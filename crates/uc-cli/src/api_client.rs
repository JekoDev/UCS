use std::{ffi::OsString, fs, io::Read, path::PathBuf};
use serde_json::{json, Value};
use uc_core::{ast::Type, semantic::TypedProgram, ParseCache, SourceUnit, Target};
use uc_project::{ResolvedProject, SplitMode, parse_relative_path, resolve_file, resolve_project};

use crate::{output, project};

#[derive(Clone, Copy)]
pub enum Format { Models, TypeScript, OpenApi, Sqlite, SqlitePython }

// Emit only models reachable from public route results.
fn public_models(program: &TypedProgram) -> Vec<&uc_core::ast::Model> {
    let by_name = program.models.iter().map(|m| (m.name.as_str(), m)).collect::<std::collections::HashMap<_, _>>();
    let mut pending = program.functions.iter().filter(|f| f.api_path.is_some())
        .filter_map(|f| f.return_type.model_dependency()).collect::<Vec<_>>();
    pending.extend(program.functions.iter().filter(|f| f.api_post)
        .filter_map(|f| f.parameters.first()?.ty.model_dependency()));
    let mut names = std::collections::BTreeSet::new();
    while let Some(name) = pending.pop() {
        if names.insert(name) {
            if let Some(model) = by_name.get(name) {
                pending.extend(model.fields.iter().filter_map(|field| field.ty.model_dependency()));
            }
        }
    }
    names.into_iter().filter_map(|name| by_name.get(name).copied()).collect()
}

fn schema(ty: &Type) -> Value {
    match ty {
        Type::String => json!({"type":"string"}),
        Type::Int => json!({"type":"string","format":"uc-int64","pattern":"^(0|-?[1-9][0-9]{0,18})$"}),
        Type::Bool => json!({"type":"boolean"}),
        Type::Float => json!({"type":"number"}),
        Type::Array(element) => json!({"type":"array","items":schema(&element.clone().ty())}),
        Type::Model(name) => json!({"$ref": format!("#/components/schemas/{name}")}),
        _ => unreachable!("checked API response"),
    }
}

fn model_schema(model: &uc_core::ast::Model) -> Value {
    let mut properties = serde_json::Map::new();
    let mut required = Vec::new();
    for field in &model.fields {
        required.push(&field.name);
        properties.insert(field.name.clone(), schema(&field.ty));
    }
    json!({"type":"object","properties":properties,"required":required,"additionalProperties":false})
}

fn ts_type(ty: &Type) -> String {
    match ty {
        Type::String | Type::Int => "string".into(),
        Type::Float => "number".into(),
        Type::Bool => "boolean".into(),
        Type::Model(name) => format!("UcModel_{name}"),
        Type::Array(element) => format!("ReadonlyArray<{}>", ts_type(&element.clone().ty())),
        _ => unreachable!("checked API response"),
    }
}

fn guard(ty: &Type) -> String {
    match ty {
        Type::String => "isText".into(),
        Type::Int => "isInt64".into(),
        Type::Float => "isFloat".into(),
        Type::Bool => "isBool".into(),
        Type::Model(name) => format!("isModel_{name}"),
        Type::Array(element) => format!("arrayOf({})", guard(&element.clone().ty())),
        _ => unreachable!("checked API response"),
    }
}

fn model_interface(model: &uc_core::ast::Model, wire: bool) -> String {
    let mut fields = String::new();
    for field in &model.fields {
        let marker = if wire && matches!(field.ty, Type::Int | Type::Array(uc_core::ast::ArrayElementType::Int)) {
            " // UC:Int"
        } else { "" };
        fields.push_str(&format!("  readonly {}: {};{marker}\n", json!(field.name), ts_type(&field.ty)));
    }
    format!("export interface UcModel_{} {{\n{fields}}}\n", model.name)
}

fn declarations(models: &[uc_core::ast::Model]) -> Result<String, String> {
    if models.is_empty() {
        return Err("no models declared in this project".into());
    }
    let mut sorted = models.iter().collect::<Vec<_>>();
    sorted.sort_by_key(|model| model.name.as_str());
    let mut text = String::new();
    for model in sorted {
        text.push('\n');
        text.push_str(&model_interface(model, true));
    }
    let digest = output::fnv1a64(text.as_bytes());
    Ok(format!("// UC wire models v1 fnv1a64={digest:016x}\n{text}"))
}

fn model_client(model: &uc_core::ast::Model) -> String {
    let name = &model.name;
    let interface = model_interface(model, false);
    let mut checks = String::new();
    for field in &model.fields {
        let key = json!(field.name);
        checks.push_str(&format!("\n    && Object.prototype.hasOwnProperty.call(value, {key}) && {}(record[{key}])", guard(&field.ty)));
    }
    format!("{interface}\nfunction isModel_{name}(value: unknown): value is UcModel_{name} {{\n  if (typeof value !== \"object\" || value === null || Array.isArray(value)) return false;\n  const record = value as Record<string, unknown>;\n  return Object.keys(record).length === {}{checks};\n}}\n", model.fields.len())
}

