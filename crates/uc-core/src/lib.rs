pub mod ast;
pub(crate) mod codegen;
pub use codegen::format_float_literal;
pub use codegen::python::python_function_binding;
pub use codegen::javascript::{JS_ARRAY_EQUAL, JS_ARRAY_NOT_EQUAL};
pub use codegen::split_support::call_graph;
pub mod diagnostic;
pub mod format;
pub mod inlay;
mod interpret;
pub use interpret::{interpret, interpret_observed, DebugFrame, DebugHook, DebugScalar};
pub mod lexer;
pub mod parser;
mod parse_cache;
pub use parse_cache::ParseCache;
pub mod semantic;
pub mod semantic_tokens;
pub mod source_map;
pub mod workflow;
use source_map::Trace;

use diagnostic::{Diagnostic, Position, Severity, Span};
use std::collections::BTreeSet;

#[derive(Clone, Debug)]
pub struct SourceUnit {
    /// Project-relative source path used to identify diagnostics.
    pub path: String,
    pub source: String,
}

#[derive(Clone, Debug)]
pub struct SourceDiagnostic {
    pub path: String,
    pub diagnostic: Diagnostic,
}

#[derive(Clone, Debug)]
pub struct MultiSourceCompilation {
    pub generated_source: Option<String>,
    pub diagnostics: Vec<SourceDiagnostic>,
}

#[derive(Clone, Debug)]
pub struct MultiSourceSplitCompilation {
    pub generated_files: Option<Vec<SplitFile>>,
    pub diagnostics: Vec<SourceDiagnostic>,
}

#[derive(Clone, Debug)]
pub struct Compilation {
    pub generated_source: Option<String>,
    pub diagnostics: Vec<Diagnostic>,
}

#[derive(Clone, Debug)]
pub struct SplitFile {
    /// Path relative to the project output root, using `/` separators.
    pub path: String,
    /// UC symbol or generated role that owns this file.
    pub symbol: String,
    /// Project-relative UC source file that defines the owner, when known.
    pub source: Option<String>,
    /// Generated project-relative files this output imports.
    pub dependencies: Vec<String>,
    pub contents: String,
}

#[derive(Clone, Debug)]
pub struct SplitCompilation {
    pub generated_files: Option<Vec<SplitFile>>,
    pub diagnostics: Vec<Diagnostic>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target { Python, JavaScript, Rust }

impl Target {
    pub fn parse(name: &str) -> Option<Self> {
        match name { "python" => Some(Self::Python), "javascript" => Some(Self::JavaScript), "rust" => Some(Self::Rust), _ => None }
    }
    pub fn name(self) -> &'static str { match self { Self::Python => "python", Self::JavaScript => "javascript", Self::Rust => "rust" } }
    pub fn extension(self) -> &'static str { match self { Self::Python => "py", Self::JavaScript => "js", Self::Rust => "rs" } }
    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::Python => &["py"],
            Self::JavaScript => &["js", "cjs", "mjs"],
            Self::Rust => &["rs"],
        }
    }
    pub fn accepts_extension(self, extension: &str) -> bool {
        self.extensions().iter().any(|candidate| extension.eq_ignore_ascii_case(candidate))
    }
}

pub fn compile(source: &str) -> Compilation { compile_for(source, Target::Python) }

pub fn compile_for(source: &str, target: Target) -> Compilation {
    let (typed, diagnostics) = match typecheck(source, target) {
        Ok(checked) => checked,
        Err(diagnostics) => return Compilation { generated_source: None, diagnostics },
    };
    let generated_source = Some(generate_single(&typed, target, &mut Trace::default()));
    Compilation { generated_source, diagnostics }
}

fn generate_single(typed: &semantic::TypedProgram, target: Target, trace: &mut Trace) -> String {
    generate_entry(typed, target, trace, "main")
}

fn generate_entry(typed: &semantic::TypedProgram, target: Target, trace: &mut Trace, entry: &str) -> String {
    match target {
        Target::Python => codegen::python::generate(typed, trace, entry),
        Target::JavaScript => codegen::javascript::generate(typed, trace, entry),
        Target::Rust => codegen::rust::generate(typed, trace, entry),
    }
}

/// A checked target with source-local test locations. Only marked functions
/// may be selected as the launcher of a standalone test program.
pub struct TestSuite {
    segments: Vec<SourceSegment>,
    program: semantic::TypedProgram,
    target: Target,
    cases: Vec<TestCase>,
}

pub struct TestCase {
    pub name: String,
    pub path: String,
    pub span: Span,
}

impl TestSuite {
    pub fn discover(sources: &[SourceUnit], split: bool, target: Target) -> (Option<Self>, Vec<SourceDiagnostic>) {
        let (program, diagnostics, segments, _) = typecheck_sources(&mut ParseCache::disabled(), sources, split, target);
        let suite = program.map(|program| {
            let cases = program.functions.iter().filter(|f| f.is_test).map(|f| {
                let mut span = f.name_span;
                let segment = segment_at(&segments, span.start.offset).expect("checked function has a source");
                localize_span(&mut span, segment);
                TestCase { name:f.name.clone(), path:segment.path.clone(), span }
            }).collect();
            Self { program, target, cases, segments }
        });
        (suite, diagnostics)
    }

    pub fn program(&self) -> &semantic::TypedProgram { &self.program }

    pub fn location(&self, mut span: Span) -> (&str, Span) {
        let segment = segment_at(&self.segments, span.start.offset).expect("checked node belongs to a source");
        localize_span(&mut span, segment);
        (&segment.path, span)
    }

    pub fn cases(&self) -> &[TestCase] { &self.cases }

    pub fn emit(&self, name: &str) -> Option<String> {
        self.cases.iter().any(|case| case.name == name)
            .then(|| generate_entry(&self.program, self.target, &mut Trace::default(), name))
    }
}

/// Compile several project sources as one UC program while retaining each diagnostic's file.
pub fn compile_sources(sources: &[SourceUnit], target: Target) -> MultiSourceCompilation {
    compile_sources_inspecting(sources, target, |_| {})
}

/// Inspect the checked program before code generation without a second analysis pass.
pub fn compile_sources_inspecting(
    sources: &[SourceUnit], target: Target, inspect: impl FnOnce(&semantic::TypedProgram),
) -> MultiSourceCompilation {
    compile_sources_inspecting_traced(&mut Trace::default(), sources, target, inspect)
}

pub fn compile_sources_inspecting_traced(
    trace: &mut Trace,
    sources: &[SourceUnit], target: Target, inspect: impl FnOnce(&semantic::TypedProgram),
) -> MultiSourceCompilation {
    ParseCache::disabled().compile(trace, sources, target, inspect)
}

impl ParseCache {
    pub fn compile(
        &mut self, trace: &mut Trace, sources: &[SourceUnit], target: Target,
        inspect: impl FnOnce(&semantic::TypedProgram),
    ) -> MultiSourceCompilation {
        self.compile_validated(trace, sources, target, inspect, |_| None)
    }

    /// Validate external entry points on the same typed snapshot used for generation.
    /// The callback returns a diagnostic in program coordinates.
    pub fn compile_validated(
        &mut self, trace: &mut Trace, sources: &[SourceUnit], target: Target,
        inspect: impl FnOnce(&semantic::TypedProgram),
        validate: impl FnOnce(&semantic::TypedProgram) -> Option<Diagnostic>,
    ) -> MultiSourceCompilation {
        let (typed, mut diagnostics, segments, _) = typecheck_sources(self, sources, false, target);
        let Some(typed) = typed else {
            return MultiSourceCompilation { generated_source: None, diagnostics };
        };
        inspect(&typed);
        if let Some(mut diagnostic) = validate(&typed) {
            let path = segment_at(&segments, diagnostic.span.start.offset).map(|segment| {
                localize_span(&mut diagnostic.span, segment);
                segment.path.clone()
            }).unwrap_or_default();
            let failed = diagnostic.severity == Severity::Error;
            diagnostics.push(SourceDiagnostic { path, diagnostic });
            if failed {
                return MultiSourceCompilation { generated_source: None, diagnostics };
            }
        }
        let generated_source = Some(generate_single(&typed, target, trace));
        MultiSourceCompilation { generated_source, diagnostics }
    }
}

/// Analyze a project source collection and return its typed representation and source-local diagnostics.
/// Split directives are accepted only when `allow_split_directives` is true.
pub fn analyze_sources(
    sources: &[SourceUnit],
    allow_split_directives: bool,
    target: Target,
) -> (Option<semantic::TypedProgram>, Vec<SourceDiagnostic>) {
    let (typed, diagnostics, _, _) = typecheck_sources(&mut ParseCache::disabled(), sources, allow_split_directives, target);
    (typed, diagnostics)
}

/// Compile the initial one-function-per-file project mode for supported targets.
pub fn compile_function_split(source: &str, target: Target) -> SplitCompilation {
    let (typed, diagnostics) = match typecheck_with_split_directives(source, true, target) {
        Ok(checked) => checked,
        Err(diagnostics) => return SplitCompilation { generated_files: None, diagnostics },
    };
    split_typed_program(&typed, diagnostics, target)
}

/// Compile several project sources into a shared function-split program.
pub fn compile_function_split_sources(
    sources: &[SourceUnit],
    target: Target,
) -> MultiSourceSplitCompilation {
    compile_split_sources_inspecting(sources, target, |_| {})
}

/// Function-split counterpart to compile_sources_inspecting.
pub fn compile_split_sources_inspecting(
    sources: &[SourceUnit], target: Target, inspect: impl FnOnce(&semantic::TypedProgram),
) -> MultiSourceSplitCompilation {
    compile_split_sources_inspecting_traced(&mut Trace::default(), sources, target, inspect)
}

pub fn compile_split_sources_inspecting_traced(
    trace: &mut Trace,
    sources: &[SourceUnit], target: Target, inspect: impl FnOnce(&semantic::TypedProgram),
) -> MultiSourceSplitCompilation {
    ParseCache::disabled().compile_split(trace, sources, target, inspect)
}

impl ParseCache {
    pub fn compile_split(
        &mut self, trace: &mut Trace, sources: &[SourceUnit], target: Target,
        inspect: impl FnOnce(&semantic::TypedProgram),
    ) -> MultiSourceSplitCompilation {
        let (typed, mut diagnostics, segments, _) = typecheck_sources(self, sources, true, target);
        let Some(typed) = typed else {
            return MultiSourceSplitCompilation { generated_files: None, diagnostics };
        };
        inspect(&typed);
        let generated = generate_split(&typed, target, trace);
        match generated {
            Ok(mut generated_files) => {
                let owners: std::collections::HashMap<_, _> = typed.functions.iter()
                    .map(|function| (function.name.as_str(), function.span.start.offset))
                    .collect();
                for file in &mut generated_files {
                    let owner_name = if file.symbol == "entry-point" {
                        Some("main")
                    } else {
                        file.symbol.strip_prefix("fn:").and_then(|symbol| symbol.split(':').next())
                    };
                    if let Some(&offset) = owner_name.and_then(|name| owners.get(name)) {
                        file.source = source_path_for_offset(&segments, offset);
                    }
                }
                MultiSourceSplitCompilation { generated_files: Some(generated_files), diagnostics }
            }
            Err((message, span)) => {
                let path = source_path_for_offset(&segments, span.start.offset)
                    .unwrap_or_else(|| sources.first().map_or_else(String::new, |source| source.path.clone()));
                let mut diagnostic = Diagnostic::error("UC3001", message, span);
                if let Some(segment) = segment_at(&segments, span.start.offset).filter(|s| s.path == path) {
                    localize_span(&mut diagnostic.span, segment);
                }
                diagnostics.push(SourceDiagnostic {
                    path,
                    diagnostic,
                });
                diagnostics.sort_by(|left, right| {
                    left.path.cmp(&right.path)
                        .then_with(|| left.diagnostic.span.start.offset.cmp(&right.diagnostic.span.start.offset))
                        .then_with(|| left.diagnostic.code.cmp(right.diagnostic.code))
                });
                MultiSourceSplitCompilation { generated_files: None, diagnostics }
            }
        }
    }
}

