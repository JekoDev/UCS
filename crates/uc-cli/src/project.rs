use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    ffi::OsString,
    fs::{self, OpenOptions},
    io::Write,
    path::{Component, Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use uc_core::{
    compile_function_split_sources, diagnostic::Severity, SourceDiagnostic,
    SourceUnit, SplitFile, Target,
};

use crate::output::{self, OutputInspection, SourceFingerprint};
type ProjectFingerprint = SourceFingerprint<'static>;

use crate::framework::Adapter;
use uc_project::{Framework, PROJECT_MAGIC_V6,
    PROJECT_MAGIC, PROJECT_MAGIC_V2, PROJECT_MAGIC_V3, PROJECT_MAGIC_V4, PROJECT_MAGIC_V5,
    ResolvedProject, SplitMode, manifest_path_string, parse_relative_path, parse_target_list,
    resolve_file, resolve_project, validate_exclusions,
};

const PROJECT_FILE: &str = "uc.project";
const MAX_AGENT_MANIFEST_BYTES: u64 = 1024 * 1024;
const MAX_AGENT_SOURCE_FILES: usize = 2_000;
const MAX_AGENT_PROJECT_SOURCE_BYTES: u64 = 8 * 1024 * 1024;
const MAX_AGENT_FILE_BYTES: u64 = 1024 * 1024;
const MAX_AGENT_DIAGNOSTICS_PER_TARGET: usize = 2_000;
const MAX_AGENT_SYMBOLS_PER_TARGET: usize = 2_000;
const MAX_AGENT_SYMBOL_QUERY_CHARS: usize = 256;
const MAX_AGENT_RENAME_NAME_CHARS: usize = 256;
const MAX_AGENT_RENAME_EDITS: usize = 2_000;
const MAX_AGENT_FUNCTION_SOURCE_BYTES: usize = 64 * 1024;
const MAX_AGENT_FUNCTION_PROPOSAL_EDITS: usize = 2_000;
const MAX_AGENT_FUNCTION_PROPOSAL_TEXT_BYTES: usize = 1024 * 1024;
const MAX_AGENT_APPLY_PROPOSAL_BYTES: u64 = 8 * 1024 * 1024;
const MAX_AGENT_AUDIT_BYTES: usize = 16 * 1024 * 1024;
const MAX_AGENT_UNDO_CHECKPOINT_BYTES: u64 = 32 * 1024 * 1024;
const MAX_AGENT_UNDO_DEPTH: usize = 20;
const AGENT_AUDIT_FILE: &str = ".uc-agent-audit.jsonl";
const AGENT_UNDO_FILE: &str = ".uc-agent-undo.json";

enum AgentSymbolFilter {
    Search {
        query: String,
        query_lowercase: String,
        kind: Option<String>,
        path: Option<String>,
        target: Option<Target>,
    },
    Inspect {
        symbol_id: String,
        target: Option<Target>,
    },
}

impl AgentSymbolFilter {
    fn target(&self) -> Option<Target> {
        match self {
            Self::Search { target, .. } | Self::Inspect { target, .. } => *target,
        }
    }

    fn matches(&self, symbol: &serde_json::Value) -> bool {
        match self {
            Self::Search { query_lowercase, kind, path, .. } => {
                let name_matches = symbol
                    .get("name")
                    .and_then(serde_json::Value::as_str)
                    .is_some_and(|name| name.to_lowercase().contains(query_lowercase));
                let kind_matches = kind.as_ref().is_none_or(|kind| {
                    symbol.get("kind").and_then(serde_json::Value::as_str) == Some(kind)
                });
                let path_matches = path.as_ref().is_none_or(|path| {
                    symbol.get("sourcePath").and_then(serde_json::Value::as_str) == Some(path)
                });
                name_matches && kind_matches && path_matches
            }
            Self::Inspect { symbol_id, .. } => {
                symbol.get("id").and_then(serde_json::Value::as_str) == Some(symbol_id)
            }
        }
    }
}

pub fn launch(args: &[OsString], direct: bool) -> Result<i32, String> {
    let usage = if direct {
        "usage: uc run <file.uc|uc.project> [--target python|javascript|rust] [--test NAME] [--steps N]"
    } else {
        "usage: uc debug-map <uc.project|file.uc> [--target python|javascript|rust] [--test NAME]"
    };
    let mut steps = None;
    let mut args = args.iter();
    let path = PathBuf::from(args.next().ok_or(usage)?);
    let (mut target, mut test) = (None, None);
    while let Some(flag) = args.next() {
        let value = args.next().and_then(|v| v.to_str()).ok_or(usage)?;
        match flag.to_str() {
            Some("--steps") if direct && steps.is_none() => {
                steps = Some(value.parse::<u64>().ok().filter(|n| *n > 0).ok_or(usage)?);
            }
            Some("--target") if target.is_none() => target = Some(Target::parse(value).ok_or(usage)?),
            Some("--test") if test.is_none() => test = Some(value),
            _ => return Err(usage.into()),
        }
    }
    let (sources, split, target) = if path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("uc")) {
        let source = fs::read_to_string(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        (vec![SourceUnit { path:path.file_name().and_then(|s| s.to_str()).ok_or(usage)?.into(), source }],
            false, target.unwrap_or(Target::Python))
    } else {
        if path.file_name().is_none_or(|name| name != PROJECT_FILE) { return Err(usage.into()); }
        let project = resolve_project(path)?;
        let selected = target.unwrap_or(project.config.target);
        if !project.config.targets.contains(&selected) { return Err("target is not configured in this project".into()); }
        (read_project_sources(&project)?, project.config.split == SplitMode::Function, selected)
    };
    let (suite, issues) = uc_core::TestSuite::discover(&sources, split, target);
    for issue in &issues {
        super::print_diagnostics(Path::new(&issue.path), std::slice::from_ref(&issue.diagnostic), false);
    }
    let Some(suite) = suite else { return Ok(1); };
    if direct {
        return crate::execute::execute(&suite, test, steps.unwrap_or(10_000_000));
    }
    let (program, marks) = uc_core::source_map::debug_program(&suite, test)
        .ok_or("unknown @test function for selected target")?;
    let inputs: Vec<_> = sources.iter().map(|unit| serde_json::json!({
        "path":unit.path, "text":unit.source
    })).collect();
    println!("{}", serde_json::json!({"version":1,"target":target.name(),"sources":inputs,
        "program":program,"marks":marks}));
    Ok(0)
}

pub fn tests_command(args: &[OsString]) -> Result<i32, String> {
    const USAGE: &str = "usage: uc test [uc.project|file.uc] (--list [--json] | --emit NAME) [--target python|javascript|rust]";
    let (mut path, mut target, mut emit) = (None, None, None);
    let (mut list, mut json) = (false, false);
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.to_str().ok_or(USAGE)? {
            "--list" if !list => list = true,
            "--json" if !json => json = true,
            "--emit" if emit.is_none() => emit = Some(args.next().and_then(|v| v.to_str()).ok_or(USAGE)?),
            "--target" if target.is_none() => target = Some(args.next().and_then(|v| v.to_str()).and_then(Target::parse).ok_or(USAGE)?),
            s if path.is_none() && !s.starts_with('-') => path = Some(PathBuf::from(arg)),
            _ => return Err(USAGE.into()),
        }
    }
    if list == emit.is_some() || (json && !list) { return Err(USAGE.into()); }
    let path = path.unwrap_or_else(|| PathBuf::from(PROJECT_FILE));
    let (sources, targets, split) = if path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("uc")) {
        let source = fs::read_to_string(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        (vec![SourceUnit { path:path.file_name().ok_or(USAGE)?.to_string_lossy().into_owned(), source }],
            vec![target.unwrap_or(Target::Python)], false)
    } else {
        let project = resolve_project(path)?;
        let targets = match target {
            Some(t) if project.config.targets.contains(&t) => vec![t],
            Some(_) => return Err("target is not configured in this project".into()),
            None => project.config.targets.clone(),
        };
        (read_project_sources(&project)?, targets, project.config.split == SplitMode::Function)
    };
    if emit.is_some() && targets.len() != 1 { return Err("choose one --target for --emit".into()); }
    let mut tests = Vec::new();
    let mut diagnostics = Vec::new();
    let mut failed = false;
    for selected in targets {
        let (suite, issues) = uc_core::TestSuite::discover(&sources, split, selected);
        for issue in &issues {
            if !json { super::print_diagnostics(Path::new(&issue.path), std::slice::from_ref(&issue.diagnostic), false); }
            diagnostics.push(agent_rename_diagnostic(selected, issue));
        }
        let Some(suite) = suite else { failed = true; continue; };
        if let Some(name) = emit {
            let program = suite.emit(name).ok_or_else(|| format!("unknown @test function '{name}' for {}", selected.name()))?;
            print!("{program}");
            return Ok(0);
        }
        for case in suite.cases() {
            let pos = case.span.start;
            if !json { println!("{} {} {}:{}:{}", selected.name(), case.name, case.path, pos.line, pos.column); }
            tests.push(serde_json::json!({"target":selected.name(), "name":case.name, "path":case.path,
                "line":pos.line, "column":pos.column}));
        }
    }
    if json { println!("{}", serde_json::json!({"tests":tests, "diagnostics":diagnostics})); }
    Ok(i32::from(failed))
}

pub fn run(args: &[OsString]) -> Result<i32, String> {
    let action = args
        .first()
        .ok_or("usage: uc project <init|sources|plan|build|typescript-models|api-client|openapi|sqlite-schema|sqlite-python|framework-plan|framework-switch> [path] [options]")?
        .to_string_lossy();
    match action.as_ref() {
        "init" => init(&args[1..]),
        "typescript-models" => crate::api_client::run(&args[1..], crate::api_client::Format::Models),
        "api-client" => crate::api_client::run(&args[1..], crate::api_client::Format::TypeScript),
        "sqlite-python" => crate::api_client::run(&args[1..], crate::api_client::Format::SqlitePython),
        "sqlite-schema" => crate::api_client::run(&args[1..], crate::api_client::Format::Sqlite),
        "openapi" => crate::api_client::run(&args[1..], crate::api_client::Format::OpenApi),
        "framework-plan" => framework_plan(&args[1..], false),
        "framework-switch" => framework_plan(&args[1..], true),
        "sources" => sources(&args[1..]),
        "plan" => plan(&args[1..]),
        "build" => build(&args[1..]),
        _ => Err(format!("unknown project command '{action}'; choose init, sources, plan, build, typescript-models, api-client, openapi, sqlite-schema, sqlite-python, framework-plan or framework-switch")),
    }
}

fn framework_plan(args: &[OsString], apply: bool) -> Result<i32, String> {
    const USAGE: &str = "usage: uc project framework-plan <flask|fastapi> [uc.project] [--json [--review]] or framework-switch <flask|fastapi> [uc.project] --reviewed-stdin --accept <file> ...";
    let adapter = Framework::parse(args.first().and_then(|v| v.to_str()).ok_or(USAGE)?)?;
    let mut path = None;
    let mut json = false;
    let mut review = false;
    let mut accepted = BTreeSet::new();
    let mut arguments = args[1..].iter();
    while let Some(arg) = arguments.next() {
        match arg.to_str().ok_or(USAGE)? {
            "--json" if !json => json = true,
            "--review" if !apply && !review => review = true,
            "--reviewed-stdin" if apply && !review => review = true,
            "--accept" if apply => {
                let name = arguments.next().and_then(|v| v.to_str()).ok_or(USAGE)?;
                if !accepted.insert(name) { return Err(format!("duplicate acceptance for {name}")); }
            }
            value if !value.starts_with('-') && path.is_none() => path = Some(PathBuf::from(value)),
            _ => return Err(USAGE.into()),
        }
    }
    if (apply && !review) || (!apply && review && !json) { return Err(USAGE.into()); }
    let reviewed = if apply {
        Some(serde_json::from_reader::<_, serde_json::Value>(std::io::stdin().lock())
            .map_err(|e| format!("invalid framework review: {e}"))?)
    } else { None };
    let path = path.unwrap_or_else(|| PathBuf::from(PROJECT_FILE));
    if path.file_name().is_none_or(|f| f != PROJECT_FILE) { return Err(USAGE.into()); }
    let manifest = output::read_regular_file_if_present(&path, "project manifest")?.ok_or("missing uc.project")?;
    let mut project = resolve_project(path)?;
    let manifest_path = project.root.join(PROJECT_FILE);
    if output::read_regular_file_if_present(&manifest_path, "project manifest")?.as_ref() != Some(&manifest) {
        return Err("manifest changed during framework review".into());
    }
    let current = project.config.framework.ok_or("framework-plan needs a UC-PROJECT 6 web project")?;
    let sources = read_project_sources(&project)?;
    project.config.framework = Some(adapter);
    let checked = project.config.compile_single(&sources, project.config.target);
    let compatible = checked.generated_source.is_some();
    let diagnostics = checked.diagnostics.iter().map(|d| serde_json::json!({
        "path":d.path, "code":d.diagnostic.code, "message":d.diagnostic.message,
        "line":d.diagnostic.span.start.line, "column":d.diagnostic.span.start.column,
    })).collect::<Vec<_>>();
    let destination = adapter.scaffold();
    let mut files = Vec::new();
    let mut changes = Vec::new();
    let mut entries = Vec::new();
    let mut blockers = Vec::new();
    if !compatible { blockers.push("Resolve the UC diagnostics.".to_owned()); }
    let upgrade = current == adapter;
    for (name, mut original) in current.scaffold().files {
        let next = destination.files.iter().find(|(path, _)| *path == name)
            .ok_or_else(|| format!("no corresponding template file for {name}"))?;
        let file = project.root.join(name);
        let legacy = (upgrade && name == "app.py").then(|| [
            ("greeting-template", crate::framework::greeting_app(current)),
            ("routes-template", crate::framework::routes_app(current)),
            ("forms-template", crate::framework::legacy_forms_app(current)),
            ("model-forms-template", crate::framework::model_forms_app(current)),
        ]);
        let status = match fs::symlink_metadata(&file) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => "missing",
            Err(_) => "unreadable",
            Ok(meta) if !meta.is_file() || meta.file_type().is_symlink() => "not-regular",
            Ok(meta) if meta.len() != original.len() as u64 &&
                legacy.as_ref().is_none_or(|versions| versions.iter().all(|(_, old)| meta.len() != old.len() as u64)) => "modified",
            Ok(_) => match fs::read(&file) {
                Ok(bytes) if bytes == original.as_bytes() => "template",
                Ok(bytes) => match legacy.into_iter().flatten().find(|(_, old)| bytes == old.as_bytes()) {
                    Some((label, old)) => { original = old; label }
                    None => "modified",
                },
                Err(_) => "unreadable",
            },
        };
        let known_previous = matches!(status, "greeting-template" | "routes-template" | "forms-template" | "model-forms-template");
        if upgrade && name == "app.py" && !known_previous {
            blockers.push(if status == "template" {
                "The route adapter is already current.".to_owned()
            } else {
                format!("app.py is {status}. Preserve it and merge the route adapter manually.")
            });
        }
        files.push(serde_json::json!({"path":name, "status":status, "templateChanges":original != next.1}));
        if original != next.1 {
            if status != "template" && !known_previous {
                blockers.push(format!("{name} is {status}. Preserve it and migrate manually."));
            } else {
                changes.push(serde_json::json!({"path":name,"before":original,"after":next.1}));
                entries.push((file, Some(original.into_bytes()), next.1.as_bytes().to_vec()));
            }
        }
    }
    // Replace only the manifest value. Preserve comments, whitespace, and line endings.
    let original = std::str::from_utf8(&manifest).map_err(|e| e.to_string())?;
    let mut updated = String::new();
    for line in original.split_inclusive('\n') {
        if let Some(value) = line.strip_prefix("framework=") {
            if value.trim() != current.name() { return Err("framework changed during review".into()); }
            let replacement = line.replacen(current.name(), adapter.name(), 1);
            if !upgrade {
                changes.push(serde_json::json!({"path":PROJECT_FILE,"before":line,"after":replacement}));
            }
            updated.push_str(&replacement);
        } else {
            updated.push_str(line);
        }
    }
    let manifest_stamp = output::fnv1a64(&manifest);
    if !upgrade { entries.push((manifest_path, Some(manifest), updated.into_bytes())); }
    let notes: &[&str] = if upgrade { &[
        "Only app.py changes. Active @api and @post handlers become public GET and POST routes with forms on /ui without authentication.",
        "Review your UC handlers, generate again and restart the local server. Existing tests remain unchanged.",
    ] } else { &[
        "Review app.py, native tests and dependencies manually. Preserve custom routes.",
        "Flask uses WSGI on port 5000. FastAPI uses ASGI with Uvicorn on port 8000 in this template.",
        "FastAPI exposes OpenAPI and documentation routes. Flask does not generate them.",
        "Repeated name parameters select the first value in Flask and the last in FastAPI.",
    ] };
    let mut report = serde_json::json!({
        "from":current.name(),"to":adapter.name(),"bindingCompatible":compatible,
        "diagnostics":diagnostics,"files":files,"notes":notes,"writes":false,
        "nativeCodeValidated":false,"canSwitch":blockers.is_empty(),"blockers":blockers,
    });
    if review {
        report["review"] = serde_json::json!({
            "root":project.root.to_string_lossy(), "changes":changes,
            "manifest":format!("{manifest_stamp:016x}"),
            "sources":format!("{:016x}",SourceFingerprint::project(&sources, true).digest()),
        });
    }
    if let Some(reviewed) = reviewed {
        if !blockers.is_empty() { return Err(blockers.join(" ")); }
        if report != reviewed { return Err("framework review is stale or modified. Review again.".into()); }
        let required = entries.iter().map(|(path, _, _)| path.file_name().unwrap().to_str().unwrap()).collect::<BTreeSet<_>>();
        if accepted != required { return Err("accept exactly the reviewed files".into()); }
        let backups = output::replace_file_set_transaction(&entries)
            .map_err(|e| format!("framework switch failed: {e}"))?;
        if json {
            println!("{}", serde_json::json!({"framework":adapter.name(),"written":required,"backupWarnings":backups}));
        } else {
            if upgrade {
                println!("Updated app.py. Generate again, run the HTTP tests and restart the local server.");
            } else {
                println!("Switched to {}. Install the new dependencies and run the HTTP tests.", adapter.name());
            }
            for path in backups { eprintln!("Retained backup: {}", path.display()); }
        }
        return Ok(0);
    }
    if json {
        println!("{report}");
    } else {
        println!("{} -> {} (read only)", current.name(), adapter.name());
        println!("UC binding compatible: {compatible}. Native code was not validated.");
        for issue in &checked.diagnostics { println!("{}: {}", issue.path, issue.diagnostic); }
        for file in files {
            println!("{}: {}{}", file["path"].as_str().unwrap(), file["status"].as_str().unwrap(),
                if file["templateChanges"] == true { " (different template)" } else { "" });
        }
        for note in notes { println!("- {note}"); }
        for blocker in blockers { println!("Blocked: {blocker}"); }
    }
    Ok(i32::from(!compatible))
}