fn response(property: &str, description: &str, ty: &Type) -> Value {
    json!({
        "description": description,
        "content": {"application/json": {"schema": {
            "type": "object", "required": [property],
            "properties": {(property): schema(ty)}
        }}}
    })
}

fn openapi(program: &TypedProgram, sources: &[SourceUnit]) -> Option<String> {
    let mut paths = std::collections::BTreeMap::new();
    let mut routes = std::collections::HashMap::new();
    for function in &program.functions {
        let Some(path) = function.api_path.as_deref() else { continue };
        routes.entry(function.source_path.as_deref()?).or_insert_with(Vec::new).push((path, function));
    }
    if routes.is_empty() { return None; }
    // Checked spans use the concatenated source coordinates, including a separator byte.
    let mut offset = 0;
    for source in sources {
        let base = offset;
        offset += source.source.len() + 1;
        let Some(handlers) = routes.get(source.path.as_str()) else { continue };
        let (tokens, _) = uc_core::lexer::lex(&source.source);
        for &(path, function) in handlers {
            let parameters = function.parameters.iter().map(|p| json!({
                "in": "query", "name": p.name, "required": true, "allowEmptyValue": true,
                "description": "Supply exactly one value. An empty string is allowed.",
                "schema": {"type":"string"}
            })).collect::<Vec<_>>();
            let mut operation = json!({
                "operationId": format!("get_{}", function.name),
                "parameters": parameters,
                "responses": {"200": response("message", "Successful UC response", &function.return_type)}
            });
            if function.api_post {
                operation["operationId"] = json!(format!("post_{}", function.name));
                operation.as_object_mut().unwrap().remove("parameters");
                operation["requestBody"] = json!({"required":true,"content":{"application/json":{
                    "schema":schema(&function.parameters[0].ty)
                }}});
                for (status, reason) in [("400", "Invalid JSON request"), ("413", "Request too large"), ("415", "Expected application/json")] {
                    operation["responses"][status] = response("error", reason, &Type::String);
                }
            } else if !parameters.is_empty() {
                operation["responses"]["400"] = response("error", "Missing or repeated query parameter", &Type::String);
            }
            if let Some(doc) = crate::lsp::function_docs(&source.source, &tokens, function.span.start.offset - base) {
                // OpenAPI descriptions are Markdown. Preserve UC comments as plain text.
                let mut text = String::new();
                for c in doc.chars() {
                    if "\\[]<>!*_#|~".contains(c) || c == '`' { text.push('\\'); }
                    text.push(c);
                }
                operation["description"] = Value::String(text);
            }
            let method = if function.api_post { "post" } else { "get" };
            paths.insert(path, json!({(method):operation}));
        }
    }
    let mut spec = json!({
        "openapi": "3.1.0", "info": {"title": "UC API", "version": "unversioned"},
        "paths": paths
    });
    for model in public_models(program) {
        spec["components"]["schemas"][&model.name] = model_schema(model);
    }
    Some(serde_json::to_string_pretty(&spec).expect("JSON document") + "\n")
}

fn render(program: &TypedProgram) -> Option<String> {
    let mut routes = program.functions.iter()
        .filter_map(|f| f.api_path.as_deref().map(|path| (path, f)))
        .collect::<Vec<_>>();
    if routes.is_empty() { return None; }
    routes.sort_by_key(|(path, _)| *path);
    let operations = routes.into_iter().map(|(path, function)| {
        let path = serde_json::Value::from(path).to_string();
        if function.api_post {
            let body = &function.parameters[0].ty;
            return format!("{path}: (body: {}, signal?: AbortSignal) => post({path}, body, {}, {}, signal),",
                ts_type(body), guard(body), guard(&function.return_type));
        }
        let names = function.parameters.iter()
            .map(|p| serde_json::Value::from(p.name.as_str()).to_string()).collect::<Vec<_>>();
        let (argument, query) = if names.is_empty() {
            (String::new(), "{}")
        } else {
            let fields = names.iter().map(|name| format!("{name}: string")).collect::<Vec<_>>().join("; ");
            (format!("query: {{ {fields} }}, "), "query")
        };
        format!("{path}: ({argument}signal?: AbortSignal) => get({path}, [{}], {query}, {}, signal),",
            names.join(", "), guard(&function.return_type))
    }).collect::<Vec<_>>().join("\n    ");
    let models = public_models(program).into_iter().map(model_client).collect::<Vec<_>>().join("\n");
    Some(include_str!("api_client.ts").replace("/* UC_OPERATIONS */", &operations)
        .replace("/* UC_MODELS */", &models))
}