fn split_typed_program(
    typed: &semantic::TypedProgram,
    mut diagnostics: Vec<Diagnostic>,
    target: Target,
) -> SplitCompilation {
    match generate_split(typed, target, &mut Trace::default()) {
        Ok(generated_files) => SplitCompilation { generated_files: Some(generated_files), diagnostics },
        Err((message, span)) => {
            diagnostics.push(Diagnostic::error("UC3001", message, span));
            diagnostics.sort_by_key(|diagnostic| (diagnostic.span.start.offset, diagnostic.code));
            SplitCompilation { generated_files: None, diagnostics }
        }
    }
}

fn generate_split(
    typed: &semantic::TypedProgram,
    target: Target,
    trace: &mut Trace,
) -> Result<Vec<SplitFile>, (String, Span)> {
    let files = match target {
        Target::Python => codegen::python::generate_function_split(trace, typed),
        Target::JavaScript => codegen::javascript::generate_function_split(trace, typed),
        Target::Rust => codegen::rust::generate_function_split(trace, typed),
    }?;
    validate_split_outputs(typed, target, &files)?;
    Ok(files)
}

fn validate_split_outputs(
    typed: &semantic::TypedProgram,
    target: Target,
    files: &[SplitFile],
) -> Result<(), (String, Span)> {
    let default_span = typed.functions.iter().find(|function| function.name == "main")
        .map_or_else(|| typed.functions.first().map_or_else(|| Span {
            start: Position { offset: 0, line: 1, column: 1 },
            end: Position { offset: 0, line: 1, column: 1 },
        }, |function| function.span), |function| function.span);
    let reserved: &[&str] = match target {
        Target::Python => &["main.py", "uc_manifest.py"],
        Target::JavaScript => &["main.cjs", "uc_manifest.cjs"],
        Target::Rust => &["main.rs", "uc_manifest.rs", "_uc_generated/mod.rs"],
    };
    let expected_extension = match target {
        Target::Python => "py",
        Target::JavaScript => "cjs",
        Target::Rust => "rs",
    };
    let mut seen = std::collections::BTreeSet::new();
    for function in &typed.functions {
        if let Some(folder) = &function.folder_path {
            let span = function.folder_path_span.unwrap_or(function.span);
            if !is_normalized_output_path(folder) {
                return Err((format!("@folder path '{}' is not a normalized project-relative directory", folder), span));
            }
            if target == Target::Python && !folder.split('/').all(is_python_identifier) {
                return Err((format!("Python @folder path '{}' must use identifier-only directory names", folder), span));
            }
        }
    }
    for file in files {
        let span = || split_file_span(typed, file).unwrap_or(default_span);
        if !is_normalized_output_path(&file.path) {
            return Err((format!("generated output path '{}' is not a normalized project-relative path", file.path), span()));
        }
        if file.symbol.starts_with("fn:") && reserved.contains(&file.path.as_str()) {
            return Err((format!("function output path '{}' is reserved by the project layout", file.path), span()));
        }
        if file.path.rsplit_once('.').map(|(_, extension)| extension) != Some(expected_extension)
            && file.symbol.starts_with("fn:")
        {
            return Err((format!("@file path '{}' must use the .{expected_extension} extension for {}", file.path, target.name()), span()));
        }
        if target == Target::Python && file.symbol.starts_with("fn:") && !is_python_importable_path(&file.path) {
            return Err((format!("Python function output path '{}' must use identifier-only directory and module names", file.path), span()));
        }
        if !seen.insert(file.path.to_ascii_lowercase()) {
            return Err((format!("multiple generated outputs use the path '{}'", file.path), span()));
        }
    }
    for file in files {
        let span = || split_file_span(typed, file).unwrap_or(default_span);
        let mut ancestor = std::path::Path::new(&file.path).parent();
        while let Some(path) = ancestor {
            let parent = path.to_string_lossy().replace('\\', "/");
            if parent.is_empty() {
                break;
            }
            if seen.contains(&parent.to_ascii_lowercase()) {
                return Err((format!("generated output '{}' conflicts with file '{}' used as a directory", file.path, parent), span()));
            }
            ancestor = path.parent();
        }
    }
    if target == Target::Python {
        let package_directories: std::collections::BTreeSet<_> = files
            .iter()
            .filter(|file| file.symbol == "package")
            .filter_map(|file| file.path.strip_suffix("/__init__.py"))
            .collect();
        for file in files.iter().filter(|file| file.symbol.starts_with("fn:")) {
            let module = file.path.strip_suffix(".py").unwrap_or(&file.path);
            if package_directories.contains(module) {
                return Err((format!("Python module '{}' conflicts with a package directory of the same name", file.path), split_file_span(typed, file).unwrap_or(default_span)));
            }
        }
        for directory in package_directories {
            if matches!(directory, "main" | "uc_manifest") {
                let file = files.iter().find(|file| file.path.starts_with(&format!("{directory}/")));
                return Err((format!("Python package directory '{directory}' conflicts with a reserved project module"), file.and_then(|file| split_file_span(typed, file)).unwrap_or(default_span)));
            }
        }
    }
    Ok(())
}

fn split_file_span(typed: &semantic::TypedProgram, file: &SplitFile) -> Option<Span> {
    let name = file.symbol.strip_prefix("fn:")?.split(':').next()?;
    let function = typed.functions.iter().find(|function| function.name == name)?;
    Some(function.file_path_span.or(function.folder_path_span).unwrap_or(function.span))
}

fn is_normalized_output_path(path: &str) -> bool {
    if path.is_empty() || path.starts_with('/') || path.contains(['\\', ':']) {
        return false;
    }
    path.split('/').all(|component| {
        !component.is_empty()
            && component != "."
            && component != ".."
            && component.is_ascii()
            && component.chars().all(|character| character.is_ascii_alphanumeric() || matches!(character, '_' | '-' | '.'))
            && !component.ends_with('.')
            && !is_windows_reserved_component(component)
    })
}

fn is_windows_reserved_component(component: &str) -> bool {
    let base = component.split('.').next().unwrap_or(component).to_ascii_uppercase();
    matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ["COM", "LPT"].iter().any(|prefix| {
            base.strip_prefix(prefix).is_some_and(|suffix| matches!(suffix, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9"))
        })
}

fn is_python_importable_path(path: &str) -> bool {
    let Some((directories, filename)) = path.rsplit_once('/') else {
        return is_python_identifier(filename_without_extension(path, "py"));
    };
    let module = filename_without_extension(filename, "py");
    directories.split('/').all(is_python_identifier) && is_python_identifier(module)
}

fn filename_without_extension<'a>(filename: &'a str, extension: &str) -> &'a str {
    filename.strip_suffix(&format!(".{extension}")).unwrap_or(filename)
}

fn is_python_identifier(value: &str) -> bool {
    let mut characters = value.chars();
    let identifier = characters.next().is_some_and(|first| first == '_' || first.is_ascii_alphabetic())
        && characters.all(|character| character == '_' || character.is_ascii_alphanumeric());
    identifier && !matches!(value,
        "False" | "None" | "True" | "and" | "as" | "assert" | "async" | "await" | "break"
        | "class" | "continue" | "def" | "del" | "elif" | "else" | "except" | "finally"
        | "for" | "from" | "global" | "if" | "import" | "in" | "is" | "lambda"
        | "nonlocal" | "not" | "or" | "pass" | "raise" | "return" | "try" | "while"
        | "with" | "yield"
    )
}

/// An explicit HTTP binding. The handler index addresses ProjectGraph.functions.
pub struct GraphRoute {
    pub handler: usize,
    pub method: &'static str,
    pub path: String,
    pub parameters: Vec<(String, ast::Type)>,
    pub result: ast::Type,
    pub uses_database: bool,
    pub writes_database: bool,
}

pub struct GraphModel {
    pub path: String,
    pub name: String,
    pub line: usize,
    pub column: usize,
    pub close_line: usize,
    pub close_column: usize,
    pub fields: Vec<GraphField>,
}

pub struct GraphField {
    pub name: String,
    pub ty: ast::Type,
    pub line: usize,
    pub column: usize,
}

/// Read-only target-specific structure. Locations are one-based UC positions.
pub struct ProjectGraph {
    pub routes: Vec<GraphRoute>,
    pub models: Vec<GraphModel>,
    pub imports: Vec<(String, String)>,
    pub functions: Vec<(String, String, usize, usize)>,
    pub calls: Vec<Vec<usize>>,
    pub workflow: Option<(usize, Vec<workflow::Step>)>,
}

/// Model, source path and one-based scalar coordinates of the closing parenthesis.
/// Shared call sites appear once even if they are compiled for multiple targets.
pub fn model_constructor_sites(sources: &[SourceUnit], split: bool, targets: &[Target])
    -> Result<BTreeSet<(String, String, usize, usize)>, Vec<SourceDiagnostic>>
{
    let mut sites = BTreeSet::new();
    let mut cache = ParseCache::default();
    for &target in targets {
        let (typed, diagnostics, segments, _) = typecheck_sources(&mut cache, sources, split, target);
        let Some(program) = typed else { return Err(diagnostics) };
        for function in program.functions {
            for (model, span) in function.constructors {
                let unit = segment_at(&segments, span.start.offset).expect("constructor belongs to a source");
                sites.insert((model, unit.path.clone(), span.end.line - unit.line_base, span.end.column - 1));
            }
        }
    }
    Ok(sites)
}

pub fn project_graph(sources: &[SourceUnit], split: bool, target: Target) -> Result<ProjectGraph, Vec<SourceDiagnostic>> {
    project_graph_with_flow(sources, split, target, None)
}

pub fn project_graph_with_flow(sources: &[SourceUnit], split: bool, target: Target, selected: Option<&str>) -> Result<ProjectGraph, Vec<SourceDiagnostic>> {
    let (typed, diagnostics, segments, imports) =
        typecheck_sources(&mut ParseCache::disabled(), sources, split, target);
    let Some(typed) = typed else { return Err(diagnostics) };
    let calls = call_graph(&typed);
    let mut uses_database = vec![false; typed.functions.len()];
    let direct = typed.functions.iter().enumerate()
        .filter_map(|(i, f)| (!f.database_calls.is_empty()).then_some(i)).collect();
    semantic::visit_callers(&calls, direct, |i| uses_database[i] = true);
    let routes = typed.functions.iter().enumerate().filter_map(|(handler, f)| {
        Some(GraphRoute {
            handler, path: f.api_path.clone()?, method: if f.api_post { "POST" } else { "GET" },
            parameters: f.parameters.iter().map(|p| (p.name.clone(), p.ty.clone())).collect(),
            result: f.return_type.clone(), uses_database: uses_database[handler],
            writes_database: f.writes_database,
        })
    }).collect();
    let workflow = selected.and_then(|name| {
        let index = typed.functions.iter().position(|f| f.name == name)
            .or_else(|| typed.functions.iter().position(|f| f.name == "main"))?;
        let function = &typed.functions[index];
        let base = segment_at(&segments, function.name_span.start.offset)?.line_base;
        Some((index, workflow::build(function, base)))
    });
    let functions = typed.functions.into_iter().map(|f| {
        let start = f.name_span.start;
        let segment = segment_at(&segments, start.offset).expect("function belongs to a source");
        (segment.path.clone(), f.name, start.line - segment.line_base, start.column)
    }).collect();
    let imports = imports.into_iter().filter_map(|i| Some((i.source_path?, i.path))).collect();
    let models = typed.models.into_iter().map(|model| {
        let start = model.span.start;
        let segment = segment_at(&segments, start.offset).expect("model belongs to a source");
        let fields = model.fields.into_iter().map(|field| GraphField {
            name: field.name,
            ty: field.ty,
            line: field.span.start.line - segment.line_base,
            column: field.span.start.column,
        }).collect();
        GraphModel {
            path: segment.path.clone(), name: model.name, fields,
            close_line: model.span.end.line - segment.line_base, close_column: model.span.end.column - 1,
            line: start.line - segment.line_base, column: start.column,
        }
    }).collect();
    Ok(ProjectGraph { routes, models, imports, functions, calls, workflow })
}

