use serde_json::{json, Value};
use std::{ffi::OsString, path::Path, process::{Command, Stdio}};
use uc_core::{compile_for, Target};

pub fn run(args: &[OsString]) -> Result<i32, String> {
    let usage = "usage: uc migrate <directory> --python <absolute-interpreter-path> [--models]";
    if !(args.len() == 3 || args.len() == 4 && args[3] == "--models") || args[1] != "--python" {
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
    let output = Command::new(python)
        .args(["-I", "-S", "-B", "-c", include_str!("migrate.py")])
        .arg(root)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("cannot start Python: {e}"))?;
    if !output.status.success() {
        return Err("analysis failed; check Python 3.9+, directory access and scan limits".into());
    }
    let mut report: Value = serde_json::from_slice(&output.stdout)
        .map_err(|_| "invalid scanner response")?;
    let models = report["models"].take();
    let items = models.as_array().ok_or("missing scanner models")?;
    let mut errors = Vec::new();
    let mut candidate = None;
    if !items.is_empty() {
        let source = items.iter().map(|m| m.as_str().ok_or("invalid schema"))
            .collect::<Result<Vec<_>, _>>()?.join("\n\n") + "\n";
        if items.len() > 128 || source.len() > 131072 {
            errors.push(json!({"message":"schema exceeds review limits"}));
        } else {
            let program = format!("{source}\nfn main() {{}}\n");
            for target in [Target::Python, Target::JavaScript, Target::Rust] {
                let result = compile_for(&program, target);
                if result.generated_source.is_none() {
                    for diagnostic in result.diagnostics.iter().take(20) {
                        errors.push(json!({"target":target.name(), "code":diagnostic.code,
                            "line":diagnostic.span.start.line, "message":diagnostic.message}));
                    }
                    if errors.is_empty() {
                        return Err("schema validation failed".into());
                    }
                }
            }
            if errors.is_empty() {
                candidate = Some(source);
            }
        }
    }
    if args.len() == 4 {
        let source = candidate.ok_or("no validated model set; review the migration report")?;
        print!("{source}");
    } else {
        report["models"] = json!(candidate);
        report["diagnostics"] = json!(errors);
        println!("{}", serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?);
    }
    Ok(0)
}