/// Return the resolved input set without compiling sources or inspecting outputs.
/// This supports editor integrations that need project-aware diagnostics for unsaved buffers.
fn sources(args: &[OsString]) -> Result<i32, String> {
    let mut manifest_path: Option<PathBuf> = None;
    let mut json = false;
    for argument in args {
        match argument.to_string_lossy().as_ref() {
            "--json" => json = true,
            option if option.starts_with('-') => return Err(format!("unknown option '{option}'")),
            _ if manifest_path.is_none() => manifest_path = Some(PathBuf::from(argument)),
            _ => return Err("uc project sources accepts one project manifest".to_owned()),
        }
    }
    if !json {
        return Err("uc project sources requires --json".to_owned());
    }
    let resolved = resolve_project(manifest_path.unwrap_or_else(|| PathBuf::from(PROJECT_FILE)))?;
    let source_paths = resolved.source_paths();
    let excluded_paths = resolved.config.excluded_sources
        .iter()
        .map(|path| manifest_path_string(path))
        .collect::<Vec<_>>();
    println!("{}", serde_json::json!({
        "framework": resolved.config.framework.map(Framework::name),
        "target": resolved.config.target.name(),
        "targets": resolved.config.targets.iter().map(|target| target.name()).collect::<Vec<_>>(),
        "outputPaths": resolved.config.targets.iter().map(|&target| {
            (target.name(), manifest_path_string(&resolved.output_for(target)))
        }).collect::<std::collections::BTreeMap<_, _>>(),
        "split": match resolved.config.split { SplitMode::Single => "single", SplitMode::Function => "function" },
        "sourceRoot": resolved.config.source_root.then(|| manifest_path_string(&resolved.config.source)),
        "sources": source_paths,
        "excluded": excluded_paths,
        "writes": false,
    }));
    Ok(0)
}

pub(crate) fn agent_project_inspect(manifest_path: &Path) -> Result<serde_json::Value, String> {
    let resolved = resolve_agent_project(manifest_path)?;
    let contents = fs::read_to_string(manifest_path)
        .map_err(|error| format!("cannot read project manifest: {error}"))?;
    let source_count = resolved.source_files.len();
    let sources = resolved.source_files.iter()
        .take(MAX_AGENT_SOURCE_FILES)
        .map(|(relative, _)| manifest_path_string(relative))
        .collect::<Vec<_>>();
    Ok(serde_json::json!({
        "schemaVersion": "uc.agent.project/1",
        "root": resolved.root.to_string_lossy(),
        "framework": resolved.config.framework.map(Framework::name),
        "projectFormat": contents.lines().next().unwrap_or(""),
        "target": resolved.config.target.name(),
        "targets": resolved.config.targets.iter().map(|target| target.name()).collect::<Vec<_>>(),
        "split": if resolved.config.split == SplitMode::Single { "single" } else { "function" },
        "source": (!resolved.config.source_root).then(|| manifest_path_string(&resolved.config.source)),
        "sourceRoot": resolved.config.source_root.then(|| manifest_path_string(&resolved.config.source)),
        "outputRoot": manifest_path_string(&resolved.config.output),
        "sourceCount": source_count,
        "sources": sources,
        "excluded": resolved.config.excluded_sources.iter().map(|path| manifest_path_string(path)).collect::<Vec<_>>(),
        "truncated": source_count > MAX_AGENT_SOURCE_FILES,
        "writes": false,
    }))
}

pub(crate) fn agent_file_inspect(manifest_path: &Path, requested_path: &str) -> Result<serde_json::Value, String> {
    let relative = parse_relative_path(requested_path, "source path")?;
    if manifest_path_string(&relative) != requested_path {
        return Err("source path must use normalized project-relative '/' separators".to_owned());
    }
    let resolved = resolve_agent_project(manifest_path)?;
    let (_, absolute) = resolved.source_files.iter()
        .find(|(path, _)| *path == relative)
        .ok_or_else(|| format!("'{requested_path}' is not an included UC source file"))?;
    let verified = resolve_file(&resolved.root, &relative, "UC source")?;
    if &verified != absolute {
        return Err("UC source changed while resolving the project; retry the request".to_owned());
    }
    let metadata = fs::symlink_metadata(&verified)
        .map_err(|error| format!("cannot inspect UC source '{requested_path}': {error}"))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err("UC source must be a regular file, not a symlink".to_owned());
    }
    if metadata.len() > MAX_AGENT_FILE_BYTES {
        return Err(format!("UC source '{requested_path}' exceeds the 1 MiB agent read limit"));
    }
    let contents = fs::read(&verified)
        .map_err(|error| format!("cannot read UC source '{requested_path}': {error}"))?;
    let contents = String::from_utf8(contents)
        .map_err(|_| format!("UC source '{requested_path}' is not valid UTF-8"))?;
    Ok(serde_json::json!({
        "schemaVersion": "uc.agent.source/1",
        "path": requested_path,
        "contents": contents,
        "readOnly": true,
    }))
}

pub(crate) fn agent_validate(manifest_path: &Path) -> Result<serde_json::Value, String> {
    let resolved = resolve_agent_project(manifest_path)?;
    ensure_agent_project_limits(&resolved)?;
    let sources = read_project_sources(&resolved)?;
    let mut target_results = Vec::new();
    let mut overall_valid = true;
    for target in &resolved.config.targets {
        let target_project = resolved.for_target(*target);
        let diagnostics = match target_project.config.split {
            SplitMode::Single => resolved.config.compile_single(&sources, *target).diagnostics,
            SplitMode::Function => compile_function_split_sources(&sources, *target).diagnostics,
        };
        let valid = diagnostics.iter().all(|item| item.diagnostic.severity != Severity::Error);
        overall_valid &= valid;
        let diagnostic_count = diagnostics.len();
        let serialized_diagnostics = diagnostics.iter()
            .take(MAX_AGENT_DIAGNOSTICS_PER_TARGET)
            .map(|item| {
                let diagnostic = &item.diagnostic;
                serde_json::json!({
                    "target": target.name(),
                    "path": item.path,
                    "code": diagnostic.code,
                    "severity": super::severity_name(diagnostic.severity),
                    "message": diagnostic.message,
                    "line": diagnostic.span.start.line,
                    "column": diagnostic.span.start.column,
                    "endLine": diagnostic.span.end.line,
                    "endColumn": diagnostic.span.end.column,
                })
            })
            .collect::<Vec<_>>();
        target_results.push(serde_json::json!({
            "target": target.name(),
            "valid": valid,
            "diagnosticCount": diagnostic_count,
            "diagnostics": serialized_diagnostics,
            "truncated": diagnostic_count > MAX_AGENT_DIAGNOSTICS_PER_TARGET,
        }));
    }
    Ok(serde_json::json!({
        "schemaVersion": "uc.agent.validation/1",
        "valid": overall_valid,
        "targets": target_results,
        "writes": false,
        "executesGeneratedCode": false,
    }))
}

pub(crate) fn agent_symbols(manifest_path: &Path) -> Result<serde_json::Value, String> {
    let resolved = resolve_agent_project(manifest_path)?;
    agent_symbols_for_project(&resolved, None)
}

pub(crate) fn agent_symbol_search(
    manifest_path: &Path,
    query: &str,
    kind: Option<&str>,
    path: Option<&str>,
    target: Option<&str>,
) -> Result<serde_json::Value, String> {
    if query.trim().is_empty() {
        return Err("symbol.search requires a non-empty query".to_owned());
    }
    if query.chars().count() > MAX_AGENT_SYMBOL_QUERY_CHARS {
        return Err(format!("symbol.search query exceeds the {MAX_AGENT_SYMBOL_QUERY_CHARS}-character limit"));
    }
    if let Some(kind) = kind {
        if !matches!(kind, "function" | "parameter" | "local") {
            return Err("symbol.search kind must be function, parameter, or local".to_owned());
        }
    }
    let resolved = resolve_agent_project(manifest_path)?;
    let target_filter = agent_target_filter(&resolved, target)?;
    let path_filter = path.map(|requested_path| {
        let relative = parse_relative_path(requested_path, "source path")?;
        if manifest_path_string(&relative) != requested_path {
            return Err("source path must use normalized project-relative '/' separators".to_owned());
        }
        if !resolved.source_files.iter().any(|(candidate, _)| candidate == &relative) {
            return Err(format!("'{requested_path}' is not an included UC source file"));
        }
        Ok(requested_path.to_owned())
    }).transpose()?;
    let filter = AgentSymbolFilter::Search {
        query: query.to_owned(),
        query_lowercase: query.to_lowercase(),
        kind: kind.map(str::to_owned),
        path: path_filter,
        target: target_filter,
    };
    agent_symbols_for_project(&resolved, Some(&filter))
}

pub(crate) fn agent_symbol_inspect(
    manifest_path: &Path,
    symbol_id: &str,
    target: Option<&str>,
) -> Result<serde_json::Value, String> {
    if symbol_id.len() > 20 {
        return Err("symbol.inspect symbol ID exceeds the 20-digit limit".to_owned());
    }
    if symbol_id.is_empty() || !symbol_id.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err("symbol.inspect requires a decimal stable symbol ID".to_owned());
    }
    let symbol_id = symbol_id
        .parse::<u64>()
        .map_err(|_| "symbol.inspect symbol ID is outside the supported range".to_owned())?
        .to_string();
    let resolved = resolve_agent_project(manifest_path)?;
    let target_filter = agent_target_filter(&resolved, target)?;
    let filter = AgentSymbolFilter::Inspect { symbol_id, target: target_filter };
    agent_symbols_for_project(&resolved, Some(&filter))
}

pub(crate) fn agent_symbol_rename(
    manifest_path: &Path,
    symbol_id: &str,
    new_name: &str,
) -> Result<serde_json::Value, String> {
    if symbol_id.len() > 20 {
        return Err("symbol.rename symbol ID exceeds the 20-digit limit".to_owned());
    }
    if symbol_id.is_empty() || !symbol_id.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err("symbol.rename requires a decimal stable symbol ID".to_owned());
    }
    let symbol_id = symbol_id
        .parse::<u64>()
        .map_err(|_| "symbol.rename symbol ID is outside the supported range".to_owned())?;
    if new_name.chars().count() > MAX_AGENT_RENAME_NAME_CHARS {
        return Err(format!("symbol.rename newName exceeds the {MAX_AGENT_RENAME_NAME_CHARS}-character limit"));
    }
    if uc_core::semantic::is_builtin(new_name) || !agent_is_identifier(new_name) {
        return Err("symbol.rename newName must be a non-keyword UC identifier other than the built-ins 'print', 'length', 'arrayAppend', 'assert', 'dbGet', 'dbPage', 'dbKeys', 'dbInsert', 'dbUpdate' and 'dbDelete'".to_owned());
    }

    let resolved = resolve_agent_project(manifest_path)?;
    ensure_agent_project_limits(&resolved)?;
    let sources = read_project_sources(&resolved)?;
    let contexts = agent_rename_contexts(&sources);
    let allow_split_directives = resolved.config.split == SplitMode::Function;
    let mut candidate: Option<(String, String)> = None;
    let mut edits = BTreeMap::new();
    let mut diagnostics = Vec::new();
    let mut project_valid = true;

    for target in &resolved.config.targets {
        let (typed, target_diagnostics) = uc_core::analyze_sources(&sources, allow_split_directives, *target);
        diagnostics.extend(target_diagnostics.iter()
            .take(MAX_AGENT_DIAGNOSTICS_PER_TARGET)
            .map(|item| agent_rename_diagnostic(*target, item)));
        if typed.is_none() {
            project_valid = false;
            continue;
        }
        let typed = typed.as_ref().unwrap();
        agent_find_rename_declarations(typed, symbol_id, &contexts, &mut candidate, &mut edits)?;
        if let Some((name, kind)) = candidate.as_ref() {
            let mut mapped = true;
            agent_collect_rename_references(
                typed,
                symbol_id,
                name,
                kind == "function",
                &contexts,
                &mut edits,
                &mut mapped,
            );
            if !mapped {
                return Err("symbol.rename could not map every typed occurrence back to its source token".to_owned());
            }
        }
    }

    let found = candidate.is_some();
    let (old_name, kind) = candidate.unwrap_or_default();
    if edits.values().map(BTreeMap::len).sum::<usize>() > MAX_AGENT_RENAME_EDITS {
        return Err(format!("symbol.rename exceeds the {MAX_AGENT_RENAME_EDITS}-edit limit"));
    }
    if !project_valid || !found {
        return Ok(serde_json::json!({
            "schemaVersion": "uc.agent.rename/1",
            "symbolId": symbol_id.to_string(),
            "found": found,
            "kind": if found { serde_json::Value::String(kind) } else { serde_json::Value::Null },
            "oldName": if found { serde_json::Value::String(old_name) } else { serde_json::Value::Null },
            "newName": new_name,
            "valid": false,
            "changes": [],
            "diagnostics": diagnostics,
            "writes": false,
            "executesGeneratedCode": false,
        }));
    }

    if old_name == new_name {
        return Ok(serde_json::json!({
            "schemaVersion": "uc.agent.rename/1",
            "symbolId": symbol_id.to_string(),
            "found": true,
            "kind": kind,
            "oldName": old_name,
            "newName": new_name,
            "valid": true,
            "changes": [],
            "diagnostics": diagnostics,
            "writes": false,
            "executesGeneratedCode": false,
        }));
    }

    let mut updated_sources = sources.clone();
    let mut changes = Vec::new();
    for (path, ranges) in &edits {
        let Some(source) = updated_sources.iter_mut().find(|source| &source.path == path) else {
            return Err(format!("symbol.rename source '{path}' is no longer in the resolved project"));
        };
        let mut file_edits = Vec::new();
        for ((start, end), range) in ranges {
            if *end > source.source.len() || *start >= *end || &source.source[*start..*end] != old_name {
                return Err(format!("symbol.rename source span for '{}' is no longer valid", source.path));
            }
            file_edits.push(serde_json::json!({
                "startOffset": start,
                "endOffset": end,
                "line": range.line,
                "column": range.column,
                "endLine": range.end_line,
                "endColumn": range.end_column,
                "oldText": old_name,
                "newText": new_name,
            }));
        }
        for ((start, end), _) in ranges.iter().rev() {
            source.source.replace_range(*start..*end, new_name);
        }
        changes.push(serde_json::json!({ "path": path, "edits": file_edits }));
    }

    diagnostics.clear();
    let mut valid = true;
    for target in &resolved.config.targets {
        let target_diagnostics = if allow_split_directives {
            compile_function_split_sources(&updated_sources, *target).diagnostics
        } else {
            resolved.config.compile_single(&updated_sources, *target).diagnostics
        };
        if target_diagnostics.iter().any(|item| item.diagnostic.severity == Severity::Error) {
            valid = false;
        }
        diagnostics.extend(target_diagnostics.iter()
            .take(MAX_AGENT_DIAGNOSTICS_PER_TARGET)
            .map(|item| agent_rename_diagnostic(*target, item)));
    }
    Ok(serde_json::json!({
        "schemaVersion": "uc.agent.rename/1",
        "symbolId": symbol_id.to_string(),
        "found": true,
        "kind": kind,
        "oldName": old_name,
        "newName": new_name,
        "valid": valid,
        "changes": if valid { changes } else { Vec::new() },
        "diagnostics": diagnostics,
        "writes": false,
        "executesGeneratedCode": false,
    }))
}

pub(crate) fn agent_function_create(
    manifest_path: &Path,
    requested_path: &str,
    function_source: &str,
) -> Result<serde_json::Value, String> {
    if requested_path.chars().count() > 1_024 {
        return Err("function.create path exceeds the 1024-character limit".to_owned());
    }
    if function_source.len() > MAX_AGENT_FUNCTION_SOURCE_BYTES {
        return Err(format!("function.create source exceeds the {} KiB limit", MAX_AGENT_FUNCTION_SOURCE_BYTES / 1024));
    }
    let relative = parse_relative_path(requested_path, "function.create path")?;
    if manifest_path_string(&relative) != requested_path {
        return Err("function.create path must use normalized project-relative '/' separators".to_owned());
    }
    if !relative.extension().and_then(|extension| extension.to_str()).is_some_and(|extension| extension.eq_ignore_ascii_case("uc")) {
        return Err("function.create path must name an included .uc source file".to_owned());
    }

    let (tokens, lex_diagnostics) = uc_core::lexer::lex(function_source);
    let (snippet, parse_diagnostics) = uc_core::parser::parse(&tokens);
    if lex_diagnostics.iter().chain(parse_diagnostics.iter()).any(|item| item.severity == Severity::Error) {
        return Err("function.create source must parse as exactly one top-level UC function".to_owned());
    }
    if snippet.functions.len() != 1 || !snippet.imports.is_empty() {
        return Err("function.create source must contain exactly one top-level UC function and no imports".to_owned());
    }
    let function_name = snippet.functions[0].name.clone();

    let resolved = resolve_agent_project(manifest_path)?;
    ensure_agent_project_limits(&resolved)?;
    let Some((_, absolute)) = resolved.source_files.iter().find(|(path, _)| path == &relative) else {
        return Err(format!("'{requested_path}' is not an included UC source file"));
    };
    let verified = resolve_file(&resolved.root, &relative, "UC source")?;
    if &verified != absolute {
        return Err("UC source changed while resolving the project; retry the request".to_owned());
    }

    let sources = read_project_sources(&resolved)?;
    let Some(original) = sources.iter().find(|source| source.path == requested_path) else {
        return Err(format!("'{requested_path}' is no longer an included UC source file"));
    };
    let mut insertion = String::new();
    if !original.source.is_empty() {
        if original.source.ends_with("\n\n") {
            // Existing blank line already separates the appended function.
        } else if original.source.ends_with('\n') {
            insertion.push('\n');
        } else {
            insertion.push_str("\n\n");
        }
    }
    insertion.push_str(function_source);
    if !insertion.ends_with('\n') {
        insertion.push('\n');
    }
    if original.source.len().saturating_add(insertion.len()) > MAX_AGENT_FILE_BYTES as usize {
        return Err("function.create would exceed the 1 MiB source-file agent limit".to_owned());
    }
    let current_project_bytes = sources.iter().map(|source| source.source.len() as u64).sum::<u64>();
    if current_project_bytes.saturating_add(insertion.len() as u64) > MAX_AGENT_PROJECT_SOURCE_BYTES {
        return Err("function.create would exceed the 8 MiB project-source agent limit".to_owned());
    }

    let mut updated_sources = sources.clone();
    let Some(updated) = updated_sources.iter_mut().find(|source| source.path == requested_path) else {
        return Err(format!("'{requested_path}' is no longer an included UC source file"));
    };
    let insertion_offset = updated.source.len();
    let line = updated.source.bytes().filter(|byte| *byte == b'\n').count() + 1;
    let column = updated.source.rsplit('\n').next().unwrap_or_default().chars().count() + 1;
    updated.source.push_str(&insertion);

    let mut valid = true;
    let mut diagnostics = Vec::new();
    let mut diagnostic_count = 0usize;
    let mut diagnostics_truncated = false;
    for target in &resolved.config.targets {
        let target_diagnostics = if resolved.config.split == SplitMode::Function {
            compile_function_split_sources(&updated_sources, *target).diagnostics
        } else {
            resolved.config.compile_single(&updated_sources, *target).diagnostics
        };
        if target_diagnostics.iter().any(|item| item.diagnostic.severity == Severity::Error) {
            valid = false;
        }
        diagnostic_count = diagnostic_count.saturating_add(target_diagnostics.len());
        diagnostics_truncated |= target_diagnostics.len() > MAX_AGENT_DIAGNOSTICS_PER_TARGET;
        diagnostics.extend(target_diagnostics.iter()
            .take(MAX_AGENT_DIAGNOSTICS_PER_TARGET)
            .map(|item| agent_rename_diagnostic(*target, item)));
    }

    Ok(serde_json::json!({
        "schemaVersion": "uc.agent.function-create/1",
        "path": requested_path,
        "functionName": function_name,
        "valid": valid,
        "changes": if valid { vec![serde_json::json!({
            "path": requested_path,
            "edits": [{
                "startOffset": insertion_offset,
                "endOffset": insertion_offset,
                "line": line,
                "column": column,
                "oldText": "",
                "newText": insertion,
            }]
        })] } else { Vec::new() },
        "diagnosticCount": diagnostic_count,
        "diagnosticsTruncated": diagnostics_truncated,
        "diagnostics": diagnostics,
        "writes": false,
        "executesGeneratedCode": false,
    }))
}