fn typecheck_sources(
    cache: &mut ParseCache,
    sources: &[SourceUnit],
    allow_split_directives: bool,
    target: Target,
) -> (Option<semantic::TypedProgram>, Vec<SourceDiagnostic>, Vec<SourceSegment>, Vec<ast::Import>) {
    let mut program = ast::Program { functions: Vec::new(), imports: Vec::new(), models: Vec::new() };
    let mut diagnostics = Vec::new();
    let mut segments = Vec::new();
    let mut source_paths = BTreeSet::new();
    let mut offset_base = 0;
    let mut line_base = 0;

    let mut previous = cache.start_revision();
    for source in sources {
        let start = offset_base;
        let end = start + source.source.len();
        let (mut parsed, mut local_diagnostics, lines) = cache.parse(&mut previous, source);
        for diagnostic in &mut local_diagnostics {
            shift_span(&mut diagnostic.span, offset_base, line_base);
        }
        diagnostics.extend(local_diagnostics.into_iter().map(|diagnostic| {
            SourceDiagnostic { path: source.path.clone(), diagnostic }
        }));
        shift_program(&mut parsed, offset_base, line_base);
        for function in &mut parsed.functions {
            function.source_path = Some(source.path.clone());
        }
        for import in &mut parsed.imports {
            import.source_path = Some(source.path.clone());
        }
        program.functions.extend(parsed.functions);
        program.models.extend(parsed.models);
        program.imports.extend(parsed.imports);
        segments.push(SourceSegment { path: source.path.clone(), start, end, line_base });
        let path_position = Position { offset: start, line: line_base + 1, column: 1 };
        if !is_normalized_uc_source_path(&source.path) {
            diagnostics.push(SourceDiagnostic {
                path: source.path.clone(),
                diagnostic: Diagnostic::error(
                    "UC2065",
                    "source collection paths must be normalized project-relative .uc paths",
                    Span { start: path_position, end: path_position },
                ),
            });
        } else if !source_paths.insert(source.path.clone()) {
            diagnostics.push(SourceDiagnostic {
                path: source.path.clone(),
                diagnostic: Diagnostic::error(
                    "UC2066",
                    format!("source collection contains '{}' more than once", source.path),
                    Span { start: path_position, end: path_position },
                ),
            });
        }
        offset_base = end + 1;
        line_base += lines;
    }

    if sources.is_empty() {
        let position = Position { offset: 0, line: 1, column: 1 };
        diagnostics.push(SourceDiagnostic {
            path: String::new(),
            diagnostic: Diagnostic::error("UC2003", "a project must contain at least one UC source", Span { start: position, end: position }),
        });
    }

    if diagnostics.iter().any(|item| item.diagnostic.severity == Severity::Error) {
        diagnostics.sort_by_key(|item| (item.diagnostic.span.start.offset, item.diagnostic.code));
        localize_diagnostics(&mut diagnostics, &segments);
        return (None, diagnostics, segments, Vec::new());
    }

    diagnostics.extend(validate_project_imports(&program, sources));
    if diagnostics.iter().any(|item| item.diagnostic.severity == Severity::Error) {
        diagnostics.sort_by_key(|item| (item.diagnostic.span.start.offset, item.diagnostic.code));
        localize_diagnostics(&mut diagnostics, &segments);
        return (None, diagnostics, segments, Vec::new());
    }

    program.functions.retain(|function| function.target.as_deref().is_none_or(|selected| selected == target.name()));
    let (typed, mut semantic_diagnostics) = semantic::check(&program);
    check_runtime_target(&typed, target, allow_split_directives, &mut semantic_diagnostics);
    for diagnostic in semantic_diagnostics {
        let path = source_path_for_offset(&segments, diagnostic.span.start.offset)
            .unwrap_or_else(|| sources.last().map_or_else(String::new, |source| source.path.clone()));
        diagnostics.push(SourceDiagnostic { path, diagnostic });
    }
    if !allow_split_directives {
        let mut reported_directives = BTreeSet::new();
        for function in &typed.functions {
            for (directive, span) in [("@file", function.file_path_span), ("@folder", function.folder_path_span)] {
                if let Some(span) = span.filter(|span| reported_directives.insert(span.start.offset)) {
                    let path = source_path_for_offset(&segments, span.start.offset)
                        .unwrap_or_else(|| sources.first().map_or_else(String::new, |source| source.path.clone()));
                    diagnostics.push(SourceDiagnostic {
                        path,
                        diagnostic: Diagnostic::error(
                            "UC3002",
                            format!("{directive} is only valid when compiling a function-split project"),
                            span,
                        ),
                    });
                }
            }
        }
    }
    diagnostics.sort_by_key(|item| (item.diagnostic.span.start.offset, item.diagnostic.code));
    localize_diagnostics(&mut diagnostics, &segments);
    if diagnostics.iter().any(|item| item.diagnostic.severity == Severity::Error) {
        (None, diagnostics, segments, Vec::new())
    } else {
        (Some(typed), diagnostics, segments, program.imports)
    }
}

#[derive(Clone)]
struct SourceSegment {
    path: String,
    start: usize,
    end: usize,
    line_base: usize,
}

fn localize_diagnostics(diagnostics: &mut [SourceDiagnostic], segments: &[SourceSegment]) {
    for item in diagnostics {
        if let Some(segment) = segment_at(segments, item.diagnostic.span.start.offset)
            .filter(|s| s.path == item.path)
        {
            localize_span(&mut item.diagnostic.span, segment);
        }
    }
}

fn localize_span(span: &mut Span, segment: &SourceSegment) {
    span.start.offset -= segment.start;
    span.end.offset = span.end.offset.saturating_sub(segment.start);
    span.start.line -= segment.line_base;
    span.end.line -= segment.line_base;
}

// Source units occupy consecutive byte ranges, including one EOF position each.
fn segment_at(segments: &[SourceSegment], offset: usize) -> Option<&SourceSegment> {
    let index = segments.partition_point(|segment| segment.end < offset);
    segments.get(index).filter(|segment| segment.start <= offset)
}

fn source_path_for_offset(segments: &[SourceSegment], offset: usize) -> Option<String> {
    segment_at(segments, offset)
        .or_else(|| segments.last())
        .map(|segment| segment.path.clone())
}

fn validate_project_imports(program: &ast::Program, sources: &[SourceUnit]) -> Vec<SourceDiagnostic> {
    let available: BTreeSet<_> = sources.iter().map(|source| source.path.as_str()).collect();
    let mut seen = BTreeSet::new();
    let mut diagnostics = Vec::new();
    for import in &program.imports {
        let source_path = import.source_path.clone().unwrap_or_default();
        let diagnostic = if !is_normalized_uc_source_path(&import.path) {
            Some(Diagnostic::error(
                "UC2060",
                "import path must be a normalized project-relative .uc path",
                import.span,
            ))
        } else if import.path == source_path {
            Some(Diagnostic::error("UC2061", "a source file cannot import itself", import.span))
        } else if !available.contains(import.path.as_str()) {
            Some(Diagnostic::error(
                "UC2062",
                format!("imported UC source '{}' is not present in the project source set", import.path),
                import.span,
            ))
        } else if !seen.insert((source_path.clone(), import.path.clone())) {
            Some(Diagnostic::error("UC2063", format!("source '{}' imports '{}' more than once", source_path, import.path), import.span))
        } else {
            None
        };
        if let Some(diagnostic) = diagnostic {
            diagnostics.push(SourceDiagnostic { path: source_path, diagnostic });
        }
    }
    diagnostics
}

fn is_normalized_uc_source_path(path: &str) -> bool {
    !path.is_empty()
        && !path.starts_with('/')
        && !path.contains(['\\', ':'])
        && path.split('/').all(|component| {
            !component.is_empty()
                && component != "."
                && component != ".."
                && !component.chars().any(char::is_control)
        })
        && path.rsplit_once('.').is_some_and(|(_, extension)| extension.eq_ignore_ascii_case("uc"))
}

fn shift_position(position: &mut Position, offset_base: usize, line_base: usize) {
    position.offset += offset_base;
    position.line += line_base;
}

fn shift_span(span: &mut Span, offset_base: usize, line_base: usize) {
    shift_position(&mut span.start, offset_base, line_base);
    shift_position(&mut span.end, offset_base, line_base);
}

fn shift_program(program: &mut ast::Program, offset_base: usize, line_base: usize) {
    for model in &mut program.models {
        shift_span(&mut model.span, offset_base, line_base);
        for field in &mut model.fields { shift_span(&mut field.span, offset_base, line_base); }
    }
    for import in &mut program.imports {
        shift_span(&mut import.span, offset_base, line_base);
    }
    for function in &mut program.functions {
        shift_span(&mut function.span, offset_base, line_base);
        shift_span(&mut function.name_span, offset_base, line_base);
        if let Some(span) = &mut function.file_path_span {
            shift_span(span, offset_base, line_base);
        }
        if let Some(span) = &mut function.folder_path_span {
            shift_span(span, offset_base, line_base);
        }
        if let Some(span) = &mut function.target_span {
            shift_span(span, offset_base, line_base);
        }
        for parameter in &mut function.parameters {
            shift_span(&mut parameter.span, offset_base, line_base);
        }
        shift_statements(&mut function.body, offset_base, line_base);
    }
}

fn shift_statements(statements: &mut [ast::Statement], offset_base: usize, line_base: usize) {
    for statement in statements {
        shift_span(&mut statement.span, offset_base, line_base);
        match &mut statement.kind {
            ast::StatementKind::Let { name_span, initializer, .. } => {
                shift_span(name_span, offset_base, line_base);
                shift_expression(initializer, offset_base, line_base);
            }
            ast::StatementKind::Assignment { value, .. } => shift_expression(value, offset_base, line_base),
            ast::StatementKind::Return(value) => {
                if let Some(value) = value {
                    shift_expression(value, offset_base, line_base);
                }
            }
            ast::StatementKind::Break | ast::StatementKind::Continue => {}
            ast::StatementKind::If { condition, then_branch, else_branch } => {
                shift_expression(condition, offset_base, line_base);
                shift_statements(then_branch, offset_base, line_base);
                if let Some(else_branch) = else_branch {
                    shift_statements(else_branch, offset_base, line_base);
                }
            }
            ast::StatementKind::While { condition, body } => {
                shift_expression(condition, offset_base, line_base);
                shift_statements(body, offset_base, line_base);
            }
            ast::StatementKind::For { name_span, iterable, body, .. } => {
                shift_span(name_span, offset_base, line_base);
                shift_expression(iterable, offset_base, line_base);
                shift_statements(body, offset_base, line_base);
            }
            ast::StatementKind::Call(expression) => shift_expression(expression, offset_base, line_base),
        }
    }
}

