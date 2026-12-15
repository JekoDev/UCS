use std::{env, fs, path::{Path, PathBuf}, process};

use uc_core::{compile_for, diagnostic::{Diagnostic, Severity}, Target};
mod execute;
mod output;
use output::write_generated;
mod lsp;
mod agent;
mod project;
mod framework;
mod api_client;
mod sqlite;
mod reverse;
mod migrate;
mod plugin;

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn main() {
    let code = match run(env::args_os().skip(1).collect()) {
        Ok(code) => code,
        Err(message) => {
            eprintln!("uc: {message}");
            2
        }
    };
    process::exit(code);
}

fn run(args: Vec<std::ffi::OsString>) -> Result<i32, String> {
    if args.is_empty() || args[0] == "--help" || args[0] == "-h" {
        print_help();
        return Ok(0);
    }
    if args[0] == "--version" || args[0] == "-V" {
        println!("uc {VERSION}");
        return Ok(0);
    }
    let command = args[0].to_string_lossy();
    if command == "plugin" { return plugin::run(&args[1..]); }
    if command == "run" {
        return std::thread::Builder::new().stack_size(32 * 1024 * 1024)
            .spawn(move || project::launch(&args[1..], true))
            .map_err(|e| e.to_string())?.join().map_err(|_| "UC execution failed".to_owned())?;
    }
    if command == "debug-map" {
        return project::launch(&args[1..], false);
    }
    if command == "test" {
        return project::tests_command(&args[1..]);
    }
    if command == "fmt" {
        let mut path = None;
        let mut check = false;
        for arg in &args[1..] {
            if arg == "--check" { check = true; }
            else if path.is_none() && Path::new(arg).extension().is_some_and(|ext| ext.eq_ignore_ascii_case("uc")) {
                path = Some(Path::new(arg));
            } else { return Err("usage: uc fmt <file.uc> [--check]".into()); }
        }
        let path = path.ok_or("usage: uc fmt <file.uc> [--check]")?;
        let source = fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let edits = uc_core::format::edits(&source, "    ")?;
        if check {
            if !edits.is_empty() {
                eprintln!("Needs formatting: {}", path.display());
                return Ok(1);
            }
        } else {
            print!("{}", uc_core::format::apply(&source, &edits));
        }
        return Ok(0);
    }
    if command == "lsp" {
        if args.len() != 1 {
            return Err("uc lsp uses the standard input/output protocol and takes no arguments".to_owned());
        }
        return lsp::run();
    }
    if command == "mcp" {
        return agent::run_mcp(&args[1..]);
    }
    if command == "agent" {
        return agent::run(&args[1..]);
    }
    if command == "project" {
        return project::run(&args[1..]);
    }
    if command == "migrate" {
        return migrate::run(&args[1..]);
    }
    if command == "reverse" {
        return reverse::run(&args[1..]);
    }
    if command != "check" && command != "build" {
        return Err(format!("unknown command '{}'; use 'uc --help'", command));
    }
    let mut source_path: Option<PathBuf> = None;
    let mut output_path: Option<PathBuf> = None;
    let mut target = Target::Python;
    let mut force = false;
    let mut json = false;
    let mut index = 1;
    while index < args.len() {
        match args[index].to_string_lossy().as_ref() {
            "--output" | "-o" => {
                index += 1;
                let value = args.get(index).ok_or("--output requires a path")?;
                output_path = Some(PathBuf::from(value));
            }
            "--target" => {
                index += 1;
                let value = args.get(index).ok_or("--target requires python, javascript, or rust")?;
                let value = value.to_string_lossy();
                target = Target::parse(&value).ok_or_else(|| format!("unsupported target '{value}'; choose python, javascript, or rust"))?;
            }
            "--force" => force = true,
            "--json" => json = true,
            option if option.starts_with('-') => return Err(format!("unknown option '{option}'")),
            _ if source_path.is_none() => source_path = Some(PathBuf::from(&args[index])),
            _ => return Err("only one .uc input file is accepted in v0.1".to_owned()),
        }
        index += 1;
    }
    let source_path = source_path.ok_or("missing input .uc file")?;
    if command == "check" && (output_path.is_some() || force) {
        return Err("--output and --force apply only to 'build'".to_owned());
    }
    process_file(source_path, target, output_path, force, json, command == "check", None)
}