pub(crate) fn agent_function_delete(
    manifest_path: &Path,
    function_id: &str,
) -> Result<serde_json::Value, String> {
    if function_id.len() > 20 {
        return Err("function.delete function ID exceeds the 20-digit limit".to_owned());
    }
    if function_id.is_empty() || !function_id.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err("function.delete requires a decimal stable function ID".to_owned());
    }
    let function_id = function_id
        .parse::<u64>()
        .map_err(|_| "function.delete function ID is outside the supported range".to_owned())?;

    let resolved = resolve_agent_project(manifest_path)?;
    ensure_agent_project_limits(&resolved)?;
    let sources = read_project_sources(&resolved)?;
    let contexts = agent_rename_contexts(&sources);
    let allow_split_directives = resolved.config.split == SplitMode::Function;
    let mut function_name: Option<String> = None;
    let mut edits = BTreeMap::<String, BTreeMap<(usize, usize), AgentRenameRange>>::new();
    let mut diagnostics = Vec::new();
    let mut baseline_valid = true;
    let mut baseline_diagnostic_count = 0usize;
    let mut baseline_diagnostics_truncated = false;

    for target in &resolved.config.targets {
        let (typed, target_diagnostics) = uc_core::analyze_sources(&sources, allow_split_directives, *target);
        baseline_diagnostic_count = baseline_diagnostic_count.saturating_add(target_diagnostics.len());
        baseline_diagnostics_truncated |= target_diagnostics.len() > MAX_AGENT_DIAGNOSTICS_PER_TARGET;
        diagnostics.extend(target_diagnostics.iter()
            .take(MAX_AGENT_DIAGNOSTICS_PER_TARGET)
            .map(|item| agent_rename_diagnostic(*target, item)));
        let Some(typed) = typed else {
            baseline_valid = false;
            continue;
        };
        for function in typed.functions.iter().filter(|function| function.id.0 == function_id) {
            if let Some(existing_name) = &function_name {
                if existing_name != &function.name {
                    return Err("function.delete ID resolves to more than one function name".to_owned());
                }
            } else {
                function_name = Some(function.name.clone());
            }
            let Some(source) = function.source_path.as_deref()
                .and_then(|path| sources.iter().find(|source| source.path == path)) else {
                return Err("function.delete could not locate the function's source file".to_owned());
            };
            let Some(range) = agent_function_delete_range(
                &contexts,
                &source.path,
                &source.source,
                function.span,
                function.exported,
                true,
            ) else {
                return Err("function.delete could not map the function declaration safely".to_owned());
            };
            edits.entry(source.path.clone()).or_default().insert((range.start, range.end), range);
        }
    }

    let found = function_name.is_some();
    let edit_count = edits.values().map(BTreeMap::len).sum::<usize>();
    let deleted_bytes = edits.values().flat_map(BTreeMap::values).map(|range| range.end - range.start).sum::<usize>();
    if edit_count > MAX_AGENT_FUNCTION_PROPOSAL_EDITS {
        return Err(format!("function.delete exceeds the {MAX_AGENT_FUNCTION_PROPOSAL_EDITS}-edit limit"));
    }
    if deleted_bytes > MAX_AGENT_FUNCTION_PROPOSAL_TEXT_BYTES {
        return Err("function.delete exceeds the 1 MiB proposal-text limit".to_owned());
    }
    if !baseline_valid || !found {
        return Ok(serde_json::json!({
            "schemaVersion": "uc.agent.function-delete/1",
            "functionId": function_id.to_string(),
            "found": found,
            "functionName": function_name,
            "valid": false,
            "changes": [],
            "diagnosticCount": baseline_diagnostic_count,
            "diagnosticsTruncated": baseline_diagnostics_truncated,
            "diagnostics": diagnostics,
            "writes": false,
            "executesGeneratedCode": false,
        }));
    }

    let mut updated_sources = sources.clone();
    let mut changes = Vec::new();
    for (path, ranges) in &edits {
        let Some(source) = updated_sources.iter_mut().find(|source| &source.path == path) else {
            return Err(format!("function.delete source '{path}' is no longer in the resolved project"));
        };
        let mut file_edits = Vec::new();
        for ((start, end), range) in ranges {
            if *end > source.source.len() || *start >= *end {
                return Err(format!("function.delete source span for '{}' is no longer valid", source.path));
            }
            let old_text = source.source.get(*start..*end)
                .ok_or_else(|| format!("function.delete source span for '{}' is not on UTF-8 boundaries", source.path))?;
            file_edits.push(serde_json::json!({
                "startOffset": start,
                "endOffset": end,
                "line": range.line,
                "column": range.column,
                "endLine": range.end_line,
                "endColumn": range.end_column,
                "oldText": old_text,
                "newText": "",
            }));
        }
        for ((start, end), _) in ranges.iter().rev() {
            source.source.replace_range(*start..*end, "");
        }
        changes.push(serde_json::json!({"path": path, "edits": file_edits}));
    }

    diagnostics.clear();
    let mut valid = true;
    let mut diagnostic_count = 0usize;
    let mut diagnostics_truncated = false;
    for target in &resolved.config.targets {
        let target_diagnostics = if allow_split_directives {
            compile_function_split_sources(&updated_sources, *target).diagnostics
        } else {
            resolved.config.compile_single(&updated_sources, *target).diagnostics
        };
        if target_diagnostics.iter().any(|item| item.diagnostic.severity == Severity::Error) {
            valid = false;
        }
        diagnostic_count = diagnostic_count.saturating_add(target_diagnostics.len());
        diagnostics_truncated |= target_diagnostics.len() > MAX_AGENT_DIAGNOSTICS_PER_TARGET;
        diagnostics.extend(target_diagnostics.iter()
            .take(MAX_AGENT_DIAGNOSTICS_PER_TARGET)
            .map(|item| agent_rename_diagnostic(*target, item)));
    }

    Ok(serde_json::json!({
        "schemaVersion": "uc.agent.function-delete/1",
        "functionId": function_id.to_string(),
        "found": true,
        "functionName": function_name,
        "valid": valid,
        "changes": if valid { changes } else { Vec::new() },
        "diagnosticCount": diagnostic_count,
        "diagnosticsTruncated": diagnostics_truncated,
        "diagnostics": diagnostics,
        "writes": false,
        "executesGeneratedCode": false,
    }))
}

pub(crate) fn agent_function_update(
    manifest_path: &Path,
    function_id: &str,
    function_source: &str,
) -> Result<serde_json::Value, String> {
    if function_id.len() > 20 {
        return Err("function.update function ID exceeds the 20-digit limit".to_owned());
    }
    if function_id.is_empty() || !function_id.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err("function.update requires a decimal stable function ID".to_owned());
    }
    let function_id = function_id
        .parse::<u64>()
        .map_err(|_| "function.update function ID is outside the supported range".to_owned())?;
    if function_source.len() > MAX_AGENT_FUNCTION_SOURCE_BYTES {
        return Err(format!("function.update source exceeds the {} KiB limit", MAX_AGENT_FUNCTION_SOURCE_BYTES / 1024));
    }
    let (tokens, lex_diagnostics) = uc_core::lexer::lex(function_source);
    let (replacement, parse_diagnostics) = uc_core::parser::parse(&tokens);
    if lex_diagnostics.iter().chain(parse_diagnostics.iter()).any(|item| item.severity == Severity::Error)
        || replacement.functions.len() != 1
        || !replacement.imports.is_empty()
    {
        return Err("function.update source must parse as exactly one top-level UC function without imports".to_owned());
    }
    let replacement = &replacement.functions[0];

    let resolved = resolve_agent_project(manifest_path)?;
    ensure_agent_project_limits(&resolved)?;
    let sources = read_project_sources(&resolved)?;
    let contexts = agent_rename_contexts(&sources);
    let allow_split_directives = resolved.config.split == SplitMode::Function;
    let mut existing_function: Option<(String, bool)> = None;
    let mut edits = BTreeMap::<String, BTreeMap<(usize, usize), AgentRenameRange>>::new();
    let mut diagnostics = Vec::new();
    let mut baseline_valid = true;
    let mut baseline_diagnostic_count = 0usize;
    let mut baseline_diagnostics_truncated = false;

    for target in &resolved.config.targets {
        let (typed, target_diagnostics) = uc_core::analyze_sources(&sources, allow_split_directives, *target);
        baseline_diagnostic_count = baseline_diagnostic_count.saturating_add(target_diagnostics.len());
        baseline_diagnostics_truncated |= target_diagnostics.len() > MAX_AGENT_DIAGNOSTICS_PER_TARGET;
        diagnostics.extend(target_diagnostics.iter()
            .take(MAX_AGENT_DIAGNOSTICS_PER_TARGET)
            .map(|item| agent_rename_diagnostic(*target, item)));
        let Some(typed) = typed else {
            baseline_valid = false;
            continue;
        };
        for function in typed.functions.iter().filter(|function| function.id.0 == function_id) {
            let candidate = (function.name.clone(), function.exported);
            if existing_function.as_ref().is_some_and(|existing| existing != &candidate) {
                return Err("function.update ID resolves to more than one function declaration".to_owned());
            }
            existing_function = Some(candidate);
            let Some(source) = function.source_path.as_deref()
                .and_then(|path| sources.iter().find(|source| source.path == path)) else {
                return Err("function.update could not locate the function's source file".to_owned());
            };
            let Some(range) = agent_function_delete_range(
                &contexts,
                &source.path,
                &source.source,
                function.span,
                function.exported,
                false,
            ) else {
                return Err("function.update could not map the function declaration safely".to_owned());
            };
            edits.entry(source.path.clone()).or_default().insert((range.start, range.end), range);
        }
    }

    let found = existing_function.is_some();
    let edit_count = edits.values().map(BTreeMap::len).sum::<usize>();
    let old_text_bytes = edits.values().flat_map(BTreeMap::values).map(|range| range.end - range.start).sum::<usize>();
    if edit_count > MAX_AGENT_FUNCTION_PROPOSAL_EDITS {
        return Err(format!("function.update exceeds the {MAX_AGENT_FUNCTION_PROPOSAL_EDITS}-edit limit"));
    }
    if old_text_bytes.saturating_add(function_source.len().saturating_mul(edit_count)) > MAX_AGENT_FUNCTION_PROPOSAL_TEXT_BYTES {
        return Err("function.update exceeds the 1 MiB proposal-text limit".to_owned());
    }
    if !baseline_valid || !found {
        return Ok(serde_json::json!({
            "schemaVersion": "uc.agent.function-update/1",
            "functionId": function_id.to_string(),
            "found": found,
            "functionName": existing_function.as_ref().map(|(name, _)| name),
            "valid": false,
            "changes": [],
            "diagnosticCount": baseline_diagnostic_count,
            "diagnosticsTruncated": baseline_diagnostics_truncated,
            "diagnostics": diagnostics,
            "writes": false,
            "executesGeneratedCode": false,
        }));
    }
    let (old_name, old_exported) = existing_function.as_ref().unwrap();
    if replacement.name != *old_name {
        return Err("function.update must preserve the function name; use symbol.rename to rename it".to_owned());
    }
    if replacement.exported != *old_exported {
        return Err("function.update must preserve whether the function is exported".to_owned());
    }

    let mut updated_sources = sources.clone();
    let mut changes = Vec::new();
    for (path, ranges) in &edits {
        let Some(source) = updated_sources.iter_mut().find(|source| &source.path == path) else {
            return Err(format!("function.update source '{path}' is no longer in the resolved project"));
        };
        let old_bytes = ranges.keys().map(|(start, end)| end - start).sum::<usize>();
        let new_bytes = function_source.len().saturating_mul(ranges.len());
        if source.source.len().saturating_sub(old_bytes).saturating_add(new_bytes) > MAX_AGENT_FILE_BYTES as usize {
            return Err(format!("function.update would exceed the 1 MiB source-file limit for '{path}'"));
        }
        let mut file_edits = Vec::new();
        for ((start, end), range) in ranges {
            if *end > source.source.len() || *start >= *end {
                return Err(format!("function.update source span for '{}' is no longer valid", source.path));
            }
            let old_text = source.source.get(*start..*end)
                .ok_or_else(|| format!("function.update source span for '{}' is not on UTF-8 boundaries", source.path))?;
            file_edits.push(serde_json::json!({
                "startOffset": start,
                "endOffset": end,
                "line": range.line,
                "column": range.column,
                "endLine": range.end_line,
                "endColumn": range.end_column,
                "oldText": old_text,
                "newText": function_source,
            }));
        }
        for ((start, end), _) in ranges.iter().rev() {
            source.source.replace_range(*start..*end, function_source);
        }
        changes.push(serde_json::json!({"path": path, "edits": file_edits}));
    }
    let updated_project_bytes = updated_sources.iter().map(|source| source.source.len() as u64).sum::<u64>();
    if updated_project_bytes > MAX_AGENT_PROJECT_SOURCE_BYTES {
        return Err("function.update would exceed the 8 MiB project-source agent limit".to_owned());
    }

    diagnostics.clear();
    let mut valid = true;
    let mut diagnostic_count = 0usize;
    let mut diagnostics_truncated = false;
    for target in &resolved.config.targets {
        let target_diagnostics = if allow_split_directives {
            compile_function_split_sources(&updated_sources, *target).diagnostics
        } else {
            resolved.config.compile_single(&updated_sources, *target).diagnostics
        };
        if target_diagnostics.iter().any(|item| item.diagnostic.severity == Severity::Error) {
            valid = false;
        }
        diagnostic_count = diagnostic_count.saturating_add(target_diagnostics.len());
        diagnostics_truncated |= target_diagnostics.len() > MAX_AGENT_DIAGNOSTICS_PER_TARGET;
        diagnostics.extend(target_diagnostics.iter()
            .take(MAX_AGENT_DIAGNOSTICS_PER_TARGET)
            .map(|item| agent_rename_diagnostic(*target, item)));
    }

    Ok(serde_json::json!({
        "schemaVersion": "uc.agent.function-update/1",
        "functionId": function_id.to_string(),
        "found": true,
        "functionName": old_name,
        "valid": valid,
        "changes": if valid { changes } else { Vec::new() },
        "diagnosticCount": diagnostic_count,
        "diagnosticsTruncated": diagnostics_truncated,
        "diagnostics": diagnostics,
        "writes": false,
        "executesGeneratedCode": false,
    }))
}

pub(crate) fn agent_apply_proposal(
    manifest_path: &Path,
    proposal_path: &Path,
    accepted_paths: &[String],
) -> Result<serde_json::Value, String> {
    agent_proposal_operation(manifest_path, proposal_path, Some(accepted_paths), true)
}

pub(crate) fn agent_preview_proposal(
    manifest_path: &Path,
    proposal_path: &Path,
) -> Result<serde_json::Value, String> {
    agent_proposal_operation(manifest_path, proposal_path, None, false)
}