fn shift_expression(expression: &mut ast::Expression, offset_base: usize, line_base: usize) {
    shift_span(&mut expression.span, offset_base, line_base);
    match &mut expression.kind {
        ast::ExpressionKind::Field { object, name_span, .. } => {
            shift_expression(object, offset_base, line_base);
            shift_span(name_span, offset_base, line_base);
        }
        ast::ExpressionKind::Call { arguments, .. } => {
            for argument in arguments {
                shift_expression(argument, offset_base, line_base);
            }
        }
        ast::ExpressionKind::Array(elements) => {
            for element in elements {
                shift_expression(element, offset_base, line_base);
            }
        }
        ast::ExpressionKind::Index { array, index } => {
            shift_expression(array, offset_base, line_base);
            shift_expression(index, offset_base, line_base);
        }
        ast::ExpressionKind::Group(inner) | ast::ExpressionKind::Unary { operand: inner, .. } => {
            shift_expression(inner, offset_base, line_base);
        }
        ast::ExpressionKind::Binary { left, right, .. } => {
            shift_expression(left, offset_base, line_base);
            shift_expression(right, offset_base, line_base);
        }
        ast::ExpressionKind::Integer(_)
        | ast::ExpressionKind::Float(_)
        | ast::ExpressionKind::String(_)
        | ast::ExpressionKind::Bool(_)
        | ast::ExpressionKind::Name(_) => {}
    }
}

fn typecheck(source: &str, target: Target) -> Result<(semantic::TypedProgram, Vec<Diagnostic>), Vec<Diagnostic>> {
    typecheck_with_split_directives(source, false, target)
}

fn check_runtime_target(program: &semantic::TypedProgram, target: Target, split: bool, diagnostics: &mut Vec<Diagnostic>) {
    if target == Target::Python && !split { return; }
    for span in program.functions.iter().flat_map(|f| &f.database_calls) {
        diagnostics.push(Diagnostic::error("UC3004", "database calls require single-module Python output", *span));
    }
    for function in program.functions.iter().filter(|f| f.api_path.is_some()) {
        diagnostics.push(Diagnostic::error("UC3003", "HTTP routes require single-module Python output", function.name_span));
    }
}

fn typecheck_with_split_directives(
    source: &str,
    allow_split_directives: bool,
    target: Target,
) -> Result<(semantic::TypedProgram, Vec<Diagnostic>), Vec<Diagnostic>> {
    let (tokens, mut diagnostics) = lexer::lex(source);
    let (program, mut parse_diagnostics) = parser::parse(&tokens);
    diagnostics.append(&mut parse_diagnostics);
    for import in &program.imports {
        diagnostics.push(Diagnostic::error(
            "UC2064",
            "imports require compilation with a project source collection",
            import.span,
        ));
    }
    if diagnostics.iter().any(|d| d.severity == Severity::Error) {
        diagnostics.sort_by_key(|d| (d.span.start.offset, d.code));
        return Err(diagnostics);
    }
    let mut program = program;
    program.functions.retain(|function| function.target.as_deref().is_none_or(|selected| selected == target.name()));
    let (typed, mut semantic_diagnostics) = semantic::check(&program);
    check_runtime_target(&typed, target, allow_split_directives, &mut semantic_diagnostics);
    diagnostics.append(&mut semantic_diagnostics);
    if !allow_split_directives {
        let mut reported_directives = BTreeSet::new();
        for function in &typed.functions {
            for (directive, span) in [("@file", function.file_path_span), ("@folder", function.folder_path_span)] {
                if let Some(span) = span.filter(|span| reported_directives.insert(span.start.offset)) {
                    diagnostics.push(Diagnostic::error(
                        "UC3002",
                        format!("{directive} is only valid when compiling a function-split project"),
                        span,
                    ));
                }
            }
        }
    }
    if diagnostics.iter().any(|d| d.severity == Severity::Error) {
        diagnostics.sort_by_key(|d| (d.span.start.offset, d.code));
        return Err(diagnostics);
    }
    diagnostics.sort_by_key(|d| (d.span.start.offset, d.code));
    Ok((typed, diagnostics))
}

#[cfg(test)]
#[path = "../../test_python.rs"]
mod test_python;

#[cfg(test)]
mod tests {
    use std::{fs, process::{Command, Output}};

    use super::*;

    fn compile_ok(source: &str) -> String {
        let result = compile(source);
        assert!(result.diagnostics.is_empty(), "unexpected diagnostics: {:?}", result.diagnostics);
        result.generated_source.expect("successful compilation generates target source")
    }

    use super::test_python::python_command;

    fn run_generated_program(target: Target, generated: &str) -> Option<Output> {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("system clock is after Unix epoch")
            .as_nanos();
        let stem = format!("uc_float_runtime_{}_{}", std::process::id(), nonce);
        match target {
            Target::Python => {
                let python = python_command()?;
                let path = std::env::temp_dir().join(format!("{stem}.py"));
                fs::write(&path, generated).expect("write generated Python program");
                let output = Command::new(python).arg(&path).output().expect("run generated Python program");
                let _ = fs::remove_file(path);
                Some(output)
            }
            Target::JavaScript => {
                if !Command::new("node").arg("--version").output().is_ok_and(|output| output.status.success()) {
                    return None;
                }
                let path = std::env::temp_dir().join(format!("{stem}.js"));
                fs::write(&path, generated).expect("write generated JavaScript program");
                let output = Command::new("node").arg(&path).output().expect("run generated JavaScript program");
                let _ = fs::remove_file(path);
                Some(output)
            }
            Target::Rust => {
                if !Command::new("rustc").arg("--version").output().is_ok_and(|output| output.status.success()) {
                    return None;
                }
                let source_path = std::env::temp_dir().join(format!("{stem}.rs"));
                let executable_path = std::env::temp_dir().join(if cfg!(windows) { format!("{stem}.exe") } else { stem.clone() });
                fs::write(&source_path, generated).expect("write generated Rust source");
                let compilation = Command::new("rustc")
                    .args(["--edition=2021"])
                    .arg(&source_path)
                    .arg("-o")
                    .arg(&executable_path)
                    .output()
                    .expect("compile generated Rust source");
                assert!(compilation.status.success(), "rustc stderr: {}", String::from_utf8_lossy(&compilation.stderr));
                let output = Command::new(&executable_path).output().expect("run generated Rust program");
                let _ = fs::remove_file(source_path);
                let _ = fs::remove_file(executable_path);
                Some(output)
            }
        }
    }

    #[test]
    fn lexes_comments_unicode_strings_and_operators() {
        let (tokens, diagnostics) = lexer::lex("/* c */ fn main() { print(\"Grüße\\n\"); // tail\n}");
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        assert!(tokens.iter().any(|t| t.kind == lexer::TokenKind::String("Grüße\n".to_owned())));
        assert!(tokens.iter().any(|t| t.kind == lexer::TokenKind::Fn));
    }

    #[test]
    fn lexes_decimal_and_exponent_float_literals() {
        let (tokens, diagnostics) = lexer::lex("fn main() { let decimal: Float = 1.25; let exponent = 2e-3; }");
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        assert!(tokens.iter().any(|token| token.kind == lexer::TokenKind::FloatType));
        assert!(tokens.iter().any(|token| token.kind == lexer::TokenKind::Float("1.25".to_owned())));
        assert!(tokens.iter().any(|token| token.kind == lexer::TokenKind::Float("2e-3".to_owned())));

        let (_, diagnostics) = lexer::lex("fn main() { let invalid = 1e+; }");
        assert!(diagnostics.iter().any(|diagnostic| diagnostic.code == "UC1007"));
    }

    #[test]
    fn rejects_invalid_escapes_and_unclosed_comments() {
        let (_, diagnostics) = lexer::lex("fn main() { print(\"\\q\"); /* never closed");
        let codes: Vec<_> = diagnostics.iter().map(|d| d.code).collect();
        assert!(codes.contains(&"UC1005"));
        assert!(codes.contains(&"UC1002"));
    }

    #[test]
    fn parser_observes_precedence_and_rejects_chained_comparisons() {
        let (tokens, lex_errors) = lexer::lex("fn main() { let x = 1 + 2 * 3; if (x < 9 < 10) {} }");
        assert!(lex_errors.is_empty());
        let (program, diagnostics) = parser::parse(&tokens);
        assert_eq!(program.functions.len(), 1);
        assert!(diagnostics.iter().any(|d| d.code == "UC1104"));
    }

    #[test]
    fn parser_lists_target_as_a_supported_directive() {
        let (tokens, lex_diagnostics) = lexer::lex("@unknown\nfn main() { }");
        assert!(lex_diagnostics.is_empty());
        let (_, diagnostics) = parser::parse(&tokens);
        let diagnostic = diagnostics.iter().find(|diagnostic| diagnostic.code == "UC1111").unwrap();
        assert!(diagnostic.message.contains("@file, @folder, @target and @test"));
    }

    #[test]
    fn typechecks_returns_scopes_and_mutability() {
        let source = "fn value() -> Int { let n = 1; if (true) { return n; } } fn main() { let x = 1; x = 2; }";
        let result = compile(source);
        let codes: Vec<_> = result.diagnostics.iter().map(|d| d.code).collect();
        assert!(codes.contains(&"UC2012"));
        assert!(codes.contains(&"UC2022"));
        assert!(result.generated_source.is_none());
    }

    #[test]
    fn supports_minimum_integer_only_as_negated_literal() {
        assert!(compile("fn main() { let x = -9223372036854775808; }").diagnostics.is_empty());
        assert!(compile("fn main() { let x = 9223372036854775808; }").diagnostics.iter().any(|d| d.code == "UC2030"));
    }

    #[test]
    fn integer_literal_boundaries_follow_the_signed_64_bit_specification() {
        for source in [
            "fn main() { print(9223372036854775807); }",
            "fn main() { print(-9223372036854775808); }",
            "fn main() { print(-((9223372036854775808))); }",
        ] {
            for target in [Target::Python, Target::JavaScript, Target::Rust] {
                let result = compile_for(source, target);
                assert!(result.diagnostics.is_empty(), "{} rejected {source:?}: {:?}", target.name(), result.diagnostics);
                assert!(result.generated_source.is_some());
            }
        }

        for source in [
            "fn main() { print(9223372036854775808); }",
            "fn main() { print(-9223372036854775809); }",
            "fn main() { print(340282366920938463463374607431768211456); }",
            "fn main() { print(-(9223372036854775808 + 0)); }",
        ] {
            let result = compile(source);
            assert!(result.generated_source.is_none(), "generated output for invalid integer boundary {source:?}");
            assert!(result.diagnostics.iter().any(|diagnostic| diagnostic.code == "UC2030"), "{source:?}: {:?}", result.diagnostics);
        }
    }

    #[test]
    fn array_append_preserves_values_and_evaluation_order() {
        let source = r#"model Row { id: Int }
fn first() -> Array<Int> { print("first"); return [1]; }
fn second() -> Int { print("second"); return 2; }
fn main() {
    let a = arrayAppend(first(), second());
    var b = a;
    b = arrayAppend(b, b[0]);
    assert(a == [1, 2]);
    assert(b == [1, 2, 1]);
    assert(arrayAppend(arrayAppend([], "a"), "b")[1] == "b");
    assert(arrayAppend([], Row(3)) == [Row(3)]);
}"#;
        for target in [Target::Python, Target::JavaScript, Target::Rust] {
            let result = compile_for(source, target);
            assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
            let Some(output) = run_generated_program(target, &result.generated_source.unwrap()) else {
                eprintln!("skipping {} append runtime: toolchain unavailable", target.name());
                continue;
            };
            assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
            assert_eq!(String::from_utf8(output.stdout).unwrap().replace("\r\n", "\n"), "first\nsecond\n");
        }
    }

