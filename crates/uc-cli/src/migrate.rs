use serde_json::{json, Value};
use std::{ffi::OsString, io::Write, path::Path, process::{Command, Stdio}};
use uc_core::{compile_for, Target};

pub fn run(args: &[OsString]) -> Result<i32, String> {
    let usage = "usage: uc migrate <directory> --python <absolute-interpreter-path> [--models|--source]";
    if !(args.len() == 3 || args.len() == 4 && (args[3] == "--models" || args[3] == "--source")) || args[1] != "--python" {
        return Err(usage.into());
    }
    let python = Path::new(&args[2]);
    if !python.is_absolute() || !python.is_file() {
        return Err("select a trusted Python executable by absolute path".into());
    }
    let root = Path::new(&args[0]).canonicalize().map_err(|_| "cannot resolve project directory")?;
    if !root.is_dir() {
        return Err("expected a project directory".into());
    }
    // Feed the embedded analyzer over stdin to keep large scripts and long
    // project paths below Windows' command line length limit.
    let mut child = Command::new(python)
        .args(["-I", "-S", "-B", "-"])
        .arg(root)
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot start Python: {e}"))?;
    let sent = child.stdin.take().ok_or("missing analyzer input")?
        .write_all(include_bytes!("migrate.py"));
    let output = child.wait_with_output().map_err(|e| format!("cannot read Python report: {e}"))?;
    sent.map_err(|e| format!("cannot send project analyzer: {e}"))?;
    if !output.status.success() {
        return Err("analysis failed; check Python 3.9+, directory access and scan limits".into());
    }
    let mut report: Value = serde_json::from_slice(&output.stdout)
        .map_err(|_| "invalid scanner response")?;
    let models = report["models"].take();
    let functions = report["functions"].take();
    let helpers = report["helpers"].take();
    let helpers = helpers.as_array().ok_or("missing scanner helpers")?;
    let models = models.as_array().ok_or("missing scanner models")?;
    let functions = functions.as_array().ok_or("missing scanner functions")?;
    let mut errors = Vec::new();
    let schema = checked_source(models, &mut errors)?;
    let source = if functions.is_empty() {
        schema.clone()
    } else if errors.is_empty() {
        let combined = models.iter().chain(functions).chain(helpers).cloned().collect::<Vec<_>>();
        checked_source(&combined, &mut errors)?
    } else { None };
    match args.get(3) {
        Some(flag) if flag == "--models" => print!("{}", schema.ok_or("no validated model set; review the migration report")?),
        Some(_) => print!("{}", source.ok_or("no validated source; review the migration report")?),
        None => {
            report["models"] = json!(schema);
            report["functionCount"] = json!(functions.len());
            report["helperCount"] = json!(helpers.len());
            report["source"] = json!(source);
            report["diagnostics"] = json!(errors);
            println!("{}", serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?);
        }
    }
    Ok(0)
}

fn checked_source(items: &[Value], errors: &mut Vec<Value>) -> Result<Option<String>, String> {
    if items.is_empty() { return Ok(None); }
    let source = items.iter().map(|m| m.as_str().ok_or("invalid declaration"))
        .collect::<Result<Vec<_>, _>>()?.join("\n\n") + "\n";
    if items.len() > 128 || source.len() > 131072 {
        errors.push(json!({"message":"source exceeds review limits"}));
        return Ok(None);
    }
    let program = format!("{source}\nfn main() {{}}\n");
    for target in [Target::Python, Target::JavaScript, Target::Rust] {
        let result = compile_for(&program, target);
        if result.generated_source.is_none() {
            for diagnostic in result.diagnostics.iter().take(20) {
                errors.push(json!({"target":target.name(), "code":diagnostic.code,
                    "line":diagnostic.span.start.line, "message":diagnostic.message}));
            }
            if errors.is_empty() {
                return Err("migration validation failed".into());
            }
        }
    }
    Ok(errors.is_empty().then_some(source))
}