fn agent_proposal_operation(
    manifest_path: &Path,
    proposal_path: &Path,
    accepted_paths: Option<&[String]>,
    apply: bool,
) -> Result<serde_json::Value, String> {
    let proposal_metadata = fs::symlink_metadata(proposal_path)
        .map_err(|error| format!("cannot inspect proposal file {}: {error}", proposal_path.display()))?;
    if proposal_metadata.file_type().is_symlink() || !proposal_metadata.is_file() {
        return Err("proposal must be a regular file, not a symlink".to_owned());
    }
    if proposal_metadata.len() > MAX_AGENT_APPLY_PROPOSAL_BYTES {
        return Err("proposal file exceeds the 8 MiB agent limit".to_owned());
    }
    let proposal_bytes = fs::read(proposal_path)
        .map_err(|error| format!("cannot read proposal file {}: {error}", proposal_path.display()))?;
    let parsed: serde_json::Value = serde_json::from_slice(&proposal_bytes)
        .map_err(|error| format!("proposal is not valid JSON: {error}"))?;
    let proposal = parsed.get("structuredContent").unwrap_or(&parsed);
    if !proposal.is_object() {
        return Err("proposal JSON must be a proposal object or contain structuredContent".to_owned());
    }
    let schema = proposal["schemaVersion"]
        .as_str()
        .ok_or("proposal must have a schemaVersion")?;
    if !matches!(schema,
        "uc.agent.rename/1"
            | "uc.agent.function-create/1"
            | "uc.agent.function-delete/1"
            | "uc.agent.function-update/1"
    ) {
        return Err(format!("unsupported proposal schema '{schema}'"));
    }
    if proposal["valid"] != serde_json::Value::Bool(true) {
        return Err("proposal must have valid=true".to_owned());
    }
    if proposal["writes"] != serde_json::Value::Bool(false)
        || proposal["executesGeneratedCode"] != serde_json::Value::Bool(false)
    {
        return Err("proposal must be a non-writing, non-executing UC agent proposal".to_owned());
    }
    if apply && accepted_paths.map_or(true, |paths| paths.is_empty()) {
        return Err("apply requires at least one exact --accept <included-source-path>".to_owned());
    }

    let resolved = resolve_agent_project(manifest_path)?;
    ensure_agent_project_limits(&resolved)?;
    let sources = read_project_sources(&resolved)?;
    let changes = proposal["changes"].as_array()
        .ok_or("proposal changes must be an array")?;
    if changes.is_empty() {
        return Err("proposal contains no changes".to_owned());
    }
    if changes.len() > MAX_AGENT_SOURCE_FILES {
        return Err("proposal changes exceed the 2,000-file agent limit".to_owned());
    }

    #[derive(Clone)]
    struct ProposedEdit {
        start: usize,
        end: usize,
        old_text: String,
        new_text: String,
    }

    let mut accepted = std::collections::BTreeSet::new();
    if let Some(accepted_paths) = accepted_paths {
        for path in accepted_paths {
            let relative = parse_relative_path(path, "--accept path")?;
            let normalized = manifest_path_string(&relative);
            if normalized != *path {
                return Err(format!("--accept path '{path}' must use normalized '/' separators"));
            }
            if !accepted.insert(normalized.clone()) {
                return Err(format!("duplicate --accept path '{normalized}'"));
            }
        }
    }

    let source_by_path = sources
        .iter()
        .map(|source| (source.path.as_str(), source.source.as_str()))
        .collect::<BTreeMap<_, _>>();
    let absolute_by_path = resolved.source_files
        .iter()
        .map(|(relative, absolute)| (manifest_path_string(relative), absolute.clone()))
        .collect::<BTreeMap<_, _>>();
    let mut changed_paths = std::collections::BTreeSet::new();
    let mut edits_by_path = BTreeMap::<String, Vec<ProposedEdit>>::new();
    let mut checkpoint_files = Vec::new();
    let mut edit_count = 0usize;
    let mut proposal_text_bytes = 0usize;

    for change in changes {
        let path = change["path"].as_str().ok_or("each proposal change must have a path")?;
        let relative = parse_relative_path(path, "proposal path")?;
        if manifest_path_string(&relative) != path {
            return Err(format!("proposal path '{path}' is not normalized"));
        }
        if !source_by_path.contains_key(path) || !absolute_by_path.contains_key(path) {
            return Err(format!("proposal path '{path}' is not an included UC source"));
        }
        if !changed_paths.insert(path.to_owned()) {
            return Err(format!("proposal contains duplicate change groups for '{path}'"));
        }
        let edits = change["edits"].as_array().ok_or("each proposal change must contain an edits array")?;
        if edits.is_empty() {
            return Err(format!("proposal change for '{path}' contains no edits"));
        }
        for edit in edits {
            edit_count = edit_count.saturating_add(1);
            if edit_count > MAX_AGENT_FUNCTION_PROPOSAL_EDITS {
                return Err("proposal exceeds the 2,000-edit agent limit".to_owned());
            }
            let start = usize::try_from(edit["startOffset"].as_u64().ok_or("proposal edit startOffset must be a non-negative integer")?)
                .map_err(|_| "proposal edit startOffset exceeds the platform limit")?;
            let end = usize::try_from(edit["endOffset"].as_u64().ok_or("proposal edit endOffset must be a non-negative integer")?)
                .map_err(|_| "proposal edit endOffset exceeds the platform limit")?;
            let old_text = edit["oldText"].as_str().ok_or("proposal edit oldText must be a string")?;
            let new_text = edit["newText"].as_str().ok_or("proposal edit newText must be a string")?;
            proposal_text_bytes = proposal_text_bytes
                .saturating_add(old_text.len())
                .saturating_add(new_text.len());
            if proposal_text_bytes > MAX_AGENT_FUNCTION_PROPOSAL_TEXT_BYTES {
                return Err("proposal exceeds the 1 MiB edit-text agent limit".to_owned());
            }
            if old_text == new_text {
                return Err(format!("proposal contains a no-op edit for '{path}'"));
            }
            edits_by_path.entry(path.to_owned()).or_default().push(ProposedEdit {
                start,
                end,
                old_text: old_text.to_owned(),
                new_text: new_text.to_owned(),
            });
        }
    }
    if apply && accepted != changed_paths {
        let missing = changed_paths.difference(&accepted).cloned().collect::<Vec<_>>();
        let extra = accepted.difference(&changed_paths).cloned().collect::<Vec<_>>();
        return Err(format!(
            "--accept paths must exactly match all changed proposal paths (missing: {}; extra: {})",
            if missing.is_empty() { "none".to_owned() } else { missing.join(", ") },
            if extra.is_empty() { "none".to_owned() } else { extra.join(", ") },
        ));
    }

    let mut updated_sources = sources.clone();
    let mut transaction_entries = Vec::with_capacity(changed_paths.len() + 1);
    let mut audit_paths = Vec::with_capacity(changed_paths.len());
    for path in &changed_paths {
        let original = source_by_path[path.as_str()];
        let source = updated_sources.iter_mut().find(|source| source.path == *path)
            .ok_or_else(|| format!("proposal source '{path}' disappeared while preparing edits"))?;
        let edits = edits_by_path.get_mut(path).ok_or("proposal edit group is missing")?;
        edits.sort_by_key(|edit| (edit.start, edit.end));
        for (index, edit) in edits.iter().enumerate() {
            if edit.start > edit.end || edit.end > original.len() {
                return Err(format!("proposal edit range is outside '{path}'"));
            }
            let actual = original.get(edit.start..edit.end)
                .ok_or_else(|| format!("proposal edit range for '{path}' is not on UTF-8 boundaries"))?;
            if actual != edit.old_text {
                return Err(format!("proposal is stale: oldText no longer matches '{path}' at byte {}", edit.start));
            }
            if index > 0 {
                let previous = &edits[index - 1];
                if edit.start < previous.end || edit.start == previous.start {
                    return Err(format!("proposal has overlapping or ambiguous edits for '{path}'"));
                }
            }
        }
        for edit in edits.iter().rev() {
            source.source.replace_range(edit.start..edit.end, &edit.new_text);
        }
        if source.source.len() > MAX_AGENT_FILE_BYTES as usize {
            return Err(format!("proposal would exceed the 1 MiB source-file limit for '{path}'"));
        }
        let destination = absolute_by_path[path].clone();
        transaction_entries.push((destination, Some(original.as_bytes().to_vec()), source.source.as_bytes().to_vec()));
        checkpoint_files.push(serde_json::json!({
            "path": path,
            "before": original,
            "after": source.source,
        }));
        audit_paths.push(serde_json::json!({
            "path": path,
            "editCount": edits.len(),
            "beforeFnv1a64": format!("{:016x}", crate::output::fnv1a64(original.as_bytes())),
            "afterFnv1a64": format!("{:016x}", crate::output::fnv1a64(source.source.as_bytes())),
        }));
    }
    let updated_project_bytes = updated_sources.iter().map(|source| source.source.len() as u64).sum::<u64>();
    if updated_project_bytes > MAX_AGENT_PROJECT_SOURCE_BYTES {
        return Err("proposal would exceed the 8 MiB project-source limit".to_owned());
    }

    for target in &resolved.config.targets {
        let diagnostics = if resolved.config.split == SplitMode::Function {
            compile_function_split_sources(&updated_sources, *target).diagnostics
        } else {
            resolved.config.compile_single(&updated_sources, *target).diagnostics
        };
        let errors = diagnostics.iter()
            .filter(|item| item.diagnostic.severity == Severity::Error)
            .take(20)
            .map(|item| format!("{}:{}:{}: {}[{}]: {}", item.path,
                item.diagnostic.span.start.line, item.diagnostic.span.start.column,
                super::severity_name(item.diagnostic.severity), item.diagnostic.code, item.diagnostic.message))
            .collect::<Vec<_>>();
        if !errors.is_empty() {
            return Err(format!("proposal fails {} validation: {}", target.name(), errors.join("; ")));
        }
    }

    if !apply {
        let preview_changes = changed_paths.iter().map(|path| {
            let original = source_by_path[path.as_str()];
            let edits = edits_by_path[path].iter().map(|edit| {
                let prefix = original.get(..edit.start).unwrap_or_default();
                let line = prefix.bytes().filter(|byte| *byte == b'\n').count() + 1;
                let column = prefix.rsplit('\n').next().unwrap_or_default().chars().count() + 1;
                serde_json::json!({
                    "startOffset": edit.start,
                    "endOffset": edit.end,
                    "line": line,
                    "column": column,
                    "oldText": edit.old_text,
                    "newText": edit.new_text,
                })
            }).collect::<Vec<_>>();
            serde_json::json!({ "path": path, "edits": edits })
        }).collect::<Vec<_>>();
        return Ok(serde_json::json!({
            "schemaVersion": "uc.agent.preview/1",
            "proposalSchemaVersion": schema,
            "valid": true,
            "changes": preview_changes,
            "validatedTargets": resolved.config.targets.iter().map(|target| target.name()).collect::<Vec<_>>(),
            "writes": false,
            "executesGeneratedCode": false,
        }));
    }

    let audit_path = resolved.root.join(AGENT_AUDIT_FILE);
    let audit_previous = read_agent_audit(&audit_path)?;
    let timestamp_millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| format!("system clock is before Unix epoch: {error}"))?
        .as_millis()
        .min(u128::from(u64::MAX)) as u64;
    let audit_record = serde_json::json!({
        "schemaVersion": "uc.agent.audit/1",
        "operation": "proposal.apply",
        "timestampUnixMillis": timestamp_millis,
        "proposalSchemaVersion": schema,
        "files": audit_paths.clone(),
    });
    let mut audit_next = audit_previous.clone().unwrap_or_default();
    if !audit_next.is_empty() && audit_next.last() != Some(&b'\n') {
        audit_next.push(b'\n');
    }
    serde_json::to_writer(&mut audit_next, &audit_record)
        .map_err(|error| format!("cannot serialize agent audit record: {error}"))?;
    audit_next.push(b'\n');
    if audit_next.len() > MAX_AGENT_AUDIT_BYTES {
        return Err("applying this proposal would exceed the 16 MiB agent audit log limit; archive it first".to_owned());
    }
    transaction_entries.push((audit_path.clone(), audit_previous, audit_next));

    let checkpoint_path = resolved.root.join(AGENT_UNDO_FILE);
    let checkpoint_previous = read_agent_checkpoint(&checkpoint_path)?;
    let mut undo_history = match checkpoint_previous.as_deref() {
        Some(bytes) => parse_agent_undo_history(bytes)?,
        None => serde_json::json!({
            "schemaVersion": "uc.agent.undo-history/1",
            "entries": [],
        }),
    };
    let entries = undo_history["entries"].as_array_mut()
        .ok_or("agent undo history entries must be an array")?;
    if entries.len() >= MAX_AGENT_UNDO_DEPTH {
        return Err(format!("agent undo history reached its {MAX_AGENT_UNDO_DEPTH}-apply limit; undo an earlier apply before making another"));
    }
    let undo_entry = serde_json::json!({
        "schemaVersion": "uc.agent.undo-entry/1",
        "appliedAtUnixMillis": timestamp_millis,
        "proposalSchemaVersion": schema,
        "files": checkpoint_files,
    });
    validate_agent_undo_entry(&undo_entry)?;
    entries.push(undo_entry);
    let undo_depth = entries.len();
    let checkpoint_next = serde_json::to_vec_pretty(&undo_history)
        .map_err(|error| format!("cannot serialize agent undo history: {error}"))?;
    if checkpoint_next.len() as u64 > MAX_AGENT_UNDO_CHECKPOINT_BYTES {
        return Err("proposal undo history exceeds the 32 MiB limit".to_owned());
    }
    transaction_entries.push((checkpoint_path.clone(), checkpoint_previous, checkpoint_next));

    let leftover_backups = crate::output::replace_file_set_transaction(&transaction_entries)
        .map_err(|error| format!("proposal apply transaction failed: {error}"))?;
    Ok(serde_json::json!({
        "schemaVersion": "uc.agent.apply/1",
        "applied": true,
        "proposalSchemaVersion": schema,
        "files": audit_paths,
        "auditPath": AGENT_AUDIT_FILE,
        "undoAvailable": true,
        "undoDepth": undo_depth,
        "undoCommand": "uc agent undo --accept <source/path>",
        "checkpointPath": AGENT_UNDO_FILE,
        "cleanupWarnings": leftover_backups.iter().map(|path| path.to_string_lossy()).collect::<Vec<_>>(),
        "writes": true,
        "executesGeneratedCode": false,
    }))
}

pub(crate) fn agent_undo_last_apply(
    manifest_path: &Path,
    accepted_paths: &[String],
) -> Result<serde_json::Value, String> {
    if accepted_paths.is_empty() {
        return Err("undo requires at least one exact --accept <included-source-path>".to_owned());
    }
    let resolved = resolve_agent_project(manifest_path)?;
    ensure_agent_project_limits(&resolved)?;
    let sources = read_project_sources(&resolved)?;
    let checkpoint_path = resolved.root.join(AGENT_UNDO_FILE);
    let checkpoint_bytes = read_agent_checkpoint(&checkpoint_path)?
        .ok_or("there is no UC agent undo checkpoint in this project")?;
    let mut undo_history = parse_agent_undo_history(&checkpoint_bytes)?;
    let entries = undo_history["entries"].as_array()
        .ok_or("agent undo history entries must be an array")?;
    let checkpoint = entries.last().cloned()
        .ok_or("there is no unapplied UC agent change available to undo")?;
    let files = checkpoint["files"].as_array()
        .ok_or("agent undo entry files must be an array")?;
    if files.is_empty() || files.len() > MAX_AGENT_SOURCE_FILES {
        return Err("agent undo entry has an invalid file count".to_owned());
    }

    let mut accepted = std::collections::BTreeSet::new();
    for path in accepted_paths {
        let relative = parse_relative_path(path, "--accept path")?;
        let normalized = manifest_path_string(&relative);
        if normalized != *path {
            return Err(format!("--accept path '{path}' must use normalized '/' separators"));
        }
        if !accepted.insert(normalized.clone()) {
            return Err(format!("duplicate --accept path '{normalized}'"));
        }
    }
    let current_by_path = sources
        .iter()
        .map(|source| (source.path.as_str(), source.source.as_str()))
        .collect::<BTreeMap<_, _>>();
    let absolute_by_path = resolved.source_files
        .iter()
        .map(|(relative, absolute)| (manifest_path_string(relative), absolute.clone()))
        .collect::<BTreeMap<_, _>>();
    let mut checkpoint_paths = std::collections::BTreeSet::new();
    let mut restore_by_path = BTreeMap::<String, (String, String)>::new();
    for file in files {
        let path = file["path"].as_str().ok_or("each checkpoint file must have a path")?;
        let relative = parse_relative_path(path, "checkpoint path")?;
        if manifest_path_string(&relative) != path {
            return Err(format!("checkpoint path '{path}' is not normalized"));
        }
        if !current_by_path.contains_key(path) || !absolute_by_path.contains_key(path) {
            return Err(format!("checkpoint path '{path}' is no longer an included UC source"));
        }
        if !checkpoint_paths.insert(path.to_owned()) {
            return Err(format!("agent undo checkpoint contains duplicate path '{path}'"));
        }
        let before = file["before"].as_str().ok_or("checkpoint before value must be source text")?;
        let after = file["after"].as_str().ok_or("checkpoint after value must be source text")?;
        if before == after {
            return Err(format!("checkpoint for '{path}' contains no source change"));
        }
        if current_by_path[path] != after {
            return Err(format!("cannot undo: '{path}' changed after the last agent apply"));
        }
        restore_by_path.insert(path.to_owned(), (before.to_owned(), after.to_owned()));
    }
    if accepted != checkpoint_paths {
        let missing = checkpoint_paths.difference(&accepted).cloned().collect::<Vec<_>>();
        let extra = accepted.difference(&checkpoint_paths).cloned().collect::<Vec<_>>();
        return Err(format!(
            "--accept paths must exactly match the last agent apply (missing: {}; extra: {})",
            if missing.is_empty() { "none".to_owned() } else { missing.join(", ") },
            if extra.is_empty() { "none".to_owned() } else { extra.join(", ") },
        ));
    }

    let mut restored_sources = sources.clone();
    let mut transaction_entries = Vec::with_capacity(checkpoint_paths.len() + 2);
    let mut audit_paths = Vec::with_capacity(checkpoint_paths.len());
    for path in &checkpoint_paths {
        let (before, after) = &restore_by_path[path];
        let source = restored_sources.iter_mut().find(|source| source.path == *path)
            .ok_or_else(|| format!("checkpoint source '{path}' disappeared while preparing undo"))?;
        source.source = before.clone();
        transaction_entries.push((
            absolute_by_path[path].clone(),
            Some(after.as_bytes().to_vec()),
            before.as_bytes().to_vec(),
        ));
        audit_paths.push(serde_json::json!({
            "path": path,
            "beforeFnv1a64": format!("{:016x}", crate::output::fnv1a64(after.as_bytes())),
            "afterFnv1a64": format!("{:016x}", crate::output::fnv1a64(before.as_bytes())),
        }));
    }
    for target in &resolved.config.targets {
        let diagnostics = if resolved.config.split == SplitMode::Function {
            compile_function_split_sources(&restored_sources, *target).diagnostics
        } else {
            resolved.config.compile_single(&restored_sources, *target).diagnostics
        };
        let errors = diagnostics.iter()
            .filter(|item| item.diagnostic.severity == Severity::Error)
            .take(20)
            .map(|item| format!("{}:{}:{}: {}[{}]: {}", item.path,
                item.diagnostic.span.start.line, item.diagnostic.span.start.column,
                super::severity_name(item.diagnostic.severity), item.diagnostic.code, item.diagnostic.message))
            .collect::<Vec<_>>();
        if !errors.is_empty() {
            return Err(format!("undo would fail {} validation: {}", target.name(), errors.join("; ")));
        }
    }

    let audit_path = resolved.root.join(AGENT_AUDIT_FILE);
    let audit_previous = read_agent_audit(&audit_path)?;
    let timestamp_millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| format!("system clock is before Unix epoch: {error}"))?
        .as_millis()
        .min(u128::from(u64::MAX)) as u64;
    let audit_record = serde_json::json!({
        "schemaVersion": "uc.agent.audit/1",
        "operation": "proposal.undo",
        "timestampUnixMillis": timestamp_millis,
        "files": audit_paths.clone(),
    });
    let mut audit_next = audit_previous.clone().unwrap_or_default();
    if !audit_next.is_empty() && audit_next.last() != Some(&b'\n') {
        audit_next.push(b'\n');
    }
    serde_json::to_writer(&mut audit_next, &audit_record)
        .map_err(|error| format!("cannot serialize agent audit record: {error}"))?;
    audit_next.push(b'\n');
    if audit_next.len() > MAX_AGENT_AUDIT_BYTES {
        return Err("undo would exceed the 16 MiB agent audit log limit; archive it first".to_owned());
    }
    transaction_entries.push((audit_path, audit_previous, audit_next));

    let remaining_entries = undo_history["entries"].as_array_mut()
        .ok_or("agent undo history entries must be an array")?;
    remaining_entries.pop().ok_or("agent undo history changed while preparing restore")?;
    let undo_depth = remaining_entries.len();
    let checkpoint_next = serde_json::to_vec_pretty(&undo_history)
        .map_err(|error| format!("cannot serialize updated agent undo history: {error}"))?;
    transaction_entries.push((
        checkpoint_path,
        Some(checkpoint_bytes),
        checkpoint_next,
    ));
    let leftover_backups = crate::output::replace_file_set_transaction(&transaction_entries)
        .map_err(|error| format!("agent undo transaction failed: {error}"))?;
    Ok(serde_json::json!({
        "schemaVersion": "uc.agent.undo/1",
        "undone": true,
        "files": audit_paths,
        "auditPath": AGENT_AUDIT_FILE,
        "checkpointPath": AGENT_UNDO_FILE,
        "undoAvailable": undo_depth > 0,
        "undoDepth": undo_depth,
        "cleanupWarnings": leftover_backups.iter().map(|path| path.to_string_lossy()).collect::<Vec<_>>(),
        "writes": true,
        "executesGeneratedCode": false,
    }))
}

pub(crate) fn agent_audit_history(manifest_path: &Path) -> Result<serde_json::Value, String> {
    let resolved = resolve_agent_project(manifest_path)?;
    let audit_path = resolved.root.join(AGENT_AUDIT_FILE);
    let bytes = read_agent_audit(&audit_path)?.unwrap_or_default();
    let records = parse_agent_audit(&bytes)?;
    let checkpoint_path = resolved.root.join(AGENT_UNDO_FILE);
    let checkpoint_bytes = read_agent_checkpoint(&checkpoint_path)?;
    let undo_history = match checkpoint_bytes.as_deref() {
        Some(bytes) => parse_agent_undo_history(bytes)?,
        None => serde_json::json!({
            "schemaVersion": "uc.agent.undo-history/1",
            "entries": [],
        }),
    };
    let entries = undo_history["entries"].as_array()
        .ok_or("agent undo history entries must be an array")?;
    let next_undo_files = entries.last().and_then(|entry| entry["files"].as_array())
        .into_iter().flatten()
        .filter_map(|file| file["path"].as_str())
        .collect::<Vec<_>>();
    Ok(serde_json::json!({
        "schemaVersion": "uc.agent.audit-history/1",
        "path": AGENT_AUDIT_FILE,
        "recordCount": records.len(),
        "records": records,
        "undoAvailable": !entries.is_empty(),
        "undoDepth": entries.len(),
        "nextUndoFiles": next_undo_files,
        "writes": false,
        "executesGeneratedCode": false,
    }))
}

fn parse_agent_undo_history(bytes: &[u8]) -> Result<serde_json::Value, String> {
    let value: serde_json::Value = serde_json::from_slice(bytes)
        .map_err(|error| format!("agent undo history is invalid JSON: {error}"))?;
    if value["schemaVersion"] == "uc.agent.undo-checkpoint/1" {
        let undone = value["undone"].as_bool()
            .ok_or("legacy agent undo checkpoint must contain a boolean undone field")?;
        let entry = serde_json::json!({
            "schemaVersion": "uc.agent.undo-entry/1",
            "appliedAtUnixMillis": value["appliedAtUnixMillis"],
            "proposalSchemaVersion": value["proposalSchemaVersion"],
            "files": value["files"],
        });
        validate_agent_undo_entry(&entry)?;
        return Ok(serde_json::json!({
            "schemaVersion": "uc.agent.undo-history/1",
            "entries": if undone { Vec::<serde_json::Value>::new() } else { vec![entry] },
        }));
    }
    if value["schemaVersion"] != "uc.agent.undo-history/1" {
        return Err("agent undo history has an unsupported schema".to_owned());
    }
    let entries = value["entries"].as_array()
        .ok_or("agent undo history entries must be an array")?;
    if entries.len() > MAX_AGENT_UNDO_DEPTH {
        return Err(format!("agent undo history exceeds its {MAX_AGENT_UNDO_DEPTH}-apply limit"));
    }
    for entry in entries {
        validate_agent_undo_entry(entry)?;
    }
    Ok(value)
}