    #[test]
    fn array_append_rejects_invalid_calls_before_emission() {
        for (args, code) in [("[1]", "UC2101"), ("1, 2", "UC2102"), ("[1], true", "UC2102"), ("[1], [2]", "UC2102")] {
            let result = compile_for(&format!("fn main() {{ let a = arrayAppend({args}); }}"), Target::Python);
            assert!(result.generated_source.is_none());
            assert!(result.diagnostics.iter().any(|d| d.code == code), "{:?}", result.diagnostics);
        }
    }

    #[test]
    fn array_equality_uses_ordered_values_and_evaluates_operands_once() {
        let source = include_str!("../../../examples/array_equality.uc");
        for target in [Target::Python, Target::JavaScript, Target::Rust] {
            let result = compile_for(source, target);
            assert!(result.diagnostics.is_empty(), "{}: {:?}", target.name(), result.diagnostics);
            let program = result.generated_source.unwrap();
            let Some(output) = run_generated_program(target, &program) else {
                eprintln!("skipping {} array equality runtime: toolchain unavailable", target.name());
                continue;
            };
            assert!(output.status.success(), "{}: {}", target.name(), String::from_utf8_lossy(&output.stderr));
            assert_eq!(String::from_utf8(output.stdout).unwrap().replace("\r\n", "\n"), "left\nright\nok\n");
        }
    }

    #[test]
    fn immutable_arrays_index_and_length_match_on_all_targets() {
        let source = r#"
fn read(values: Array<Int>, index: Int) -> Int { return values[index]; }
fn first_label(values: Array<String>) -> String { return values[0]; }
fn empty_values() -> Array<Int> { return []; }
fn main() {
    let values: Array<Int> = [4, 5, 6];
    let empty: Array<Int> = [];
    let returned_empty = empty_values();
    let empty_strings: Array<String> = [];
    let rates: Array<Float> = [1.5, 2.25];
    let flags: Array<Bool> = [true, false];
    var replacement = values;
    replacement = [8, 9];
    print(length(values));
    print(read(values, 1));
    print(length(empty));
    print(length(returned_empty));
    print(length(empty_strings));
    print(values[2]);
    print(replacement[0]);
    print(first_label(["moss", "paw"]));
    print(rates[1]);
    print(flags[0]);
}
"#;
        let expected = "3\n5\n0\n0\n0\n6\n8\nmoss\n2.25\ntrue\n";
        for target in [Target::Python, Target::JavaScript, Target::Rust] {
            let result = compile_for(source, target);
            assert!(result.diagnostics.is_empty(), "{}: {:?}", target.name(), result.diagnostics);
            let generated = result.generated_source.expect("valid array program generates for each target");
            let Some(output) = run_generated_program(target, &generated) else {
                eprintln!("skipping {} array runtime: toolchain is unavailable", target.name());
                continue;
            };
            assert!(output.status.success(), "{} stderr: {}", target.name(), String::from_utf8_lossy(&output.stderr));
            let actual = String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n");
            assert_eq!(actual, expected, "{} array behavior differs from UC semantics", target.name());
        }
    }

    #[test]
    fn for_in_iterates_arrays_in_order_once_and_scopes_immutable_bindings_on_all_targets() {
        let source = r#"
fn make_values() -> Array<Int> {
    print("once");
    return [9, 10];
}
fn main() {
    let values = [1, 2, 3];
    for value in values {
        print(value);
    }
    print(length(values));
    for word in ["a", "b"] { print(word); }
    for active in [true, false] { print(active); }
    for rate in [1.5, 2.25] { print(rate); }
    for value in [6] {
        for value in [7, 8] { print(value); }
        print(value);
    }
    for value in make_values() { print(value); }
    let empty: Array<Int> = [];
    for value in empty { print(value); }
}
"#;
        let expected = "1\n2\n3\n3\na\nb\ntrue\nfalse\n1.5\n2.25\n7\n8\n6\nonce\n9\n10\n";
        for target in [Target::Python, Target::JavaScript, Target::Rust] {
            let result = compile_for(source, target);
            assert!(result.diagnostics.is_empty(), "{}: {:?}", target.name(), result.diagnostics);
            let generated = result.generated_source.expect("valid for-in program generates for each target");
            let Some(output) = run_generated_program(target, &generated) else {
                eprintln!("skipping {} for-in runtime: toolchain is unavailable", target.name());
                continue;
            };
            assert!(output.status.success(), "{} stderr: {}", target.name(), String::from_utf8_lossy(&output.stderr));
            let actual = String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n");
            assert_eq!(actual, expected, "{} for-in behavior differs from UC semantics", target.name());
        }
    }

    #[test]
    fn assertions_evaluate_arguments_once_and_stop_on_failure() {
        let source = r#"
fn condition() -> Bool { print("condition"); return true; }
fn message() -> String { print("message"); return "failed"; }
fn main() {
    assert(condition(), message());
    assert(true);
    print("before");
    assert(false, "bad " + "input");
    print("after");
}
"#;
        for target in [Target::Python, Target::JavaScript, Target::Rust] {
            let result = compile_for(source, target);
            assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
            let Some(output) = run_generated_program(target, &result.generated_source.unwrap()) else {
                eprintln!("skipping {} assertions: toolchain unavailable", target.name());
                continue;
            };
            assert!(!output.status.success());
            assert_eq!(String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n"), "condition\nmessage\nbefore\n");
            let errors = String::from_utf8_lossy(&output.stderr);
            assert!(errors.contains("UC assertion failed: bad input"), "{}: {errors}", target.name());
        }
    }

    #[test]
    fn string_iteration_visits_scalars_once_on_all_targets() {
        let source = r#"
fn make() -> String {
    print("once");
    return "A🌱é";
}
fn main() {
    var text = make();
    var count = 0;
    for ch in text {
        text = "changed";
        print(ch);
        count = count + length(ch);
    }
    print(count);
    for ch in "" { print("unexpected"); }
    for ch in make() {
        if (ch == "A") { continue; }
        if (ch == "e") { break; }
        print(ch + "!");
    }
    for word in ["ab", "🌱"] {
        for ch in word { print(ch); }
    }
}
"#;
        let expected = "once\nA\n🌱\ne\n\u{301}\n4\nonce\n🌱!\na\nb\n🌱\n";
        for target in [Target::Python, Target::JavaScript, Target::Rust] {
            let result = compile_for(source, target);
            assert!(result.diagnostics.is_empty(), "{}: {:?}", target.name(), result.diagnostics);
            let Some(output) = run_generated_program(target, &result.generated_source.unwrap()) else {
                eprintln!("skipping {} string iteration: toolchain unavailable", target.name());
                continue;
            };
            assert!(output.status.success(), "{}: {}", target.name(), String::from_utf8_lossy(&output.stderr));
            assert_eq!(String::from_utf8(output.stdout).unwrap().replace("\r\n", "\n"), expected, "{}", target.name());
        }
    }

    #[test]
    fn model_values_are_immutable_and_field_receivers_run_once() {
        let source = include_str!("../../../examples/models.uc");
        for target in [Target::Python, Target::JavaScript, Target::Rust] {
            let result = compile_for(source, target);
            assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
            let Some(output) = run_generated_program(target, &result.generated_source.unwrap()) else { continue };
            assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
            assert_eq!(String::from_utf8(output.stdout).unwrap().replace("\r\n", "\n"), "title\nleft\nright\nMaple leaf\n7\n9\ntitle\nM\n");
        }
    }

    #[test]
    fn break_and_continue_control_the_nearest_loop_on_all_targets() {
        let source = r#"
fn main() {
    for value in [1, 2, 3, 4, 5] {
        if (value == 2) { continue; }
        if (value == 5) { break; }
        print(value);
    }
    for outer in [1, 2, 3] {
        var inner = 0;
        while (inner < 3) {
            inner = inner + 1;
            if (inner == 2) { continue; }
            if (outer == 2) { break; }
            print(outer * 10 + inner);
        }
    }
}
"#;
        let expected = "1\n3\n4\n11\n13\n31\n33\n";
        for target in [Target::Python, Target::JavaScript, Target::Rust] {
            let result = compile_for(source, target);
            assert!(result.diagnostics.is_empty(), "{}: {:?}", target.name(), result.diagnostics);
            let generated = result.generated_source.expect("loop-control program generates for each target");
            let Some(output) = run_generated_program(target, &generated) else {
                eprintln!("skipping {} break/continue runtime: toolchain is unavailable", target.name());
                continue;
            };
            assert!(output.status.success(), "{} stderr: {}", target.name(), String::from_utf8_lossy(&output.stderr));
            let actual = String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n");
            assert_eq!(actual, expected, "{} break/continue control flow differs from UC semantics", target.name());
        }
    }

    #[test]
    fn string_length_counts_unicode_scalar_values_on_all_targets() {
        let source = r#"
fn main() {
    print(length(""));
    print(length("A🦊é"));
    print(length("é"));
    print(length("👩‍💻"));
}
"#;
        let expected = "0\n3\n2\n3\n";
        for target in [Target::Python, Target::JavaScript, Target::Rust] {
            let result = compile_for(source, target);
            assert!(result.diagnostics.is_empty(), "{}: {:?}", target.name(), result.diagnostics);
            let generated = result.generated_source.expect("string length program generates for each target");
            let Some(output) = run_generated_program(target, &generated) else {
                eprintln!("skipping {} string length runtime: toolchain is unavailable", target.name());
                continue;
            };
            assert!(output.status.success(), "{} stderr: {}", target.name(), String::from_utf8_lossy(&output.stderr));
            let actual = String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n");
            assert_eq!(actual, expected, "{} string length differs from Unicode scalar semantics", target.name());
        }
    }

    #[test]
    fn string_indexing_selects_unicode_scalars_on_all_targets() {
        let source = r#"
fn main() {
    let text = "A🦊é";
    print(text[0] == "A");
    print(text[1] == "🦊");
    print(text[2] == "é");
    print(length("é"[1]));
    print(length("👩‍💻"[1]));
}
"#;
        let expected = "true\ntrue\ntrue\n1\n1\n";
        for target in [Target::Python, Target::JavaScript, Target::Rust] {
            let result = compile_for(source, target);
            assert!(result.diagnostics.is_empty(), "{}: {:?}", target.name(), result.diagnostics);
            let generated = result.generated_source.expect("string indexing program generates for each target");
            let Some(output) = run_generated_program(target, &generated) else {
                eprintln!("skipping {} string indexing runtime: toolchain is unavailable", target.name());
                continue;
            };
            assert!(output.status.success(), "{} stderr: {}", target.name(), String::from_utf8_lossy(&output.stderr));
            let actual = String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n");
            assert_eq!(actual, expected, "{} string indexing differs from Unicode scalar semantics", target.name());
        }
    }

    #[test]
    fn function_split_tracks_calls_nested_inside_array_literals() {
        let source = "fn value() -> Int { return 7; } fn main() { let values: Array<Int> = [value()]; print(length(values)); }";
        for target in [Target::Python, Target::JavaScript, Target::Rust] {
            let result = compile_function_split(source, target);
            assert!(result.diagnostics.is_empty(), "{}: {:?}", target.name(), result.diagnostics);
            let files = result.generated_files.expect("function split generates array project files");
            let value = files.iter().find(|file| file.symbol.starts_with("fn:value:")).unwrap();
            let main = files.iter().find(|file| file.symbol.starts_with("fn:main:")).unwrap();
            assert_eq!(main.dependencies, [value.path.clone()], "{} dependency graph", target.name());
        }
    }

    #[test]
    fn function_split_tracks_calls_in_for_iterables_and_bodies() {
        let source = "fn values() -> Array<Int> { return [1, 2]; } fn twice(value: Int) -> Int { return value * 2; } fn main() { for item in values() { print(twice(item)); } }";
        for target in [Target::Python, Target::JavaScript, Target::Rust] {
            let result = compile_function_split(source, target);
            assert!(result.diagnostics.is_empty(), "{}: {:?}", target.name(), result.diagnostics);
            let files = result.generated_files.expect("function split generates loop project files");
            let values = files.iter().find(|file| file.symbol.starts_with("fn:values:")).unwrap();
            let twice = files.iter().find(|file| file.symbol.starts_with("fn:twice:")).unwrap();
            let main = files.iter().find(|file| file.symbol.starts_with("fn:main:")).unwrap();
            assert!(main.dependencies.contains(&values.path), "{} iterable dependency", target.name());
            assert!(main.dependencies.contains(&twice.path), "{} loop-body dependency", target.name());
        }
    }

    #[test]
    fn array_and_string_indexing_trap_for_negative_and_out_of_bounds_indices() {
        for source in [
            "fn main() { print([1][-1]); }",
            "fn main() { print([1][1]); }",
            "fn main() { print(\"x\"[-1]); }",
            "fn main() { print(\"x\"[1]); }",
        ] {
            for target in [Target::Python, Target::JavaScript, Target::Rust] {
                let result = compile_for(source, target);
                assert!(result.diagnostics.is_empty(), "{}: {:?}", target.name(), result.diagnostics);
                let generated = result.generated_source.expect("valid indexing expression generates");
                let Some(output) = run_generated_program(target, &generated) else {
                    eprintln!("skipping {} array bounds runtime: toolchain is unavailable", target.name());
                    continue;
                };
                assert!(!output.status.success(), "{} accepted invalid array index in {source:?}", target.name());
            }
        }
    }

    #[test]
    fn float_literals_and_arithmetic_match_binary64_output_on_each_target() {
        let source = r#"
fn main() {
    print(1.0);
    print(-0.0);
    print(0.1);
    print(0.1 + 0.2);
    print(1.0 / 3.0);
    print(-5.5 % 2.0);
    print(1e-6);
    print(1e-7);
    print(1e20);
    print(1e21);
    print(1e-400);
    print(-1e-400);
    print(5e-324);
    print(1.7976931348623157e308);
    print(2.0 < 3.0);
    print(0.0 == -0.0);
}
"#;
        let expected = "1\n-0\n0.1\n0.30000000000000004\n0.3333333333333333\n-1.5\n0.000001\n1e-7\n100000000000000000000\n1e+21\n0\n-0\n5e-324\n1.7976931348623157e+308\ntrue\ntrue\n";
        for target in [Target::Python, Target::JavaScript, Target::Rust] {
            let result = compile_for(source, target);
            assert!(result.diagnostics.is_empty(), "{}: {:?}", target.name(), result.diagnostics);
            let Some(generated) = result.generated_source else { panic!("{} did not generate Float output", target.name()) };
            let Some(output) = run_generated_program(target, &generated) else {
                eprintln!("skipping {} Float runtime: toolchain is unavailable", target.name());
                continue;
            };
            assert!(output.status.success(), "{} stderr: {}", target.name(), String::from_utf8_lossy(&output.stderr));
            let actual = String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n");
            assert_eq!(actual, expected, "{} Float output differs from UC semantics", target.name());
        }
    }

    #[test]
    fn float_formatting_matches_for_deterministic_binary64_samples() {
        let mut source = String::from("fn main() {\n");
        let mut expected = String::new();
        let mut state = 0x9e37_79b9_7f4a_7c15u64;
        let mut samples = 0;
        for _ in 0..256 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let value = f64::from_bits(state);
            if !value.is_finite() { continue; }
            let literal = format!("{value:.16e}");
            assert_eq!(literal.parse::<f64>().unwrap().to_bits(), value.to_bits());
            source.push_str(&format!("    print({literal});\n"));
            expected.push_str(&codegen::float_literal(value.to_bits()));
            expected.push('\n');
            samples += 1;
        }
        source.push_str("}\n");
        assert!(samples >= 200, "sampled only {samples} finite binary64 values");

        for target in [Target::Python, Target::JavaScript, Target::Rust] {
            let result = compile_for(&source, target);
            assert!(result.diagnostics.is_empty(), "{}: {:?}", target.name(), result.diagnostics);
            let Some(generated) = result.generated_source else { panic!("{} did not generate sampled Float output", target.name()) };
            let Some(output) = run_generated_program(target, &generated) else {
                eprintln!("skipping {} Float runtime: toolchain is unavailable", target.name());
                continue;
            };
            assert!(output.status.success(), "{} stderr: {}", target.name(), String::from_utf8_lossy(&output.stderr));
            let actual = String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n");
            assert_eq!(actual, expected, "{} Float formatting differs in deterministic binary64 sample", target.name());
        }
    }