fn process_file(
    source_path: PathBuf, target: Target, output_path: Option<PathBuf>, force: bool,
    json: bool, check: bool, report_path: Option<&Path>,
) -> Result<i32, String> {
    if !source_path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("uc")) {
        return Err("input source must use the .uc extension".to_owned());
    }
    let source_bytes = fs::read(&source_path).map_err(|error| format!("cannot read {}: {error}", source_path.display()))?;
    let source = std::str::from_utf8(&source_bytes).map_err(|_| format!("{} is not valid UTF-8", source_path.display()))?;
    let result = compile_for(source, target);
    if json || !result.diagnostics.is_empty() {
        print_diagnostics(&source_path, &result.diagnostics, json);
    }
    if result.diagnostics.iter().any(|d| d.severity == Severity::Error) { return Ok(1); }
    if check {
        if !json { println!("UC check succeeded: {}", source_path.display()); }
        return Ok(0);
    }
    let generated = result.generated_source.ok_or("compiler produced no output despite a successful check")?;
    let output_path = output_path.unwrap_or_else(|| source_path.with_extension(target.extension()));
    let generated_path = write_generated(&source_path, &output_path, &output::SourceFingerprint::direct(&source_bytes), generated.as_bytes(), force, target)?;
    if let Some(path) = report_path {
        project::print_single_change(path, generated_path.change);
    } else if !json {
        println!("Generated {}", generated_path.path.display());
    }
    Ok(0)
}