fn validate_agent_undo_entry(entry: &serde_json::Value) -> Result<(), String> {
    if entry["schemaVersion"] != "uc.agent.undo-entry/1"
        || entry["appliedAtUnixMillis"].as_u64().is_none()
        || !matches!(entry["proposalSchemaVersion"].as_str(),
            Some("uc.agent.rename/1" | "uc.agent.function-create/1" | "uc.agent.function-delete/1" | "uc.agent.function-update/1"))
    {
        return Err("agent undo entry has an unsupported header".to_owned());
    }
    let files = entry["files"].as_array()
        .ok_or("agent undo entry files must be an array")?;
    if files.is_empty() || files.len() > MAX_AGENT_SOURCE_FILES {
        return Err("agent undo entry has an invalid file count".to_owned());
    }
    let mut paths = BTreeSet::new();
    for file in files {
        let path = file["path"].as_str().ok_or("each undo entry file must have a path")?;
        let relative = parse_relative_path(path, "undo entry path")?;
        if manifest_path_string(&relative) != path {
            return Err(format!("undo entry path '{path}' is not normalized"));
        }
        if !paths.insert(path.to_owned()) {
            return Err(format!("agent undo entry contains duplicate path '{path}'"));
        }
        let before = file["before"].as_str().ok_or("undo entry before value must be source text")?;
        let after = file["after"].as_str().ok_or("undo entry after value must be source text")?;
        if before == after {
            return Err(format!("agent undo entry for '{path}' contains no source change"));
        }
        if before.len() > MAX_AGENT_FILE_BYTES as usize || after.len() > MAX_AGENT_FILE_BYTES as usize {
            return Err(format!("agent undo entry for '{path}' exceeds the 1 MiB source limit"));
        }
    }
    Ok(())
}

fn read_agent_checkpoint(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            Err(format!("agent undo checkpoint must be a regular file, not a symlink: {}", path.display()))
        }
        Ok(metadata) if metadata.len() > MAX_AGENT_UNDO_CHECKPOINT_BYTES => {
            Err("agent undo checkpoint exceeds the 32 MiB limit".to_owned())
        }
        Ok(_) => {
            let bytes = fs::read(path)
                .map_err(|error| format!("cannot read agent undo checkpoint {}: {error}", path.display()))?;
            parse_agent_undo_history(&bytes)
                .map_err(|error| format!("{error}: {}", path.display()))?;
            Ok(Some(bytes))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("cannot inspect agent undo checkpoint {}: {error}", path.display())),
    }
}

fn read_agent_audit(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            Err(format!("agent audit path must be a regular file, not a symlink: {}", path.display()))
        }
        Ok(metadata) if metadata.len() > MAX_AGENT_AUDIT_BYTES as u64 => {
            Err("agent audit log exceeds the 16 MiB limit; archive it before continuing".to_owned())
        }
        Ok(_) => {
            let bytes = fs::read(path)
                .map_err(|error| format!("cannot read agent audit log {}: {error}", path.display()))?;
            parse_agent_audit(&bytes)?;
            Ok(Some(bytes))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("cannot inspect agent audit log {}: {error}", path.display())),
    }
}

fn parse_agent_audit(bytes: &[u8]) -> Result<Vec<serde_json::Value>, String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "agent audit log is not valid UTF-8".to_owned())?;
    let mut records = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let record: serde_json::Value = serde_json::from_str(line)
            .map_err(|error| format!("agent audit log line {} is invalid JSON: {error}", index + 1))?;
        if record["schemaVersion"] != "uc.agent.audit/1"
            || !matches!(record["operation"].as_str(), Some("proposal.apply" | "proposal.undo"))
            || record["timestampUnixMillis"].as_u64().is_none()
            || !record["files"].is_array()
        {
            return Err(format!("agent audit log line {} has an unsupported record shape", index + 1));
        }
        records.push(record);
    }
    Ok(records)
}

fn agent_function_delete_range(
    contexts: &[AgentRenameSource],
    path: &str,
    source: &str,
    span: uc_core::diagnostic::Span,
    exported: bool,
    include_directives: bool,
) -> Option<AgentRenameRange> {
    let context = contexts.iter().find(|context| {
        context.path == path
            && span.start.offset >= context.offset_base
            && span.end.offset <= context.end_offset
    })?;
    let local_start = span.start.offset.checked_sub(context.offset_base)?;
    let local_end = span.end.offset.checked_sub(context.offset_base)?;
    let function_index = context.tokens.iter().position(|token| {
        token.span.start.offset == local_start && matches!(&token.kind, uc_core::lexer::TokenKind::Fn)
    })?;
    let function_token = &context.tokens[function_index];
    let end_token = context.tokens.iter().find(|token| {
        token.span.end.offset == local_end && matches!(&token.kind, uc_core::lexer::TokenKind::RBrace)
    })?;
    let mut start_token = if exported {
        let export_token = context.tokens.get(function_index.checked_sub(1)?)?;
        if !matches!(&export_token.kind, uc_core::lexer::TokenKind::Export)
            || !source.get(export_token.span.end.offset..function_token.span.start.offset)?
                .chars().all(char::is_whitespace)
        {
            return None;
        }
        export_token
    } else {
        function_token
    };
    // Updates retain the declaration's annotations. Deletion must also remove
    // function-specific directives so they cannot attach to the next function.
    // A folder directive belongs to the surrounding file and stays in place.
    if include_directives {
        use uc_core::lexer::TokenKind;
        let tokens = &context.tokens;
        let mut index = function_index - usize::from(exported);
        loop {
            let first = if index >= 2 && tokens[index - 2].kind == TokenKind::At
                && matches!(&tokens[index - 1].kind, TokenKind::Identifier(name) if name == "test") {
                index - 2
            } else if index >= 5 && tokens[index - 5].kind == TokenKind::At
                && matches!(&tokens[index - 4].kind, TokenKind::Identifier(name) if matches!(name.as_str(), "api" | "file" | "target"))
                && tokens[index - 1].kind == TokenKind::RParen {
                index - 5
            } else { break };
            for pair in tokens[first..=index].windows(2) {
                if !source.get(pair[0].span.end.offset..pair[1].span.start.offset)?.trim().is_empty() {
                    return None;
                }
            }
            start_token = &tokens[first];
            index = first;
        }
    }
    Some(AgentRenameRange {
        start: start_token.span.start.offset,
        end: end_token.span.end.offset,
        line: start_token.span.start.line,
        column: start_token.span.start.column,
        end_line: end_token.span.end.line,
        end_column: end_token.span.end.column,
    })
}

fn agent_is_identifier(source: &str) -> bool {
    let (tokens, diagnostics) = uc_core::lexer::lex(source);
    diagnostics.is_empty()
        && tokens.len() == 2
        && matches!(&tokens[0].kind, uc_core::lexer::TokenKind::Identifier(name) if name == source)
}

#[derive(Clone, Copy)]
struct AgentRenameRange {
    start: usize,
    end: usize,
    line: usize,
    column: usize,
    end_line: usize,
    end_column: usize,
}

struct AgentRenameSource {
    path: String,
    offset_base: usize,
    end_offset: usize,
    tokens: Vec<uc_core::lexer::Token>,
}

fn agent_rename_contexts(sources: &[SourceUnit]) -> Vec<AgentRenameSource> {
    let mut offset_base = 0;
    sources.iter().map(|source| {
        let end_offset = offset_base + source.source.len();
        let (tokens, _) = uc_core::lexer::lex(&source.source);
        let context = AgentRenameSource {
            path: source.path.clone(),
            offset_base,
            end_offset,
            tokens,
        };
        offset_base = end_offset + 1;
        context
    }).collect()
}

fn agent_rename_range(
    contexts: &[AgentRenameSource],
    path: Option<&str>,
    global_span: uc_core::diagnostic::Span,
    name: &str,
) -> Option<AgentRenameRange> {
    let context = contexts.iter().find(|context| {
        Some(context.path.as_str()) == path
            && global_span.start.offset >= context.offset_base
            && global_span.end.offset <= context.end_offset
    })?;
    let local_start = global_span.start.offset.checked_sub(context.offset_base)?;
    let local_end = global_span.end.offset.checked_sub(context.offset_base)?;
    let token = context.tokens.iter().find(|token| {
        token.span.start.offset >= local_start
            && token.span.end.offset <= local_end
            && matches!(&token.kind, uc_core::lexer::TokenKind::Identifier(token_name) if token_name == name)
    })?;
    Some(AgentRenameRange {
        start: token.span.start.offset,
        end: token.span.end.offset,
        line: token.span.start.line,
        column: token.span.start.column,
        end_line: token.span.end.line,
        end_column: token.span.end.column,
    })
}

fn agent_rename_add(
    edits: &mut BTreeMap<String, BTreeMap<(usize, usize), AgentRenameRange>>,
    contexts: &[AgentRenameSource],
    path: Option<&str>,
    span: uc_core::diagnostic::Span,
    name: &str,
) -> bool {
    let Some(path) = path else { return false };
    let Some(range) = agent_rename_range(contexts, Some(path), span, name) else { return false };
    edits.entry(path.to_owned()).or_default().insert((range.start, range.end), range);
    true
}

fn agent_find_rename_declarations(
    typed: &uc_core::semantic::TypedProgram,
    symbol_id: u64,
    contexts: &[AgentRenameSource],
    candidate: &mut Option<(String, String)>,
    edits: &mut BTreeMap<String, BTreeMap<(usize, usize), AgentRenameRange>>,
) -> Result<(), String> {
    for function in &typed.functions {
        if function.id.0 == symbol_id {
            agent_merge_rename_candidate(candidate, "function", &function.name)?;
            if !agent_rename_add(edits, contexts, function.source_path.as_deref(), function.span, &function.name) {
                return Err("symbol.rename could not locate the function declaration token".to_owned());
            }
        }
        for parameter in &function.parameters {
            if parameter.id.0 == symbol_id {
                agent_merge_rename_candidate(candidate, "parameter", &parameter.name)?;
                if !agent_rename_add(edits, contexts, function.source_path.as_deref(), parameter.span, &parameter.name) {
                    return Err("symbol.rename could not locate the parameter declaration token".to_owned());
                }
            }
        }
        agent_find_local_declarations(function, &function.body, symbol_id, contexts, candidate, edits)?;
    }
    Ok(())
}

fn agent_merge_rename_candidate(
    candidate: &mut Option<(String, String)>,
    kind: &str,
    name: &str,
) -> Result<(), String> {
    if let Some((existing_name, existing_kind)) = candidate {
        if existing_name != name || existing_kind != kind {
            return Err("symbol.rename ID resolves to more than one symbol in the configured targets".to_owned());
        }
    } else {
        *candidate = Some((name.to_owned(), kind.to_owned()));
    }
    Ok(())
}