    #[test]
    fn float_arithmetic_traps_on_nonfinite_results_and_zero_division() {
        for target in [Target::Python, Target::JavaScript, Target::Rust] {
            for expression in ["1e308 * 2.0", "1.0 / 0.0", "1.0 % -0.0"] {
                let source = format!("fn main() {{ print({expression}); }}");
                let result = compile_for(&source, target);
                assert!(result.diagnostics.is_empty(), "{}: {:?}", target.name(), result.diagnostics);
                let Some(generated) = result.generated_source else { panic!("{} rejected {expression}", target.name()) };
                let Some(output) = run_generated_program(target, &generated) else {
                    eprintln!("skipping {} Float traps: toolchain is unavailable", target.name());
                    break;
                };
                assert!(!output.status.success(), "{} did not trap for {expression}", target.name());
            }
        }
    }

    #[test]
    fn missing_entry_point_diagnostic_uses_a_valid_source_position() {
        let result = compile("");
        let diagnostic = result.diagnostics.iter().find(|d| d.code == "UC2003").unwrap();
        assert_eq!(diagnostic.span.start.line, 1);
        assert_eq!(diagnostic.span.start.column, 1);
    }

    #[test]
    fn python_output_is_deterministic_and_uses_checked_integer_helpers() {
        let source = "fn add(a: Int, b: Int) -> Int { return a + b; } fn main() { print(add(1, 2)); }";
        let first = compile_ok(source);
        let second = compile_ok(source);
        assert_eq!(first, second);
        assert!(first.contains("def _uc_add(a, b):"));
        assert!(first.contains("_uc_add("));
    }

    #[test]
    fn generated_python_matches_checked_integer_and_output_semantics() {
        let Some(python) = python_command() else { eprintln!("skipping runtime test: Python is unavailable"); return; };
        let source = r#"
fn main() {
    print(-7 / 3);
    print(-7 % 3);
    print(true);
    print("a" + "b");
}
"#;
        let generated = compile_ok(source);
        let path = std::env::temp_dir().join(format!("uc_runtime_test_{}.py", std::process::id()));
        fs::write(&path, generated).expect("write temporary generated program");
        let result = Command::new(python).arg(&path).output().expect("run generated program");
        let _ = fs::remove_file(&path);
        assert!(result.status.success(), "stderr: {}", String::from_utf8_lossy(&result.stderr));
        let output = String::from_utf8_lossy(&result.stdout).replace("\r\n", "\n");
        assert_eq!(output, "-2\n-1\ntrue\nab\n");
    }

    #[test]
    fn generated_python_traps_on_int_overflow_and_zero_division() {
        let Some(python) = python_command() else { eprintln!("skipping runtime test: Python is unavailable"); return; };
        for expression in ["9223372036854775807 + 1", "1 / 0", "(-9223372036854775808) / -1"] {
            let source = format!("fn main() {{ print({expression}); }}");
            let generated = compile_ok(&source);
            let path = std::env::temp_dir().join(format!("uc_trap_test_{}.py", std::process::id()));
            fs::write(&path, generated).expect("write temporary generated program");
            let result = Command::new(python).arg(&path).output().expect("run generated program");
            let _ = fs::remove_file(&path);
            assert!(!result.status.success(), "expected a runtime trap for {expression}");
        }
    }

    #[test]
    fn generated_boolean_operators_short_circuit() {
        let Some(python) = python_command() else {
            eprintln!("skipping runtime test: Python is unavailable");
            return;
        };
        let source = r#"
fn danger() -> Bool {
    let unused = 1 / 0;
    return true;
}
fn main() {
    print(false && danger());
    print(true || danger());
}
"#;
        let generated = compile_ok(source);
        let path = std::env::temp_dir().join(format!("uc_short_circuit_{}.py", std::process::id()));
        fs::write(&path, generated).expect("write temporary generated program");
        let result = Command::new(python).arg(&path).output().expect("run generated program");
        let _ = fs::remove_file(&path);
        assert!(result.status.success(), "stderr: {}", String::from_utf8_lossy(&result.stderr));
        let output = String::from_utf8_lossy(&result.stdout).replace("\r\n", "\n");
        assert_eq!(output, "false\ntrue\n");
    }

    #[test]
    fn javascript_target_preserves_checked_int_and_print_semantics() {
        let Some(node) = Command::new("node")
            .arg("--version")
            .output()
            .ok()
            .filter(|result| result.status.success())
            .map(|_| "node")
        else {
            eprintln!("skipping JavaScript runtime test: Node.js is unavailable");
            return;
        };
        let source = r#"
fn main() {
    print(-7 / 3);
    print(-7 % 3);
    print(-9223372036854775808);
    print(true);
    print("a" + "b");
}
"#;
        let result = compile_for(source, Target::JavaScript);
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        let generated = result.generated_source.expect("successful JavaScript generation");
        assert!(generated.contains("9223372036854775808n"));
        let path = std::env::temp_dir().join(format!("uc_runtime_test_{}.js", std::process::id()));
        fs::write(&path, generated).expect("write temporary generated program");
        let output = Command::new(node).arg(&path).output().expect("run generated program");
        assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
        let stdout = String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n");
        assert_eq!(stdout, "-2\n-1\n-9223372036854775808\ntrue\nab\n");

        let overflow = compile_for("fn main() { print(9223372036854775807 + 1); }", Target::JavaScript);
        let generated = overflow.generated_source.expect("overflow is checked at runtime");
        fs::write(&path, generated).expect("write overflow program");
        let output = Command::new(node).arg(&path).output().expect("run overflow program");
        let _ = fs::remove_file(path);
        assert!(!output.status.success());
    }