fn export_models(project: &ResolvedProject, sources: &[SourceUnit], render: impl Fn(&[uc_core::ast::Model]) -> Result<String, String>) -> Result<Option<String>, String> {
    let mut cache = ParseCache::default();
    let mut artifact = None;
    for target in &project.config.targets {
        let inspect = |program: &TypedProgram| {
            // Models are project-wide and cannot carry target directives.
            if artifact.is_none() { artifact = Some(render(&program.models)); }
        };
        let (valid, diagnostics) = match project.for_target(*target).config.split {
            SplitMode::Single => {
                let result = cache.compile_validated(&mut Default::default(), sources, *target,
                    inspect, |program| project.config.framework.and_then(|f| f.validate(program)));
                (result.generated_source.is_some(), result.diagnostics)
            }
            SplitMode::Function => {
                let result = cache.compile_split(&mut Default::default(), sources, *target, inspect);
                (result.generated_files.is_some(), result.diagnostics)
            }
        };
        crate::project::print_source_diagnostics(&project.root, &diagnostics, false);
        if !valid { return Ok(None); }
    }
    artifact.transpose()
}

pub fn run(args: &[OsString], format: Format) -> Result<i32, String> {
    let (label, usage) = match format {
        Format::Models => ("TypeScript models", "usage: uc project typescript-models [uc.project] [-o models.d.ts [--reviewed-stdin] | --check models.d.ts]"),
        Format::TypeScript => ("TypeScript client", "usage: uc project api-client [uc.project] [-o client.ts [--reviewed-stdin] | --check client.ts]"),
        Format::SqlitePython => ("SQLite Python adapter", "usage: uc project sqlite-python [uc.project] [-o uc_db.py [--reviewed-stdin] | --check uc_db.py]"),
        Format::Sqlite => ("SQLite schema", "usage: uc project sqlite-schema [uc.project] [-o schema.sql [--reviewed-stdin] | --check schema.sql]"),
        Format::OpenApi => ("OpenAPI document", "usage: uc project openapi [uc.project] [-o openapi.json [--reviewed-stdin] | --check openapi.json]"),
    };
    let mut manifest = None;
    let mut destination = None;
    let mut reviewed = false;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.to_str().ok_or(usage)? {
            "--reviewed-stdin" if !reviewed => reviewed = true,
            flag @ ("-o" | "--check") if destination.is_none() => {
                let name = args.next().and_then(|s| s.to_str()).ok_or(usage)?;
                let valid = match format {
                    Format::Models => name.ends_with(".d.ts"),
                    Format::TypeScript => name.ends_with(".ts") && !name.ends_with(".d.ts"),
                    Format::OpenApi => name.ends_with(".json"),
                    Format::Sqlite => name.ends_with(".sql"),
                    Format::SqlitePython => name.strip_suffix(".py").is_some_and(|stem|
                        stem.starts_with("uc_db") && stem.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')),
                };
                if !valid || name.starts_with('-') {
                    return Err(usage.into());
                }
                destination = Some((parse_relative_path(name, label)?, flag == "--check"));
            }
            name if !name.starts_with('-') && manifest.is_none() => manifest = Some(PathBuf::from(arg)),
            _ => return Err(usage.into()),
        }
    }
    let mut preview = Vec::new();
    if reviewed {
        if !matches!(&destination, Some((_, false))) { return Err(usage.into()); }
        std::io::stdin().lock().take(1_048_577).read_to_end(&mut preview)
            .map_err(|e| format!("cannot read {label} review: {e}"))?;
        if preview.len() > 1_048_576 { return Err(format!("{label} review exceeds 1 MiB")); }
    }
    let project = resolve_project(manifest.unwrap_or_else(|| PathBuf::from("uc.project")))?;
    let sources = project::read_project_sources(&project)?;
    let artifact = if matches!(format, Format::Models | Format::Sqlite | Format::SqlitePython) {
        let Some(text) = export_models(&project, &sources, |models| match format {
            Format::Models => declarations(models),
            _ => crate::sqlite::export(models, matches!(format, Format::SqlitePython)),
        })? else { return Ok(1) };
        text
    } else {
        let framework = project.config.framework.ok_or_else(|| format!("{label} requires a Flask or FastAPI project"))?;
        let mut artifact = None;
        let compilation = ParseCache::default().compile_validated(
            &mut Default::default(), &sources, Target::Python,
            |program| artifact = if matches!(format, Format::TypeScript) { render(program) }
                else { openapi(program, &sources) },
            |program| framework.validate(program),
        );
        project::print_source_diagnostics(&project.root, &compilation.diagnostics, false);
        if compilation.generated_source.is_none() { return Ok(1); }
        artifact.ok_or("no active @api or @post handlers in this project")?
    };
    if reviewed && preview != artifact.as_bytes() {
        return Err(format!("{label} changed since preview. Review again."));
    }
    match destination {
        None => print!("{artifact}"),
        Some((path, true)) => {
            let file = resolve_file(&project.root, &path, label)?;
            if fs::read(&file).map_err(|e| e.to_string())? != artifact.as_bytes() {
                eprintln!("{} differs from the generated {label}", path.display());
                return Ok(1);
            }
        }
        Some((path, false)) => {
            let file = project.root.join(&path);
            output::replace_file_set_transaction(&[(file, None, artifact.into_bytes())])
                .map_err(|e| format!("cannot create {} (requires a new file in an existing folder): {e}", path.display()))?;
            println!("Created {}", path.display());
        }
    }
    Ok(0)
}