fn agent_find_local_declarations(
    function: &uc_core::semantic::TypedFunction,
    statements: &[uc_core::semantic::TypedStatement],
    symbol_id: u64,
    contexts: &[AgentRenameSource],
    candidate: &mut Option<(String, String)>,
    edits: &mut BTreeMap<String, BTreeMap<(usize, usize), AgentRenameRange>>,
) -> Result<(), String> {
    use uc_core::semantic::TypedStatementKind;
    for statement in statements {
        match &statement.kind {
            TypedStatementKind::Let { id, name, name_span, .. } if id.0 == symbol_id => {
                agent_merge_rename_candidate(candidate, "local", name)?;
                if !agent_rename_add(edits, contexts, function.source_path.as_deref(), *name_span, name) {
                    return Err("symbol.rename could not locate the local declaration token".to_owned());
                }
            }
            TypedStatementKind::If { then_branch, else_branch, .. } => {
                agent_find_local_declarations(function, then_branch, symbol_id, contexts, candidate, edits)?;
                if let Some(else_branch) = else_branch {
                    agent_find_local_declarations(function, else_branch, symbol_id, contexts, candidate, edits)?;
                }
            }
            TypedStatementKind::While { body, .. } => {
                agent_find_local_declarations(function, body, symbol_id, contexts, candidate, edits)?;
            }
            TypedStatementKind::For { id, name, name_span, body, .. } => {
                if id.0 == symbol_id {
                    agent_merge_rename_candidate(candidate, "local", name)?;
                    if !agent_rename_add(edits, contexts, function.source_path.as_deref(), *name_span, name) {
                        return Err("symbol.rename could not locate the for-in binding token".to_owned());
                    }
                }
                agent_find_local_declarations(function, body, symbol_id, contexts, candidate, edits)?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn agent_collect_rename_references(
    typed: &uc_core::semantic::TypedProgram,
    symbol_id: u64,
    name: &str,
    is_function: bool,
    contexts: &[AgentRenameSource],
    edits: &mut BTreeMap<String, BTreeMap<(usize, usize), AgentRenameRange>>,
    mapped: &mut bool,
) {
    for function in &typed.functions {
        agent_collect_rename_statement_references(
            function,
            &function.body,
            symbol_id,
            name,
            is_function,
            contexts,
            edits,
            mapped,
        );
    }
}

fn agent_collect_rename_statement_references(
    function: &uc_core::semantic::TypedFunction,
    statements: &[uc_core::semantic::TypedStatement],
    symbol_id: u64,
    name: &str,
    is_function: bool,
    contexts: &[AgentRenameSource],
    edits: &mut BTreeMap<String, BTreeMap<(usize, usize), AgentRenameRange>>,
    mapped: &mut bool,
) {
    use uc_core::semantic::TypedStatementKind;
    for statement in statements {
        match &statement.kind {
            TypedStatementKind::Let { initializer, .. } => agent_collect_rename_expression_references(
                function, initializer, symbol_id, name, is_function, contexts, edits, mapped,
            ),
            TypedStatementKind::Assignment { id, name: assigned, value } => {
                if !is_function && id.0 == symbol_id
                    && !agent_rename_add(edits, contexts, function.source_path.as_deref(), statement.span, assigned)
                {
                    *mapped = false;
                }
                agent_collect_rename_expression_references(
                    function, value, symbol_id, name, is_function, contexts, edits, mapped,
                );
            }
            TypedStatementKind::Return(value) => {
                if let Some(value) = value {
                    agent_collect_rename_expression_references(
                        function, value, symbol_id, name, is_function, contexts, edits, mapped,
                    );
                }
            }
            TypedStatementKind::Break | TypedStatementKind::Continue => {}
            TypedStatementKind::If { condition, then_branch, else_branch } => {
                agent_collect_rename_expression_references(
                    function, condition, symbol_id, name, is_function, contexts, edits, mapped,
                );
                agent_collect_rename_statement_references(
                    function, then_branch, symbol_id, name, is_function, contexts, edits, mapped,
                );
                if let Some(else_branch) = else_branch {
                    agent_collect_rename_statement_references(
                        function, else_branch, symbol_id, name, is_function, contexts, edits, mapped,
                    );
                }
            }
            TypedStatementKind::While { condition, body } => {
                agent_collect_rename_expression_references(
                    function, condition, symbol_id, name, is_function, contexts, edits, mapped,
                );
                agent_collect_rename_statement_references(
                    function, body, symbol_id, name, is_function, contexts, edits, mapped,
                );
            }
            TypedStatementKind::For { id, name: binding_name, name_span, iterable, body, .. } => {
                if !is_function && id.0 == symbol_id
                    && !agent_rename_add(edits, contexts, function.source_path.as_deref(), *name_span, binding_name)
                {
                    *mapped = false;
                }
                agent_collect_rename_expression_references(
                    function, iterable, symbol_id, name, is_function, contexts, edits, mapped,
                );
                agent_collect_rename_statement_references(
                    function, body, symbol_id, name, is_function, contexts, edits, mapped,
                );
            }
            TypedStatementKind::Call(expression) => agent_collect_rename_expression_references(
                function, expression, symbol_id, name, is_function, contexts, edits, mapped,
            ),
        }
    }
}

fn agent_collect_rename_expression_references(
    function: &uc_core::semantic::TypedFunction,
    expression: &uc_core::semantic::TypedExpression,
    symbol_id: u64,
    name: &str,
    is_function: bool,
    contexts: &[AgentRenameSource],
    edits: &mut BTreeMap<String, BTreeMap<(usize, usize), AgentRenameRange>>,
    mapped: &mut bool,
) {
    use uc_core::semantic::TypedExpressionKind;
    match &expression.kind {
        TypedExpressionKind::Name { name: reference, symbol } if !is_function && symbol.0 == symbol_id => {
            if !agent_rename_add(edits, contexts, function.source_path.as_deref(), expression.span, reference) {
                *mapped = false;
            }
        }
        TypedExpressionKind::Call { name: called, arguments } => {
            if is_function && called == name
                && !agent_rename_add(edits, contexts, function.source_path.as_deref(), expression.span, called)
            {
                *mapped = false;
            }
            for argument in arguments {
                agent_collect_rename_expression_references(
                    function, argument, symbol_id, name, is_function, contexts, edits, mapped,
                );
            }
        }
        TypedExpressionKind::Construct(elements) | TypedExpressionKind::Array(elements) => {
            for element in elements {
                agent_collect_rename_expression_references(
                    function, element, symbol_id, name, is_function, contexts, edits, mapped,
                );
            }
        }
        TypedExpressionKind::Index { array, index } => {
            agent_collect_rename_expression_references(
                function, array, symbol_id, name, is_function, contexts, edits, mapped,
            );
            agent_collect_rename_expression_references(
                function, index, symbol_id, name, is_function, contexts, edits, mapped,
            );
        }
        TypedExpressionKind::Field { object: inner, .. } | TypedExpressionKind::Group(inner) | TypedExpressionKind::Unary { operand: inner, .. } => {
            agent_collect_rename_expression_references(
                function, inner, symbol_id, name, is_function, contexts, edits, mapped,
            );
        }
        TypedExpressionKind::Binary { left, right, .. } => {
            agent_collect_rename_expression_references(
                function, left, symbol_id, name, is_function, contexts, edits, mapped,
            );
            agent_collect_rename_expression_references(
                function, right, symbol_id, name, is_function, contexts, edits, mapped,
            );
        }
        TypedExpressionKind::Integer(_) | TypedExpressionKind::Float(_) | TypedExpressionKind::String(_) | TypedExpressionKind::Bool(_) | TypedExpressionKind::Name { .. } => {}
    }
}

fn agent_rename_diagnostic(target: Target, item: &SourceDiagnostic) -> serde_json::Value {
    let diagnostic = &item.diagnostic;
    serde_json::json!({
        "target": target.name(),
        "path": item.path,
        "code": diagnostic.code,
        "severity": super::severity_name(diagnostic.severity),
        "message": diagnostic.message,
        "line": diagnostic.span.start.line,
        "column": diagnostic.span.start.column,
        "endLine": diagnostic.span.end.line,
        "endColumn": diagnostic.span.end.column,
    })
}

fn agent_target_filter(resolved: &ResolvedProject, name: Option<&str>) -> Result<Option<Target>, String> {
    let target = name
        .map(|name| Target::parse(name).ok_or_else(|| format!("unsupported target '{name}'")))
        .transpose()?;
    if let Some(target) = target {
        if !resolved.config.targets.contains(&target) {
            return Err(format!("target '{}' is not configured in this project", target.name()));
        }
    }
    Ok(target)
}

fn agent_symbols_for_project(
    resolved: &ResolvedProject,
    filter: Option<&AgentSymbolFilter>,
) -> Result<serde_json::Value, String> {
    ensure_agent_project_limits(resolved)?;
    let sources = read_project_sources(&resolved)?;
    let locations = agent_source_locations(&sources);
    let allow_split_directives = resolved.config.split == SplitMode::Function;
    let targets = filter
        .and_then(AgentSymbolFilter::target)
        .map(|target| vec![target])
        .unwrap_or_else(|| resolved.config.targets.clone());
    let mut target_results = Vec::new();
    for target in &targets {
        let (typed, diagnostics) = uc_core::analyze_sources(&sources, allow_split_directives, *target);
        let type_checked = typed.is_some();
        let mut symbols = Vec::new();
        let mut symbol_count = 0;
        if let Some(typed) = &typed {
            for function in &typed.functions {
                agent_push_symbol(&mut symbols, &mut symbol_count, serde_json::json!({
                    "kind": "function",
                    "id": function.id.0.to_string(),
                    "name": function.name,
                    "apiPath": function.api_path,
                    "apiMethod": function.api_path.as_ref().map(|_| if function.api_post { "POST" } else { "GET" }),
                    "returnType": function.return_type.name(),
                    "exported": function.exported,
                    "sourcePath": function.source_path,
                    "location": agent_symbol_location(function.source_path.as_deref(), function.span, &locations),
                }), filter);
                for parameter in &function.parameters {
                    agent_push_symbol(&mut symbols, &mut symbol_count, serde_json::json!({
                        "kind": "parameter",
                        "id": parameter.id.0.to_string(),
                        "name": parameter.name,
                        "type": parameter.ty.name(),
                        "mutable": false,
                        "ownerFunction": function.name,
                        "ownerFunctionId": function.id.0.to_string(),
                        "sourcePath": function.source_path,
                        "location": agent_symbol_location(function.source_path.as_deref(), parameter.span, &locations),
                    }), filter);
                }
                agent_collect_local_symbols(function, &function.body, &locations, &mut symbols, &mut symbol_count, filter);
            }
        }
        let truncated = symbol_count > MAX_AGENT_SYMBOLS_PER_TARGET;
        let diagnostic_count = diagnostics.len();
        let serialized_diagnostics = diagnostics.iter()
            .take(MAX_AGENT_DIAGNOSTICS_PER_TARGET)
            .map(|item| {
                let diagnostic = &item.diagnostic;
                serde_json::json!({
                    "path": item.path,
                    "code": diagnostic.code,
                    "severity": super::severity_name(diagnostic.severity),
                    "message": diagnostic.message,
                    "line": diagnostic.span.start.line,
                    "column": diagnostic.span.start.column,
                    "endLine": diagnostic.span.end.line,
                    "endColumn": diagnostic.span.end.column,
                })
            })
            .collect::<Vec<_>>();
        let mut target_result = match filter {
            Some(AgentSymbolFilter::Search { .. }) => serde_json::json!({
                "target": target.name(),
                "typeChecked": type_checked,
                "matchCount": symbol_count,
                "matches": symbols,
                "truncated": truncated,
            }),
            Some(AgentSymbolFilter::Inspect { .. }) => serde_json::json!({
                "target": target.name(),
                "typeChecked": type_checked,
                "found": symbol_count > 0,
                "matchCount": symbol_count,
                "matches": symbols,
                "truncated": truncated,
            }),
            None => serde_json::json!({
                "target": target.name(),
                "typeChecked": type_checked,
                "symbolCount": symbol_count,
                "symbols": symbols,
                "truncated": truncated,
            }),
        };
        target_result["diagnosticCount"] = serde_json::json!(diagnostic_count);
        target_result["diagnostics"] = serde_json::json!(serialized_diagnostics);
        target_result["diagnosticsTruncated"] = serde_json::json!(diagnostic_count > MAX_AGENT_DIAGNOSTICS_PER_TARGET);
        target_results.push(target_result);
    }
    let schema_version = match filter {
        Some(AgentSymbolFilter::Search { .. }) => "uc.agent.search/1",
        Some(AgentSymbolFilter::Inspect { .. }) => "uc.agent.symbol-inspect/1",
        None => "uc.agent.symbols/1",
    };
    let mut result = serde_json::json!({
        "schemaVersion": schema_version,
        "targets": target_results,
        "writes": false,
        "executesGeneratedCode": false,
    });
    match filter {
        Some(AgentSymbolFilter::Search { query, kind, path, target, .. }) => {
            result["query"] = serde_json::json!(query);
            result["filters"] = serde_json::json!({
                "kind": kind,
                "path": path,
                "target": target.map(Target::name),
            });
        }
        Some(AgentSymbolFilter::Inspect { symbol_id, target }) => {
            result["symbolId"] = serde_json::json!(symbol_id);
            result["targetFilter"] = serde_json::json!(target.map(Target::name));
        }
        None => {}
    }
    Ok(result)
}

fn agent_source_locations(sources: &[SourceUnit]) -> std::collections::BTreeMap<String, usize> {
    let mut locations = std::collections::BTreeMap::new();
    let mut line_base = 0;
    for source in sources {
        locations.insert(source.path.clone(), line_base);
        line_base += source.source.bytes().filter(|byte| *byte == b'\n').count() + 1;
    }
    locations
}

fn agent_symbol_location(
    source_path: Option<&str>,
    span: uc_core::diagnostic::Span,
    locations: &std::collections::BTreeMap<String, usize>,
) -> serde_json::Value {
    let line_base = source_path
        .and_then(|path| locations.get(path))
        .copied()
        .unwrap_or_default();
    serde_json::json!({
        "line": span.start.line.saturating_sub(line_base),
        "column": span.start.column,
        "endLine": span.end.line.saturating_sub(line_base),
        "endColumn": span.end.column,
    })
}

fn agent_push_symbol(
    symbols: &mut Vec<serde_json::Value>,
    count: &mut usize,
    symbol: serde_json::Value,
    filter: Option<&AgentSymbolFilter>,
) {
    if filter.is_some_and(|filter| !filter.matches(&symbol)) {
        return;
    }
    *count = count.saturating_add(1);
    if symbols.len() < MAX_AGENT_SYMBOLS_PER_TARGET {
        symbols.push(symbol);
    }
}

fn agent_collect_local_symbols(
    function: &uc_core::semantic::TypedFunction,
    statements: &[uc_core::semantic::TypedStatement],
    locations: &std::collections::BTreeMap<String, usize>,
    symbols: &mut Vec<serde_json::Value>,
    symbol_count: &mut usize,
    filter: Option<&AgentSymbolFilter>,
) {
    use uc_core::semantic::TypedStatementKind;
    for statement in statements {
        match &statement.kind {
            TypedStatementKind::Let { id, name, ty, mutable, .. } => agent_push_symbol(symbols, symbol_count, serde_json::json!({
                "kind": "local",
                "id": id.0.to_string(),
                "name": name,
                "type": ty.name(),
                "mutable": mutable,
                "ownerFunction": function.name,
                "ownerFunctionId": function.id.0.to_string(),
                "sourcePath": function.source_path,
                "location": agent_symbol_location(function.source_path.as_deref(), statement.span, locations),
            }), filter),
            TypedStatementKind::If { then_branch, else_branch, .. } => {
                agent_collect_local_symbols(function, then_branch, locations, symbols, symbol_count, filter);
                if let Some(else_branch) = else_branch {
                    agent_collect_local_symbols(function, else_branch, locations, symbols, symbol_count, filter);
                }
            }
            TypedStatementKind::While { body, .. } => {
                agent_collect_local_symbols(function, body, locations, symbols, symbol_count, filter);
            }
            TypedStatementKind::For { id, name, ty, name_span, body, .. } => {
                agent_push_symbol(symbols, symbol_count, serde_json::json!({
                    "kind": "local",
                    "id": id.0.to_string(),
                    "name": name,
                    "type": ty.name(),
                    "mutable": false,
                    "ownerFunction": function.name,
                    "ownerFunctionId": function.id.0.to_string(),
                    "sourcePath": function.source_path,
                    "location": agent_symbol_location(function.source_path.as_deref(), *name_span, locations),
                }), filter);
                agent_collect_local_symbols(function, body, locations, symbols, symbol_count, filter);
            }
            TypedStatementKind::Assignment { .. }
            | TypedStatementKind::Return(_)
            | TypedStatementKind::Break
            | TypedStatementKind::Continue
            | TypedStatementKind::Call(_) => {}
        }
    }
}

fn resolve_agent_project(manifest_path: &Path) -> Result<ResolvedProject, String> {
    let metadata = fs::symlink_metadata(manifest_path)
        .map_err(|error| format!("cannot inspect project manifest {}: {error}", manifest_path.display()))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err("project manifest must be a regular file, not a symlink".to_owned());
    }
    if metadata.len() > MAX_AGENT_MANIFEST_BYTES {
        return Err("project manifest exceeds the 1 MiB agent limit".to_owned());
    }
    resolve_project(manifest_path.to_path_buf())
}

fn ensure_agent_project_limits(resolved: &ResolvedProject) -> Result<(), String> {
    if resolved.source_files.len() > MAX_AGENT_SOURCE_FILES {
        return Err(format!("project exceeds the {} source-file agent limit", MAX_AGENT_SOURCE_FILES));
    }
    let mut total_bytes = 0u64;
    for (relative, absolute) in &resolved.source_files {
        let verified = resolve_file(&resolved.root, relative, "UC source")?;
        if &verified != absolute {
            return Err(format!("UC source '{}' changed while resolving the project; retry the request", manifest_path_string(relative)));
        }
        let metadata = fs::symlink_metadata(&verified)
            .map_err(|error| format!("cannot inspect UC source {}: {error}", verified.display()))?;
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err(format!("UC source {} must be a regular file, not a symlink", verified.display()));
        }
        total_bytes = total_bytes.saturating_add(metadata.len());
        if total_bytes > MAX_AGENT_PROJECT_SOURCE_BYTES {
            return Err("project source text exceeds the 8 MiB agent limit".to_owned());
        }
    }
    Ok(())
}

fn init(args: &[OsString]) -> Result<i32, String> {
    let mut framework = None;
    let mut catalog = false;
    let mut directory: Option<&OsString> = None;
    let mut target = Target::Python;
    let mut target_explicit = false;
    let mut targets: Option<Vec<Target>> = None;
    let mut split = SplitMode::Single;
    let mut source_root: Option<PathBuf> = None;
    let mut excluded_sources = Vec::new();
    let mut index = 0;
    while index < args.len() {
        match args[index].to_string_lossy().as_ref() {
            "--template" => {
                if catalog {
                    return Err("--template may be specified only once".into());
                }
                index += 1;
                if args.get(index).and_then(|s| s.to_str()) != Some("catalog") {
                    return Err("--template requires catalog".into());
                }
                catalog = true;
            }
            "--framework" => {
                if framework.is_some() {
                    return Err("--framework may be specified only once".to_owned());
                }
                index += 1;
                let name = args.get(index).and_then(|value| value.to_str()).ok_or("--framework requires flask or fastapi")?;
                framework = Some(Framework::parse(name)?);
            }
            "--target" => {
                index += 1;
                let value = args.get(index).ok_or("--target requires python, javascript, or rust")?;
                let value = value.to_string_lossy();
                target = Target::parse(&value)
                    .ok_or_else(|| format!("unsupported target '{value}'; choose python, javascript, or rust"))?;
                target_explicit = true;
            }
            "--targets" => {
                index += 1;
                let value = args.get(index).ok_or("--targets requires a comma-separated target list")?;
                let value = value.to_str().ok_or("target list must be valid UTF-8")?;
                if targets.is_some() {
                    return Err("--targets may be specified only once".to_owned());
                }
                targets = Some(parse_target_list(value)?);
            }
            "--split" => {
                index += 1;
                let value = args.get(index).ok_or("--split requires single or function")?;
                split = match value.to_string_lossy().as_ref() {
                    "single" => SplitMode::Single,
                    "function" => SplitMode::Function,
                    other => return Err(format!("unsupported split mode '{other}'; choose single or function")),
                };
            }
            "--source-root" => {
                index += 1;
                if source_root.is_some() {
                    return Err("--source-root may be specified only once".to_owned());
                }
                let value = args.get(index).ok_or("--source-root requires a normalized project-relative path")?;
                let value = value.to_str().ok_or("source root must be valid UTF-8")?;
                source_root = Some(parse_relative_path(value, "source root")?);
            }
            "--exclude" => {
                index += 1;
                let value = args.get(index).ok_or("--exclude requires a project-relative .uc path")?;
                let value = value.to_str().ok_or("excluded source path must be valid UTF-8")?;
                excluded_sources.push(parse_relative_path(value, "excluded source path")?);
            }
            option if option.starts_with('-') => return Err(format!("unknown option '{option}'")),
            _ if directory.is_none() => directory = Some(&args[index]),
            _ => return Err("uc project init accepts one project directory".to_owned()),
        }
        index += 1;
    }

    let directory = directory.ok_or("usage: uc project init <directory> [--framework flask|fastapi [--template catalog]] [--target python|javascript|rust] [--targets python,javascript,...] [--split single|function] [--source-root path] [--exclude source.uc ...]")?;
    let targets = targets.unwrap_or_else(|| vec![target]);
    if target_explicit && !targets.contains(&target) {
        return Err(format!("default target '{}' must appear in --targets", target.name()));
    }
    if !target_explicit {
        target = targets[0];
    }
    let directory = directory
        .to_str()
        .ok_or("project directory must be valid UTF-8")?;
    let relative_root = parse_relative_path(directory, "project directory")?;
    let current = env::current_dir()
        .map_err(|error| format!("cannot resolve current directory: {error}"))?;
    let root = fs::canonicalize(&current)
        .map_err(|error| format!("cannot resolve current directory: {error}"))?;
    let use_source_root = source_root.is_some();
    let source_root = source_root.unwrap_or_else(|| PathBuf::from("src"));
    if !use_source_root && !excluded_sources.is_empty() {
        return Err("--exclude requires --source-root".to_owned());
    }
    validate_exclusions(&source_root, &excluded_sources)?;
    excluded_sources.sort();
    if catalog && framework.is_none() {
        return Err("--template catalog requires --framework flask or fastapi".into());
    }
    let scaffold = if let Some(adapter) = framework {
        adapter.check(&targets, split, &source_root, &excluded_sources)?;
        let template = if catalog {
            crate::framework::catalog_scaffold(adapter, &source_root)?
        } else {
            adapter.scaffold()
        };
        let parent = ensure_directories(&root, relative_root.parent().ok_or("missing project parent")?)?;
        let path = parent.join(relative_root.file_name().ok_or("missing project name")?);
        fs::create_dir(&path).map_err(|error| format!("framework requires a new directory {}: {error}", path.display()))?;
        Some(template)
    } else { None };
    let project_root = ensure_directories(&root, &relative_root)?;

    let manifest_path = project_root.join(PROJECT_FILE);
    let source_path = project_root.join(&source_root).join("main.uc");
    if fs::symlink_metadata(&manifest_path).is_ok() || fs::symlink_metadata(&source_path).is_ok() {
        return Err(format!("project initialization would overwrite an existing manifest or {}", source_path.display()));
    }
    ensure_directories(&project_root, &source_root)?;


    let output = match &scaffold {
        Some(template) => template.output.to_owned(),
        None if split == SplitMode::Function => "build".to_owned(),
        None => format!("build/main.{}", target.extension()),
    };
    let manifest = if let Some(adapter) = framework {
        let field = if use_source_root { "sourceRoot" } else { "source" };
        let path = if use_source_root { manifest_path_string(&source_root) } else { "src/main.uc".to_owned() };
        let exclusions = excluded_sources.iter().map(|path| format!("exclude={}\n", manifest_path_string(path))).collect::<String>();
        format!("{PROJECT_MAGIC_V6}\nframework={}\ntarget={}\n{field}={path}\noutput={output}\nsplit=single\n{exclusions}", adapter.name(), target.name())
    } else if targets.len() > 1 {
        let source_field = if use_source_root {
            format!("sourceRoot={}\n", manifest_path_string(&source_root))
        } else {
            "source=src/main.uc\n".to_owned()
        };
        let exclusion_fields = excluded_sources.iter()
            .map(|path| format!("exclude={}\n", manifest_path_string(path)))
            .collect::<String>();
        format!(
            "{PROJECT_MAGIC_V5}\ntarget={}\ntargets={}\n{}output=build\nsplit={}\n{}",
            target.name(),
            targets.iter().map(|item| item.name()).collect::<Vec<_>>().join(","),
            source_field,
            if split == SplitMode::Function { "function" } else { "single" },
            exclusion_fields,
        )
    } else if use_source_root && !excluded_sources.is_empty() {
        let exclusion_fields = excluded_sources.iter()
            .map(|path| format!("exclude={}\n", manifest_path_string(path)))
            .collect::<String>();
        format!(
            "{PROJECT_MAGIC_V4}\ntarget={}\nsourceRoot={}\noutput={}\nsplit={}\n{}",
            target.name(),
            manifest_path_string(&source_root),
            output,
            if split == SplitMode::Function { "function" } else { "single" },
            exclusion_fields,
        )
    } else if use_source_root {
        format!(
            "{PROJECT_MAGIC_V3}\ntarget={}\nsourceRoot={}\noutput={}\nsplit={}\n",
            target.name(),
            manifest_path_string(&source_root),
            output,
            if split == SplitMode::Function { "function" } else { "single" },
        )
    } else {
        match split {
            SplitMode::Single => format!(
                "{PROJECT_MAGIC}\ntarget={}\nsource=src/main.uc\noutput={output}\n",
                target.name()
            ),
            SplitMode::Function => format!(
                "{PROJECT_MAGIC_V2}\ntarget={}\nsource=src/main.uc\noutput=build\nsplit=function\n",
                target.name()
            ),
        }
    };
    let mut source = "fn main() {\n    print(\"Hello from UC\");\n}\n";
    if let Some(scaffold) = scaffold {
        source = scaffold.source;
        for (path, contents) in scaffold.files {
            write_new_file(&project_root.join(path), contents.as_bytes())?;
        }
    }
    write_new_file(&manifest_path, manifest.as_bytes())?;
    let source = source.as_bytes();
    if let Err(error) = write_new_file(&source_path, source) {
        let _ = fs::remove_file(&manifest_path);
        return Err(error);
    }
    println!("Created UC project at {}", project_root.display());
    if catalog { println!("See CATALOG.md for database setup and local startup."); }
    Ok(0)
}

#[derive(Clone, Copy, PartialEq)]
enum BuildFormat { Text, Json, Report }

fn change_entry(path: &Path, change: &str) -> serde_json::Value {
    serde_json::json!({ "path": manifest_path_string(path), "change": change })
}

pub(super) fn print_single_change(path: &Path, change: &str) {
    println!("{}", serde_json::json!({ "changes": [change_entry(path, change)] }));
}

fn build(args: &[OsString]) -> Result<i32, String> {
    let mut reverse_baseline = false;
    let mut manifest_path: Option<PathBuf> = None;
    let mut force = false;
    let mut json = false;
    let mut report = false;
    for argument in args {
        match argument.to_string_lossy().as_ref() {
            "--reverse-baseline" => reverse_baseline = true,
            "--report" => report = true,
            "--force" => force = true,
            "--json" => json = true,
            option if option.starts_with('-') => return Err(format!("unknown option '{option}'")),
            _ if manifest_path.is_none() => manifest_path = Some(PathBuf::from(argument)),
            _ => return Err("uc project build accepts one project manifest".to_owned()),
        }
    }
    let format = match (json, report) {
        (true, true) => return Err("choose either --json or --report".to_owned()),
        (true, false) => BuildFormat::Json,
        (false, true) => BuildFormat::Report,
        _ => BuildFormat::Text,
    };
    let resolved = resolve_project(manifest_path.unwrap_or_else(|| PathBuf::from(PROJECT_FILE)))?;
    if resolved.config.targets.len() > 1 {
        return build_multiple_targets(&resolved, force, format, reverse_baseline);
    }
    if reverse_baseline && (resolved.config.split != SplitMode::Single || !resolved.config.source_root) {
        return Err("--reverse-baseline requires a source root and single output per target".into());
    }
    if resolved.config.split == SplitMode::Function {
        return build_function_split(&resolved, force, format);
    }
    if resolved.config.source_root || resolved.config.framework.is_some() {
        let (sources, fingerprint) = project_inputs(&resolved)?;
        let compilation = resolved.config.compile_single(&sources, resolved.config.target);
        if !compilation.diagnostics.is_empty() {
            print_source_diagnostics(&resolved.root, &compilation.diagnostics, json);
        }
        if compilation.diagnostics.iter().any(|item| item.diagnostic.severity == Severity::Error) {
            return Ok(1);
        }
        let generated = compilation.generated_source.ok_or("compiler produced no output despite successful validation")?;
        let output_parent = resolved.config.output.parent().ok_or("project output must have a parent directory")?;
        if reverse_baseline { crate::reverse::save_baseline(&resolved, &sources, fingerprint.digest())?; }
        ensure_directories(&resolved.root, output_parent)?;
        let generated_path = output::write_generated(
            &resolved.source_anchor_path,
            &resolved.output_path,
            &fingerprint,
            generated.as_bytes(),
            force,
            resolved.config.target,
        )?;
        if report {
            print_single_change(&resolved.config.output, generated_path.change);
        } else if !json {
            println!("Generated {}", generated_path.path.display());
        }
        return Ok(0);
    }
    let output_parent = resolved
        .config
        .output
        .parent()
        .ok_or("project output must have a parent directory")?;
    ensure_directories(&resolved.root, output_parent)?;

    super::process_file(
        resolved.source_path, resolved.config.target, Some(resolved.output_path),
        force, json, false, report.then_some(&resolved.config.output),
    )
}

fn plan(args: &[OsString]) -> Result<i32, String> {
    let mut manifest_path: Option<PathBuf> = None;
    let mut json = false;
    let mut include_generated = false;
    for argument in args {
        match argument.to_string_lossy().as_ref() {
            "--json" => json = true,
            "--include-generated" => include_generated = true,
            option if option.starts_with('-') => return Err(format!("unknown option '{option}'")),
            _ if manifest_path.is_none() => manifest_path = Some(PathBuf::from(argument)),
            _ => return Err("uc project plan accepts one project manifest".to_owned()),
        }
    }
    if include_generated && !json {
        return Err("--include-generated requires --json".to_owned());
    }
    let resolved = resolve_project(manifest_path.unwrap_or_else(|| PathBuf::from(PROJECT_FILE)))?;
    if resolved.config.targets.len() > 1 {
        return plan_multiple_targets(&resolved, json, include_generated);
    }
    if resolved.config.split == SplitMode::Function {
        return plan_function_split(&resolved, json, include_generated);
    }
    let (sources, fingerprint) = project_inputs(&resolved)?;
    let compilation = resolved.config.compile_single(&sources, resolved.config.target);
    if !compilation.diagnostics.is_empty() {
        print_source_diagnostics(&resolved.root, &compilation.diagnostics, json);
    }
    if compilation
        .diagnostics
        .iter()
        .any(|item| item.diagnostic.severity == Severity::Error)
    {
        return Ok(1);
    }
    let generated = compilation.generated_source
        .ok_or("compiler produced no output despite successful validation")?;

    let output_parent = resolved
        .config
        .output
        .parent()
        .ok_or("project output must have a parent directory")?;
    let parent_exists = inspect_directories(&resolved.root, output_parent)?;
    let inspection = if parent_exists {
        output::inspect_output(&resolved.output_path, resolved.config.target, &fingerprint)?
    } else {
        OutputInspection::MissingParent
    };
    let status = match &inspection {
        OutputInspection::New => "new",
        OutputInspection::Managed => "managed",
        OutputInspection::Stale => "stale",
        OutputInspection::MissingParent => "new-parent",
        OutputInspection::Conflict(_) => "conflict",
    };
    let conflict = match &inspection {
        OutputInspection::Conflict(message) => Some(message.as_str()),
        _ => None,
    };
    let source_display = manifest_path_string(&resolved.config.source);
    let source_root_json = if resolved.config.source_root {
        format!("\"{}\"", super::json_escape(&source_display))
    } else {
        "null".to_owned()
    };
    let sources_json = resolved.source_files
        .iter()
        .map(|(relative, _)| format!("\"{}\"", super::json_escape(&manifest_path_string(relative))))
        .collect::<Vec<_>>()
        .join(",");
    let excluded_json = resolved.config.excluded_sources
        .iter()
        .map(|path| format!("\"{}\"", super::json_escape(&manifest_path_string(path))))
        .collect::<Vec<_>>()
        .join(",");
    let output_display = manifest_path_string(&resolved.config.output);
    let sidecar_display = format!("{output_display}.ucmanifest");
    let framework_field = resolved.config.framework.map(|f| format!(r#""framework":"{}", "#, f.name())).unwrap_or_default();
    if json {
        let conflict_json = conflict
            .map(|message| format!("\"{}\"", super::json_escape(message)))
            .unwrap_or_else(|| "null".to_owned());
        let contents_json = if include_generated {
            format!(",\"contents\":\"{}\"", super::json_escape(&generated))
        } else {
            String::new()
        };
        println!(
            "{{{framework_field}\"target\":\"{}\",\"source\":\"{}\",\"sourceRoot\":{},\"sources\":[{}],\"excluded\":[{}],\"outputs\":[{{\"path\":\"{}\",\"sidecar\":\"{}\",\"status\":\"{}\",\"conflict\":{}{}}}],\"writes\":false}}",
            super::json_escape(resolved.config.target.name()),
            super::json_escape(&source_display),
            source_root_json,
            sources_json,
            excluded_json,
            super::json_escape(&output_display),
            super::json_escape(&sidecar_display),
            status,
            conflict_json,
            contents_json,
        );
    } else {
        println!("Generation plan (no files written):");
        println!("  target:  {}", resolved.config.target.name());
        if let Some(f) = resolved.config.framework { println!("  framework: {}", f.name()); }
        println!("  source:  {source_display}");
        for (relative, _) in &resolved.source_files {
            println!("  input:   {}", manifest_path_string(relative));
        }
        for path in &resolved.config.excluded_sources {
            println!("  exclude: {}", manifest_path_string(path));
        }
        println!("  output:  {output_display} ({status})");
        println!("  sidecar: {sidecar_display}");
        if let Some(message) = conflict {
            eprintln!("Conflict: {message}");
        }
    }
    Ok(if conflict.is_some() { 1 } else { 0 })
}

struct MultiTargetOutput {
    relative_path: PathBuf,
    contents: String,
    source: Option<String>,
    symbol: Option<String>,
    dependencies: Vec<String>,
    status: &'static str,
    conflict: Option<String>,
}

struct MultiTargetObsolete {
    relative_path: PathBuf,
    status: &'static str,
    conflict: Option<String>,
}

struct MultiTargetPlan {
    resolved: ResolvedProject,
    source: ProjectFingerprint,
    diagnostics: Vec<SourceDiagnostic>,
    outputs: Vec<MultiTargetOutput>,
    obsolete: Vec<MultiTargetObsolete>,
    fatal_conflict: Option<String>,
}

fn prepare_multi_target_plans(base: &ResolvedProject) -> Result<Vec<MultiTargetPlan>, String> {
    let (sources, fingerprint) = project_inputs(base)?;
    prepare_target_outputs(base, &sources, fingerprint)
}

fn prepare_target_outputs(base: &ResolvedProject, sources: &[SourceUnit], fingerprint: ProjectFingerprint) -> Result<Vec<MultiTargetPlan>, String> {
    let mut cache = uc_core::ParseCache::default();
    base.config.targets.iter().map(|&target| {
        prepare_multi_target_plan(base, target, sources, fingerprint, &mut cache)
    }).collect()
}

fn prepare_multi_target_plan(
    base: &ResolvedProject, target: Target, sources: &[SourceUnit], source: ProjectFingerprint,
    cache: &mut uc_core::ParseCache,
) -> Result<MultiTargetPlan, String> {
    let resolved = base.for_target(target);
    let mut plan = MultiTargetPlan {
        resolved,
        source,
        diagnostics: Vec::new(),
        outputs: Vec::new(),
        obsolete: Vec::new(),
        fatal_conflict: None,
    };

    match plan.resolved.config.split {
        SplitMode::Single => {
            let compilation = cache.compile(&mut Default::default(), sources, target, |_| {});
            plan.diagnostics = compilation.diagnostics;
            if plan.diagnostics.iter().any(|item| item.diagnostic.severity == Severity::Error) {
                return Ok(plan);
            }
            let generated = compilation.generated_source
                .ok_or("compiler produced no output despite successful validation")?;
            let relative_path = plan.resolved.config.output.clone();
            let parent = relative_path.parent().ok_or("project output must have a parent directory")?;
            let inspection = if inspect_directories(&plan.resolved.root, parent)? {
                output::inspect_output(&plan.resolved.root.join(&relative_path), target, &plan.source)?
            } else {
                OutputInspection::MissingParent
            };
            let (status, conflict) = output_status(inspection);
            plan.outputs.push(MultiTargetOutput {
                relative_path,
                contents: generated,
                source: None,
                symbol: None,
                dependencies: Vec::new(),
                status,
                conflict,
            });
        }
        SplitMode::Function => {
            let compilation = cache.compile_split(&mut Default::default(), sources, target, |_| {});
            plan.diagnostics = compilation.diagnostics;
            if plan.diagnostics.iter().any(|item| item.diagnostic.severity == Severity::Error) {
                return Ok(plan);
            }
            let Some(mut files) = compilation.generated_files else {
                return Err("function splitter produced no files after successful validation".to_owned());
            };
            let source_display = manifest_path_string(&plan.resolved.config.source);
            let source_paths = plan.resolved.source_files
                .iter()
                .map(|(relative, _)| manifest_path_string(relative))
                .collect::<Vec<_>>();
            let inventory = split_inventory(&source_display, &source_paths, target, &files);
            let inventory_name = split_inventory_name(target);
            files.push(SplitFile {
                path: inventory_name.clone(),
                symbol: "generated-file-manifest".to_owned(),
                source: None,
                dependencies: Vec::new(),
                contents: inventory,
            });
            let current_paths: std::collections::BTreeSet<_> = files.iter().map(|file| file.path.as_str()).collect();
            let previous = previous_split_outputs(&plan.resolved, &plan.source)?;
            if let Some(message) = previous.conflict {
                plan.fatal_conflict = Some(message);
            } else {
                for path in previous.paths {
                    if current_paths.contains(path.as_str()) {
                        continue;
                    }
                    let relative_path = plan.resolved.config.output.join(&path);
                    let parent = relative_path.parent().ok_or("obsolete generated file must have a parent directory")?;
                    let inspection = if inspect_directories(&plan.resolved.root, parent)? {
                        output::inspect_output(&plan.resolved.root.join(&relative_path), target, &plan.source)?
                    } else {
                        OutputInspection::MissingParent
                    };
                    let (status, conflict) = match inspection {
                        OutputInspection::New | OutputInspection::MissingParent => ("missing", None),
                        OutputInspection::Managed | OutputInspection::Stale => ("obsolete", None),
                        OutputInspection::Conflict(message) => ("conflict", Some(message)),
                    };
                    plan.obsolete.push(MultiTargetObsolete { relative_path, status, conflict });
                }
            }
            for file in files {
                let relative_path = plan.resolved.config.output.join(&file.path);
                let parent = relative_path.parent().ok_or("generated project file must have a parent directory")?;
                let inspection = if inspect_directories(&plan.resolved.root, parent)? {
                    output::inspect_output(&plan.resolved.root.join(&relative_path), target, &plan.source)?
                } else {
                    OutputInspection::MissingParent
                };
                let (status, conflict) = output_status(inspection);
                plan.outputs.push(MultiTargetOutput {
                    relative_path,
                    contents: file.contents,
                    source: file.source,
                    symbol: Some(file.symbol),
                    dependencies: file.dependencies,
                    status,
                    conflict,
                });
            }
        }
    }
    Ok(plan)
}

fn output_status(inspection: OutputInspection) -> (&'static str, Option<String>) {
    match inspection {
        OutputInspection::New => ("new", None),
        OutputInspection::Managed => ("managed", None),
        OutputInspection::Stale => ("stale", None),
        OutputInspection::MissingParent => ("new-parent", None),
        OutputInspection::Conflict(message) => ("conflict", Some(message)),
    }
}

fn collect_multi_target_diagnostics(plans: &[MultiTargetPlan]) -> Vec<serde_json::Value> {
    let mut diagnostics = Vec::new();
    for plan in plans {
        for item in &plan.diagnostics {
            let diagnostic = &item.diagnostic;
            diagnostics.push(serde_json::json!({
                "target": plan.resolved.config.target.name(),
                "path": plan.resolved.root.join(&item.path).to_string_lossy(),
                "source": item.path,
                "code": diagnostic.code,
                "severity": super::severity_name(diagnostic.severity),
                "message": diagnostic.message,
                "line": diagnostic.span.start.line,
                "column": diagnostic.span.start.column,
                "endLine": diagnostic.span.end.line,
                "endColumn": diagnostic.span.end.column,
            }));
        }
    }
    diagnostics
}

fn print_multi_target_diagnostics(plans: &[MultiTargetPlan], json: bool) {
    if json {
        println!("{}", serde_json::json!(collect_multi_target_diagnostics(plans)));
        return;
    }
    for plan in plans {
        if !plan.diagnostics.is_empty() {
            eprintln!("Target {}:", plan.resolved.config.target.name());
            print_source_diagnostics(&plan.resolved.root, &plan.diagnostics, false);
        }
    }
}

fn multi_target_has_errors(plans: &[MultiTargetPlan]) -> bool {
    plans.iter().any(|plan| plan.diagnostics.iter().any(|item| item.diagnostic.severity == Severity::Error))
}

fn multi_target_has_conflicts(plans: &[MultiTargetPlan]) -> bool {
    plans.iter().any(|plan| {
        plan.fatal_conflict.is_some()
            || plan.outputs.iter().any(|output| output.conflict.is_some())
            || plan.obsolete.iter().any(|output| output.conflict.is_some())
    })
}

fn plan_multiple_targets(resolved: &ResolvedProject, json: bool, include_generated: bool) -> Result<i32, String> {
    let plans = prepare_multi_target_plans(resolved)?;
    let diagnostics = collect_multi_target_diagnostics(&plans);
    if !json {
        print_multi_target_diagnostics(&plans, false);
    }
    let outputs = plans.iter().flat_map(|plan| {
        plan.outputs.iter().map(move |output| {
            let path = manifest_path_string(&output.relative_path);
            let mut item = serde_json::json!({
                "target": plan.resolved.config.target.name(),
                "path": path,
                "sidecar": format!("{path}.ucmanifest"),
                "symbol": output.symbol,
                "source": output.source,
                "dependencies": output.dependencies,
                "status": output.status,
                "conflict": output.conflict,
            });
            if include_generated {
                item["contents"] = serde_json::json!(output.contents);
            }
            item
        })
    }).collect::<Vec<_>>();
    let obsolete = plans.iter().flat_map(|plan| {
        plan.obsolete.iter().map(move |output| serde_json::json!({
            "target": plan.resolved.config.target.name(),
            "path": manifest_path_string(&output.relative_path),
            "status": output.status,
            "conflict": output.conflict,
        }))
    }).collect::<Vec<_>>();
    if json {
        println!("{}", serde_json::json!({
            "target": resolved.config.target.name(),
            "targets": resolved.config.targets.iter().map(|target| target.name()).collect::<Vec<_>>(),
            "split": if resolved.config.split == SplitMode::Single { "single" } else { "function" },
            "source": manifest_path_string(&resolved.config.source),
            "sourceRoot": resolved.config.source_root.then(|| manifest_path_string(&resolved.config.source)),
            "sources": resolved.source_files.iter().map(|(path, _)| manifest_path_string(path)).collect::<Vec<_>>(),
            "excluded": resolved.config.excluded_sources.iter().map(|path| manifest_path_string(path)).collect::<Vec<_>>(),
            "outputs": outputs,
            "obsolete": obsolete,
            "diagnostics": diagnostics,
            "writes": false,
        }));
    } else {
        println!("Multi-target generation plan (no files written):");
        for plan in &plans {
            println!("  target: {}", plan.resolved.config.target.name());
            for output in &plan.outputs {
                println!("    output: {} ({})", manifest_path_string(&output.relative_path), output.status);
                if let Some(conflict) = &output.conflict {
                    eprintln!("Conflict: {conflict}");
                }
            }
            for output in &plan.obsolete {
                println!("    obsolete: {} ({})", manifest_path_string(&output.relative_path), output.status);
                if let Some(conflict) = &output.conflict {
                    eprintln!("Conflict: {conflict}");
                }
            }
            if let Some(conflict) = &plan.fatal_conflict {
                eprintln!("Conflict: {conflict}");
            }
        }
    }
    Ok(if multi_target_has_errors(&plans) || multi_target_has_conflicts(&plans) { 1 } else { 0 })
}

fn build_multiple_targets(resolved: &ResolvedProject, force: bool, format: BuildFormat, reverse_baseline: bool) -> Result<i32, String> {
    let json = format == BuildFormat::Json;
    let mut changes = Vec::new();
    let (sources, fingerprint) = project_inputs(resolved)?;
    let plans = prepare_target_outputs(resolved, &sources, fingerprint)?;
    if multi_target_has_errors(&plans) {
        print_multi_target_diagnostics(&plans, json);
        return Ok(1);
    }
    if !json {
        print_multi_target_diagnostics(&plans, false);
    }
    if let Some(conflict) = plans.iter().find_map(|plan| plan.fatal_conflict.as_deref())
        .or_else(|| plans.iter().flat_map(|plan| plan.obsolete.iter()).find_map(|output| output.conflict.as_deref()))
    {
        return Err(format!("cannot safely update multi-target project: {conflict}"));
    }
    if !force {
        if let Some(conflict) = plans.iter().flat_map(|plan| plan.outputs.iter()).find_map(|output| output.conflict.as_deref()) {
            return Err(conflict.to_owned());
        }
    }

    if reverse_baseline { crate::reverse::save_baseline(resolved, &sources, fingerprint.digest())?; }
    for plan in &plans {
        for output in &plan.outputs {
            let parent = output.relative_path.parent().ok_or("generated output must have a parent directory")?;
            ensure_directories(&plan.resolved.root, parent)?;
        }
    }
    for plan in &plans {
        if plan.resolved.config.split == SplitMode::Function {
            let inventory_name = split_inventory_name(plan.resolved.config.target);
            for output in plan.outputs.iter().filter(|output| output.relative_path.file_name().and_then(|name| name.to_str()) != Some(inventory_name.as_str())) {
                let result = output::write_generated(
                    &plan.resolved.source_anchor_path,
                    &plan.resolved.root.join(&output.relative_path),
                    &plan.source,
                    output.contents.as_bytes(),
                    force,
                    plan.resolved.config.target,
                )?;
                if format == BuildFormat::Report {
                    changes.push(change_entry(&output.relative_path, result.change));
                } else if !json { println!("Generated {}", plan.resolved.root.join(&output.relative_path).display()); }
            }
            for obsolete in plan.obsolete.iter().filter(|output| output.status == "obsolete") {
                if output::remove_managed_output(
                    &plan.resolved.root.join(&obsolete.relative_path),
                    plan.resolved.config.target,
                    &plan.source,
                )? && format == BuildFormat::Report {
                    changes.push(change_entry(&obsolete.relative_path, "removed"));
                }
            }
            let inventory_name = split_inventory_name(plan.resolved.config.target);
            let inventory = plan.outputs.iter()
                .find(|output| output.relative_path.file_name().and_then(|name| name.to_str()) == Some(inventory_name.as_str()))
                .ok_or("generated-file manifest is missing from the multi-target plan")?;
            let result = output::write_generated(
                &plan.resolved.source_anchor_path,
                &plan.resolved.root.join(&inventory.relative_path),
                &plan.source,
                inventory.contents.as_bytes(),
                force,
                plan.resolved.config.target,
            )?;
            if format == BuildFormat::Report {
                changes.push(change_entry(&inventory.relative_path, result.change));
            } else if !json { println!("Generated {}", plan.resolved.root.join(&inventory.relative_path).display()); }
        } else {
            let output = plan.outputs.first().ok_or("multi-target plan has no generated output")?;
            let result = output::write_generated(
                &plan.resolved.source_anchor_path,
                &plan.resolved.root.join(&output.relative_path),
                &plan.source,
                output.contents.as_bytes(),
                force,
                plan.resolved.config.target,
            )?;
            if format == BuildFormat::Report {
                changes.push(change_entry(&output.relative_path, result.change));
            } else if !json { println!("Generated {}", plan.resolved.root.join(&output.relative_path).display()); }
        }
    }
    if json {
        println!("{}", serde_json::json!({
            "builtTargets": resolved.config.targets.iter().map(|target| target.name()).collect::<Vec<_>>(),
            "outputs": plans.iter().flat_map(|plan| plan.outputs.iter().map(|output| manifest_path_string(&output.relative_path))).collect::<Vec<_>>(),
            "diagnostics": collect_multi_target_diagnostics(&plans),
            "writes": true,
        }));
    }
    if format == BuildFormat::Report {
        println!("{}", serde_json::json!({ "changes": changes }));
    }
    Ok(0)
}

fn compile_function_project(
    resolved: &ResolvedProject,
    json: bool,
) -> Result<Option<(Vec<SplitFile>, ProjectFingerprint)>, String> {
    let (sources, fingerprint) = project_inputs(resolved)?;
    let compilation = compile_function_split_sources(&sources, resolved.config.target);
    if !compilation.diagnostics.is_empty() {
        print_source_diagnostics(&resolved.root, &compilation.diagnostics, json);
    }
    if compilation
        .diagnostics
        .iter()
        .any(|item| item.diagnostic.severity == Severity::Error)
    {
        return Ok(None);
    }
    let Some(mut files) = compilation.generated_files else {
        return Err("function splitter produced no files after successful validation".to_owned());
    };
    let source_display = manifest_path_string(&resolved.config.source);
    let source_paths = resolved.source_paths();
    let inventory = split_inventory(&source_display, &source_paths, resolved.config.target, &files);
    let inventory_path = split_inventory_name(resolved.config.target);
    files.push(SplitFile {
        path: inventory_path,
        symbol: "generated-file-manifest".to_owned(),
        source: None,
        dependencies: Vec::new(),
        contents: inventory,
    });
    Ok(Some((files, fingerprint)))
}

fn project_inputs(resolved: &ResolvedProject) -> Result<(Vec<SourceUnit>, ProjectFingerprint), String> {
    let sources = read_project_sources(resolved)?;
    let fingerprint = SourceFingerprint::project(&sources, resolved.config.source_root);
    Ok((sources, fingerprint))
}

pub(crate) fn read_project_sources(resolved: &ResolvedProject) -> Result<Vec<SourceUnit>, String> {
    let mut sources = Vec::with_capacity(resolved.source_files.len());
    for (relative, absolute) in &resolved.source_files {
        let bytes = fs::read(absolute)
            .map_err(|error| format!("cannot read UC source {}: {error}", absolute.display()))?;
        let source = String::from_utf8(bytes)
            .map_err(|_| format!("{} is not valid UTF-8", absolute.display()))?;
        sources.push(SourceUnit { path: manifest_path_string(relative), source });
    }
    Ok(sources)
}

pub(crate) fn print_source_diagnostics(root: &Path, diagnostics: &[SourceDiagnostic], json: bool) {
    if json {
        if diagnostics.is_empty() {
            println!("[]");
            return;
        }
        println!("[");
        for (index, item) in diagnostics.iter().enumerate() {
            let diagnostic = &item.diagnostic;
            let comma = if index + 1 == diagnostics.len() { "" } else { "," };
            println!(
                "  {{\"code\":\"{}\",\"severity\":\"{}\",\"message\":\"{}\",\"line\":{},\"column\":{},\"path\":\"{}\"}}{}",
                super::json_escape(diagnostic.code),
                super::severity_name(diagnostic.severity),
                super::json_escape(&diagnostic.message),
                diagnostic.span.start.line,
                diagnostic.span.start.column,
                super::json_escape(&root.join(&item.path).display().to_string()),
                comma
            );
        }
        println!("]");
    } else {
        for item in diagnostics {
            let diagnostic = &item.diagnostic;
            eprintln!(
                "{}:{}:{}: {}[{}]: {}",
                root.join(&item.path).display(),
                diagnostic.span.start.line,
                diagnostic.span.start.column,
                super::severity_name(diagnostic.severity),
                diagnostic.code,
                diagnostic.message
            );
        }
    }
}

fn split_inventory(source: &str, source_paths: &[String], target: Target, files: &[SplitFile]) -> String {
    let comment = match target {
        Target::Python => "# ",
        Target::Rust => "// ",
        Target::JavaScript => "// ",
    };
    let mut contents = format!("{comment}UC-GENERATED-PROJECT 1\n{comment}target={}\n{comment}source={source}\n", target.name());
    for source_path in source_paths {
        contents.push_str(comment);
        contents.push_str("input=");
        contents.push_str(source_path);
        contents.push('\n');
    }
    for file in files {
        contents.push_str(comment);
        contents.push_str("file=");
        contents.push_str(&file.path);
        contents.push('\n');
        contents.push_str(comment);
        contents.push_str("symbol=");
        contents.push_str(&file.symbol);
        contents.push('\n');
        contents.push_str(comment);
        contents.push_str("depends=");
        contents.push_str(&file.dependencies.join(","));
        contents.push('\n');
        if let Some(source_path) = &file.source {
            contents.push_str(comment);
            contents.push_str("source_file=");
            contents.push_str(source_path);
            contents.push('\n');
        }
    }
    contents
}

fn split_inventory_name(target: Target) -> String {
    let extension = if target == Target::JavaScript { "cjs" } else { target.extension() };
    format!("uc_manifest.{extension}")
}

struct SplitPlanItem<'a> {
    file: &'a SplitFile,
    path: PathBuf,
    relative_path: PathBuf,
    status: &'static str,
    conflict: Option<String>,
}

fn inspect_function_outputs<'a>(
    resolved: &ResolvedProject,
    files: &'a [SplitFile],
    source: &ProjectFingerprint,
) -> Result<Vec<SplitPlanItem<'a>>, String> {
    let mut planned = Vec::with_capacity(files.len());
    for file in files {
        let relative_path = resolved.config.output.join(&file.path);
        let parent = relative_path
            .parent()
            .ok_or("generated project file must have a parent directory")?;
        let inspection = if inspect_directories(&resolved.root, parent)? {
            output::inspect_output(&resolved.root.join(&relative_path), resolved.config.target, source)?
        } else {
            OutputInspection::MissingParent
        };
        let (status, conflict) = match inspection {
            OutputInspection::New => ("new", None),
            OutputInspection::Managed => ("managed", None),
            OutputInspection::Stale => ("stale", None),
            OutputInspection::MissingParent => ("new-parent", None),
            OutputInspection::Conflict(message) => ("conflict", Some(message)),
        };
        planned.push(SplitPlanItem {
            file,
            path: resolved.root.join(&relative_path),
            relative_path,
            status,
            conflict,
        });
    }
    Ok(planned)
}

fn plan_function_split(resolved: &ResolvedProject, json: bool, include_generated: bool) -> Result<i32, String> {
    let Some((files, source)) = compile_function_project(resolved, json)? else {
        return Ok(1);
    };
    let planned = inspect_function_outputs(resolved, &files, &source)?;
    let previous = previous_split_outputs(resolved, &source)?;
    let current_paths: std::collections::BTreeSet<_> = files.iter().map(|file| file.path.as_str()).collect();
    let mut obsolete = Vec::new();
    if previous.conflict.is_none() {
        for path in &previous.paths {
            if current_paths.contains(path.as_str()) {
                continue;
            }
            let relative_path = resolved.config.output.join(path);
            let parent = relative_path.parent().ok_or("obsolete generated file must have a parent directory")?;
            let inspection = if inspect_directories(&resolved.root, parent)? {
                output::inspect_output(&resolved.root.join(&relative_path), resolved.config.target, &source)?
            } else {
                OutputInspection::MissingParent
            };
            let (status, conflict) = match inspection {
                OutputInspection::New | OutputInspection::MissingParent => ("missing", None),
                OutputInspection::Managed | OutputInspection::Stale => ("obsolete", None),
                OutputInspection::Conflict(message) => ("conflict", Some(message)),
            };
            obsolete.push((manifest_path_string(&relative_path), status, conflict));
        }
    }
    let has_conflict = planned.iter().any(|item| item.conflict.is_some())
        || previous.conflict.is_some()
        || obsolete.iter().any(|(_, _, conflict)| conflict.is_some());
    if json {
        let sources_json = resolved.source_files
            .iter()
            .map(|(relative, _)| format!("\"{}\"", super::json_escape(&manifest_path_string(relative))))
            .collect::<Vec<_>>()
            .join(",");
        let excluded_json = resolved.config.excluded_sources
            .iter()
            .map(|path| format!("\"{}\"", super::json_escape(&manifest_path_string(path))))
            .collect::<Vec<_>>()
            .join(",");
        let source_root_json = if resolved.config.source_root {
            format!("\"{}\"", super::json_escape(&manifest_path_string(&resolved.config.source)))
        } else {
            "null".to_owned()
        };
        let outputs = planned
            .iter()
            .map(|item| {
                let path = manifest_path_string(&item.relative_path);
                let sidecar = format!("{path}.ucmanifest");
                let conflict = item
                    .conflict
                    .as_deref()
                    .map(|message| format!("\"{}\"", super::json_escape(message)))
                    .unwrap_or_else(|| "null".to_owned());
                let contents = if include_generated {
                    format!(",\"contents\":\"{}\"", super::json_escape(&item.file.contents))
                } else {
                    String::new()
                };
                format!(
                    "{{\"path\":\"{}\",\"sidecar\":\"{}\",\"symbol\":\"{}\",\"source\":{},\"dependencies\":[{}],\"status\":\"{}\",\"conflict\":{}{}}}",
                    super::json_escape(&path),
                    super::json_escape(&sidecar),
                    super::json_escape(&item.file.symbol),
                    serde_json::json!(&item.file.source),
                    item.file.dependencies.iter()
                        .map(|dependency| format!("\"{}\"", super::json_escape(dependency)))
                        .collect::<Vec<_>>().join(","),
                    item.status,
                    conflict,
                    contents,
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        let obsolete_json = obsolete
            .iter()
            .map(|(path, status, conflict)| {
                let conflict = conflict
                    .as_deref()
                    .map(|message| format!("\"{}\"", super::json_escape(message)))
                    .unwrap_or_else(|| "null".to_owned());
                format!(
                    "{{\"path\":\"{}\",\"status\":\"{}\",\"conflict\":{}}}",
                    super::json_escape(path), status, conflict
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        println!(
            "{{\"target\":\"{}\",\"split\":\"function\",\"source\":\"{}\",\"sourceRoot\":{},\"sources\":[{}],\"excluded\":[{}],\"outputs\":[{}],\"obsolete\":[{}],\"writes\":false}}",
            resolved.config.target.name(),
            super::json_escape(&manifest_path_string(&resolved.config.source)),
            source_root_json,
            sources_json,
            excluded_json,
            outputs,
            obsolete_json,
        );
    } else {
        println!("Generation plan (no files written):");
        println!("  target:  {}", resolved.config.target.name());
        println!("  split:   function");
        println!("  source:  {}", manifest_path_string(&resolved.config.source));
        for (relative, _) in &resolved.source_files {
            println!("  input:   {}", manifest_path_string(relative));
        }
        for path in &resolved.config.excluded_sources {
            println!("  exclude: {}", manifest_path_string(path));
        }
        for item in &planned {
            let path = manifest_path_string(&item.relative_path);
            println!("  output:  {path} ({}) [{}]", item.status, item.file.symbol);
            if !item.file.dependencies.is_empty() {
                println!("    depends: {}", item.file.dependencies.join(", "));
            }
            if let Some(message) = &item.conflict {
                eprintln!("Conflict: {message}");
            }
        }
        for (path, status, conflict) in &obsolete {
            println!("  obsolete: {path} ({status})");
            if let Some(message) = conflict {
                eprintln!("Conflict: {message}");
            }
        }
    }
    Ok(if has_conflict { 1 } else { 0 })
}

fn build_function_split(resolved: &ResolvedProject, force: bool, format: BuildFormat) -> Result<i32, String> {
    let json = format == BuildFormat::Json;
    let mut changes = Vec::new();
    let Some((files, source)) = compile_function_project(resolved, json)? else {
        return Ok(1);
    };
    let planned = inspect_function_outputs(resolved, &files, &source)?;
    let previous = previous_split_outputs(resolved, &source)?;
    if let Some(message) = previous.conflict {
        return Err(format!("cannot safely update the function-split project because its generated-file manifest conflicts: {message}"));
    }
    let current_paths: std::collections::BTreeSet<_> = files.iter().map(|file| file.path.as_str()).collect();
    let mut obsolete = Vec::new();
    for path in previous.paths {
        if current_paths.contains(path.as_str()) {
            continue;
        }
        let relative_path = resolved.config.output.join(&path);
        let parent = relative_path.parent().ok_or("obsolete generated file must have a parent directory")?;
        let inspection = if inspect_directories(&resolved.root, parent)? {
            output::inspect_output(&resolved.root.join(&relative_path), resolved.config.target, &source)?
        } else {
            OutputInspection::MissingParent
        };
        match inspection {
            OutputInspection::Conflict(message) => {
                return Err(format!("obsolete generated file {path} has manual changes and was preserved: {message}"));
            }
            OutputInspection::Managed | OutputInspection::Stale => obsolete.push(relative_path),
            OutputInspection::New | OutputInspection::MissingParent => {}
        }
    }
    if let Some(conflict) = planned.iter().find_map(|item| item.conflict.as_deref()) {
        if !force {
            return Err(conflict.to_owned());
        }
    }
    for item in &planned {
        let parent = item.relative_path.parent().ok_or("generated project file must have a parent directory")?;
        ensure_directories(&resolved.root, parent)?;
    }
    let inventory_name = split_inventory_name(resolved.config.target);
    for item in planned.iter().filter(|item| item.file.path != inventory_name) {
        let result = output::write_generated(
            &resolved.source_anchor_path,
            &item.path,
            &source,
            item.file.contents.as_bytes(),
            force,
            resolved.config.target,
        )?;
        if format == BuildFormat::Report {
            changes.push(change_entry(&item.relative_path, result.change));
        } else if !json {
            println!("Generated {}", item.path.display());
        }
    }
    for relative_path in obsolete {
        if output::remove_managed_output(
            &resolved.root.join(&relative_path),
            resolved.config.target,
            &source,
        )? && format == BuildFormat::Report {
            changes.push(change_entry(&relative_path, "removed"));
        }
    }
    let inventory = planned
        .iter()
        .find(|item| item.file.path == inventory_name)
        .ok_or("generated-file manifest is missing from the output plan")?;
    let result = output::write_generated(
        &resolved.source_anchor_path,
        &inventory.path,
        &source,
        inventory.file.contents.as_bytes(),
        force,
        resolved.config.target,
    )?;
    if format == BuildFormat::Report {
        changes.push(change_entry(&inventory.relative_path, result.change));
    } else if !json {
        println!("Generated {}", inventory.path.display());
    }
    if format == BuildFormat::Report {
        println!("{}", serde_json::json!({ "changes": changes }));
    }
    Ok(0)
}

struct PreviousSplitOutputs {
    paths: Vec<String>,
    conflict: Option<String>,
}

fn previous_split_outputs(resolved: &ResolvedProject, source: &ProjectFingerprint) -> Result<PreviousSplitOutputs, String> {
    let relative_path = resolved.config.output.join(split_inventory_name(resolved.config.target));
    let parent = relative_path.parent().ok_or("generated-file manifest must have a parent directory")?;
    if !inspect_directories(&resolved.root, parent)? {
        return Ok(PreviousSplitOutputs { paths: Vec::new(), conflict: None });
    }
    let path = resolved.root.join(&relative_path);
    match output::inspect_output(&path, resolved.config.target, source)? {
        OutputInspection::Conflict(message) => Ok(PreviousSplitOutputs { paths: Vec::new(), conflict: Some(message) }),
        OutputInspection::New | OutputInspection::MissingParent => Ok(PreviousSplitOutputs { paths: Vec::new(), conflict: None }),
        OutputInspection::Managed | OutputInspection::Stale => {
            let contents = fs::read_to_string(&path)
                .map_err(|error| format!("cannot read generated-file manifest {}: {error}", path.display()))?;
            let source = manifest_path_string(&resolved.config.source);
            Ok(PreviousSplitOutputs { paths: parse_split_inventory(&contents, &source, resolved.config.target)?, conflict: None })
        }
    }
}

fn parse_split_inventory(contents: &str, expected_source: &str, target: Target) -> Result<Vec<String>, String> {
    let comment = match target {
        Target::Python => "# ",
        Target::Rust => "// ",
        Target::JavaScript => "// ",
    };
    let expected_header = format!("{comment}UC-GENERATED-PROJECT 1");
    let source_prefix = format!("{comment}source=");
    let file_prefix = format!("{comment}file=");
    if contents.lines().next() != Some(expected_header.as_str()) {
        return Err("generated-file manifest has an unsupported header".to_owned());
    }
    let mut paths = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    let mut source = None;
    for line in contents.lines().skip(1) {
        if let Some(value) = line.strip_prefix(source_prefix.as_str()) {
            if source.replace(value).is_some() {
                return Err("generated-file manifest has duplicate source fields".to_owned());
            }
            continue;
        }
        let Some(value) = line.strip_prefix(file_prefix.as_str()) else { continue };
        let relative = parse_relative_path(value, "generated-file inventory path")?;
        if relative == Path::new(&split_inventory_name(target))
            || !relative.extension().and_then(|extension| extension.to_str()).is_some_and(|extension| target.accepts_extension(extension))
        {
            return Err(format!("invalid generated-file inventory path '{value}'"));
        }
        let normalized = manifest_path_string(&relative);
        if !seen.insert(normalized.clone()) {
            return Err(format!("duplicate generated-file inventory path '{normalized}'"));
        }
        paths.push(normalized);
    }
    if source != Some(expected_source) {
        return Err("generated-file manifest belongs to a different source path".to_owned());
    }
    Ok(paths)
}

fn ensure_directories(root: &Path, relative: &Path) -> Result<PathBuf, String> {
    let mut current = root.to_path_buf();
    for component in relative.components() {
        let Component::Normal(name) = component else {
            return Err("project directory path contains an invalid component".to_owned());
        };
        current.push(name);
        match fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
                return Err(format!("project path is not a real directory: {}", current.display()));
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                fs::create_dir(&current).map_err(|error| {
                    format!("cannot create project directory {}: {error}", current.display())
                })?;
            }
            Err(error) => {
                return Err(format!("cannot inspect project directory {}: {error}", current.display()));
            }
        }
    }
    Ok(current)
}

fn inspect_directories(root: &Path, relative: &Path) -> Result<bool, String> {
    let mut current = root.to_path_buf();
    for component in relative.components() {
        let Component::Normal(name) = component else {
            return Err("project output directory contains an invalid component".to_owned());
        };
        current.push(name);
        match fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
                return Err(format!("project output path is not a real directory: {}", current.display()));
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(format!("cannot inspect project output directory {}: {error}", current.display())),
        }
    }
    Ok(true)
}

fn write_new_file(path: &Path, contents: &[u8]) -> Result<(), String> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| format!("cannot create {} without overwriting: {error}", path.display()))?;
    let result = file.write_all(contents).and_then(|()| file.sync_all());
    drop(file);
    if let Err(error) = result {
        let _ = fs::remove_file(path);
        return Err(format!("cannot write {}: {error}", path.display()));
    }
    Ok(())
}