    #[test]
    fn rust_target_preserves_uc_runtime_semantics() {
        let Some(rustc) = Command::new("rustc")
            .arg("--version")
            .output()
            .ok()
            .filter(|result| result.status.success())
            .map(|_| "rustc")
        else {
            eprintln!("skipping Rust runtime test: rustc is unavailable");
            return;
        };
        let source = r#"
fn quotient(a: Int, b: Int) -> Int { return a / b; }
fn identity(value: String) -> String { return value; }
fn danger() -> Bool { let unused = 1 / 0; return true; }
fn main() {
    print(quotient(-7, 3));
    print(-7 % 3);
    print(-9223372036854775808);
    print(true);
    print("a" + "b");
    let word = "leaf";
    print(word);
    print(word + "y");
    print(identity(word));
    print(word);
    print(false && danger());
    print(true || danger());
    var n = (0);
    while ((n < 2)) { n = (n + 1); }
    let valid = ((n == 2) && !(false || false));
    if ((valid && (n >= 1))) { assert((!false)); }
    assert(((n < 1) == false));
    assert(!((n == 2) && false));
    assert((-1.5) < 0.0);
    assert(((true || danger()) && true));
}
"#;
        let result = compile_for(source, Target::Rust);
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        let generated = result.generated_source.expect("successful Rust generation");
        assert!(generated.contains("checked_add"));
        assert!(generated.contains("i64::MIN"));

        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("system clock is after Unix epoch")
            .as_nanos();
        let stem = format!("uc_rust_runtime_{}_{}", std::process::id(), nonce);
        let source_path = std::env::temp_dir().join(format!("{stem}.rs"));
        let executable_path = std::env::temp_dir().join(if cfg!(windows) { format!("{stem}.exe") } else { stem.clone() });
        fs::write(&source_path, generated).expect("write generated Rust source");
        let compilation = Command::new(rustc)
            .args(["--edition=2021", "-Dunused-parens"])
            .arg(&source_path)
            .arg("-o")
            .arg(&executable_path)
            .output()
            .expect("compile generated Rust source");
        assert!(compilation.status.success(), "rustc stderr: {}", String::from_utf8_lossy(&compilation.stderr));
        let execution = Command::new(&executable_path).output().expect("run generated Rust program");
        assert!(execution.status.success(), "stderr: {}", String::from_utf8_lossy(&execution.stderr));
        let stdout = String::from_utf8_lossy(&execution.stdout).replace("\r\n", "\n");
        assert_eq!(stdout, "-2\n-1\n-9223372036854775808\ntrue\nab\nleaf\nleafy\nleaf\nleaf\nfalse\ntrue\n");
        let _ = fs::remove_file(source_path);
        let _ = fs::remove_file(executable_path);
    }

    #[test]
    fn rust_target_traps_on_overflow_and_invalid_division() {
        let Some(rustc) = Command::new("rustc")
            .arg("--version")
            .output()
            .ok()
            .filter(|result| result.status.success())
            .map(|_| "rustc")
        else {
            eprintln!("skipping Rust runtime test: rustc is unavailable");
            return;
        };
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("system clock is after Unix epoch")
            .as_nanos();
        let stem = format!("uc_rust_trap_{}_{}", std::process::id(), nonce);
        let source_path = std::env::temp_dir().join(format!("{stem}.rs"));
        let executable_path = std::env::temp_dir().join(if cfg!(windows) { format!("{stem}.exe") } else { stem.clone() });
        for expression in [
            "9223372036854775807 + 1",
            "1 / 0",
            "(-9223372036854775808) / -1",
            "(-9223372036854775808) % -1",
        ] {
            let source = format!("fn main() {{ print({expression}); }}");
            let result = compile_for(&source, Target::Rust);
            assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
            fs::write(&source_path, result.generated_source.unwrap()).expect("write generated Rust source");
            let compilation = Command::new(rustc)
                .args(["--edition=2021"])
                .arg(&source_path)
                .arg("-o")
                .arg(&executable_path)
                .output()
                .expect("compile generated Rust source");
            assert!(compilation.status.success(), "rustc stderr: {}", String::from_utf8_lossy(&compilation.stderr));
            let execution = Command::new(&executable_path).output().expect("run generated Rust program");
            assert!(!execution.status.success(), "expected a runtime trap for {expression}");
        }
        let _ = fs::remove_file(source_path);
        let _ = fs::remove_file(executable_path);
    }

    #[test]
    fn python_function_split_records_import_dependencies() {
        let result = compile_function_split(
            "fn greet(name: String) -> String { return \"Hello, \" + name; } fn main() { print(greet(\"Milo\")); }",
            Target::Python,
        );
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        let files = result.generated_files.expect("function split generates project files");
        let main_function = files.iter().find(|file| file.symbol.starts_with("fn:main:")).unwrap();
        assert_eq!(main_function.dependencies.len(), 1);
        assert!(main_function.dependencies[0].starts_with("_uc_generated/function_"));
        let launcher = files.iter().find(|file| file.path == "main.py").unwrap();
        assert_eq!(launcher.dependencies.len(), 1);
        assert!(launcher.dependencies[0].starts_with("_uc_generated/function_"));
    }

    #[test]
    fn python_function_split_rejects_cross_function_import_cycles() {
        let result = compile_function_split(
            "fn left() -> Int { return right(); } fn right() -> Int { return left(); } fn main() { print(left()); }",
            Target::Python,
        );
        assert!(result.generated_files.is_none());
        assert!(result.diagnostics.iter().any(|diagnostic| diagnostic.code == "UC3001"));
    }

    #[test]
    fn javascript_function_split_rejects_cross_function_require_cycles() {
        let result = compile_function_split(
            "fn left() -> Int { return right(); } fn right() -> Int { return left(); } fn main() { print(left()); }",
            Target::JavaScript,
        );
        assert!(result.generated_files.is_none());
        assert!(result.diagnostics.iter().any(|diagnostic| {
            diagnostic.code == "UC3001" && diagnostic.message.contains("CommonJS imports")
        }));
    }