fn print_help() {
    println!("Unified Code compiler {VERSION}\n\nUSAGE:\n    uc run <file.uc|uc.project> [--target python|javascript|rust] [--test NAME] [--steps N]\n    uc plugin init <id> | test <file|-> | lint <file|-> [uc.project] [--deny-warnings]\n    uc migrate <directory> --python <absolute-interpreter-path> [--models|--source]\n    uc debug-map <uc.project|file.uc> [--target python|javascript|rust] [--test NAME]\n    uc fmt <file.uc> [--check]\n    uc check <file.uc> [--target python|javascript|rust] [--json]\n    uc build <file.uc> [--target python|javascript|rust] [-o <file>] [--force] [--json]\n    uc test [uc.project|file.uc] (--list [--json] | --emit NAME) [--target python|javascript|rust]\n    uc project sqlite-python [uc.project] [-o uc_db.py [--reviewed-stdin] | --check uc_db.py]\n    uc project sqlite-schema [uc.project] [-o schema.sql [--reviewed-stdin] | --check schema.sql]\n    uc project openapi [uc.project] [-o openapi.json [--reviewed-stdin] | --check openapi.json]\n    uc project typescript-models [uc.project] [-o models.d.ts [--reviewed-stdin] | --check models.d.ts]\n    uc project api-client [uc.project] [-o client.ts [--reviewed-stdin] | --check client.ts]\n    uc project framework-plan <flask|fastapi> [uc.project] [--json [--review]]\n    uc project framework-switch <flask|fastapi> [uc.project] --reviewed-stdin --accept <file> ... [--json]\n    uc project init <directory> [--framework flask|fastapi [--template catalog]] [--target python|javascript|rust] [--targets python,javascript,rust] [--split single|function] [--source-root path] [--exclude source.uc ...]\n    uc project sources [uc.project] --json\n    uc project plan [uc.project] [--json]\n    uc project build [uc.project] [--reverse-baseline] [--force] [--json | --report]\n    uc reverse preview <source.uc> <generated.py|generated.js|generated.rs> [--json]\n    uc reverse apply <source.uc> <generated.py|generated.js|generated.rs> --accept [--json]\n    uc reverse undo <source.uc> <generated.py|generated.js|generated.rs> [--json]\n    uc reverse preview <uc.project> <project-relative-output> [--json]\n    uc reverse apply <uc.project> <project-relative-output> [--reviewed-stdin] --accept <source/path> [--accept <source/path> ...] [--json]\n    uc reverse preview-finish <uc.project> [--json]\n    uc reverse finish <uc.project> --reviewed-stdin --accept <project-relative-output> [--json]\n    uc reverse preview-undo <uc.project> [--json]\n    uc reverse undo <uc.project> <project-relative-output> [--reviewed-stdin] --accept <source/path> [--accept <source/path> ...] [--json]\n    uc agent preview <proposal.json> [--project uc.project] [--json]\n    uc agent apply <proposal.json> --accept <source/path> [--accept <source/path> ...] [--project uc.project]\n    uc agent undo --accept <source/path> [--accept <source/path> ...] [--project uc.project]\n    uc agent audit [--project uc.project] [--json]\n    uc lsp\n    uc mcp [uc.project]\n\nCOMMANDS:\n    run     Execute checked UC directly without generating target code.\n    debug-map  Print a standalone program and statement offsets as JSON without running it.\n    fmt     Print formatted UC to stdout, or check layout without writing.\n    check   Parse and validate a UC source file against the current language subset.\n    build   Generate standalone Python 3, JavaScript, or Rust source.\n    test    List checked @test functions or print one standalone test program without running it.\n    project Create a scaffold, list resolved source inputs, preview outputs, or build a project.\n    reverse Preview, explicitly apply, or undo mapped Python, JavaScript or Rust edits.\n    agent   Preview, apply, undo, or review the audit history for an agent proposal.\n    lsp     Serve UC diagnostics over Language Server Protocol on stdin/stdout.\n    mcp     Serve read-only UC project tools over MCP stdio.\n\nGeneration never runs the generated program. Each output gets a .ucmanifest sidecar. Direct Python, JavaScript and Rust single-file builds record local UC and generated-code baselines for reverse preview. Reverse apply requires --accept and creates a .ucundo checkpoint; undo refuses if UC, generated output, or its manifest changed after apply. Unmanaged files and edited generated files are preserved unless --force is supplied for that exact output path.");
}

fn print_diagnostics(path: &Path, diagnostics: &[Diagnostic], json: bool) {
    if json {
        if diagnostics.is_empty() {
            println!("[]");
            return;
        }
        println!("[");
        for (index, diagnostic) in diagnostics.iter().enumerate() {
            let comma = if index + 1 == diagnostics.len() { "" } else { "," };
            println!("  {{\"code\":\"{}\",\"severity\":\"{}\",\"message\":\"{}\",\"line\":{},\"column\":{},\"path\":\"{}\"}}{}",
                json_escape(diagnostic.code), severity_name(diagnostic.severity), json_escape(&diagnostic.message),
                diagnostic.span.start.line, diagnostic.span.start.column, json_escape(&path.to_string_lossy()), comma);
        }
        println!("]");
    } else {
        for diagnostic in diagnostics {
            eprintln!("{}:{}:{}: {}[{}]: {}", path.display(), diagnostic.span.start.line, diagnostic.span.start.column,
                severity_name(diagnostic.severity), diagnostic.code, diagnostic.message);
        }
    }
}

fn severity_name(severity: Severity) -> &'static str { match severity { Severity::Error => "error", Severity::Warning => "warning" } }

fn json_escape(value: &str) -> String {
    let mut out = String::new();
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if ch.is_control() => out.push_str(&format!("\\u{:04x}", ch as u32)),
            ch => out.push(ch),
        }
    }
    out
}