    #[test]
    fn route_graph_tracks_explicit_bindings_and_transitive_database_access() {
        let mut sources = [SourceUnit { path: "main.uc".into(), source: r#"model Item { name: String }
fn save(item: Item) -> Item { let key = dbInsert("Item", item); return dbGet("Item", key); }
fn helper() -> Array<Item> { return dbPage("Item", 20); }
@api("/api/list") fn list() -> Array<Item> { return helper(); }
@post("/api/save") fn store(item: Item) -> Item { return save(item); }
@api("/api/find") fn find(q: String) -> String { return q; }
fn greet(name: String) -> String { return name; }
fn main() {}"#.into() }];
        let graph = project_graph(&sources, false, Target::Python).unwrap();
        assert_eq!(graph.routes.len(), 3);
        let list = &graph.routes[0];
        assert_eq!((list.path.as_str(), list.method, list.result.name()), ("/api/list", "GET", "Array<Item>".into()));
        assert!(list.uses_database && !list.writes_database && list.parameters.is_empty());
        let store = &graph.routes[1];
        assert_eq!(graph.functions[store.handler].1, "store");
        assert_eq!(graph.functions[store.handler].2, 5);
        assert!(store.uses_database && store.writes_database);
        assert_eq!(store.method, "POST");
        assert_eq!(store.parameters[0].1.model_dependency(), Some("Item"));
        let find = &graph.routes[2];
        assert!(!find.uses_database && !find.writes_database);
        assert_eq!(find.parameters[0].0, "q");
        assert!(project_graph(&sources, false, Target::Rust).is_err());
        sources[0].source.push_str("\n@api(\"/api/find\") fn duplicate() -> String { return \"x\"; }");
        assert!(project_graph(&sources, false, Target::Python).is_err());
    }

    #[test]
    fn model_edits_collect_nested_and_target_specific_constructors_once() {
        let sources = [
            SourceUnit { path:"types.uc".into(), source:"model Item { id: Int }\nmodel Boxed { item: Item }".into() },
            SourceUnit { path:"main.uc".into(), source:concat!(
                "// Item(7)\nfn common() -> Boxed { return Boxed(Item(1)); }\n",
                "@target(python) fn main() { print(\"Item(2)\"); let a = Item(3); }\n",
                "@target(rust) fn main() { let b = Item(\n    4\n); }"
            ).into() },
        ];
        let sites = model_constructor_sites(&sources, false, &[Target::Python, Target::Rust]).unwrap();
        assert_eq!(sites.len(), 4);
        for (model,path,line,column) in sites {
            assert_eq!(path, "main.uc");
            let text = sources[1].source.lines().nth(line-1).unwrap();
            assert_eq!(text.chars().nth(column-1), Some(')'));
            if model == "Boxed" {
                assert_eq!(line, 2);
                assert!(text[..column-1].ends_with("Item(1)"));
            } else {
                assert_eq!(model, "Item");
                assert!(matches!(line, 2 | 3 | 6));
            }
        }
    }

    #[test]
    fn model_graph_keeps_checked_types_and_file_local_field_locations() {
        let mut sources = [
            SourceUnit { path: "main.uc".into(), source: "fn main() {}\n".into() },
            SourceUnit { path: "models.uc".into(), source: concat!(
                "// catalog\nmodel Item { name: String }\n",
                "model Order {\n    first: Item\n    rest: Array<Item>\n    codes: Array<Int>\n}"
            ).into() },
        ];
        for target in [Target::Python, Target::JavaScript, Target::Rust] {
            let graph = project_graph(&sources, false, target).unwrap();
            let order = graph.models.iter().find(|m| m.name == "Order").unwrap();
            assert_eq!((order.path.as_str(), order.line, order.column), ("models.uc", 3, 1));
            let fields: Vec<_> = order.fields.iter().map(|f|
                (f.name.as_str(), f.ty.model_dependency(), f.line, f.column)).collect();
            assert_eq!(fields, [("first", Some("Item"), 4, 5), ("rest", Some("Item"), 5, 5), ("codes", None, 6, 5)]);
            assert_eq!(order.fields[1].ty.name(), "Array<Item>");
            assert_eq!((order.close_line, order.close_column), (7, 1));
        }
        sources[1].source = "model Order { item: Unknown }".into();
        assert!(project_graph(&sources, false, Target::Python).is_err());
    }

    #[test]
    fn project_graph_tracks_imports_target_selection_recursion_and_source_positions() {
        let mut sources = [
            SourceUnit { path:"lib.uc".into(), source:"// 🐾\nexport fn helper() -> Int { return helper(); }".into() },
            SourceUnit { path:"main.uc".into(), source:concat!(
                "import \"lib.uc\";\n",
                "@target(python) fn main() { print(helper() + helper()); }\n",
                "@target(rust) fn main() { print(1); }"
            ).into() },
        ];
        let graph = project_graph(&sources, false, Target::Python).unwrap();
        assert_eq!(graph.imports, vec![("main.uc".into(),"lib.uc".into())]);
        assert_eq!(graph.calls, vec![vec![0], vec![0]]);
        assert_eq!(graph.functions[0], ("lib.uc".into(),"helper".into(),2,11));
        assert_eq!(graph.functions[1].2, 2);
        let other = project_graph(&sources, false, Target::Rust).unwrap();
        assert_eq!(other.calls, vec![vec![0], vec![]]);
        assert_eq!(other.functions[1].2, 3);
        sources[1].source = "fn main() { print(helper()); }".into();
        assert!(project_graph(&sources, false, Target::Python).is_err());
    }

    #[test]
    fn project_imports_resolve_exported_functions_across_modules() {
        let sources = vec![
            SourceUnit {
                path: "src/lib/greetings.uc".to_owned(),
                source: "export fn greet(name: String) -> String { return \"Hello, \" + name; }".to_owned(),
            },
            SourceUnit {
                path: "src/services/message.uc".to_owned(),
                source: "import \"src/lib/greetings.uc\";\nexport fn message() -> String { return greet(\"Milo\"); }".to_owned(),
            },
            SourceUnit {
                path: "src/main.uc".to_owned(),
                source: "import \"src/services/message.uc\";\nfn main() { print(message()); }".to_owned(),
            },
        ];
        let compilation = compile_sources(&sources, Target::Python);
        assert!(compilation.diagnostics.is_empty(), "{:?}", compilation.diagnostics);
        assert!(compilation.generated_source.unwrap().contains("Hello, "));

        let split = compile_function_split_sources(&sources, Target::Python);
        assert!(split.diagnostics.is_empty(), "{:?}", split.diagnostics);
        let files = split.generated_files.unwrap();
        let message = files.iter().find(|file| file.symbol.starts_with("fn:message:")).unwrap();
        assert_eq!(message.dependencies.len(), 1);
        let launcher = files.iter().find(|file| file.symbol == "entry-point").unwrap();
        assert_eq!(launcher.dependencies.len(), 1);
        let mut reordered = sources;
        reordered.reverse();
        reordered.insert(1, SourceUnit { path: "src/empty.uc".into(), source: String::new() });
        reordered.insert(2, SourceUnit { path: "src/comment.uc".into(), source: "// 🐾\n".into() });
        for target in [Target::Python, Target::JavaScript, Target::Rust] {
            let result = compile_function_split_sources(&reordered, target);
            let files = result.generated_files.unwrap();
            for (prefix, path) in [
                ("fn:greet:", "src/lib/greetings.uc"),
                ("fn:message:", "src/services/message.uc"),
                ("fn:main:", "src/main.uc"),
                ("entry-point", "src/main.uc"),
            ] {
                let file = files.iter().find(|file| file.symbol.starts_with(prefix)).unwrap();
                assert_eq!(file.source.as_deref(), Some(path));
            }
        }
    }

    #[test]
    fn project_imports_reject_missing_paths_private_symbols_and_unimported_symbols() {
        let imported_sources = |helper: &str, main: &str| vec![
            SourceUnit { path: "src/helper.uc".to_owned(), source: helper.to_owned() },
            SourceUnit { path: "src/main.uc".to_owned(), source: main.to_owned() },
        ];
        let private = compile_sources(
            &imported_sources("fn hidden() -> Int { return 1; }", "import \"src/helper.uc\";\nfn main() { print(hidden()); }"),
            Target::Python,
        );
        assert!(private.generated_source.is_none());
        assert!(private.diagnostics.iter().any(|item| item.diagnostic.code == "UC2044"));

        let unimported = compile_sources(
            &imported_sources("export fn visible() -> Int { return 1; }", "fn main() { print(visible()); }"),
            Target::Python,
        );
        assert!(unimported.generated_source.is_none());
        assert!(unimported.diagnostics.iter().any(|item| item.diagnostic.code == "UC2044"));

        let missing = compile_sources(
            &[SourceUnit {
                path: "src/main.uc".to_owned(),
                source: "import \"src/missing.uc\";\nfn main() { }".to_owned(),
            }],
            Target::Python,
        );
        assert!(missing.generated_source.is_none());
        assert!(missing.diagnostics.iter().any(|item| item.diagnostic.code == "UC2062"));
    }

    #[test]
    fn imports_require_a_source_collection_and_reject_project_escape() {
        let direct = compile("import \"src/helper.uc\"; fn main() { }");
        assert!(direct.generated_source.is_none());
        assert!(direct.diagnostics.iter().any(|diagnostic| diagnostic.code == "UC2064"));

        let escaped = compile_sources(
            &[
                SourceUnit { path: "src/helper.uc".to_owned(), source: "export fn helper() { }".to_owned() },
                SourceUnit { path: "src/main.uc".to_owned(), source: "import \"../helper.uc\"; fn main() { }".to_owned() },
            ],
            Target::Python,
        );
        assert!(escaped.generated_source.is_none());
        assert!(escaped.diagnostics.iter().any(|item| item.diagnostic.code == "UC2060"));
    }

    #[test]
    fn multi_source_compilation_resolves_functions_across_files() {
        let sources = vec![
            SourceUnit {
                path: "src/greetings.uc".to_owned(),
                source: "export fn greet(name: String) -> String { return \"Hello, \" + name; }".to_owned(),
            },
            SourceUnit {
                path: "src/main.uc".to_owned(),
                source: "import \"src/greetings.uc\";\nfn main() { print(greet(\"Milo\")); }".to_owned(),
            },
        ];
        let compilation = compile_sources(&sources, Target::Python);
        assert!(compilation.diagnostics.is_empty(), "{:?}", compilation.diagnostics);
        let generated = compilation.generated_source.unwrap();
        assert!(generated.contains("def _uc_fn_"));
        assert!(generated.contains("Hello, "));

        let split = compile_function_split_sources(&sources, Target::Python);
        assert!(split.diagnostics.is_empty(), "{:?}", split.diagnostics);
        let files = split.generated_files.unwrap();
        let main = files.iter().find(|file| file.symbol.starts_with("fn:main:")).unwrap();
        assert_eq!(main.dependencies.len(), 1);
        assert!(main.dependencies[0].starts_with("_uc_generated/function_"));
    }

    #[test]
    fn multi_source_diagnostics_retain_the_origin_path_and_local_line() {
        let sources = vec![
            SourceUnit {
                path: "src/greetings.uc".to_owned(),
                source: "export fn greet(name: String) -> Int {\n    return name;\n}".to_owned(),
            },
            SourceUnit {
                path: "src/main.uc".to_owned(),
                source: "import \"src/greetings.uc\";\nfn main() { print(greet(\"Milo\")); }".to_owned(),
            },
        ];
        let compilation = compile_sources(&sources, Target::Python);
        let diagnostic = compilation.diagnostics.iter()
            .find(|item| item.diagnostic.code == "UC2051")
            .expect("the return type mismatch is diagnosed");
        assert_eq!(diagnostic.path, "src/greetings.uc");
        assert_eq!(diagnostic.diagnostic.span.start.line, 2);
        assert!(compilation.generated_source.is_none());
    }

    #[test]
    fn file_directive_is_limited_to_function_split_and_sets_the_output_path() {
        let source = "@file(\"services/greeting.py\")\nfn greet() -> String { return \"hello\"; }\nfn main() { print(greet()); }";
        let single = compile(source);
        assert!(single.generated_source.is_none());
        assert!(single.diagnostics.iter().any(|diagnostic| diagnostic.code == "UC3002"));

        let split = compile_function_split(source, Target::Python);
        assert!(split.diagnostics.is_empty(), "unexpected diagnostics: {:?}", split.diagnostics);
        let files = split.generated_files.expect("function split should produce outputs");
        assert!(files.iter().any(|file| file.path == "services/greeting.py"));
        assert!(files.iter().any(|file| file.path == "services/__init__.py"));
        assert!(files.iter().any(|file| file.path == "main.py"));
    }

    #[test]
    fn folder_directive_sets_function_paths_for_all_targets_and_file_overrides_it() {
        let source = "@folder(\"services\")\nfn helper() { }\nfn main() { helper(); }";
        for (target, extension) in [
            (Target::Python, ".py"),
            (Target::JavaScript, ".cjs"),
            (Target::Rust, ".rs"),
        ] {
            let split = compile_function_split(source, target);
            assert!(split.diagnostics.is_empty(), "unexpected {target:?} diagnostics: {:?}", split.diagnostics);
            let files = split.generated_files.expect("function split should produce outputs");
            let helper = files.iter().find(|file| file.symbol.starts_with("fn:helper:")).unwrap();
            let main = files.iter().find(|file| file.symbol.starts_with("fn:main:")).unwrap();
            assert!(helper.path.starts_with("services/function_"));
            assert!(helper.path.ends_with(extension));
            assert!(main.path.starts_with("services/function_"));
            assert!(main.path.ends_with(extension));
        }

        let overridden = compile_function_split(
            "@folder(\"services\")\n@file(\"launch.py\")\nfn main() { }",
            Target::Python,
        );
        assert!(overridden.diagnostics.is_empty(), "unexpected diagnostics: {:?}", overridden.diagnostics);
        let files = overridden.generated_files.unwrap();
        assert!(files.iter().any(|file| file.symbol.starts_with("fn:main:") && file.path == "launch.py"));

        let single = compile("@folder(\"services\")\nfn main() { }");
        assert!(single.generated_source.is_none());
        assert!(single.diagnostics.iter().any(|diagnostic| diagnostic.code == "UC3002"));
    }

    #[test]
    fn target_directive_selects_backend_specific_function_implementations() {
        let source = "@target(python)\nfn greeting() -> String { return \"Python\"; }\n@target(javascript)\nfn greeting() -> String { return \"JavaScript\"; }\nfn main() { print(greeting()); }";
        let python = compile_for(source, Target::Python);
        assert!(python.diagnostics.is_empty(), "unexpected Python diagnostics: {:?}", python.diagnostics);
        let python = python.generated_source.unwrap();
        assert!(python.contains("Python"));
        assert!(!python.contains("JavaScript"));

        let javascript = compile_for(source, Target::JavaScript);
        assert!(javascript.diagnostics.is_empty(), "unexpected JavaScript diagnostics: {:?}", javascript.diagnostics);
        let javascript = javascript.generated_source.unwrap();
        assert!(javascript.contains("JavaScript"));
        assert!(!javascript.contains("Python"));

        let rust = compile_for(source, Target::Rust);
        assert!(rust.generated_source.is_none());
        assert!(rust.diagnostics.iter().any(|diagnostic| diagnostic.code == "UC2042"));

        let unsupported = compile_for("@target(php) fn main() { }", Target::Python);
        assert!(unsupported.generated_source.is_none());
        assert!(unsupported.diagnostics.iter().any(|diagnostic| diagnostic.code == "UC1115"));

        let split = compile_function_split(
            "@target(rust)\n@file(\"entry/main.rs\")\nfn main() { }",
            Target::Rust,
        );
        assert!(split.diagnostics.is_empty(), "unexpected split diagnostics: {:?}", split.diagnostics);
        assert!(split.generated_files.unwrap().iter().any(|file| file.symbol.starts_with("fn:main:") && file.path == "entry/main.rs"));
    }

    #[test]
    fn target_filtering_precedes_split_output_path_validation() {
        let source = "@target(python)\n@file(\"helper.py\")\nfn helper() -> Int { return 1; }\n@target(javascript)\n@file(\"../outside.cjs\")\nfn helper() -> Int { return 2; }\nfn main() { print(helper()); }";
        let python = compile_function_split(source, Target::Python);
        assert!(python.diagnostics.is_empty(), "unexpected Python diagnostics: {:?}", python.diagnostics);
        assert!(python.generated_files.unwrap().iter().any(|file| file.symbol.starts_with("fn:helper:") && file.path == "helper.py"));

        let javascript = compile_function_split(source, Target::JavaScript);
        assert!(javascript.generated_files.is_none());
        assert!(javascript.diagnostics.iter().any(|diagnostic| {
            diagnostic.code == "UC3001" && diagnostic.message.contains("not a normalized project-relative path")
        }));
    }

    #[test]
    fn file_directive_rejects_traversal_and_target_extension_mismatch() {
        for (path, target) in [
            ("../outside.py", Target::Python),
            ("service/greeting.py", Target::JavaScript),
            ("main.py", Target::Python),
            ("services/not-a-module.py", Target::Python),
            ("class/helper.py", Target::Python),
        ] {
            let source = format!("@file(\"{path}\")\nfn helper() {{ }}\nfn main() {{ helper(); }}");
            let split = compile_function_split(&source, target);
            assert!(split.generated_files.is_none());
            assert!(split.diagnostics.iter().any(|diagnostic| diagnostic.code == "UC3001"));
        }
        let duplicate = compile_function_split(
            "@file(\"Services/greet.py\") fn greet() { } @file(\"services/greet.py\") fn main() { greet(); }",
            Target::Python,
        );
        assert!(duplicate.generated_files.is_none());
        assert!(duplicate.diagnostics.iter().any(|diagnostic| diagnostic.code == "UC3001"));

        let invalid_folder = compile_function_split(
            "@folder(\"../outside\")\n@file(\"main.py\")\nfn main() { }",
            Target::Python,
        );
        assert!(invalid_folder.generated_files.is_none());
        assert!(invalid_folder.diagnostics.iter().any(|diagnostic| diagnostic.code == "UC3001"));
    }
}
