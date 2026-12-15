#[path = "../../test_python.rs"]
mod test_python;

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
};

static NEXT: AtomicUsize = AtomicUsize::new(0);

fn sandbox() -> PathBuf {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock is after Unix epoch")
        .as_nanos();
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("CLI crate is nested under the workspace root")
        .to_path_buf();
    let path = workspace.join("target").join(format!(
        "uc_cli_test_{}_{}_{}",
        std::process::id(),
        nonce,
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&path).expect("create test directory");
    path
}

fn invoke(directory: &PathBuf, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_uc"))
        .args(args)
        .current_dir(directory)
        .output()
        .expect("run uc CLI")
}

#[test]
fn test_inventory_respects_project_targets_and_reports_local_positions_without_writes() {
    let root = sandbox();
    fs::create_dir(root.join("src")).unwrap();
    fs::write(root.join("uc.project"), "UC-PROJECT 5\ntarget=python\ntargets=python,javascript,rust\nsourceRoot=src\noutput=build\nsplit=function\n").unwrap();
    fs::write(root.join("src/main.uc"), "fn main() { print(0); }\nfn ordinary() {}\n").unwrap();
    fs::write(root.join("src/tests.uc"), "// 🌿\r\n@test fn shared() { assert(true); }\r\n@target(rust) @test @file(\"only.rs\") fn specific() {}\n").unwrap();
    let before = snapshot_tree(&root);
    let out = invoke(&root, &["test", "--list", "--json"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let cases = report["tests"].as_array().unwrap();
    assert_eq!(cases.len(), 4);
    assert_eq!(cases[0]["path"], "src/tests.uc");
    assert_eq!(cases[0]["line"], 2);
    assert_eq!(cases[0]["column"], 10);
    assert_eq!(cases[3]["name"], "specific");
    assert_eq!(cases[3]["target"], "rust");
    for args in [vec!["test","--emit","shared"], vec!["test","--target","rust","--emit","ordinary"],
        vec!["test","--target","python","--emit","specific"], vec!["test","--list","--emit","shared"]] {
        let out = invoke(&root, &args);
        assert!(!out.status.success());
        assert!(out.stdout.is_empty());
    }
    assert!(invoke(&root, &["test","--target","rust","--emit","specific"]).status.success());
    assert_eq!(snapshot_tree(&root), before);
}

#[test]
fn debug_snapshot_maps_each_target_and_refuses_invalid_launches_without_writes() {
    let root = sandbox();
    let source = "fn main() { /* 🌱 */ print(11); }\r\n@test fn failure() { assert(false); }\r\n";
    fs::write(root.join("main.uc"), source).unwrap();
    fs::write(root.join("bad.uc"), "fn main() { invalid(); }").unwrap();
    let before = snapshot_tree(&root);
    for target in ["python", "javascript", "rust"] {
        let out = invoke(&root, &["debug-map", "main.uc", "--target", target, "--test", "failure"]);
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let data: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(data["sources"][0]["text"], source);
        assert_eq!(data["target"], target);
        let emitted = invoke(&root, &["test","main.uc","--target",target,"--emit","failure"]);
        let program = data["program"].as_str().unwrap();
        assert_eq!(program.as_bytes(), emitted.stdout);
        for needle in ["print(11)", "assert(false)"] {
            let pos = source.find(needle).unwrap();
            let mark = data["marks"].as_array().unwrap().iter().find(|m| m[1] == pos).unwrap();
            let native = mark[0].as_u64().unwrap() as usize;
            assert!(program[..native].ends_with('\n'));
            assert!(program[native..].lines().next().unwrap().contains(if needle.starts_with("assert") { "assert" } else { "11" }));
        }
    }
    for args in [vec!["debug-map","bad.uc"], vec!["debug-map","main.uc","--test","main"],
        vec!["debug-map","main.uc","--target","bad"]] {
        let out = invoke(&root, &args);
        assert!(!out.status.success());
        assert!(out.stdout.is_empty());
    }
    assert_eq!(before, snapshot_tree(&root));
}

#[test]
fn invalid_test_declarations_never_emit_code() {
    let root = sandbox();
    for (source, code) in [
        ("@test fn main() {}", "UC2077"),
        ("fn main() {} @test fn wrong(a:Int) {}", "UC2077"),
        ("fn main() {} @test fn wrong() -> Int { return 1; }", "UC2077"),
        ("fn main() {} @test @test fn wrong() {}", "UC1118"),
        ("fn main() {} @test", "UC1118"),
    ] {
        fs::write(root.join("bad.uc"), source).unwrap();
        let out = invoke(&root, &["test","bad.uc","--list","--json"]);
        assert_eq!(out.status.code(), Some(1));
        let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(report["tests"], serde_json::json!([]));
        assert_eq!(report["diagnostics"][0]["code"], code);
        let out = invoke(&root, &["test","bad.uc","--emit","wrong"]);
        assert_eq!(out.status.code(), Some(1));
        assert!(out.stdout.is_empty());
    }
}

#[test]
fn selected_test_launcher_preserves_main_and_traps_on_all_targets() {
    let root = sandbox();
    let source = r#"fn main() { print("app"); }
@test fn success() -> Unit { assert(true); print("pass"); }
@test fn failure() { assert(false, "expected failure"); }
"#;
    fs::write(root.join("app.uc"), source).unwrap();
    let formatted = invoke(&root, &["fmt","app.uc"]);
    assert!(formatted.status.success());
    assert!(String::from_utf8_lossy(&formatted.stdout).contains("@test\nfn success() -> Unit {"));
    for (target, ext) in [("python","py"),("javascript","js"),("rust","rs")] {
        for case in ["success", "failure", "main"] {
            let script = root.join(format!("case.{ext}"));
            if case == "main" {
                let built = invoke(&root, &["build","app.uc","--target",target,"-o",script.to_str().unwrap(),"--force"]);
                assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
            } else {
                let emitted = invoke(&root, &["test","app.uc","--target",target,"--emit",case]);
                assert!(emitted.status.success(), "{}", String::from_utf8_lossy(&emitted.stderr));
                fs::write(&script, emitted.stdout).unwrap();
            }
            let result = match target {
                "python" => Command::new(test_python::python_command().expect("Python 3 required")).arg("-I").arg(&script).output(),
                "javascript" => Command::new("node").arg(&script).output(),
                _ => {
                    let exe = root.join(format!("run-{}{}", case, std::env::consts::EXE_SUFFIX));
                    let compiled = Command::new("rustc").args(["--edition=2021","-O"]).arg(&script).arg("-o").arg(&exe).output().unwrap();
                    assert!(compiled.status.success(), "{}", String::from_utf8_lossy(&compiled.stderr));
                    Command::new(exe).output()
                }
            }.unwrap();
            if case == "failure" {
                assert!(!result.status.success());
                assert!(result.stdout.is_empty());
                assert!(String::from_utf8_lossy(&result.stderr).contains("UC assertion failed: expected failure"));
            } else {
                assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
                assert_eq!(String::from_utf8_lossy(&result.stdout).trim(), if case == "main" { "app" } else { "pass" });
            }
        }
    }
}

fn snapshot_tree(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    fn collect(root: &Path, directory: &Path, files: &mut Vec<(PathBuf, Vec<u8>)>) {
        for entry in fs::read_dir(directory).expect("read generated output directory") {
            let entry = entry.expect("read generated output entry");
            let path = entry.path();
            if entry.file_type().expect("read generated output file type").is_dir() {
                collect(root, &path, files);
            } else {
                files.push((
                    path.strip_prefix(root).expect("generated path is beneath output root").to_path_buf(),
                    fs::read(path).expect("read generated output bytes"),
                ));
            }
        }
    }

    let mut files = Vec::new();
    collect(root, root, &mut files);
    files.sort_by(|left, right| left.0.cmp(&right.0));
    files
}

#[cfg(unix)]
fn create_test_file_symlink(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

#[cfg(windows)]
fn create_test_file_symlink(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::windows::fs::symlink_file(target, link)
}

#[cfg(unix)]
fn create_test_directory_symlink(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

#[cfg(windows)]
fn create_test_directory_symlink(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::windows::fs::symlink_dir(target, link)
}

#[test]
fn fmt_checks_and_prints_without_mutating_sources() {
    let directory = sandbox();
    let path = directory.join("demo.uc");
    fs::write(&path, "fn main(){print(1);}").unwrap();
    let before = snapshot_tree(&directory);
    let check = invoke(&directory, &["fmt", "demo.uc", "--check"]);
    assert_eq!(check.status.code(), Some(1));
    let result = invoke(&directory, &["fmt", "demo.uc"]);
    assert!(result.status.success());
    assert_eq!(result.stdout, b"fn main() {\n    print(1);\n}\n");
    assert_eq!(snapshot_tree(&directory), before);
    fs::write(&path, result.stdout).unwrap();
    assert!(invoke(&directory, &["fmt", "--check", "demo.uc"]).status.success());
    fs::write(&path, "fn main(").unwrap();
    let invalid = invoke(&directory, &["fmt", "demo.uc"]);
    assert!(!invalid.status.success() && invalid.stdout.is_empty());
}

#[test]
fn check_command_reports_valid_and_invalid_sources() {
    let directory = sandbox();
    fs::write(directory.join("good.uc"), "fn main() { print(\"ok\"); }").unwrap();
    fs::write(directory.join("bad.uc"), "fn main() { print(unknown); }").unwrap();

    let good = invoke(&directory, &["check", "good.uc", "--json"]);
    assert!(good.status.success());
    assert_eq!(String::from_utf8_lossy(&good.stdout).trim(), "[]");

    let bad = invoke(&directory, &["check", "bad.uc", "--json"]);
    assert_eq!(bad.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&bad.stdout).contains("UC2031"));
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn mcp_stdio_process_exposes_read_only_project_tools() {
    let directory = sandbox();
    fs::create_dir_all(directory.join("src")).unwrap();
    fs::write(
        directory.join("uc.project"),
        "UC-PROJECT 1\ntarget=python\nsource=src/main.uc\noutput=build/main.py\n",
    ).unwrap();
    fs::write(directory.join("src/main.uc"), "fn main() { print(\"agent\"); }\n").unwrap();
    let before = snapshot_tree(&directory);
    let metadata = serde_json::json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {},
        "io.modelcontextprotocol/clientInfo": {"name": "uc-cli-test", "version": "1.0"}
    });
    let requests = [
        serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "server/discover", "params": {"_meta": metadata.clone()}}),
        serde_json::json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {"_meta": metadata.clone()}}),
        serde_json::json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "project.inspect", "arguments": {}, "_meta": metadata.clone()}}),
        serde_json::json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": "file.inspect", "arguments": {"path": "src/main.uc"}, "_meta": metadata.clone()}}),
        serde_json::json!({"jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": {"name": "compiler.validate", "arguments": {}, "_meta": metadata.clone()}}),
        serde_json::json!({"jsonrpc": "2.0", "id": 6, "method": "tools/call", "params": {"name": "project.symbols", "arguments": {}, "_meta": metadata.clone()}}),
        serde_json::json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": {"name": "symbol.search", "arguments": {"query": "main", "kind": "function", "path": "src/main.uc", "target": "python"}, "_meta": metadata.clone()}}),
        serde_json::json!({"jsonrpc": "2.0", "id": 8, "method": "tools/call", "params": {"name": "symbol.inspect", "arguments": {"symbolId": "18446744073709551615", "target": "python"}, "_meta": metadata.clone()}}),
        serde_json::json!({"jsonrpc": "2.0", "id": 9, "method": "tools/call", "params": {"name": "symbol.rename", "arguments": {"symbolId": "18446744073709551615", "newName": "renamed"}, "_meta": metadata.clone()}}),
        serde_json::json!({"jsonrpc": "2.0", "id": 10, "method": "tools/call", "params": {"name": "function.create", "arguments": {"path": "src/main.uc", "source": "fn extra() {}"}, "_meta": metadata.clone()}}),
        serde_json::json!({"jsonrpc": "2.0", "id": 11, "method": "tools/call", "params": {"name": "function.delete", "arguments": {"functionId": "18446744073709551615"}, "_meta": metadata.clone()}}),
        serde_json::json!({"jsonrpc": "2.0", "id": 12, "method": "tools/call", "params": {"name": "function.update", "arguments": {"functionId": "18446744073709551615", "source": "fn missing() {}"}, "_meta": metadata.clone()}}),
    ];
    let mut child = Command::new(env!("CARGO_BIN_EXE_uc"))
        .args(["mcp", "uc.project"])
        .current_dir(&directory)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start MCP server process");
    {
        let stdin = child.stdin.as_mut().unwrap();
        for request in &requests {
            stdin.write_all(&serde_json::to_vec(request).unwrap()).unwrap();
            stdin.write_all(b"\n").unwrap();
        }
    }
    drop(child.stdin.take());
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let lines = String::from_utf8(output.stdout).unwrap().lines().map(str::to_owned).collect::<Vec<_>>();
    assert_eq!(lines.len(), requests.len());
    let responses = lines.iter().map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap()).collect::<Vec<_>>();
    assert_eq!(responses[0]["result"]["supportedVersions"][0], "2026-07-28");
    assert_eq!(responses[1]["result"]["tools"].as_array().unwrap().len(), 10);
    assert_eq!(responses[2]["result"]["structuredContent"]["schemaVersion"], "uc.agent.project/1");
    assert!(responses[3]["result"]["structuredContent"]["contents"].as_str().unwrap().contains("agent"));
    assert_eq!(responses[4]["result"]["structuredContent"]["valid"], true);
    assert_eq!(responses[5]["result"]["structuredContent"]["schemaVersion"], "uc.agent.symbols/1");
    assert_eq!(responses[5]["result"]["structuredContent"]["targets"][0]["symbols"][0]["kind"], "function");
    assert_eq!(responses[6]["result"]["structuredContent"]["schemaVersion"], "uc.agent.search/1");
    assert_eq!(responses[6]["result"]["structuredContent"]["targets"][0]["matchCount"], 1);
    assert_eq!(responses[6]["result"]["structuredContent"]["targets"][0]["matches"][0]["name"], "main");
    assert_eq!(responses[7]["result"]["structuredContent"]["schemaVersion"], "uc.agent.symbol-inspect/1");
    assert_eq!(responses[8]["result"]["structuredContent"]["schemaVersion"], "uc.agent.rename/1");
    assert_eq!(responses[8]["result"]["structuredContent"]["found"], false);
    assert_eq!(responses[8]["result"]["structuredContent"]["writes"], false);
    assert_eq!(responses[9]["result"]["structuredContent"]["schemaVersion"], "uc.agent.function-create/1");
    assert_eq!(responses[9]["result"]["structuredContent"]["functionName"], "extra");
    assert_eq!(responses[9]["result"]["structuredContent"]["valid"], true);
    assert_eq!(responses[9]["result"]["structuredContent"]["writes"], false);
    assert_eq!(responses[10]["result"]["structuredContent"]["schemaVersion"], "uc.agent.function-delete/1");
    assert_eq!(responses[10]["result"]["structuredContent"]["found"], false);
    assert_eq!(responses[10]["result"]["structuredContent"]["writes"], false);
    assert_eq!(responses[11]["result"]["structuredContent"]["schemaVersion"], "uc.agent.function-update/1");
    assert_eq!(responses[11]["result"]["structuredContent"]["found"], false);
    assert_eq!(responses[11]["result"]["structuredContent"]["writes"], false);
    assert_eq!(snapshot_tree(&directory), before, "read-only MCP calls must not create or modify files");
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn build_refuses_existing_output_and_force_replaces_only_that_file() {
    let directory = sandbox();
    fs::write(directory.join("app.uc"), "fn main() { print(\"generated\"); }").unwrap();
    let output_path = directory.join("app.py");
    let manifest_path = directory.join("app.py.ucmanifest");

    let first = invoke(&directory, &["build", "app.uc", "-o", "app.py"]);
    assert!(first.status.success(), "{}", String::from_utf8_lossy(&first.stderr));
    let first_contents = fs::read_to_string(&output_path).unwrap();
    let first_manifest = fs::read_to_string(&manifest_path).unwrap();
    assert!(first_contents.contains("generated"));
    assert!(first_manifest.starts_with("UC-GENERATED-MANIFEST 2\n"));
    assert!(first_manifest.contains("target=python\n"));

    let unchanged = invoke(&directory, &["build", "app.uc", "-o", "app.py"]);
    assert!(unchanged.status.success(), "{}", String::from_utf8_lossy(&unchanged.stderr));
    assert_eq!(fs::read_to_string(&output_path).unwrap(), first_contents);
    assert_eq!(fs::read_to_string(&manifest_path).unwrap(), first_manifest);

    fs::write(&output_path, "manual edit\n").unwrap();
    fs::write(directory.join("app.uc"), "fn main() { print(\"updated\"); }").unwrap();
    let refused = invoke(&directory, &["build", "app.uc", "-o", "app.py"]);
    assert_eq!(refused.status.code(), Some(2));
    assert_eq!(fs::read_to_string(&output_path).unwrap(), "manual edit\n");
    assert_eq!(fs::read_to_string(&manifest_path).unwrap(), first_manifest);

    let replaced = invoke(&directory, &["build", "app.uc", "-o", "app.py", "--force"]);
    assert!(replaced.status.success(), "{}", String::from_utf8_lossy(&replaced.stderr));
    assert!(fs::read_to_string(&output_path).unwrap().contains("updated"));
    let updated_manifest = fs::read_to_string(&manifest_path).unwrap();
    assert_ne!(updated_manifest, first_manifest);
    assert!(updated_manifest.contains("output_fnv1a64="));
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn invalid_source_never_creates_output() {
    let directory = sandbox();
    fs::write(directory.join("bad.uc"), "fn main() { let x: Int = true; }").unwrap();
    let result = invoke(&directory, &["build", "bad.uc", "-o", "bad.py"]);
    assert_eq!(result.status.code(), Some(1));
    assert!(!directory.join("bad.py").exists());
    assert!(!directory.join("bad.py.ucmanifest").exists());
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn malformed_manifest_is_preserved_until_force_is_explicit() {
    let directory = sandbox();
    fs::write(directory.join("app.uc"), "fn main() { print(\"ok\"); }").unwrap();
    let first = invoke(&directory, &["build", "app.uc", "-o", "app.py"]);
    assert!(first.status.success(), "{}", String::from_utf8_lossy(&first.stderr));

    let output_path = directory.join("app.py");
    let manifest_path = directory.join("app.py.ucmanifest");
    let original_output = fs::read(&output_path).unwrap();
    let corrupt_manifest = b"not a UC manifest\n";
    fs::write(&manifest_path, corrupt_manifest).unwrap();

    let refused = invoke(&directory, &["build", "app.uc", "-o", "app.py"]);
    assert_eq!(refused.status.code(), Some(2));
    assert_eq!(fs::read(&output_path).unwrap(), original_output);
    assert_eq!(fs::read(&manifest_path).unwrap(), corrupt_manifest);

    let forced = invoke(&directory, &["build", "app.uc", "-o", "app.py", "--force"]);
    assert!(forced.status.success(), "{}", String::from_utf8_lossy(&forced.stderr));
    assert!(fs::read_to_string(&manifest_path).unwrap().starts_with("UC-GENERATED-MANIFEST 2\n"));
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn reverse_preview_classifies_baseline_drift_without_writing() {
    let directory = sandbox();
    let source_path = directory.join("app.uc");
    let native_path = directory.join("app.py");
    let original_source = b"// retain UC formatting\nfn main() { print(\"baseline\"); }\n";
    fs::write(&source_path, original_source).unwrap();
    let built = invoke(&directory, &["build", "app.uc", "-o", "app.py"]);
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));

    let original_native = fs::read(&native_path).unwrap();
    let original_manifest = fs::read(directory.join("app.py.ucmanifest")).unwrap();
    let clean = invoke(&directory, &["reverse", "preview", "app.uc", "app.py", "--json"]);
    assert!(clean.status.success(), "{}", String::from_utf8_lossy(&clean.stderr));
    assert!(String::from_utf8_lossy(&clean.stdout).contains("\"state\":\"clean\""));
    assert!(String::from_utf8_lossy(&clean.stdout).contains("\"writes\":false"));
    assert_eq!(fs::read(&source_path).unwrap(), original_source);
    let baseline_native = fs::read(&native_path).unwrap();
    assert_eq!(baseline_native, original_native);
    assert_eq!(fs::read(directory.join("app.py.ucmanifest")).unwrap(), original_manifest);

    fs::write(&native_path, b"# native edit\n").unwrap();
    let native_changed = invoke(&directory, &["reverse", "preview", "app.uc", "app.py", "--json"]);
    assert!(native_changed.status.success(), "{}", String::from_utf8_lossy(&native_changed.stderr));
    let native_result = String::from_utf8_lossy(&native_changed.stdout);
    assert!(native_result.contains("\"state\":\"native_changed\""));
    assert!(native_result.contains("\"source_changed\":false"));
    assert!(native_result.contains("\"native_changed\":true"));
    fs::write(&native_path, baseline_native).unwrap();

    fs::write(&source_path, "fn main() { print(\"uc edit\"); }\n").unwrap();
    let uc_changed = invoke(&directory, &["reverse", "preview", "app.uc", "app.py", "--json"]);
    assert!(uc_changed.status.success(), "{}", String::from_utf8_lossy(&uc_changed.stderr));
    let uc_result = String::from_utf8_lossy(&uc_changed.stdout);
    assert!(uc_result.contains("\"state\":\"uc_changed\""));
    assert!(uc_result.contains("\"source_changed\":true"));
    assert!(uc_result.contains("\"native_changed\":false"));

    let native_before_preview = fs::read(&native_path).unwrap();
    fs::write(&native_path, b"# native edit\n").unwrap();
    let native_after_edit = fs::read(&native_path).unwrap();
    let both_changed = invoke(&directory, &["reverse", "preview", "app.uc", "app.py", "--json"]);
    assert!(both_changed.status.success(), "{}", String::from_utf8_lossy(&both_changed.stderr));
    let both_result = String::from_utf8_lossy(&both_changed.stdout);
    assert!(both_result.contains("\"state\":\"both_changed\""));
    assert!(both_result.contains("\"writes\":false"));
    assert_eq!(fs::read(&source_path).unwrap(), b"fn main() { print(\"uc edit\"); }\n");
    assert_eq!(fs::read(&native_path).unwrap(), native_after_edit);
    assert_ne!(native_before_preview, native_after_edit);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn reverse_preview_proposes_supported_python_print_edit_and_reports_overlap() {
    let directory = sandbox();
    let source_path = directory.join("app.uc");
    let native_path = directory.join("app.py");
    let original_source = "// preserve this comment\nfn helper() { print(\"helper\"); }\nfn main() { print(\"old\"); }\n";
    fs::write(&source_path, original_source).unwrap();
    let built = invoke(&directory, &["build", "app.uc", "-o", "app.py"]);
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));

    let generated = fs::read_to_string(&native_path).unwrap();
    let edited_native = generated.replace("_uc_print(\"old\")", "_uc_print(\"native\")");
    assert_ne!(generated, edited_native);
    fs::write(&native_path, edited_native).unwrap();

    let unchanged_uc_proposal = invoke(&directory, &["reverse", "preview", "app.uc", "app.py", "--json"]);
    assert!(unchanged_uc_proposal.status.success(), "{}", String::from_utf8_lossy(&unchanged_uc_proposal.stderr));
    let unchanged_uc_json = String::from_utf8_lossy(&unchanged_uc_proposal.stdout);
    assert!(unchanged_uc_json.contains("\"proposal_available\":true"));
    assert!(unchanged_uc_json.contains("fn main() { print(\\\"native\\\"); }"));

    let uc_with_independent_edit = "// preserve this comment\nfn helper() { print(\"helper UC\"); }\nfn main() { print(\"old\"); }\n";
    fs::write(&source_path, uc_with_independent_edit).unwrap();

    let proposal = invoke(&directory, &["reverse", "preview", "app.uc", "app.py", "--json"]);
    assert!(proposal.status.success(), "{}", String::from_utf8_lossy(&proposal.stderr));
    let proposal_json = String::from_utf8_lossy(&proposal.stdout);
    assert!(proposal_json.contains("\"state\":\"both_changed\""));
    assert!(proposal_json.contains("\"proposal_available\":true"));
    assert!(proposal_json.contains("helper UC"));
    assert!(proposal_json.contains("native"));
    assert!(proposal_json.contains("preserve this comment"));
    assert!(proposal_json.contains("\"writes\":false"));
    assert_eq!(fs::read_to_string(&source_path).unwrap(), uc_with_independent_edit);

    let overlapping_uc = "// preserve this comment\nfn helper() { print(\"helper UC\"); }\nfn main() { print(\"uc edit\"); }\n";
    fs::write(&source_path, overlapping_uc).unwrap();
    let conflict = invoke(&directory, &["reverse", "preview", "app.uc", "app.py", "--json"]);
    assert!(conflict.status.success(), "{}", String::from_utf8_lossy(&conflict.stderr));
    let conflict_json = String::from_utf8_lossy(&conflict.stdout);
    assert!(conflict_json.contains("\"proposal_available\":false"));
    assert!(conflict_json.contains("changed the same print literal differently"));
    let conflict_value: serde_json::Value = serde_json::from_slice(&conflict.stdout).unwrap();
    let conflicts = conflict_value["conflicts"].as_array().unwrap();
    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0]["function"], "main");
    assert_eq!(conflicts[0]["source_line"], 3);
    assert_eq!(conflicts[0]["baseline_uc_literal"], "\"old\"");
    assert_eq!(conflicts[0]["current_uc_literal"], "\"uc edit\"");
    assert_eq!(conflicts[0]["native_proposed_uc_literal"], "\"native\"");
    assert_eq!(fs::read_to_string(&source_path).unwrap(), overlapping_uc);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn reverse_preview_merges_independent_print_edits_within_one_function() {
    let directory = sandbox();
    let source_path = directory.join("app.uc");
    let native_path = directory.join("app.py");
    let original_source = "fn main() { print(\"first\"); print(\"target\"); }\n";
    fs::write(&source_path, original_source).unwrap();
    let built = invoke(&directory, &["build", "app.uc", "-o", "app.py"]);
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));

    let generated = fs::read_to_string(&native_path).unwrap();
    let edited_native = generated.replace("_uc_print(\"target\")", "_uc_print(\"native target\")");
    assert_ne!(generated, edited_native);
    fs::write(&native_path, edited_native).unwrap();
    let current_source = original_source.replace("first", "UC first");
    fs::write(&source_path, &current_source).unwrap();

    let preview = invoke(&directory, &["reverse", "preview", "app.uc", "app.py", "--json"]);
    assert!(preview.status.success(), "{}", String::from_utf8_lossy(&preview.stderr));
    let preview_value: serde_json::Value = serde_json::from_slice(&preview.stdout).unwrap();
    assert_eq!(preview_value["proposal_available"], true);
    assert!(preview_value["conflicts"].as_array().unwrap().is_empty());
    assert!(preview_value["proposal"].as_str().unwrap().contains("print(\"UC first\"); print(\"native target\")"));
    assert_eq!(fs::read_to_string(&source_path).unwrap(), current_source);

    let applied = invoke(&directory, &["reverse", "apply", "app.uc", "app.py", "--accept"]);
    assert!(applied.status.success(), "{}", String::from_utf8_lossy(&applied.stderr));
    assert_eq!(
        fs::read_to_string(&source_path).unwrap(),
        "fn main() { print(\"UC first\"); print(\"native target\"); }\n",
    );
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn reverse_preview_maps_python_local_initializer_and_preserves_independent_uc_edit() {
    let directory = sandbox();
    let source_path = directory.join("app.uc");
    let native_path = directory.join("app.py");
    let original_source = "fn main() { let count = 1; let caption = \"caption\"; let enabled = true; var message = \"old\"; let copy = count; }\n";
    fs::write(&source_path, original_source).unwrap();
    let built = invoke(&directory, &["build", "app.uc", "-o", "app.py"]);
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));

    let generated = fs::read_to_string(&native_path).unwrap();
    let count_symbol = generated.lines()
        .find(|line| line.contains("_count = 1"))
        .unwrap()
        .trim()
        .split_once(" = ")
        .unwrap()
        .0
        .to_owned();
    let message_symbol = generated.lines()
        .find(|line| line.contains("_message = \"old\""))
        .unwrap()
        .trim()
        .split_once(" = ")
        .unwrap()
        .0
        .to_owned();
    let edited_native = generated
        .replace("_count = 1", "_count = 2")
        .replace("_caption = \"caption\"", "_caption = \"native caption\"")
        .replace("_enabled = True", "_enabled = False")
        .replace(&format!("_copy = {count_symbol}"), &format!("_copy = {message_symbol}"));
    assert_ne!(generated, edited_native);
    fs::write(&native_path, edited_native).unwrap();
    let current_source = original_source.replace("old", "UC edit");
    fs::write(&source_path, &current_source).unwrap();

    let preview = invoke(&directory, &["reverse", "preview", "app.uc", "app.py", "--json"]);
    assert!(preview.status.success(), "{}", String::from_utf8_lossy(&preview.stderr));
    let json: serde_json::Value = serde_json::from_slice(&preview.stdout).unwrap();
    assert_eq!(json["proposal_available"], true);
    assert_eq!(json["proposal_edit_count"], 4);
    assert!(json["proposal"].as_str().unwrap().contains("let count = 2;"));
    assert!(json["proposal"].as_str().unwrap().contains("let caption = \"native caption\";"));
    assert!(json["proposal"].as_str().unwrap().contains("let enabled = false;"));
    assert!(json["proposal"].as_str().unwrap().contains("var message = \"UC edit\";"));
    assert!(json["proposal"].as_str().unwrap().contains("let copy = message;"));
    let edit = &json["proposal_edits"][0];
    assert_eq!(edit["symbol_kind"], "local");
    assert_eq!(edit["symbol_name"], "count");
    assert_eq!(edit["function"], "main");
    assert_eq!(edit["old_uc_literal"], "1");
    assert_eq!(edit["new_uc_literal"], "2");
    let symbol_id = edit["symbol_id"].as_str().unwrap();
    assert!(generated.contains(&format!("_uc_local_{symbol_id}_count = 1")));
    assert!(json["proposal_edits"].as_array().unwrap().iter().any(|edit| edit["symbol_name"] == "caption"));
    assert!(json["proposal_edits"].as_array().unwrap().iter().any(|edit| edit["symbol_name"] == "enabled"));
    let copy_edit = json["proposal_edits"].as_array().unwrap().iter()
        .find(|edit| edit["symbol_name"] == "copy")
        .unwrap();
    assert_eq!(copy_edit["old_uc_expression"], "count");
    assert_eq!(copy_edit["new_uc_expression"], "message");
    assert_eq!(fs::read_to_string(&source_path).unwrap(), current_source);

    let applied = invoke(&directory, &["reverse", "apply", "app.uc", "app.py", "--accept"]);
    assert!(applied.status.success(), "{}", String::from_utf8_lossy(&applied.stderr));
    let applied_source = fs::read_to_string(&source_path).unwrap();
    assert!(applied_source.contains("let count = 2;"));
    assert!(applied_source.contains("let caption = \"native caption\";"));
    assert!(applied_source.contains("let enabled = false;"));
    assert!(applied_source.contains("var message = \"UC edit\";"));
    assert!(applied_source.contains("let copy = message;"));
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn reverse_preview_reports_javascript_local_initializer_conflict_by_symbol() {
    let directory = sandbox();
    let source_path = directory.join("app.uc");
    let native_path = directory.join("app.js");
    let original_source = "fn main() { var score = 1; }\n";
    fs::write(&source_path, original_source).unwrap();
    let built = invoke(&directory, &["build", "app.uc", "--target", "javascript", "-o", "app.js"]);
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));

    let generated = fs::read_to_string(&native_path).unwrap();
    let edited_native = generated.replace("_score = 1n;", "_score = 7n;");
    assert_ne!(generated, edited_native);
    fs::write(&native_path, edited_native).unwrap();
    let current_source = original_source.replace("score = 1", "score = 8");
    fs::write(&source_path, &current_source).unwrap();

    let preview = invoke(&directory, &["reverse", "preview", "app.uc", "app.js", "--json"]);
    assert!(preview.status.success(), "{}", String::from_utf8_lossy(&preview.stderr));
    let json: serde_json::Value = serde_json::from_slice(&preview.stdout).unwrap();
    assert_eq!(json["proposal_available"], false);
    assert_eq!(json["conflicts"].as_array().unwrap().len(), 1);
    assert_eq!(json["diagnostics"][0]["code"], "UC-RV-0004");
    assert_eq!(json["diagnostics"][0]["kind"], "merge_conflict");
    let conflict = &json["conflicts"][0];
    assert_eq!(conflict["symbol_kind"], "local");
    assert_eq!(conflict["symbol_name"], "score");
    assert_eq!(conflict["baseline_uc_literal"], "1");
    assert_eq!(conflict["current_uc_literal"], "8");
    assert_eq!(conflict["native_proposed_uc_literal"], "7");
    assert_eq!(conflict["baseline_uc_expression"], "1");
    assert_eq!(conflict["current_uc_expression"], "8");
    assert_eq!(conflict["native_proposed_uc_expression"], "7");
    assert_eq!(fs::read_to_string(&source_path).unwrap(), current_source);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn reverse_rust_preserves_typed_helpers_and_rejects_noncanonical_edits() {
    let directory = sandbox();
    let path = directory.join("app.rs");
    let uc = directory.join("app.uc");
    let source = r#"fn greet(name: String) -> String { return "Hello " + name; }
fn main() {
    let caption = "tree";
    print(greet(caption));
    print(1.5 + 2.5);
    assert(length(caption) > 1, "short");
    let values = [1, 2];
    print(values[1]);
    while (false) { break; }
}"#;
    let expected = source.replace("Hello ", "Hi ").replace("tree", "🌱\\nleaf").replace("1.5", "3.5")
        .replace("short", "tiny").replace("values[1]", "values[0]").replace("while (false)", "while (true)");
    for (text, output) in [(expected.as_str(), "other.rs"), (source, "app.rs")] {
        fs::write(&uc, text).unwrap();
        let build = invoke(&directory, &["build", "app.uc", "--target", "rust", "-o", output]);
        assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
    }
    let original = fs::read_to_string(&path).unwrap();
    for (before, after) in [
        ("_caption.clone()", "_caption"),
        ("_uc_index(&_uc_local_", "_uc_index(_uc_local_"),
        ("_uc_assert_message(_uc_string_length(", "_uc_assert(_uc_string_length("),
        ("0x3ff8000000000000u64", "0x7ff0000000000000u64"),
        ("String::from(\"tree\")", "\"new\".to_string()"),
        ("vec![1i64, 2i64]", "vec![1, 2]"),
        ("_values = vec!", "_other = vec!"),
        ("while false {", "while 1i64 {"),
    ] {
        let edited = original.replace(before, after);
        assert_ne!(edited, original, "fixture lacks {before}");
        fs::write(&path, &edited).unwrap();
        let apply = invoke(&directory, &["reverse", "apply", "app.uc", "app.rs", "--accept"]);
        assert!(!apply.status.success(), "accepted {after}");
        assert_eq!(fs::read_to_string(&uc).unwrap(), source);
        assert_eq!(fs::read_to_string(&path).unwrap(), edited);
        assert!(!directory.join("app.uc.ucundo").exists());
    }
    let edited = fs::read(directory.join("other.rs")).unwrap();
    fs::write(&path, &edited).unwrap();
    let result = invoke(&directory, &["reverse", "preview", "app.uc", "app.rs", "--json"]);
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    let preview: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(preview["proposal"], expected, "{preview}");
    assert!(invoke(&directory, &["reverse", "apply", "app.uc", "app.rs", "--accept"]).status.success());
    assert_eq!(fs::read_to_string(&uc).unwrap(), expected);
    fs::write(&path, &original).unwrap();
    assert!(!invoke(&directory, &["reverse", "undo", "app.uc", "app.rs"]).status.success());
    assert_eq!(fs::read_to_string(&uc).unwrap(), expected);
    fs::write(&path, edited).unwrap();
    assert!(invoke(&directory, &["reverse", "undo", "app.uc", "app.rs"]).status.success());
    assert_eq!(fs::read_to_string(&uc).unwrap(), source);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn reverse_repeated_statements_follow_verified_origins_during_merge_and_undo() {
    let source = r#"fn show(x: Int) { print(x); }
fn value() -> Int { if (true) { return 7; } return 7; }
fn main() {
    print("🌱"); print(1); print(1);
    var n = 0; n = 0; n = 0;
    if (true) { n = 0; } if (true) { print(n); }
    show(2); show(2); assert(true); assert(true);
}"#;
    let native_change = |s: &str| s.replace("print(1); print(1)", "print(1); print(9)")
        .replacen("return 7; }", "return 8; }", 1)
        .replace("var n = 0; n = 0; n = 0;", "var n = 3; n = 0; n = 4;")
        .replace("n = 0; } if (true)", "n = 5; } if (false)")
        .replace("show(2); assert(true); assert(true)", "show(6); assert(false); assert(true)");
    for (target, native, other) in [("python", "app.py", "other.py"), ("javascript", "app.js", "other.js"), ("rust", "app.rs", "other.rs")] {
        let directory = sandbox();
        let path = directory.join(native);
        let uc = directory.join("app.uc");
        let expected = native_change(source);
        for (text, output) in [(expected.as_str(), other), (source, native)] {
            fs::write(&uc, text).unwrap();
            let build = invoke(&directory, &["build", "app.uc", "--target", target, "-o", output]);
            assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
        }
        let edited = fs::read(directory.join(other)).unwrap();
        fs::write(&path, &edited).unwrap();
        let preview = || {
            let output = invoke(&directory, &["reverse", "preview", "app.uc", native, "--json"]);
            serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap()
        };
        let clean = preview();
        assert_eq!(clean["proposal"], expected, "{clean}");
        assert_eq!(clean["proposal_edit_count"], 8);
        let conflict = source.replace("print(1); print(1)", "print(1); print(10)");
        fs::write(&uc, &conflict).unwrap();
        assert_eq!(preview()["conflicts"].as_array().unwrap().len(), 1);
        assert!(!invoke(&directory, &["reverse", "apply", "app.uc", native, "--accept"]).status.success());
        assert_eq!(fs::read_to_string(&uc).unwrap(), conflict);
        let local = |s: &str| s.replacen("print(1)", "print(1234)", 1).replace("} return 7;", "} return 77;");
        let concurrent = local(source);
        fs::write(&uc, &concurrent).unwrap();
        let merged = preview();
        assert_eq!(merged["proposal"], local(&expected), "{merged}");
        assert!(invoke(&directory, &["reverse", "apply", "app.uc", native, "--accept"]).status.success());
        assert_eq!(fs::read_to_string(&uc).unwrap(), local(&expected));
        assert_eq!(fs::read(&path).unwrap(), edited);
        assert!(invoke(&directory, &["reverse", "undo", "app.uc", native]).status.success());
        assert_eq!(fs::read_to_string(&uc).unwrap(), concurrent);
        fs::remove_dir_all(directory).unwrap();
    }
}

#[test]
fn reverse_for_and_assignment_merge_by_loop_and_variable_identity() {
    for (target, native, other) in [("python", "app.py", "other.py"), ("javascript", "app.js", "other.js"), ("rust", "app.rs", "other.rs")] {
        let directory = sandbox();
        let uc = directory.join("app.uc");
        let path = directory.join(native);
        let source = r#"fn main() {
    var n = 0;
    for item in [1, 2] { n = n + item; }
    for item in [1, 2] { n = n + 3; }
    for item in "a" { print(item); }
    print(n);
}"#;
        let expected = source.replace("[1, 2] { n = n + 3", "[7, 2] { n = n + 5")
            .replace("\"a\"", "\"in of\"").replace("var n = 0", "var n = 4");
        for (text, output) in [(expected.as_str(), other), (source, native)] {
            fs::write(&uc, text).unwrap();
            let build = invoke(&directory, &["build", "app.uc", "--target", target, "-o", output]);
            assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
        }
        let edited = fs::read_to_string(directory.join(other)).unwrap();
        fs::write(&path, &edited).unwrap();
        let preview = || {
            let result = invoke(&directory, &["reverse", "preview", "app.uc", native, "--json"]);
            serde_json::from_slice::<serde_json::Value>(&result.stdout).unwrap()
        };
        let clean = preview();
        assert_eq!(clean["proposal"], expected, "{clean}");
        assert_eq!(clean["proposal_edit_count"], 4);
        for conflict in [source.replace("+ 3", "+ 6"), source.replace("[1, 2] { n = n + 3", "[8, 2] { n = n + 3")] {
            fs::write(&uc, &conflict).unwrap();
            let result = preview();
            assert_eq!(result["conflicts"].as_array().unwrap().len(), 1, "{result}");
        }
        let concurrent = source.replace("2] { n = n + 3", "9] { n = n - 3");
        let merged = expected.replace("2] { n = n + 5", "9] { n = n - 5");
        fs::write(&uc, &concurrent).unwrap();
        let result = preview();
        assert_eq!(result["proposal"], merged, "{result}");
        assert!(invoke(&directory, &["reverse", "apply", "app.uc", native, "--accept"]).status.success());
        assert_eq!(fs::read_to_string(&uc).unwrap(), merged);
        assert_eq!(fs::read_to_string(&path).unwrap(), edited);
        assert!(invoke(&directory, &["reverse", "undo", "app.uc", native]).status.success());
        assert_eq!(fs::read_to_string(&uc).unwrap(), concurrent);
        fs::remove_dir_all(directory).unwrap();
    }
}

#[test]
fn reverse_for_and_assignment_reject_forged_bindings_and_bad_types() {
    for (target, native, suffix) in [("python", "app.py", ""), ("javascript", "app.js", "n")] {
        let directory = sandbox();
        let uc = directory.join("app.uc");
        let path = directory.join(native);
        let source = "fn main() { var n = 0; for item in \"x\" { n = 0; n = 3; n = 3; n = 4; } print(n); }";
        fs::write(&uc, source).unwrap();
        assert!(invoke(&directory, &["build", "app.uc", "--target", target, "-o", native]).status.success());
        let original = fs::read_to_string(&path).unwrap();
        let header = original.lines().find(|line| line.contains("_item ") && line.contains("\"x\"")).unwrap();
        let edits = [
            original.replace(header, &header.replace("_item ", "_other ")),
            original.replace(header, &header.replace("\"x\"", &format!("3{suffix}"))),
            original.replace(header, &header.replace("for ", "for  ")),
            original.replacen(&format!("_n = 3{suffix}"), &format!("_n =  8{suffix}"), 1),
            original.replace("_n = 4", "_z = 4"),
            original.replace(&format!("_n = 4{suffix}"), "_n = \"bad\""),
        ];
        for edited in edits {
            assert_ne!(original, edited);
            fs::write(&path, &edited).unwrap();
            let result = invoke(&directory, &["reverse", "apply", "app.uc", native, "--accept"]);
            assert!(!result.status.success(), "{edited}");
            assert_eq!(fs::read_to_string(&uc).unwrap(), source);
            assert_eq!(fs::read_to_string(&path).unwrap(), edited);
        }
        fs::remove_dir_all(directory).unwrap();
    }
}

#[test]
fn reverse_array_equality_preserves_typed_comparisons_and_rejects_identity() {
    let original = "fn main() { let values = [1, 2]; print(values == [1, 2]); print(values != [4, 5]); }";
    let expected = original.replace("== [1, 2]", "== [1, 3]").replace("!= [4, 5]", "!= [4, 6]");
    for (target, native) in [("python","app.py"), ("javascript","app.js"), ("rust","app.rs")] {
        let root = sandbox();
        let source = root.join("app.uc");
        let output = root.join(native);
        fs::write(&source, original).unwrap();
        assert!(invoke(&root, &["build","app.uc","--target",target,"-o",native]).status.success());
        let generated = fs::read_to_string(&output).unwrap();
        if target == "javascript" {
            let bad = generated.replace(uc_core::JS_ARRAY_EQUAL, "((a, b) => a === b)");
            assert_ne!(bad, generated);
            fs::write(&output, bad).unwrap();
            assert!(!invoke(&root, &["reverse","apply","app.uc",native,"--accept"]).status.success());
            assert_eq!(fs::read_to_string(&source).unwrap(), original);
        }
        let edited = uc_core::compile_for(&expected, uc_core::Target::parse(target).unwrap()).generated_source.unwrap();
        fs::write(&output, edited).unwrap();
        let result = invoke(&root, &["reverse","apply","app.uc",native,"--accept"]);
        assert!(result.status.success(), "{target}: {} {}", String::from_utf8_lossy(&result.stdout), String::from_utf8_lossy(&result.stderr));
        assert_eq!(fs::read_to_string(&source).unwrap(), expected);
    }
}

#[test]
fn reverse_arrays_merge_elements_index_and_length_across_targets() {
    for (target, native, other) in [("python", "app.py", "other.py"), ("javascript", "app.js", "other.js"), ("rust", "app.rs", "other.rs")] {
        let directory = sandbox();
        let path = directory.join(native);
        let uc = directory.join("app.uc");
        let source = r#"fn list() -> Array<Int> { return [1]; }
fn main() {
    let values = [10, 20, 30];
    let empty: Array<Int> = [];
    print(values[0]);
    print(length(["a, b", "c"]));
    print("abc"[0]);
    print(length("hello"));
}"#;
        let expected = source.replace("[1]", "[]").replace("10,", "11,").replace("= [];", "= [4];")
            .replace("values[0]", "values[2]").replace("a, b", "x, y")
            .replace("\"abc\"[0]", "\"abc\"[1]").replace("hello", "world");
        // Generate the edited fixture independently with each target's actual lowering.
        for (text, output) in [(expected.as_str(), other), (source, native)] {
            fs::write(&uc, text).unwrap();
            let build = invoke(&directory, &["build", "app.uc", "--target", target, "-o", output]);
            assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
        }
        let edited = fs::read_to_string(directory.join(other)).unwrap();
        fs::write(&path, &edited).unwrap();
        let preview = || {
            let result = invoke(&directory, &["reverse", "preview", "app.uc", native, "--json"]);
            serde_json::from_slice::<serde_json::Value>(&result.stdout).unwrap()
        };
        let clean = preview();
        assert_eq!(clean["proposal"], expected, "{clean}");
        assert_eq!(clean["proposal_edit_count"], 7);
        for conflicting in [source.replace("10,", "12,"), source.replace("30]", "30, 40]")] {
            fs::write(&uc, &conflicting).unwrap();
            let result = preview();
            assert_eq!(result["conflicts"].as_array().unwrap().len(), 1, "{result}");
            assert!(!invoke(&directory, &["reverse", "apply", "app.uc", native, "--accept"]).status.success());
            assert_eq!(fs::read_to_string(&uc).unwrap(), conflicting);
        }
        let concurrent = source.replace("20,", "22,").replace("abc", "xyz");
        fs::write(&uc, &concurrent).unwrap();
        let merged = expected.replace("20,", "22,").replace("abc", "xyz");
        let result = preview();
        assert_eq!(result["proposal"], merged, "{result}");
        assert!(invoke(&directory, &["reverse", "apply", "app.uc", native, "--accept"]).status.success());
        assert_eq!(fs::read_to_string(&uc).unwrap(), merged);
        assert_eq!(fs::read_to_string(&path).unwrap(), edited);
        assert!(invoke(&directory, &["reverse", "undo", "app.uc", native]).status.success());
        assert_eq!(fs::read_to_string(&uc).unwrap(), concurrent);
        fs::remove_dir_all(directory).unwrap();
    }
}

#[test]
fn reverse_arrays_reject_invalid_elements_helpers_and_mutable_syntax() {
    for (target, native, array, invalid, index, wrong) in [
        ("python", "app.py", "(1,)", ["(1)", "(1, 2,)", "(1, True)", "[1]"], ", 0)", ", False)"),
        ("javascript", "app.js", "Object.freeze([1n])",
            ["[1n]", "Object.freeze([1n,])", "Object.freeze([1n, true])", "Object.freeze([1])"], ", 0n)", ", false)"),
    ] {
        let directory = sandbox();
        let path = directory.join(native);
        let uc = directory.join("app.uc");
        let source = "fn main() { let values: Array<Int> = [1]; print(values[0]); }";
        fs::write(&uc, source).unwrap();
        assert!(invoke(&directory, &["build", "app.uc", "--target", target, "-o", native]).status.success());
        let original = fs::read_to_string(&path).unwrap();
        let line = original.lines().find(|line| line.contains("_uc_print(_uc_index(")).unwrap();
        let mut edits = invalid.map(|bad| original.replace(array, bad)).to_vec();
        edits.push(original.replace(line, &line.replace(index, wrong)));
        edits.push(original.replace(line, &line.replace("_uc_index", "_uc_string_index")));
        for edited in edits {
            assert_ne!(original, edited);
            fs::write(&path, &edited).unwrap();
            let result = invoke(&directory, &["reverse", "apply", "app.uc", native, "--accept"]);
            assert!(!result.status.success(), "{edited}");
            assert_eq!(fs::read_to_string(&uc).unwrap(), source);
            assert_eq!(fs::read_to_string(&path).unwrap(), edited);
        }
        fs::remove_dir_all(directory).unwrap();
    }
}

#[test]
fn reverse_assertions_merge_conditions_messages_and_optional_arguments() {
    for (target, native, yes, no, number) in [
        ("python", "app.py", "True", "False", "1"),
        ("javascript", "app.js", "true", "false", "1n"),
    ] {
        let directory = sandbox();
        let path = directory.join(native);
        let uc = directory.join("app.uc");
        let source = "fn main() { assert(true, \"a, b\"); assert(false); assert(true); assert(true); }\n";
        fs::write(&uc, source).unwrap();
        let build = invoke(&directory, &["build", "app.uc", "--target", target, "-o", native]);
        assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
        let original = fs::read_to_string(&path).unwrap();
        let preview = || {
            let result = invoke(&directory, &["reverse", "preview", "app.uc", native, "--json"]);
            serde_json::from_slice::<serde_json::Value>(&result.stdout).unwrap()
        };
        let one = format!("_uc_assert({no})");
        let two = format!("_uc_assert({yes}, \"a, b\")");
        let duplicate = format!("_uc_assert({yes})");
        for invalid in [
            original.replace(&one, "_uc_assert()"),
            original.replace(&one, &format!("_uc_assert({number})")),
            original.replace(&one, &format!("_uc_assert({no}, {number})")),
            original.replace(&one, &format!("_uc_assert({no}, \"a\", \"b\")")),
            original.replace(&one, &format!("_uc_print({no})")),
            original.replace(&two, &format!("_uc_assert({no},\"a, b\")")),
            original.replacen(&duplicate, &format!("_uc_assert( {no})"), 1),
        ] {
            assert_ne!(invalid, original);
            fs::write(&path, &invalid).unwrap();
            let rejected = preview();
            assert_eq!(rejected["proposal_available"], false, "{rejected}");
            assert!(!invoke(&directory, &["reverse", "apply", "app.uc", native, "--accept"]).status.success());
            assert_eq!(fs::read_to_string(&uc).unwrap(), source);
            assert_eq!(fs::read_to_string(&path).unwrap(), invalid);
        }
        fs::write(&path, original.replace(&two, &duplicate)).unwrap();
        assert_eq!(preview()["proposal"], source.replace(", \"a, b\"", ""));
        let concurrent = source.replace("a, b", "local");
        fs::write(&uc, &concurrent).unwrap();
        assert_eq!(preview()["conflicts"].as_array().unwrap().len(), 1);
        let edited = original.replace(&two, &format!("_uc_assert({no}, \"a, b\")"))
            .replace(&one, &format!("_uc_assert({no}, \"new, text\")"));
        fs::write(&path, &edited).unwrap();
        let merged = concurrent.replace("true, ", "false, ").replace("assert(false);", "assert(false, \"new, text\");");
        let result = preview();
        assert_eq!(result["proposal"], merged, "{result}");
        assert_eq!(result["proposal_edit_count"], 2);
        assert!(invoke(&directory, &["reverse", "apply", "app.uc", native, "--accept"]).status.success());
        assert_eq!(fs::read_to_string(&uc).unwrap(), merged);
        assert!(invoke(&directory, &["reverse", "undo", "app.uc", native]).status.success());
        assert_eq!(fs::read_to_string(&uc).unwrap(), concurrent);
        fs::remove_dir_all(directory).unwrap();
    }
}

#[test]
fn reverse_standalone_calls_merge_arguments_and_reject_invalid_bindings() {
    for (target, native, suffix) in [("python", "app.py", ""), ("javascript", "app.js", "n")] {
        let directory = sandbox();
        let uc = directory.join("app.uc");
        let path = directory.join(native);
        let source = "fn id(x: Int) -> Int { return x; }\nfn show(x: Int, y: Int) { print(x + y); }\nfn main() { if (true) { show(id(3), 5); } show(1, 2); show(1, 2); }\n";
        fs::write(&uc, source).unwrap();
        let build = invoke(&directory, &["build", "app.uc", "--target", target, "-o", native]);
        assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
        let original = fs::read_to_string(&path).unwrap();
        let args = format!("_id(3{suffix}), 5{suffix})");
        let line = original.lines().find(|line| line.contains(&args)).unwrap();
        let duplicate = format!("_show(1{suffix}, 2{suffix})");
        let preview = || {
            let result = invoke(&directory, &["reverse", "preview", "app.uc", native, "--json"]);
            serde_json::from_slice::<serde_json::Value>(&result.stdout).unwrap()
        };
        for invalid in [
            original.replacen(&duplicate, &duplicate.replace("_show", "_other"), 1),
            original.replace(&args, &format!("_id(3{suffix}), \"wrong\")")),
            original.replace(&args, &format!("_id(3{suffix}))")),
            original.replace(line, &line.replace("_show(", "_id(")),
            original.replace(line, &line.replace(", ", ",")),
        ] {
            assert_ne!(invalid, original);
            fs::write(&path, invalid).unwrap();
            let rejected = preview();
            assert_eq!(rejected["proposal_available"], false, "{rejected}");
            assert!(!invoke(&directory, &["reverse", "apply", "app.uc", native, "--accept"]).status.success());
            assert_eq!(fs::read_to_string(&uc).unwrap(), source);
        }
        let edited = original.replace(&args, &args.replace('3', "7"));
        fs::write(&path, &edited).unwrap();
        assert_eq!(preview()["proposal"], source.replace("id(3)", "id(7)"));
        fs::write(&uc, source.replace("id(3)", "id(8)")).unwrap();
        assert_eq!(preview()["conflicts"].as_array().unwrap().len(), 1);
        let concurrent = source.replace(", 5)", ", 9)");
        fs::write(&uc, &concurrent).unwrap();
        let merged = concurrent.replace("id(3)", "id(7)");
        assert_eq!(preview()["proposal"], merged);
        assert!(invoke(&directory, &["reverse", "apply", "app.uc", native, "--accept"]).status.success());
        assert_eq!(fs::read_to_string(&uc).unwrap(), merged);
        assert_eq!(fs::read_to_string(&path).unwrap(), edited);
        assert!(invoke(&directory, &["reverse", "undo", "app.uc", native]).status.success());
        assert_eq!(fs::read_to_string(&uc).unwrap(), concurrent);
        fs::remove_dir_all(directory).unwrap();
    }
}

#[test]
fn reverse_conditions_merge_distinct_loop_and_branch_edits_across_targets() {
    for (target, native, suffix) in [("python", "app.py", ""), ("javascript", "app.js", "n")] {
        let directory = sandbox();
        let uc = directory.join("app.uc");
        let path = directory.join(native);
        let source = "fn main() { var n = 0; while (n < 5) { if (n < 5) { print(n); } n = n + 1; } }\n";
        fs::write(&uc, source).unwrap();
        let build = invoke(&directory, &["build", "app.uc", "--target", target, "-o", native]);
        assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
        let original = fs::read_to_string(&path).unwrap();
        let mut edited = original.clone();
        for (prefix, limit) in [("while ", 8), ("if ", 3)] {
            let line = original.lines().find(|line| line.trim_start().starts_with(prefix)
                && line.contains(&format!(" < 5{suffix})"))).unwrap();
            let changed = line.replace(" < 5", &format!(" < {limit}"));
            edited = edited.replace(line, &changed);
        }
        fs::write(&path, &edited).unwrap();
        let preview = || {
            let result = invoke(&directory, &["reverse", "preview", "app.uc", native, "--json"]);
            serde_json::from_slice::<serde_json::Value>(&result.stdout).unwrap()
        };
        let expected = source.replace("while (n < 5)", "while (n < 8)").replace("if (n < 5)", "if (n < 3)");
        let clean = preview();
        assert_eq!(clean["proposal"], expected, "{clean}");
        assert_eq!(clean["proposal_edit_count"], 2);
        assert_eq!(fs::read_to_string(&uc).unwrap(), source);
        fs::write(&uc, source.replace("if (n < 5)", "if (n < 2)")).unwrap();
        let conflict = preview();
        assert_eq!(conflict["proposal_available"], false, "{conflict}");
        assert_eq!(conflict["conflicts"].as_array().unwrap().len(), 1);
        let concurrent = source.replace("if (n < ", "if (n <= ");
        fs::write(&uc, &concurrent).unwrap();
        let merged = expected.replace("if (n < ", "if (n <= ");
        assert_eq!(preview()["proposal"], merged);
        assert!(invoke(&directory, &["reverse", "apply", "app.uc", native, "--accept"]).status.success());
        assert_eq!(fs::read_to_string(&uc).unwrap(), merged);
        assert_eq!(fs::read_to_string(&path).unwrap(), edited);
        assert!(invoke(&directory, &["reverse", "undo", "app.uc", native]).status.success());
        assert_eq!(fs::read_to_string(&uc).unwrap(), concurrent);
        fs::remove_dir_all(directory).unwrap();
    }
}

#[test]
fn reverse_conditions_require_boolean_values_and_intact_headers() {
    for (target, native, header, invalid) in [
        ("python", "app.py", "while False:", ["while 1:", "if False:", "while False", "while  True:"]),
        ("javascript", "app.js", "while (false) {", ["while (1n) {", "if (false) {", "while (false)", "while ( true) {"]),
    ] {
        let directory = sandbox();
        let source = "fn main() { while (false) { break; } if (true) { print(1); } if (true) { print(2); } }\n";
        let uc = directory.join("app.uc");
        let path = directory.join(native);
        fs::write(&uc, source).unwrap();
        assert!(invoke(&directory, &["build", "app.uc", "--target", target, "-o", native]).status.success());
        let original = fs::read_to_string(&path).unwrap();
        let duplicate = if target == "python" {
            original.replacen("if True:", "if 1:", 1)
        } else {
            original.replacen("if (true) {", "if (1n) {", 1)
        };
        for edited in invalid.map(|line| original.replace(header, line)).into_iter().chain([duplicate]) {
            assert_ne!(original, edited);
            fs::write(&path, &edited).unwrap();
            let result = invoke(&directory, &["reverse", "preview", "app.uc", native, "--json"]);
            let json: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
            assert_eq!(json["proposal_available"], false, "{json}");
            assert!(!invoke(&directory, &["reverse", "apply", "app.uc", native, "--accept"]).status.success());
            assert_eq!(fs::read_to_string(&uc).unwrap(), source);
            assert_eq!(fs::read_to_string(&path).unwrap(), edited);
        }
        fs::remove_dir_all(directory).unwrap();
    }
}

#[test]
fn reverse_return_edits_distinguish_print_and_merge_nested_branch_expressions() {
    for (target, native, suffix) in [("python", "app.py", ""), ("javascript", "app.js", "n")] {
        let directory = sandbox();
        let uc = directory.join("app.uc");
        let path = directory.join(native);
        let source = "fn choose(n: Int) -> Int { print(2); if (n > 0) { return n + 4; } return 2; }\nfn main() { print(choose(5)); }\n";
        fs::write(&uc, source).unwrap();
        assert!(invoke(&directory, &["build", "app.uc", "--target", target, "-o", native]).status.success());
        let original = fs::read_to_string(&path).unwrap();
        let edited = original.lines().map(|line| {
            if line.trim_start().starts_with("return _uc_add(_uc_") {
                line.replace(&format!(", 4{suffix})"), &format!(", 9{suffix})"))
            } else if line.trim_start().starts_with(&format!("return 2{suffix}")) {
                line.replace(&format!("return 2{suffix}"), &format!("return 7{suffix}"))
            } else {
                line.to_owned()
            }
        }).collect::<Vec<_>>().join("\n") + "\n";
        fs::write(&path, &edited).unwrap();
        let preview = || {
            let result = invoke(&directory, &["reverse", "preview", "app.uc", native, "--json"]);
            serde_json::from_slice::<serde_json::Value>(&result.stdout).unwrap()
        };
        let expected = source.replace("n + 4", "n + 9").replace("return 2", "return 7");
        let clean = preview();
        assert_eq!(clean["proposal"], expected, "{clean}");
        assert_eq!(clean["proposal_edit_count"], 2);
        assert_eq!(fs::read_to_string(&uc).unwrap(), source);
        fs::write(&uc, source.replace("return 2", "return 8")).unwrap();
        let conflict = preview();
        assert_eq!(conflict["proposal_available"], false, "{conflict}");
        assert!(conflict["conflicts"].as_array().is_some_and(|values| values.len() == 1), "{conflict}");
        let concurrent = source.replace("n + 4", "n - 4");
        fs::write(&uc, &concurrent).unwrap();
        let merged = expected.replace("n + 9", "n - 9");
        assert_eq!(preview()["proposal"], merged);
        assert!(invoke(&directory, &["reverse", "apply", "app.uc", native, "--accept"]).status.success());
        assert_eq!(fs::read_to_string(&uc).unwrap(), merged);
        assert_eq!(fs::read_to_string(&path).unwrap(), edited);
        assert!(invoke(&directory, &["reverse", "undo", "app.uc", native]).status.success());
        assert_eq!(fs::read_to_string(&uc).unwrap(), concurrent);
        fs::remove_dir_all(directory).unwrap();
    }
}

#[test]
fn reverse_return_edits_reject_type_errors_and_statement_changes() {
    for (body, replacement, reason) in [
        ("if (true) { return 7; } return 7;", "return False", "static checking"),
        ("return 7;", "return \"oops\"", "static checking"),
        ("return 7;", "_uc_print(9)", "unsupported_native_syntax"),
        ("return 7;", "return  9", "unsupported_native_syntax"),
    ] {
        let directory = sandbox();
        let source = format!("fn result() -> Int {{ {body} }}\nfn main() {{ print(result()); }}\n");
        let uc = directory.join("app.uc");
        let path = directory.join("app.py");
        fs::write(&uc, &source).unwrap();
        assert!(invoke(&directory, &["build", "app.uc", "--target", "python", "-o", "app.py"]).status.success());
        let original = fs::read_to_string(&path).unwrap();
        let edited = original.replacen("return 7\n", &format!("{replacement}\n"), 1);
        assert_ne!(original, edited);
        fs::write(&path, &edited).unwrap();
        let result = invoke(&directory, &["reverse", "preview", "app.uc", "app.py", "--json"]);
        let json: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(json["proposal_available"], false, "{json}");
        assert!(json.to_string().contains(reason), "{json}");
        assert!(!invoke(&directory, &["reverse", "apply", "app.uc", "app.py", "--accept"]).status.success());
        assert_eq!(fs::read_to_string(&uc).unwrap(), source);
        assert_eq!(fs::read_to_string(&path).unwrap(), edited);
        fs::remove_dir_all(directory).unwrap();
    }
}

#[test]
fn reverse_print_expressions_merge_nested_calls_and_preserve_local_references() {
    for (target, native, old, new) in [
        ("python", "app.py", "_identity(2)", "_identity(9)"),
        ("javascript", "app.js", "_identity(2n)", "_identity(9n)"),
    ] {
        let directory = sandbox();
        let source = "fn identity(x: Int) -> Int { return x; }\nfn main() { let n = 3; if (true) { print(n + identity(2)); } }\n";
        let uc = directory.join("app.uc");
        let output = directory.join(native);
        fs::write(&uc, source).unwrap();
        let build = invoke(&directory, &["build", "app.uc", "--target", target, "-o", native]);
        assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
        let generated = fs::read_to_string(&output).unwrap();
        let edited = generated.replace(old, new);
        assert_ne!(generated, edited);
        fs::write(&output, &edited).unwrap();
        let preview = || {
            let result = invoke(&directory, &["reverse", "preview", "app.uc", native, "--json"]);
            serde_json::from_slice::<serde_json::Value>(&result.stdout).unwrap()
        };
        assert_eq!(preview()["proposal"], source.replace("identity(2)", "identity(9)"));
        let line = edited.lines().find(|line| line.contains(new)).unwrap();
        let start = line.find("_uc_fn_").unwrap() + "_uc_fn_".len();
        let id = &line[start..start + 16];
        let forged = line.replace(id, &format!("{:016x}", u64::from_str_radix(id, 16).unwrap() ^ 1));
        fs::write(&output, edited.replace(line, &forged)).unwrap();
        let rejected = preview();
        assert_eq!(rejected["proposal_available"], false);
        assert_eq!(rejected["diagnostics"][0]["code"], "UC-RV-0003");
        fs::write(&output, &edited).unwrap();
        let overlap = source.replace("identity(2)", "identity(8)");
        fs::write(&uc, &overlap).unwrap();
        assert_eq!(preview()["proposal_available"], false);
        let current = source.replace("n + identity", "n - identity");
        fs::write(&uc, &current).unwrap();
        let expected = current.replace("identity(2)", "identity(9)");
        let proposal = preview();
        assert_eq!(proposal["proposal"], expected, "{proposal}");
        assert_eq!(fs::read_to_string(&uc).unwrap(), current);
        assert!(invoke(&directory, &["reverse", "apply", "app.uc", native, "--accept"]).status.success());
        assert_eq!(fs::read_to_string(&uc).unwrap(), expected);
        assert_eq!(fs::read_to_string(&output).unwrap(), edited);
        assert!(invoke(&directory, &["reverse", "undo", "app.uc", native]).status.success());
        assert_eq!(fs::read_to_string(&uc).unwrap(), current);
        fs::remove_dir_all(directory).unwrap();
    }
}

#[test]
fn reverse_print_expressions_reject_comment_loss_with_repeated_sites() {
    for body in ["print(1 /* keep */ + 2);", "print(1 /* keep */ + 2); print(1 + 2);"] {
        let directory = sandbox();
        let source = format!("fn main() {{ {body} }}\n");
        fs::write(directory.join("app.uc"), &source).unwrap();
        assert!(invoke(&directory, &["build", "app.uc", "--target", "python", "-o", "app.py"]).status.success());
        let path = directory.join("app.py");
        let generated = fs::read_to_string(&path).unwrap();
        let edited = generated.replacen("_uc_add(1, 2)", "_uc_add(1, 3)", 1);
        assert_ne!(generated, edited);
        fs::write(&path, &edited).unwrap();
        let result = invoke(&directory, &["reverse", "preview", "app.uc", "app.py", "--json"]);
        let json: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(json["proposal_available"], false, "{json}");
        assert!(json.to_string().contains("inline comment"), "{json}");
        assert!(!invoke(&directory, &["reverse", "apply", "app.uc", "app.py", "--accept"]).status.success());
        assert_eq!(fs::read_to_string(directory.join("app.uc")).unwrap(), source);
        assert_eq!(fs::read_to_string(path).unwrap(), edited);
        fs::remove_dir_all(directory).unwrap();
    }
}

#[test]
fn reverse_preview_maps_nested_function_call_initializers_for_python_and_javascript() {
    for (target, extension) in [("python", "py"), ("javascript", "js")] {
        let directory = sandbox();
        let source_path = directory.join("app.uc");
        let native_path = directory.join(format!("app.{extension}"));
        let original_source = "fn identity(value: Int) -> Int { return value; }\nfn combine(left: Int, right: Int) -> Int { return left + right; }\nfn main() { let independent = 10; let total = combine(identity(2), combine(3, 4)); }\n";
        fs::write(&source_path, original_source).unwrap();
        let built = invoke(&directory, &["build", "app.uc", "--target", target, "-o", native_path.file_name().unwrap().to_str().unwrap()]);
        assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));

        let generated = fs::read_to_string(&native_path).unwrap();
        let initializer = generated.lines().find(|line| line.contains("_total = ")).unwrap();
        let (old_call, new_call) = if target == "javascript" {
            ("_identity(2n)", "_identity(9n)")
        } else {
            ("_identity(2)", "_identity(9)")
        };
        let edited_initializer = initializer.replace(old_call, new_call);
        assert_ne!(initializer, edited_initializer);
        let edited_native = generated.replace(initializer, &edited_initializer);
        fs::write(&native_path, &edited_native).unwrap();
        let current_source = original_source.replace("let independent = 10", "let independent = 12");
        fs::write(&source_path, &current_source).unwrap();

        let preview = invoke(&directory, &["reverse", "preview", "app.uc", native_path.file_name().unwrap().to_str().unwrap(), "--json"]);
        assert!(preview.status.success(), "{}", String::from_utf8_lossy(&preview.stderr));
        let json: serde_json::Value = serde_json::from_slice(&preview.stdout).unwrap();
        assert_eq!(json["proposal_available"], true, "{}", String::from_utf8_lossy(&preview.stdout));
        assert_eq!(json["proposal_edit_count"], 1);
        assert!(json["diagnostics"].as_array().unwrap().is_empty());
        assert_eq!(json["proposal_edits"][0]["new_uc_expression"], "combine(identity(9), combine(3, 4))");
        assert!(json["proposal"].as_str().unwrap().contains("let independent = 12;"));
        assert!(json["proposal"].as_str().unwrap().contains("let total = combine(identity(9), combine(3, 4));"));

        let applied = invoke(&directory, &["reverse", "apply", "app.uc", native_path.file_name().unwrap().to_str().unwrap(), "--accept"]);
        assert!(applied.status.success(), "{}", String::from_utf8_lossy(&applied.stderr));
        let applied_source = fs::read_to_string(&source_path).unwrap();
        assert!(applied_source.contains("let independent = 12;"));
        assert!(applied_source.contains("let total = combine(identity(9), combine(3, 4));"));
        assert_eq!(fs::read_to_string(&native_path).unwrap(), edited_native);
        let undone = invoke(&directory, &["reverse", "undo", "app.uc", native_path.file_name().unwrap().to_str().unwrap()]);
        assert!(undone.status.success(), "{}", String::from_utf8_lossy(&undone.stderr));
        assert_eq!(fs::read_to_string(&source_path).unwrap(), current_source);
        fs::remove_dir_all(directory).unwrap();
    }
}

#[test]
fn reverse_preview_rejects_function_call_with_mismatched_generated_symbol_id() {
    let directory = sandbox();
    let source_path = directory.join("app.uc");
    let native_path = directory.join("app.py");
    let original_source = "fn identity(value: Int) -> Int { return value; }\nfn main() { let result = identity(1); }\n";
    fs::write(&source_path, original_source).unwrap();
    let built = invoke(&directory, &["build", "app.uc", "-o", "app.py"]);
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));

    let generated = fs::read_to_string(&native_path).unwrap();
    let initializer = generated.lines().find(|line| line.contains("_result = ")).unwrap();
    let call_start = initializer.find("_uc_fn_").unwrap();
    let id_start = call_start + "_uc_fn_".len();
    let id_end = id_start + 16;
    let function_id = u64::from_str_radix(&initializer[id_start..id_end], 16).unwrap();
    let wrong_id = format!("{:016x}", function_id ^ 1);
    let edited_initializer = format!("{}{}{}", &initializer[..id_start], wrong_id, &initializer[id_end..]);
    let edited_native = generated.replace(initializer, &edited_initializer);
    assert_ne!(generated, edited_native);
    fs::write(&native_path, edited_native).unwrap();

    let preview = invoke(&directory, &["reverse", "preview", "app.uc", "app.py", "--json"]);
    assert!(preview.status.success(), "{}", String::from_utf8_lossy(&preview.stderr));
    let json: serde_json::Value = serde_json::from_slice(&preview.stdout).unwrap();
    assert_eq!(json["proposal_available"], false);
    assert_eq!(json["diagnostics"].as_array().unwrap().len(), 1);
    assert_eq!(json["diagnostics"][0]["code"], "UC-RV-0003");
    assert_eq!(json["diagnostics"][0]["kind"], "ambiguous_symbol_mapping");
    assert_eq!(json["diagnostics"][0]["baseline_native_line"], initializer);
    assert_eq!(json["diagnostics"][0]["current_native_line"], edited_initializer);
    assert_eq!(fs::read_to_string(&source_path).unwrap(), original_source);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn reverse_preview_reports_three_way_conflict_for_function_call_initializer() {
    let directory = sandbox();
    let source_path = directory.join("app.uc");
    let native_path = directory.join("app.py");
    let original_source = "fn identity(value: Int) -> Int { return value; }\nfn main() { let result = identity(1); }\n";
    fs::write(&source_path, original_source).unwrap();
    let built = invoke(&directory, &["build", "app.uc", "-o", "app.py"]);
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));

    let generated = fs::read_to_string(&native_path).unwrap();
    let edited_native = generated.replace("_identity(1)", "_identity(2)");
    assert_ne!(generated, edited_native);
    fs::write(&native_path, &edited_native).unwrap();
    let current_source = original_source.replace("identity(1)", "identity(3)");
    fs::write(&source_path, &current_source).unwrap();

    let preview = invoke(&directory, &["reverse", "preview", "app.uc", "app.py", "--json"]);
    assert!(preview.status.success(), "{}", String::from_utf8_lossy(&preview.stderr));
    let json: serde_json::Value = serde_json::from_slice(&preview.stdout).unwrap();
    assert_eq!(json["proposal_available"], false);
    assert_eq!(json["conflicts"].as_array().unwrap().len(), 1);
    assert_eq!(json["diagnostics"][0]["code"], "UC-RV-0004");
    let conflict = &json["conflicts"][0];
    assert_eq!(conflict["symbol_kind"], "local");
    assert_eq!(conflict["symbol_name"], "result");
    assert_eq!(conflict["baseline_uc_expression"], "identity(1)");
    assert_eq!(conflict["current_uc_expression"], "identity(3)");
    assert_eq!(conflict["native_proposed_uc_expression"], "identity(2)");
    assert_eq!(fs::read_to_string(&source_path).unwrap(), current_source);
    assert_eq!(fs::read_to_string(&native_path).unwrap(), edited_native);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn reverse_preview_reports_multiple_function_call_conflicts_by_local_symbol() {
    let directory = sandbox();
    let source_path = directory.join("app.uc");
    let native_path = directory.join("app.js");
    let original_source = "fn identity(value: Int) -> Int { return value; }\nfn main() { let left = identity(1); let right = identity(2); }\n";
    fs::write(&source_path, original_source).unwrap();
    let built = invoke(&directory, &["build", "app.uc", "--target", "javascript", "-o", "app.js"]);
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));

    let generated = fs::read_to_string(&native_path).unwrap();
    let edited_native = generated
        .replace("_identity(1n)", "_identity(10n)")
        .replace("_identity(2n)", "_identity(20n)");
    assert_ne!(generated, edited_native);
    fs::write(&native_path, &edited_native).unwrap();
    let current_source = original_source
        .replace("identity(1)", "identity(3)")
        .replace("identity(2)", "identity(4)");
    fs::write(&source_path, &current_source).unwrap();

    let preview = invoke(&directory, &["reverse", "preview", "app.uc", "app.js", "--json"]);
    assert!(preview.status.success(), "{}", String::from_utf8_lossy(&preview.stderr));
    let json: serde_json::Value = serde_json::from_slice(&preview.stdout).unwrap();
    assert_eq!(json["proposal_available"], false);
    assert_eq!(json["diagnostics"][0]["code"], "UC-RV-0004");
    let conflicts = json["conflicts"].as_array().unwrap();
    assert_eq!(conflicts.len(), 2);
    assert_eq!(conflicts[0]["symbol_name"], "left");
    assert_eq!(conflicts[0]["baseline_uc_expression"], "identity(1)");
    assert_eq!(conflicts[0]["current_uc_expression"], "identity(3)");
    assert_eq!(conflicts[0]["native_proposed_uc_expression"], "identity(10)");
    assert_eq!(conflicts[1]["symbol_name"], "right");
    assert_eq!(conflicts[1]["baseline_uc_expression"], "identity(2)");
    assert_eq!(conflicts[1]["current_uc_expression"], "identity(4)");
    assert_eq!(conflicts[1]["native_proposed_uc_expression"], "identity(20)");
    assert_eq!(fs::read_to_string(&source_path).unwrap(), current_source);
    assert_eq!(fs::read_to_string(&native_path).unwrap(), edited_native);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn reverse_preview_merges_independent_function_call_edits_across_targets() {
    for (target, extension, old_combine, new_combine, old_identity, new_identity) in [
        ("python", "py", "_combine(1, 2)", "_combine(10, 2)", "_identity(3)", "_identity(30)"),
        ("javascript", "js", "_combine(1n, 2n)", "_combine(10n, 2n)", "_identity(3n)", "_identity(30n)"),
    ] {
        let directory = sandbox();
        let source_path = directory.join("app.uc");
        let native_path = directory.join(format!("app.{extension}"));
        let original_source = "fn identity(value: Int) -> Int { return value; }\nfn combine(left: Int, right: Int) -> Int { return left + right; }\nfn main() { let total = combine(1, 2); let left = identity(3); let right = identity(4); }\n";
        fs::write(&source_path, original_source).unwrap();
        let built = invoke(&directory, &["build", "app.uc", "--target", target, "-o", native_path.file_name().unwrap().to_str().unwrap()]);
        assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));

        let generated = fs::read_to_string(&native_path).unwrap();
        let edited_native = generated
            .replace(old_combine, new_combine)
            .replace(old_identity, new_identity);
        assert_ne!(generated, edited_native);
        fs::write(&native_path, &edited_native).unwrap();
        let current_source = original_source
            .replace("combine(1, 2)", "combine(1, 20)")
            .replace("identity(4)", "identity(40)");
        fs::write(&source_path, &current_source).unwrap();

        let preview = invoke(&directory, &["reverse", "preview", "app.uc", native_path.file_name().unwrap().to_str().unwrap(), "--json"]);
        assert!(preview.status.success(), "{}", String::from_utf8_lossy(&preview.stderr));
        let json: serde_json::Value = serde_json::from_slice(&preview.stdout).unwrap();
        assert_eq!(json["proposal_available"], true, "{}", String::from_utf8_lossy(&preview.stdout));
        assert_eq!(json["proposal_edit_count"], 2);
        assert!(json["conflicts"].as_array().unwrap().is_empty());
        let proposal = json["proposal"].as_str().unwrap();
        assert!(proposal.contains("let total = combine(10, 20);"));
        assert!(proposal.contains("let left = identity(30);"));
        assert!(proposal.contains("let right = identity(40);"));

        let applied = invoke(&directory, &["reverse", "apply", "app.uc", native_path.file_name().unwrap().to_str().unwrap(), "--accept"]);
        assert!(applied.status.success(), "{}", String::from_utf8_lossy(&applied.stderr));
        let applied_source = fs::read_to_string(&source_path).unwrap();
        assert!(applied_source.contains("let total = combine(10, 20);"));
        assert!(applied_source.contains("let left = identity(30);"));
        assert!(applied_source.contains("let right = identity(40);"));
        fs::remove_dir_all(directory).unwrap();
    }
}

#[test]
fn reverse_preview_merges_independent_nested_argument_branches_across_targets() {
    for (target, extension, old_left, new_left, old_right, new_right) in [
        ("python", "py", "_combine(1, 2)", "_combine(10, 2)", "_combine(3, 4)", "_combine(3, 40)"),
        ("javascript", "js", "_combine(1n, 2n)", "_combine(10n, 2n)", "_combine(3n, 4n)", "_combine(3n, 40n)"),
    ] {
        let directory = sandbox();
        let source_path = directory.join("app.uc");
        let native_path = directory.join(format!("app.{extension}"));
        let original_source = "fn combine(left: Int, right: Int) -> Int { return left + right; }\nfn main() { let tree = combine(combine(1, 2), combine(3, 4)); }\n";
        fs::write(&source_path, original_source).unwrap();
        let built = invoke(&directory, &["build", "app.uc", "--target", target, "-o", native_path.file_name().unwrap().to_str().unwrap()]);
        assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));

        let generated = fs::read_to_string(&native_path).unwrap();
        let edited_native = generated
            .replace(old_left, new_left)
            .replace(old_right, new_right);
        assert_ne!(generated, edited_native);
        fs::write(&native_path, edited_native).unwrap();
        let current_source = original_source
            .replace("combine(1, 2)", "combine(1, 20)")
            .replace("combine(3, 4)", "combine(30, 4)");
        fs::write(&source_path, &current_source).unwrap();

        let preview = invoke(&directory, &["reverse", "preview", "app.uc", native_path.file_name().unwrap().to_str().unwrap(), "--json"]);
        assert!(preview.status.success(), "{}", String::from_utf8_lossy(&preview.stderr));
        let json: serde_json::Value = serde_json::from_slice(&preview.stdout).unwrap();
        assert_eq!(json["proposal_available"], true, "{}", String::from_utf8_lossy(&preview.stdout));
        assert_eq!(json["proposal_edit_count"], 1);
        assert!(json["conflicts"].as_array().unwrap().is_empty());
        assert!(json["proposal"].as_str().unwrap().contains("let tree = combine(combine(10, 20), combine(30, 40));"));
        fs::remove_dir_all(directory).unwrap();
    }
}

#[test]
fn reverse_preview_merges_binary_operator_and_independent_operand_edit_across_targets() {
    for (target, extension, old_native, new_native) in [
        ("python", "py", "_uc_add(1, 2)", "_uc_sub(1, 2)"),
        ("javascript", "js", "_uc_add(1n, 2n)", "_uc_sub(1n, 2n)"),
    ] {
        let directory = sandbox();
        let source_path = directory.join("app.uc");
        let native_path = directory.join(format!("app.{extension}"));
        let original_source = "fn main() { let result = 1 + 2; }\n";
        fs::write(&source_path, original_source).unwrap();
        let built = invoke(&directory, &["build", "app.uc", "--target", target, "-o", native_path.file_name().unwrap().to_str().unwrap()]);
        assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));

        let generated = fs::read_to_string(&native_path).unwrap();
        let edited_native = generated.replace(old_native, new_native);
        assert_ne!(generated, edited_native);
        fs::write(&native_path, &edited_native).unwrap();
        let current_source = original_source.replace("1 + 2", "1 + 20");
        fs::write(&source_path, &current_source).unwrap();

        let preview = invoke(&directory, &["reverse", "preview", "app.uc", native_path.file_name().unwrap().to_str().unwrap(), "--json"]);
        assert!(preview.status.success(), "{}", String::from_utf8_lossy(&preview.stderr));
        let json: serde_json::Value = serde_json::from_slice(&preview.stdout).unwrap();
        assert_eq!(json["proposal_available"], true, "{}", String::from_utf8_lossy(&preview.stdout));
        assert_eq!(json["proposal_edit_count"], 1);
        assert!(json["conflicts"].as_array().unwrap().is_empty());
        assert!(json["proposal"].as_str().unwrap().contains("let result = 1 - 20;"));
        fs::remove_dir_all(directory).unwrap();
    }
}

#[test]
fn reverse_preview_reports_conflicting_binary_operator_changes_across_targets() {
    for (target, extension, old_native, new_native) in [
        ("python", "py", "_uc_add(1, 2)", "_uc_mul(1, 2)"),
        ("javascript", "js", "_uc_add(1n, 2n)", "_uc_mul(1n, 2n)"),
    ] {
        let directory = sandbox();
        let source_path = directory.join("app.uc");
        let native_path = directory.join(format!("app.{extension}"));
        let original_source = "fn main() { let result = 1 + 2; }\n";
        fs::write(&source_path, original_source).unwrap();
        let built = invoke(&directory, &["build", "app.uc", "--target", target, "-o", native_path.file_name().unwrap().to_str().unwrap()]);
        assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));

        let generated = fs::read_to_string(&native_path).unwrap();
        let edited_native = generated.replace(old_native, new_native);
        assert_ne!(generated, edited_native);
        fs::write(&native_path, &edited_native).unwrap();
        let current_source = original_source.replace("1 + 2", "1 - 2");
        fs::write(&source_path, &current_source).unwrap();

        let preview = invoke(&directory, &["reverse", "preview", "app.uc", native_path.file_name().unwrap().to_str().unwrap(), "--json"]);
        assert!(preview.status.success(), "{}", String::from_utf8_lossy(&preview.stderr));
        let json: serde_json::Value = serde_json::from_slice(&preview.stdout).unwrap();
        assert_eq!(json["proposal_available"], false, "{}", String::from_utf8_lossy(&preview.stdout));
        assert_eq!(json["diagnostics"][0]["code"], "UC-RV-0004");
        assert_eq!(json["conflicts"].as_array().unwrap().len(), 1);
        let conflict = &json["conflicts"][0];
        assert_eq!(conflict["symbol_name"], "result");
        assert_eq!(conflict["baseline_uc_expression"], "1 + 2");
        assert_eq!(conflict["current_uc_expression"], "1 - 2");
        assert_eq!(conflict["native_proposed_uc_expression"], "1 * 2");
        fs::remove_dir_all(directory).unwrap();
    }
}

#[test]
fn reverse_preview_reports_overlapping_edit_inside_nested_call_argument_across_targets() {
    for (target, extension, old_native, new_native) in [
        ("python", "py", "_identity(1)", "_identity(10)"),
        ("javascript", "js", "_identity(1n)", "_identity(10n)"),
    ] {
        let directory = sandbox();
        let source_path = directory.join("app.uc");
        let native_path = directory.join(format!("app.{extension}"));
        let original_source = "fn identity(value: Int) -> Int { return value; }\nfn apply(left: Int, right: Int) -> Int { return left + right; }\nfn main() { let result = apply(identity(1), 2); }\n";
        fs::write(&source_path, original_source).unwrap();
        let built = invoke(&directory, &["build", "app.uc", "--target", target, "-o", native_path.file_name().unwrap().to_str().unwrap()]);
        assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));

        let generated = fs::read_to_string(&native_path).unwrap();
        let edited_native = generated.replace(old_native, new_native);
        assert_ne!(generated, edited_native);
        fs::write(&native_path, &edited_native).unwrap();
        let current_source = original_source.replace("identity(1)", "identity(20)");
        fs::write(&source_path, &current_source).unwrap();

        let preview = invoke(&directory, &["reverse", "preview", "app.uc", native_path.file_name().unwrap().to_str().unwrap(), "--json"]);
        assert!(preview.status.success(), "{}", String::from_utf8_lossy(&preview.stderr));
        let json: serde_json::Value = serde_json::from_slice(&preview.stdout).unwrap();
        assert_eq!(json["proposal_available"], false, "{}", String::from_utf8_lossy(&preview.stdout));
        assert_eq!(json["diagnostics"][0]["code"], "UC-RV-0004");
        assert_eq!(json["conflicts"].as_array().unwrap().len(), 1);
        let conflict = &json["conflicts"][0];
        assert_eq!(conflict["symbol_name"], "result");
        assert_eq!(conflict["baseline_uc_expression"], "apply(identity(1), 2)");
        assert_eq!(conflict["current_uc_expression"], "apply(identity(20), 2)");
        assert_eq!(conflict["native_proposed_uc_expression"], "apply(identity(10), 2)");
        fs::remove_dir_all(directory).unwrap();
    }
}

#[test]
fn reverse_preview_keeps_clean_expression_builds_byte_identical() {
    let original_source = b"// expressions remain unchanged on a clean preview\nfn identity(value: Int) -> Int { return value; }\nfn combine(left: Int, right: Int) -> Int { return left + right; }\nfn main() { let count = 7; let enabled = true; let message = \"line\\nleaf\"; let copy = count; let negative = -count; let grouped = (count + 2) * 3; let nested = combine(identity(count), grouped); let disabled = !enabled; print(\"ready\"); }\n";
    for (target, extension) in [("python", "py"), ("javascript", "js")] {
        let directory = sandbox();
        let source_path = directory.join("app.uc");
        let native_path = directory.join(format!("app.{extension}"));
        let manifest_path = directory.join(format!("app.{extension}.ucmanifest"));
        fs::write(&source_path, original_source).unwrap();
        let built = invoke(&directory, &["build", "app.uc", "--target", target, "-o", native_path.file_name().unwrap().to_str().unwrap()]);
        assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));

        let original_native = fs::read(&native_path).unwrap();
        let original_manifest = fs::read(&manifest_path).unwrap();
        let preview = invoke(&directory, &["reverse", "preview", "app.uc", native_path.file_name().unwrap().to_str().unwrap(), "--json"]);
        assert!(preview.status.success(), "{}", String::from_utf8_lossy(&preview.stderr));
        let json: serde_json::Value = serde_json::from_slice(&preview.stdout).unwrap();
        assert_eq!(json["state"], "clean");
        assert_eq!(json["writes"], false);
        assert_eq!(fs::read(&source_path).unwrap(), original_source);
        assert_eq!(fs::read(&native_path).unwrap(), original_native);
        assert_eq!(fs::read(&manifest_path).unwrap(), original_manifest);
        fs::remove_dir_all(directory).unwrap();
    }
}

#[test]
fn reverse_preview_aggregates_multiple_native_line_diagnostics() {
    let directory = sandbox();
    let source_path = directory.join("app.uc");
    let native_path = directory.join("app.py");
    let original_source = "fn main() { let first = 1; let second = 2; let third = 3; }\n";
    fs::write(&source_path, original_source).unwrap();
    let built = invoke(&directory, &["build", "app.uc", "-o", "app.py"]);
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));

    let generated = fs::read_to_string(&native_path).unwrap();
    let mut lines: Vec<String> = generated.lines().map(str::to_owned).collect();
    let first_index = lines.iter().position(|line| line.contains("_first = ")).unwrap();
    let second_index = lines.iter().position(|line| line.contains("_second = ")).unwrap();
    let third_index = lines.iter().position(|line| line.contains("_third = ")).unwrap();
    let first_before = lines[first_index].clone();
    let second_before = lines[second_index].clone();
    let third_before = lines[third_index].clone();
    lines[first_index] = first_before.replace(" = 1", " = native_call(1)");
    lines[second_index] = second_before.replace("_second = ", "_renamed = ");
    lines[third_index] = third_before.replace(" = 3", " = another_native_call(3)");
    let edited_native = format!("{}\n", lines.join("\n"));
    fs::write(&native_path, &edited_native).unwrap();

    let preview = invoke(&directory, &["reverse", "preview", "app.uc", "app.py", "--json"]);
    assert!(preview.status.success(), "{}", String::from_utf8_lossy(&preview.stderr));
    let json: serde_json::Value = serde_json::from_slice(&preview.stdout).unwrap();
    assert_eq!(json["proposal_available"], false);
    assert_eq!(json["proposal"], serde_json::Value::Null);
    let diagnostics = json["diagnostics"].as_array().unwrap();
    assert_eq!(diagnostics.len(), 3, "{}", String::from_utf8_lossy(&preview.stdout));
    assert_eq!(diagnostics[0]["code"], "UC-RV-0001");
    assert_eq!(diagnostics[0]["native_line"], first_index + 1);
    assert_eq!(diagnostics[0]["baseline_native_line"], first_before);
    assert_eq!(diagnostics[0]["current_native_line"], lines[first_index]);
    assert_eq!(diagnostics[1]["code"], "UC-RV-0003");
    assert_eq!(diagnostics[1]["native_line"], second_index + 1);
    assert_eq!(diagnostics[2]["code"], "UC-RV-0001");
    assert_eq!(diagnostics[2]["native_line"], third_index + 1);
    assert_eq!(fs::read_to_string(&source_path).unwrap(), original_source);

    let human = invoke(&directory, &["reverse", "preview", "app.uc", "app.py"]);
    assert!(human.status.success());
    let human_output = String::from_utf8_lossy(&human.stdout);
    assert!(human_output.contains("diagnostic: UC-RV-0001 [unsupported_native_syntax]"));
    assert!(human_output.contains("diagnostic: UC-RV-0003 [ambiguous_symbol_mapping]"));
    assert!(human_output.contains("    baseline:"));
    assert!(human_output.contains("    current:  "));
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn reverse_preview_classifies_line_ending_only_changes_as_layout_diagnostics() {
    let directory = sandbox();
    fs::write(directory.join("app.uc"), "fn main() { print(1); }\n").unwrap();
    let built = invoke(&directory, &["build", "app.uc", "-o", "app.py"]);
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));

    let native_path = directory.join("app.py");
    let generated = fs::read_to_string(&native_path).unwrap();
    let line_ending_edit = generated.replace('\n', "\r\n");
    assert_ne!(generated, line_ending_edit);
    fs::write(&native_path, line_ending_edit).unwrap();

    let preview = invoke(&directory, &["reverse", "preview", "app.uc", "app.py", "--json"]);
    assert!(preview.status.success(), "{}", String::from_utf8_lossy(&preview.stderr));
    let json: serde_json::Value = serde_json::from_slice(&preview.stdout).unwrap();
    assert_eq!(json["proposal_available"], false);
    assert_eq!(json["diagnostics"].as_array().unwrap().len(), 1);
    assert_eq!(json["diagnostics"][0]["code"], "UC-RV-0002");
    assert_eq!(json["diagnostics"][0]["kind"], "native_layout_changed");
    assert!(json["reason"].as_str().unwrap().contains("formatting-only edits"));
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn reverse_preview_maps_python_unary_binary_and_grouped_initializers() {
    let directory = sandbox();
    let source_path = directory.join("app.uc");
    let native_path = directory.join("app.py");
    let original_source = "fn main() { let a = 1; let b = 2; let calc = a + b * 3; let grouped = (a + b) * 2; let enabled = !false; }\n";
    fs::write(&source_path, original_source).unwrap();
    let built = invoke(&directory, &["build", "app.uc", "-o", "app.py"]);
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));

    let generated = fs::read_to_string(&native_path).unwrap();
    let local_name = |name: &str| {
        generated.lines()
            .find(|line| line.contains(&format!("_{name} = ")))
            .unwrap()
            .trim()
            .split_once(" = ")
            .unwrap()
            .0
            .to_owned()
    };
    let a = local_name("a");
    let b = local_name("b");
    let calc = local_name("calc");
    let grouped = local_name("grouped");
    let original_calc = format!("{calc} = _uc_add({a}, _uc_mul({b}, 3))");
    let edited_calc = format!("{calc} = _uc_sub({b}, _uc_mul({a}, 4))");
    let original_grouped = format!("{grouped} = _uc_mul((_uc_add({a}, {b})), 2)");
    let edited_grouped = format!("{grouped} = _uc_mul((_uc_sub({b}, {a})), 4)");
    let edited_native = generated
        .replace(&original_calc, &edited_calc)
        .replace(&original_grouped, &edited_grouped)
        .replace("_enabled = (not False)", "_enabled = (not True)");
    assert_ne!(generated, edited_native);
    fs::write(&native_path, edited_native).unwrap();
    let current_source = original_source.replace("let b = 2", "let b = 5");
    fs::write(&source_path, &current_source).unwrap();

    let preview = invoke(&directory, &["reverse", "preview", "app.uc", "app.py", "--json"]);
    assert!(preview.status.success(), "{}", String::from_utf8_lossy(&preview.stderr));
    let json: serde_json::Value = serde_json::from_slice(&preview.stdout).unwrap();
    assert_eq!(json["proposal_available"], true, "{}", String::from_utf8_lossy(&preview.stdout));
    assert_eq!(json["proposal_edit_count"], 3);
    let proposal = json["proposal"].as_str().unwrap();
    assert!(proposal.contains("let b = 5;"));
    assert!(proposal.contains("let calc = b - a * 4;"));
    assert!(proposal.contains("let grouped = (b - a) * 4;"));
    assert!(proposal.contains("let enabled = !true;"));

    let applied = invoke(&directory, &["reverse", "apply", "app.uc", "app.py", "--accept"]);
    assert!(applied.status.success(), "{}", String::from_utf8_lossy(&applied.stderr));
    let applied_source = fs::read_to_string(&source_path).unwrap();
    assert!(applied_source.contains("let calc = b - a * 4;"));
    assert!(applied_source.contains("let grouped = (b - a) * 4;"));
    assert!(applied_source.contains("let enabled = !true;"));
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn reverse_preview_reports_javascript_binary_initializer_conflict_as_expression() {
    let directory = sandbox();
    let source_path = directory.join("app.uc");
    let native_path = directory.join("app.js");
    let original_source = "fn main() { let left = true; let right = false; let choose = left && !right; }\n";
    fs::write(&source_path, original_source).unwrap();
    let built = invoke(&directory, &["build", "app.uc", "--target", "javascript", "-o", "app.js"]);
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));

    let generated = fs::read_to_string(&native_path).unwrap();
    let local_name = |name: &str| {
        let declaration = generated.lines()
            .find(|line| line.contains(&format!("_{name} = ")))
            .unwrap()
            .trim();
        let assignment = declaration
            .strip_prefix("const ")
            .or_else(|| declaration.strip_prefix("let "))
            .unwrap();
        assignment
            .split_once(" = ")
            .unwrap()
            .0
            .to_owned()
    };
    let left = local_name("left");
    let right = local_name("right");
    let choose = generated.lines().find(|line| line.contains("_choose = ")).unwrap();
    let edited_choose = choose.replace(&format!("({left} && (!{right}))"), &format!("({right} || (!{left}))"));
    let edited_native = generated.replace(choose, &edited_choose);
    assert_ne!(generated, edited_native);
    fs::write(&native_path, edited_native).unwrap();
    let current_source = original_source.replace("left && !right", "false && !right");
    fs::write(&source_path, &current_source).unwrap();

    let preview = invoke(&directory, &["reverse", "preview", "app.uc", "app.js", "--json"]);
    assert!(preview.status.success(), "{}", String::from_utf8_lossy(&preview.stderr));
    let json: serde_json::Value = serde_json::from_slice(&preview.stdout).unwrap();
    assert_eq!(json["proposal_available"], false, "{}", String::from_utf8_lossy(&preview.stdout));
    let conflict = &json["conflicts"][0];
    assert_eq!(conflict["symbol_kind"], "local");
    assert_eq!(conflict["symbol_name"], "choose");
    assert_eq!(conflict["baseline_uc_expression"], "left && !right");
    assert_eq!(conflict["current_uc_expression"], "false && !right");
    assert_eq!(conflict["native_proposed_uc_expression"], "right || !left");
    assert_eq!(fs::read_to_string(&source_path).unwrap(), current_source);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn reverse_preview_rejects_expression_edit_that_would_drop_uc_comment() {
    let directory = sandbox();
    let source_path = directory.join("app.uc");
    let native_path = directory.join("app.py");
    let source = "fn main() { let a = 1; let b = 2; let result = a /* retain this comment */ + b; }\n";
    fs::write(&source_path, source).unwrap();
    let built = invoke(&directory, &["build", "app.uc", "-o", "app.py"]);
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));

    let generated = fs::read_to_string(&native_path).unwrap();
    let result_line = generated.lines().find(|line| line.contains("_result = ")).unwrap();
    let edited_line = result_line.replace("_uc_add(", "_uc_sub(");
    let edited_native = generated.replace(result_line, &edited_line);
    assert_ne!(generated, edited_native);
    fs::write(&native_path, edited_native).unwrap();

    let preview = invoke(&directory, &["reverse", "preview", "app.uc", "app.py", "--json"]);
    assert!(preview.status.success(), "{}", String::from_utf8_lossy(&preview.stderr));
    let json: serde_json::Value = serde_json::from_slice(&preview.stdout).unwrap();
    assert_eq!(json["proposal_available"], false);
    assert!(json["reason"].as_str().unwrap().contains("refusing to discard it"));
    assert_eq!(json["writes"], false);
    assert_eq!(fs::read_to_string(&source_path).unwrap(), source);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn reverse_preview_maps_multiple_print_string_edits_across_functions() {
    let directory = sandbox();
    let source_path = directory.join("app.uc");
    let native_path = directory.join("app.py");
    let original_source = "// preserve formatting\nfn helper() { print(\"old helper\"); }\nfn main() { print(\"old main\"); }\n";
    fs::write(&source_path, original_source).unwrap();
    let built = invoke(&directory, &["build", "app.uc", "-o", "app.py"]);
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));

    let generated = fs::read_to_string(&native_path).unwrap();
    let edited_native = generated
        .replace("_uc_print(\"old helper\")", "_uc_print(\"new helper\")")
        .replace("_uc_print(\"old main\")", "_uc_print(\"new main\")");
    assert_ne!(generated, edited_native);
    fs::write(&native_path, &edited_native).unwrap();
    let current_source = format!("// independent UC edit\n{original_source}");
    fs::write(&source_path, &current_source).unwrap();

    let preview = invoke(&directory, &["reverse", "preview", "app.uc", "app.py", "--json"]);
    assert!(preview.status.success(), "{}", String::from_utf8_lossy(&preview.stderr));
    let json = String::from_utf8_lossy(&preview.stdout);
    assert!(json.contains("\"proposal_available\":true"), "{json}");
    assert!(json.contains("\"proposal_edit_count\":2"), "{json}");
    assert!(json.contains("new helper"), "{json}");
    assert!(json.contains("new main"), "{json}");
    assert!(json.contains("preserve formatting"), "{json}");
    assert!(json.contains("\"writes\":false"), "{json}");
    let json_value: serde_json::Value = serde_json::from_slice(&preview.stdout).unwrap();
    let edits = json_value["proposal_edits"].as_array().unwrap();
    assert_eq!(edits.len(), 2);
    assert_eq!(edits[0]["function"], "helper");
    let symbol_id = edits[0]["symbol_id"].as_str().unwrap();
    assert_eq!(symbol_id.len(), 16);
    assert!(symbol_id.chars().all(|ch| ch.is_ascii_hexdigit()));
    assert_eq!(edits[0]["source_line"], 3);
    assert_eq!(edits[0]["old_uc_literal"], "\"old helper\"");
    assert_eq!(edits[0]["new_uc_literal"], "\"new helper\"");
    assert_eq!(fs::read_to_string(&source_path).unwrap(), current_source);

    let text_preview = invoke(&directory, &["reverse", "preview", "app.uc", "app.py"]);
    assert!(text_preview.status.success(), "{}", String::from_utf8_lossy(&text_preview.stderr));
    let diff = String::from_utf8_lossy(&text_preview.stdout);
    for value in ["old helper", "new helper", "old main", "new main"] {
        assert!(diff.contains(value), "{diff}");
    }
    assert!(diff.contains(&format!("edit: helper#{symbol_id} at UC 3:")), "{diff}");
    assert!(diff.contains("edit: main#"), "{diff}");
    assert!(diff.contains("at UC 4:"), "{diff}");

    let applied = invoke(&directory, &["reverse", "apply", "app.uc", "app.py", "--accept"]);
    assert!(applied.status.success(), "{}", String::from_utf8_lossy(&applied.stderr));
    let applied_source = fs::read_to_string(&source_path).unwrap();
    assert!(applied_source.contains("print(\"new helper\")"));
    assert!(applied_source.contains("print(\"new main\")"));
    assert!(applied_source.starts_with("// independent UC edit\n// preserve formatting\n"));
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn reverse_preview_maps_canonical_python_escaped_string_literals() {
    let directory = sandbox();
    let source_path = directory.join("app.uc");
    let native_path = directory.join("app.py");
    fs::write(&source_path, r#"fn main() { print("old\n"); }"#).unwrap();
    let built = invoke(&directory, &["build", "app.uc", "-o", "app.py"]);
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));

    let generated = fs::read_to_string(&native_path).unwrap();
    let noncanonical_escape = generated.replace("_uc_print(\"old\\n\")", "_uc_print(\"old\\x0a\")");
    fs::write(&native_path, &noncanonical_escape).unwrap();
    let rejected = invoke(&directory, &["reverse", "preview", "app.uc", "app.py", "--json"]);
    assert!(rejected.status.success(), "{}", String::from_utf8_lossy(&rejected.stderr));
    let rejected_json = String::from_utf8_lossy(&rejected.stdout);
    assert!(rejected_json.contains("\"proposal_available\":false"), "{rejected_json}");
    assert!(rejected_json.contains("canonical generated print-literal syntax"), "{rejected_json}");

    let escaped_literal = r#""quote: \" slash: \\ line\n tab\t nul\x00""#;
    let edited_native = generated.replace(
        "_uc_print(\"old\\n\")",
        &format!("_uc_print({escaped_literal})"),
    );
    assert_ne!(generated, edited_native);
    fs::write(&native_path, edited_native).unwrap();

    let preview = invoke(&directory, &["reverse", "preview", "app.uc", "app.py", "--json"]);
    assert!(preview.status.success(), "{}", String::from_utf8_lossy(&preview.stderr));
    let preview_json = String::from_utf8_lossy(&preview.stdout);
    assert!(preview_json.contains("\"proposal_available\":true"), "{preview_json}");
    assert!(preview_json.contains("\"proposal_edit_count\":1"), "{preview_json}");

    let applied = invoke(&directory, &["reverse", "apply", "app.uc", "app.py", "--accept"]);
    assert!(applied.status.success(), "{}", String::from_utf8_lossy(&applied.stderr));
    assert_eq!(
        fs::read_to_string(&source_path).unwrap(),
        r#"fn main() { print("quote: \" slash: \\ line\n tab\t nul\0"); }"#,
    );
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn reverse_preview_maps_integer_boolean_and_string_print_literals() {
    let directory = sandbox();
    let source_path = directory.join("app.uc");
    let native_path = directory.join("app.py");
    fs::write(&source_path, "fn main() { print(1); print(true); print(\"old\"); print(4); }\n").unwrap();
    let built = invoke(&directory, &["build", "app.uc", "-o", "app.py"]);
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));

    let generated = fs::read_to_string(&native_path).unwrap();
    let noncanonical_negative = generated.replace("_uc_print(1)", "_uc_print(-7)");
    fs::write(&native_path, &noncanonical_negative).unwrap();
    let unsupported = invoke(&directory, &["reverse", "preview", "app.uc", "app.py", "--json"]);
    assert!(unsupported.status.success(), "{}", String::from_utf8_lossy(&unsupported.stderr));
    assert!(String::from_utf8_lossy(&unsupported.stdout).contains("\"proposal_available\":false"));

    let edited_native = generated
        .replace("_uc_print(1)", "_uc_print(_uc_neg(7))")
        .replace("_uc_print(True)", "_uc_print(False)")
        .replace("_uc_print(\"old\")", "_uc_print(\"new\")")
        .replace("_uc_print(4)", "_uc_print(-9223372036854775808)");
    assert_ne!(generated, edited_native);
    fs::write(&native_path, &edited_native).unwrap();

    let preview = invoke(&directory, &["reverse", "preview", "app.uc", "app.py", "--json"]);
    assert!(preview.status.success(), "{}", String::from_utf8_lossy(&preview.stderr));
    let json = String::from_utf8_lossy(&preview.stdout);
    assert!(json.contains("\"proposal_available\":true"), "{json}");
    assert!(json.contains("\"proposal_edit_count\":4"), "{json}");
    assert!(json.contains("print(-7)"), "{json}");
    assert!(json.contains("print(false)"), "{json}");
    assert!(json.contains("print(\\\"new\\\")"), "{json}");
    assert!(json.contains("print(-9223372036854775808)"), "{json}");

    let applied = invoke(&directory, &["reverse", "apply", "app.uc", "app.py", "--accept"]);
    assert!(applied.status.success(), "{}", String::from_utf8_lossy(&applied.stderr));
    let applied_source = fs::read_to_string(&source_path).unwrap();
    assert!(applied_source.contains("print(-7)"));
    assert!(applied_source.contains("print(false)"));
    assert!(applied_source.contains("print(\"new\")"));
    assert!(applied_source.contains("print(-9223372036854775808)"));
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn reverse_preview_maps_float_prints_and_direct_local_initializers() {
    for (target, native_name, old_print, new_print, old_negative_print, new_negative_print, old_local, new_local) in [
        ("python", "app.py", "_uc_print(1.25)", "_uc_print(4.5)", "_uc_print((-0.0))", "_uc_print((-0.5))", " = 2.5", " = 3.125"),
        ("javascript", "app.js", "_uc_print(1.25);", "_uc_print(4.5);", "_uc_print((-0));", "_uc_print((-0.5));", " = 2.5;", " = 3.125;"),
    ] {
        let directory = sandbox();
        let source_path = directory.join("app.uc");
        let native_path = directory.join(native_name);
        fs::write(&source_path, "fn main() { print(1.25); print(-1e-400); let rate: Float = 2.5; }\n").unwrap();

        let build_args = if target == "python" {
            vec!["build", "app.uc", "-o", native_name]
        } else {
            vec!["build", "app.uc", "--target", "javascript", "-o", native_name]
        };
        let built = invoke(&directory, &build_args);
        assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));

        let generated = fs::read_to_string(&native_path).unwrap();
        assert!(generated.contains(old_print), "{generated}");
        assert!(generated.contains(old_local), "{generated}");
        let edited_native = generated
            .replacen(old_print, new_print, 1)
            .replacen(old_negative_print, new_negative_print, 1)
            .replacen(old_local, new_local, 1);
        assert_ne!(generated, edited_native);
        fs::write(&native_path, &edited_native).unwrap();

        let preview = invoke(&directory, &["reverse", "preview", "app.uc", native_name, "--json"]);
        assert!(preview.status.success(), "{}", String::from_utf8_lossy(&preview.stderr));
        let preview_json: serde_json::Value = serde_json::from_slice(&preview.stdout).unwrap();
        assert_eq!(preview_json["proposal_available"], true, "{}", String::from_utf8_lossy(&preview.stdout));
        assert_eq!(preview_json["proposal_edit_count"], 3, "{}", String::from_utf8_lossy(&preview.stdout));

        let applied = invoke(&directory, &["reverse", "apply", "app.uc", native_name, "--accept"]);
        assert!(applied.status.success(), "{}", String::from_utf8_lossy(&applied.stderr));
        let applied_source = fs::read_to_string(&source_path).unwrap();
        assert!(applied_source.contains("print(4.5)"), "{applied_source}");
        assert!(applied_source.contains("print(-0.5)"), "{applied_source}");
        assert!(applied_source.contains("let rate: Float = 3.125"), "{applied_source}");
        assert_eq!(fs::read_to_string(&native_path).unwrap(), edited_native);
        fs::remove_dir_all(directory).unwrap();
    }
}

#[test]
fn reverse_preview_maps_float_binary_arithmetic_on_python_and_javascript() {
    for (target, native_name) in [("python", "app.py"), ("javascript", "app.js")] {
        let directory = sandbox();
        let source_path = directory.join("app.uc");
        let native_path = directory.join(native_name);
        fs::write(
            &source_path,
            "fn main() { let add: Float = 1.25 + 2.5; let subtract: Float = 4.0 - 1.5; let multiply: Float = 2.0 * 3.0; let divide: Float = 6.0 / 2.0; let remainder: Float = 7.0 % 2.0; let merged: Float = 8.0 + 9.0; }\n",
        )
        .unwrap();

        let build_args = if target == "python" {
            vec!["build", "app.uc", "-o", native_name]
        } else {
            vec!["build", "app.uc", "--target", "javascript", "-o", native_name]
        };
        let built = invoke(&directory, &build_args);
        assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));

        let generated = fs::read_to_string(&native_path).unwrap();
        let (four, two, three, five, six, seven, eight, nine, eleven) = if target == "python" {
            ("4.0", "2.0", "3.0", "5.0", "6.0", "7.0", "8.0", "9.0", "11.0")
        } else {
            ("4", "2", "3", "5", "6", "7", "8", "9", "11")
        };
        let edited_native = generated
            .replace("_uc_float_add(1.25, 2.5)", "_uc_float_add(1.25, 4.5)")
            .replace(&format!("_uc_float_sub({four}, 1.5)"), &format!("_uc_float_add({four}, 1.5)"))
            .replace(&format!("_uc_float_mul({two}, {three})"), &format!("_uc_float_mul({two}, {five})"))
            .replace(&format!("_uc_float_div({six}, {two})"), &format!("_uc_float_rem({six}, {two})"))
            .replace(&format!("_uc_float_rem({seven}, {two})"), &format!("_uc_float_div({seven}, {two})"))
            .replace(&format!("_uc_float_add({eight}, {nine})"), &format!("_uc_float_add({eight}, {eleven})"));
        assert_ne!(generated, edited_native);
        let source_with_current_edit = fs::read_to_string(&source_path)
            .unwrap()
            .replace(
                "let merged: Float = 8.0 + 9.0;",
                "let merged: Float = 10.0 + 9.0;",
            );
        fs::write(&source_path, source_with_current_edit).unwrap();
        fs::write(&native_path, &edited_native).unwrap();

        let preview = invoke(&directory, &["reverse", "preview", "app.uc", native_name, "--json"]);
        assert!(preview.status.success(), "{}", String::from_utf8_lossy(&preview.stderr));
        let preview_json: serde_json::Value = serde_json::from_slice(&preview.stdout).unwrap();
        assert_eq!(preview_json["proposal_available"], true, "{}", String::from_utf8_lossy(&preview.stdout));
        assert_eq!(preview_json["proposal_edit_count"], 6, "{}", String::from_utf8_lossy(&preview.stdout));

        let applied = invoke(&directory, &["reverse", "apply", "app.uc", native_name, "--accept"]);
        assert!(applied.status.success(), "{}", String::from_utf8_lossy(&applied.stderr));
        let applied_source = fs::read_to_string(&source_path).unwrap();
        for expression in [
            "let add: Float = 1.25 + 4.5;",
            "let subtract: Float = 4.0 + 1.5;",
            "let multiply: Float = 2.0 * 5.0;",
            "let divide: Float = 6.0 % 2.0;",
            "let remainder: Float = 7.0 / 2.0;",
            "let merged: Float = 10.0 + 11.0;",
        ] {
            assert!(applied_source.contains(expression), "{applied_source}");
        }
        assert_eq!(fs::read_to_string(&native_path).unwrap(), edited_native);
        fs::remove_dir_all(directory).unwrap();
    }
}

#[test]
fn reverse_float_groups_preserve_signed_zero_and_refuse_conflicts_and_wrong_helpers() {
    for (target, native, zero) in [("python", "app.py", "0.0"), ("javascript", "app.js", "0")] {
        let directory = sandbox();
        let source = directory.join("app.uc");
        let output = directory.join(native);
        let original = "fn main() { let x: Float = (1.5 + 2.5) * -0.0; }\n";
        fs::write(&source, original).unwrap();
        let built = invoke(&directory, &["build", "app.uc", "--target", target, "-o", native]);
        assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
        let generated = fs::read_to_string(&output).unwrap();
        assert!(generated.contains(&format!("_uc_float_mul((_uc_float_add(1.5, 2.5)), (-{zero}))")));
        let preview = || {
            let result = invoke(&directory, &["reverse", "preview", "app.uc", native, "--json"]);
            assert!(result.status.success());
            serde_json::from_slice::<serde_json::Value>(&result.stdout).unwrap()
        };
        for invalid in ["_uc_add(1.5, 3.5)", "(1.5 + 3.5)"] {
            fs::write(&output, generated.replace("_uc_float_add(1.5, 2.5)", invalid)).unwrap();
            assert_eq!(preview()["proposal_available"], false);
            assert!(!invoke(&directory, &["reverse", "apply", "app.uc", native, "--accept"]).status.success());
            assert_eq!(fs::read_to_string(&source).unwrap(), original);
            assert!(!directory.join("app.uc.ucundo").exists());
        }
        let edited = generated.replace("_uc_float_add(1.5, 2.5)", "_uc_float_add(1.5, 3.5)");
        fs::write(&output, &edited).unwrap();
        fs::write(&source, original.replace("2.5", "4.5")).unwrap();
        assert_eq!(preview()["diagnostics"][0]["code"], "UC-RV-0004");
        fs::write(&source, original).unwrap();
        assert!(invoke(&directory, &["reverse", "apply", "app.uc", native, "--accept"]).status.success());
        assert_eq!(fs::read_to_string(&source).unwrap(), original.replace("2.5", "3.5"));
        assert!(invoke(&directory, &["reverse", "undo", "app.uc", native]).status.success());
        assert_eq!(fs::read_to_string(&source).unwrap(), original);
        assert_eq!(fs::read_to_string(&output).unwrap(), edited);
        fs::remove_dir_all(directory).unwrap();
    }
}

#[test]
fn reverse_preview_apply_and_undo_support_javascript_print_literals() {
    let directory = sandbox();
    let source_path = directory.join("app.uc");
    let native_path = directory.join("app.js");
    let manifest_path = directory.join("app.js.ucmanifest");
    let checkpoint_path = directory.join("app.uc.ucundo");
    let original_source = b"// retain this comment\nfn helper() { print(\"old helper\"); }\nfn main() { print(1); print(true); print(\"old\"); }\n";
    fs::write(&source_path, original_source).unwrap();
    let built = invoke(&directory, &["build", "app.uc", "--target", "javascript", "-o", "app.js"]);
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    assert!(fs::read_to_string(&manifest_path).unwrap().starts_with("UC-GENERATED-MANIFEST 2\n"));
    let original_manifest = fs::read(&manifest_path).unwrap();
    let generated = fs::read_to_string(&native_path).unwrap();
    let escaped_literal = r#""quote: \" slash: \\ line\n tab\t separator\u2028""#;
    let edited_native = generated
        .replace("_uc_print(\"old helper\")", &format!("_uc_print({escaped_literal})"))
        .replace("_uc_print(1n)", "_uc_print(_uc_neg(7n))")
        .replace("_uc_print(true)", "_uc_print(false)")
        .replace("_uc_print(\"old\")", "_uc_print(\"new\")");
    assert_ne!(generated, edited_native);
    fs::write(&native_path, &edited_native).unwrap();

    let preview = invoke(&directory, &["reverse", "preview", "app.uc", "app.js", "--json"]);
    assert!(preview.status.success(), "{}", String::from_utf8_lossy(&preview.stderr));
    let preview_json = String::from_utf8_lossy(&preview.stdout);
    assert!(preview_json.contains("\"target\":\"javascript\""), "{preview_json}");
    assert!(preview_json.contains("\"proposal_available\":true"), "{preview_json}");
    assert!(preview_json.contains("\"proposal_edit_count\":4"), "{preview_json}");
    assert!(preview_json.contains("print(-7)"), "{preview_json}");
    assert!(preview_json.contains("print(false)"), "{preview_json}");
    assert!(preview_json.contains("separator"), "{preview_json}");

    let applied = invoke(&directory, &["reverse", "apply", "app.uc", "app.js", "--accept", "--json"]);
    assert!(applied.status.success(), "{}", String::from_utf8_lossy(&applied.stderr));
    assert!(String::from_utf8_lossy(&applied.stdout).contains("\"target\":\"javascript\""));
    let applied_source = fs::read_to_string(&source_path).unwrap();
    assert!(applied_source.contains("print(-7); print(false); print(\"new\")"));
    assert!(applied_source.contains("print(\"quote: \\\" slash: \\\\ line\\n tab\\t separator\u{2028}\")"));
    assert!(checkpoint_path.is_file());
    assert_eq!(fs::read(&native_path).unwrap(), edited_native.as_bytes());
    assert_eq!(fs::read(&manifest_path).unwrap(), original_manifest);

    let undone = invoke(&directory, &["reverse", "undo", "app.uc", "app.js", "--json"]);
    assert!(undone.status.success(), "{}", String::from_utf8_lossy(&undone.stderr));
    assert!(String::from_utf8_lossy(&undone.stdout).contains("\"target\":\"javascript\""));
    assert_eq!(fs::read(&source_path).unwrap(), original_source);
    assert!(!checkpoint_path.exists());
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn reverse_preview_does_not_map_python_launcher_edits_to_a_uc_function() {
    let directory = sandbox();
    fs::write(directory.join("app.uc"), "fn main() { print(\"hello\"); }\n").unwrap();
    let built = invoke(&directory, &["build", "app.uc", "-o", "app.py"]);
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));

    let native_path = directory.join("app.py");
    let generated = fs::read_to_string(&native_path).unwrap();
    let launcher = generated.lines().find(|line| line.trim_start().starts_with("_uc_fn_")).unwrap();
    let edited = generated.replace(launcher, "    _uc_print(\"launcher edit\")");
    fs::write(&native_path, edited).unwrap();

    let preview = invoke(&directory, &["reverse", "preview", "app.uc", "app.py", "--json"]);
    assert!(preview.status.success(), "{}", String::from_utf8_lossy(&preview.stderr));
    let result = String::from_utf8_lossy(&preview.stdout);
    assert!(result.contains("\"proposal_available\":false"));
    assert!(result.contains("not inside a generated UC function"));
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn reverse_apply_requires_explicit_acceptance_and_does_not_write_without_it() {
    let directory = sandbox();
    let source_path = directory.join("app.uc");
    let native_path = directory.join("app.py");
    let original_source = b"fn main() { print(\"old\"); }\n";
    fs::write(&source_path, original_source).unwrap();
    let built = invoke(&directory, &["build", "app.uc", "-o", "app.py"]);
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let generated = fs::read(&native_path).unwrap();
    let edited = String::from_utf8(generated.clone()).unwrap().replace("_uc_print(\"old\")", "_uc_print(\"native\")");
    assert_ne!(generated, edited.as_bytes());
    fs::write(&native_path, edited.as_bytes()).unwrap();

    let refused = invoke(&directory, &["reverse", "apply", "app.uc", "app.py", "--json"]);
    assert_eq!(refused.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&refused.stderr).contains("requires explicit --accept"));
    assert_eq!(fs::read(&source_path).unwrap(), original_source);
    assert_eq!(fs::read(&native_path).unwrap(), edited.as_bytes());
    assert!(!directory.join("app.uc.ucundo").exists());
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn reverse_apply_and_undo_restore_source_without_touching_generated_files() {
    let directory = sandbox();
    let source_path = directory.join("app.uc");
    let native_path = directory.join("app.py");
    let manifest_path = directory.join("app.py.ucmanifest");
    let checkpoint_path = directory.join("app.uc.ucundo");
    let original_source = b"// keep this comment\nfn main() { print(\"old\"); }\n";
    fs::write(&source_path, original_source).unwrap();
    let built = invoke(&directory, &["build", "app.uc", "-o", "app.py"]);
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let original_native = fs::read(&native_path).unwrap();
    let original_manifest = fs::read(&manifest_path).unwrap();
    let edited_native = String::from_utf8(original_native.clone()).unwrap().replace("_uc_print(\"old\")", "_uc_print(\"native\")");
    assert_ne!(original_native, edited_native.as_bytes());
    fs::write(&native_path, edited_native.as_bytes()).unwrap();

    let applied = invoke(&directory, &["reverse", "apply", "app.uc", "app.py", "--accept", "--json"]);
    assert!(applied.status.success(), "{}", String::from_utf8_lossy(&applied.stderr));
    assert!(String::from_utf8_lossy(&applied.stdout).contains("\"proposal_applied\":true"));
    assert!(fs::read_to_string(&source_path).unwrap().contains("fn main() { print(\"native\"); }"));
    assert!(checkpoint_path.is_file());
    assert_eq!(fs::read(&native_path).unwrap(), edited_native.as_bytes());
    assert_eq!(fs::read(&manifest_path).unwrap(), original_manifest);

    let undone = invoke(&directory, &["reverse", "undo", "app.uc", "app.py", "--json"]);
    assert!(undone.status.success(), "{}", String::from_utf8_lossy(&undone.stderr));
    assert!(String::from_utf8_lossy(&undone.stdout).contains("\"source_restored\":true"));
    assert_eq!(fs::read(&source_path).unwrap(), original_source);
    assert!(!checkpoint_path.exists());
    assert_eq!(fs::read(&native_path).unwrap(), edited_native.as_bytes());
    assert_eq!(fs::read(&manifest_path).unwrap(), original_manifest);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn reverse_undo_refuses_to_overwrite_later_uc_python_or_manifest_edits() {
    let directory = sandbox();
    let source_path = directory.join("app.uc");
    let native_path = directory.join("app.py");
    let manifest_path = directory.join("app.py.ucmanifest");
    let checkpoint_path = directory.join("app.uc.ucundo");
    let original_source = b"fn main() { print(\"old\"); }\n";
    fs::write(&source_path, original_source).unwrap();
    let built = invoke(&directory, &["build", "app.uc", "-o", "app.py"]);
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let original_native = fs::read(&native_path).unwrap();
    let original_manifest = fs::read(&manifest_path).unwrap();
    let edited_native = String::from_utf8(original_native.clone()).unwrap().replace("_uc_print(\"old\")", "_uc_print(\"native\")");
    fs::write(&native_path, edited_native.as_bytes()).unwrap();
    let applied = invoke(&directory, &["reverse", "apply", "app.uc", "app.py", "--accept"]);
    assert!(applied.status.success(), "{}", String::from_utf8_lossy(&applied.stderr));
    let applied_source = fs::read(&source_path).unwrap();
    assert_ne!(applied_source, original_source);

    let manual_source = b"// later UC work\nfn main() { print(\"native\"); }\n";
    fs::write(&source_path, manual_source).unwrap();
    let uc_conflict = invoke(&directory, &["reverse", "undo", "app.uc", "app.py"]);
    assert_eq!(uc_conflict.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&uc_conflict.stderr).contains("UC source changed after reverse apply"));
    assert_eq!(fs::read(&source_path).unwrap(), manual_source);
    assert!(checkpoint_path.is_file());

    fs::write(&source_path, &applied_source).unwrap();
    fs::write(&native_path, b"# later Python work\n").unwrap();
    let python_conflict = invoke(&directory, &["reverse", "undo", "app.uc", "app.py"]);
    assert_eq!(python_conflict.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&python_conflict.stderr).contains("generated output or manifest changed"));
    assert_eq!(fs::read(&source_path).unwrap(), applied_source);
    assert_eq!(fs::read(&native_path).unwrap(), b"# later Python work\n");
    assert!(checkpoint_path.is_file());

    fs::write(&native_path, &edited_native).unwrap();
    fs::write(&manifest_path, b"later manifest change\n").unwrap();
    let manifest_conflict = invoke(&directory, &["reverse", "undo", "app.uc", "app.py"]);
    assert_eq!(manifest_conflict.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&manifest_conflict.stderr).contains("generated output or manifest changed"));
    assert_eq!(fs::read(&source_path).unwrap(), applied_source);
    assert!(checkpoint_path.is_file());
    assert_ne!(fs::read(&manifest_path).unwrap(), original_manifest);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn reverse_apply_refuses_unsupported_python_edits_without_writing() {
    let directory = sandbox();
    let source_path = directory.join("app.uc");
    let native_path = directory.join("app.py");
    let original_source = b"fn main() { print(\"hello\"); }\n";
    fs::write(&source_path, original_source).unwrap();
    let built = invoke(&directory, &["build", "app.uc", "-o", "app.py"]);
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let generated = fs::read_to_string(&native_path).unwrap();
    let launcher = generated.lines().find(|line| line.trim_start().starts_with("_uc_fn_")).unwrap();
    let edited = generated.replace(launcher, "    _uc_print(\"unsupported\")");
    fs::write(&native_path, edited.as_bytes()).unwrap();

    let refused = invoke(&directory, &["reverse", "apply", "app.uc", "app.py", "--accept"]);
    assert_eq!(refused.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&refused.stderr).contains("no safe UC proposal is available"));
    assert_eq!(fs::read(&source_path).unwrap(), original_source);
    assert_eq!(fs::read(&native_path).unwrap(), edited.as_bytes());
    assert!(!directory.join("app.uc.ucundo").exists());
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn unmanaged_output_is_refused_without_force() {
    let directory = sandbox();
    fs::write(directory.join("app.uc"), "fn main() { print(\"generated\"); }").unwrap();
    fs::write(directory.join("app.py"), "user-owned output\n").unwrap();

    let refused = invoke(&directory, &["build", "app.uc", "-o", "app.py"]);
    assert_eq!(refused.status.code(), Some(2));
    assert_eq!(fs::read_to_string(directory.join("app.py")).unwrap(), "user-owned output\n");
    assert!(!directory.join("app.py.ucmanifest").exists());

    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn javascript_target_uses_the_matching_output_extension() {
    let directory = sandbox();
    fs::write(directory.join("app.uc"), "fn main() { print(7); }").unwrap();
    let result = invoke(
        &directory,
        &["build", "app.uc", "--target", "javascript", "-o", "app.js"],
    );
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    assert!(fs::read_to_string(directory.join("app.js")).unwrap().contains("7n"));
    assert!(directory.join("app.js.ucmanifest").exists());

    let wrong_extension = invoke(
        &directory,
        &["build", "app.uc", "--target", "javascript", "-o", "wrong.py"],
    );
    assert_eq!(wrong_extension.status.code(), Some(2));
    assert!(!directory.join("wrong.py").exists());
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn rust_target_uses_the_matching_output_extension_and_manifest() {
    let directory = sandbox();
    fs::write(directory.join("app.uc"), "fn main() { print(7); }").unwrap();
    let result = invoke(&directory, &["build", "app.uc", "--target", "rust"]);
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    let generated = fs::read_to_string(directory.join("app.rs")).unwrap();
    assert!(generated.contains("7i64"));
    let manifest = fs::read_to_string(directory.join("app.rs.ucmanifest")).unwrap();
    assert!(manifest.contains("target=rust\n"));

    let wrong_extension = invoke(
        &directory,
        &["build", "app.uc", "--target", "rust", "-o", "wrong.py"],
    );
    assert_eq!(wrong_extension.status.code(), Some(2));
    assert!(!directory.join("wrong.py").exists());
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn typescript_models_export_all_saved_models_independently_of_routes() {
    let dir = sandbox();
    let mut previous = None;
    for split in ["single", "function"] {
        assert!(invoke(&dir, &["project", "init", split, "--source-root", "lib",
            "--targets", "python,javascript,rust", "--split", split]).status.success());
        let root = dir.join(split);
        let source = root.join("lib/types.uc");
        fs::write(root.join("lib/main.uc"), "fn main() {}").unwrap();
        let preview = || invoke(&root, &["project", "typescript-models"]);
        assert!(!preview().status.success());
        let person = "model Person { id: Int; name: String; price: Float; active: Bool }";
        fs::write(&source, person).unwrap();
        fs::write(root.join("lib/orders.uc"), "model Basket { owner: Person; items: Array<Person>; flags: Array<Bool> }").unwrap();
        let result = preview();
        assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
        let text = String::from_utf8(result.stdout).unwrap();
        assert!(text.contains("export interface UcModel_Basket"));
        assert!(text.contains("readonly \"owner\": UcModel_Person;"));
        assert!(text.contains("readonly \"items\": ReadonlyArray<UcModel_Person>;"));
        assert!(text.contains("readonly \"flags\": ReadonlyArray<boolean>;"));
        assert!(text.contains("readonly \"id\": string;"));
        assert!(text.contains("readonly \"price\": number;"));
        assert!(!text.contains("fetch("));
        if let Some(old) = previous.replace(text.clone()) { assert_eq!(text, old); }
        let path = root.join("models.d.ts");
        let create = || invoke(&root, &["project", "typescript-models", "-o", "models.d.ts"]);
        let check = || invoke(&root, &["project", "typescript-models", "--check", "models.d.ts"]);
        for name in ["../outside.d.ts", "client.ts", "uc.project", "src/main.uc"] {
            assert!(!invoke(&root, &["project", "typescript-models", "-o", name]).status.success());
        }
        let apply = || {
            let mut child = Command::new(env!("CARGO_BIN_EXE_uc")).current_dir(&root)
                .args(["project","typescript-models","-o","models.d.ts","--reviewed-stdin"])
                .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
            child.stdin.take().unwrap().write_all(text.as_bytes()).unwrap();
            child.wait_with_output().unwrap()
        };
        fs::write(&source, format!("{person} @target(rust) fn broken() -> Int {{ return false; }}")).unwrap();
        assert!(!create().status.success());
        fs::write(&source, format!("{person} model Internal {{ tag: String }}")).unwrap();
        assert!(String::from_utf8(preview().stdout).unwrap().contains("UcModel_Internal"));
        assert!(!apply().status.success());
        assert!(!path.exists());
        fs::write(&source, person).unwrap();
        assert!(apply().status.success());
        assert!(check().status.success());
        fs::write(&path, "edited").unwrap();
        assert!(!check().status.success());
        assert!(!create().status.success());
        assert_eq!(fs::read_to_string(path).unwrap(), "edited");
    }
}

#[test]
fn sqlite_schema_preserves_nested_values_and_order_in_memory() {
    let dir = sandbox();
    let mut previous = None;
    for split in ["single", "function"] {
        let init = invoke(&dir, &["project", "init", split, "--source-root", "lib",
            "--targets", "python,rust", "--split", split]);
        assert!(init.status.success(), "{}", String::from_utf8_lossy(&init.stderr));
        let root = dir.join(split);
        fs::write(root.join("lib/main.uc"), "model Basket { owner: Person; items: Array<Person>; flags: Array<Bool> } fn main() {}").unwrap();
        fs::write(root.join("lib/schema.uc"), "model Person { id: Int; select: String; price: Float; active: Bool }").unwrap();
        let preview = invoke(&root, &["project", "sqlite-schema"]);
        assert!(preview.status.success(), "{}", String::from_utf8_lossy(&preview.stderr));
        if let Some(bytes) = previous.replace(preview.stdout.clone()) { assert_eq!(preview.stdout, bytes); }
        assert!(!root.join("schema.sql").exists());
        let create = || invoke(&root, &["project","sqlite-schema","-o","schema.sql"]);
        let check = || invoke(&root, &["project","sqlite-schema","--check","schema.sql"]);
        assert!(create().status.success());
        assert!(check().status.success());
        assert!(!create().status.success());
        assert_eq!(fs::read(root.join("schema.sql")).unwrap(), preview.stdout);
        let python = test_python::python_command().expect("CPython with sqlite3");
        let result = Command::new(python).current_dir(&root).args(["-I","-B","-c", r#"
import sqlite3, pathlib
db = sqlite3.connect(":memory:")
db.executescript(pathlib.Path("schema.sql").read_text(encoding="utf-8"))
assert db.execute("PRAGMA foreign_keys").fetchone() == (1,)
assert {r[1] for r in db.execute("PRAGMA table_list") if r[1].startswith("uc_") and r[5]} == {
    "uc_model_Basket", "uc_model_Person", "uc_array_6_Basket_items", "uc_array_6_Basket_flags"}
assert [(r[1], r[2], r[5]) for r in db.execute("PRAGMA table_info(uc_array_6_Basket_items)")] == [
    ("uc$owner", "INTEGER", 1), ("uc$position", "INTEGER", 2), ("uc$value", "INTEGER", 0)]
assert {(r[3], r[2], r[4], r[6]) for r in db.execute("PRAGMA foreign_key_list(uc_array_6_Basket_items)")} == {
    ("uc$owner", "uc_model_Basket", "uc$key", "CASCADE"), ("uc$value", "uc_model_Person", "uc$key", "NO ACTION")}
assert [(r[1], r[2]) for r in db.execute("PRAGMA table_info(uc_model_Person)")] == [
    ("uc$key", "INTEGER"), ("id", "INTEGER"), ("select", "TEXT"), ("price", "REAL"), ("active", "INTEGER")]
db.executemany("INSERT INTO uc_model_Person VALUES (?,?,?,?,?)",
               [(1, 2**63-1, "Maple 🌿", 1.5, 1), (2, -(2**63), "Oak", 0.0, 0)])
db.execute("INSERT INTO uc_model_Basket VALUES (10, 1)")
db.executemany("INSERT INTO uc_array_6_Basket_items VALUES (?,?,?)", [(10,2,2),(10,0,2),(10,1,1)])
assert db.execute('SELECT p."select" FROM uc_array_6_Basket_items i JOIN uc_model_Person p ON i."uc$value" = p."uc$key" ORDER BY i."uc$position"').fetchall() == [("Oak",), ("Maple 🌿",), ("Oak",)]
for query in [
    "INSERT INTO uc_model_Basket VALUES (20, 99)",
    "INSERT INTO uc_array_6_Basket_items VALUES (10,3,99)",
    "INSERT INTO uc_array_6_Basket_items VALUES (10,1,1)",
    "INSERT INTO uc_array_6_Basket_flags VALUES (10,-1,1)",
    "INSERT INTO uc_array_6_Basket_flags VALUES (10,0,2)",
    "INSERT INTO uc_model_Person VALUES (3,1,NULL,0,1)",
    "INSERT INTO uc_model_Person VALUES (3,1,'bad',1e999,1)",
    "INSERT INTO uc_model_Person VALUES (3,'bad','bad',1,1)",
    "DELETE FROM uc_model_Person WHERE id = 9223372036854775807",
]:
    try: db.execute(query)
    except sqlite3.IntegrityError: pass
    else: raise AssertionError(query)
db.execute("DELETE FROM uc_model_Basket")
assert db.execute("SELECT COUNT(*) FROM uc_array_6_Basket_items").fetchone() == (0,)
assert db.execute("SELECT COUNT(*) FROM uc_model_Person").fetchone() == (2,)
assert not db.execute("PRAGMA foreign_key_check").fetchall()
"#]).output().unwrap();
        assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
        fs::write(root.join("lib/schema.uc"), "model Person { name: String }").unwrap();
        assert_eq!(check().status.code(), Some(1));
        assert_eq!(fs::read(root.join("schema.sql")).unwrap(), preview.stdout);
        fs::write(root.join("lib/schema.uc"), "model Person { name: String } @target(rust) fn broken() -> Int { return false; }").unwrap();
        assert!(!invoke(&root, &["project","sqlite-schema","-o","new.sql"]).status.success());
        assert!(!root.join("new.sql").exists());
    }
}

#[test]
fn sqlite_schema_rechecks_review_and_rejects_ambiguous_names() {
    let dir = sandbox();
    assert!(invoke(&dir, &["project","init","db"]).status.success());
    let root = dir.join("db");
    let source = root.join("src/main.uc");
    let preview = || invoke(&root, &["project","sqlite-schema"]);
    for bad in ["", "model A { x: Int; X: Int }", "model A { x: Int } model a { y: Int }"] {
        fs::write(&source, format!("{bad} fn main() {{}}")).unwrap();
        assert!(!preview().status.success());
        assert!(!invoke(&root, &["project","sqlite-schema","-o","schema.sql"]).status.success());
        assert!(!root.join("schema.sql").exists());
    }
    fs::write(&source, "model A { x: Int } fn main() {}").unwrap();
    let before = preview();
    assert!(before.status.success());
    for name in ["../bad.sql", "db.sqlite", "src/main.uc", "uc.project", "missing/schema.sql"] {
        assert!(!invoke(&root, &["project","sqlite-schema","-o",name]).status.success());
    }
    let apply = |bytes: &[u8]| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_uc")).current_dir(&root)
            .args(["project","sqlite-schema","-o","schema.sql","--reviewed-stdin"])
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        child.stdin.take().unwrap().write_all(bytes).unwrap();
        child.wait_with_output().unwrap()
    };
    fs::write(&source, "model A { x: String } fn main() {}").unwrap();
    assert!(!apply(&before.stdout).status.success());
    assert!(!root.join("schema.sql").exists());
    let current = preview();
    assert!(apply(&current.stdout).status.success());
    assert!(!apply(&current.stdout).status.success());
    assert_eq!(fs::read(root.join("schema.sql")).unwrap(), current.stdout);
}

#[test]
fn web_models_export_only_reachable_types_and_serve_named_fields() {
    let dir = sandbox();
    for (fw, env) in [("flask", "UC_TEST_FLASK_PYTHON"), ("fastapi", "UC_TEST_FASTAPI_PYTHON")] {
        assert!(invoke(&dir, &["project", "init", fw, "--framework", fw, "--source-root", "lib"]).status.success());
        let root = dir.join(fw);
        let source = include_str!("../../../examples/api_models.uc").to_string()
            + "\nmodel Private { note: String }\n@api(\"/api/empty\") fn empty() -> Array<Product> { return []; }";
        fs::write(root.join("lib/main.uc"), source).unwrap();
        let spec = invoke(&root, &["project", "openapi"]);
        assert!(spec.status.success(), "{}", String::from_utf8_lossy(&spec.stderr));
        let doc: serde_json::Value = serde_json::from_slice(&spec.stdout).unwrap();
        let schemas = &doc["components"]["schemas"];
        assert_eq!(schemas.as_object().unwrap().len(), 2);
        assert_eq!(schemas["Product"]["properties"]["id"]["format"], "uc-int64");
        assert_eq!(schemas["Catalog"]["properties"]["products"]["items"]["$ref"], "#/components/schemas/Product");
        let message = |path: &str| &doc["paths"][path]["get"]["responses"]["200"]["content"]["application/json"]["schema"]["properties"]["message"];
        assert_eq!(message("/api/catalog")["$ref"], "#/components/schemas/Catalog");
        assert_eq!(message("/api/products")["items"]["$ref"], "#/components/schemas/Product");
        assert_eq!(message("/api/greeting")["type"], "string");
        let echo = &doc["paths"]["/api/echo"]["post"];
        assert_eq!(echo["requestBody"]["content"]["application/json"]["schema"]["$ref"], "#/components/schemas/Catalog");
        assert_eq!(echo["requestBody"]["required"], true);
        assert!(echo.get("parameters").is_none());
        for status in ["400", "413", "415"] { assert!(echo["responses"][status].is_object()); }
        let client = invoke(&root, &["project", "api-client"]);
        assert!(client.status.success());
        let ts = String::from_utf8(client.stdout).unwrap();
        assert!(ts.contains("ReadonlyArray<UcModel_Product>") && !ts.contains("UcModel_Private"));
        assert!(!root.join("uc_routes.py").exists());
        assert!(invoke(&root, &["project", "build"]).status.success());
        let Some(python) = std::env::var_os(env) else { eprintln!("skipped {fw} model HTTP check"); continue };
        let request = r#"import sys
from app import app
product = {"id":"9223372036854775807","name":"Maple 🌿","price":2.5,"tags":["leaf","tree"]}
def verify_post(send):
    import json
    catalog = {"available": True, "products": [product]}
    def post(data, media="application/json", path="/api/echo"):
        return send(path, data, media)
    assert post(json.dumps(catalog), "application/json; charset=utf-8") == (200, {"message":catalog})
    assert post("[]", path="/api/first") == (200, {"message":""})
    assert post(json.dumps([product]), path="/api/first") == (200, {"message":product["name"]})
    assert post("{}", "text/plain")[0] == 415
    assert post(" " * 1048577)[0] == 413
    for raw in ["{", "null", "[]", "{}", '{"available":true,"available":false,"products":[]}',
                '{"available":1,"products":[]}', '{"available":true,"extra":false,"products":[]}', b"\xff"]:
        assert post(raw)[0] == 400, repr(raw)
    for bad in [{"id":1},{"id":"00"},{"id":"-0"},{"id":"9223372036854775808"},{"id":"-9223372036854775809"},
                {"price":True},{"price":float("inf")},{"tags":[False]},{"name":"\ud800"}]:
        raw = json.dumps(dict(catalog, products=[dict(product, **bad)]))
        assert post(raw)[0] == 400, repr(raw)

def verify(get):
    assert get("/api/catalog?name=Maple%20%F0%9F%8C%BF") == {"message":{"products":[product],"available":True}}
    assert get("/api/products?name=Maple%20%F0%9F%8C%BF") == {"message":[product]}
    assert get("/api/empty") == {"message":[]}
    assert get("/api/catalog") == {"error":"Expected one value for name"}
if sys.argv[1] == "flask":
    client = app.test_client()
    verify(lambda path: client.get(path).get_json())
    def send(path, raw, media):
        r = client.post(path, data=raw, content_type=media)
        return r.status_code, r.get_json()
    verify_post(send)
    assert client.get("/api/echo").status_code == 405
else:
    from fastapi.testclient import TestClient
    with TestClient(app) as client:
        verify(lambda path: client.get(path).json())
        def send(path, raw, media):
            r = client.post(path, content=raw, headers={"content-type":media})
            return r.status_code, r.json()
        verify_post(send)
        assert client.get("/api/echo").status_code == 405
        assert client.get("/openapi.json").json()["paths"]["/api/echo"]["post"]["requestBody"]["required"]
        props = client.get("/openapi.json").json()["paths"]["/api/catalog"]["get"]["responses"]["200"]["content"]["application/json"]["schema"]["properties"]
        assert props["message"]["properties"]["products"]["items"]["properties"]["id"]["format"] == "uc-int64"
"#;
        let result = Command::new(python).args(["-E","-s","-B","-c",request,fw]).current_dir(&root).output().unwrap();
        assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    }
}

#[test]
fn openapi_uses_active_typed_routes_and_their_own_docs() {
    let dir = sandbox();
    let mut previous = None;
    for fw in ["flask", "fastapi"] {
        assert!(invoke(&dir, &["project", "init", fw, "--framework", fw, "--source-root", "lib"]).status.success());
        let root = dir.join(fw);
        fs::write(root.join("lib/a.uc"), "// 🌿\r\n/// Private helper.\r\nfn helper() {}\r\n").unwrap();
        let extra = root.join("lib/z.uc");
        let source = r#"/// Greeting 🌿.
/// One <name> and [a link](example).
@target(python) @api("/api/team") export fn team(first: String, last: String) -> String {
    return first + last;
}
/// Hidden endpoint.
@target(javascript) @api("/api/ignored") fn unused() -> String { return ""; }
"#;
        fs::write(&extra, source.replace('\n', "\r\n")).unwrap();
        let preview = invoke(&root, &["project","openapi"]);
        assert!(preview.status.success(), "{}", String::from_utf8_lossy(&preview.stderr));
        if let Some(first) = previous.replace(preview.stdout.clone()) { assert_eq!(first, preview.stdout); }
        let spec: serde_json::Value = serde_json::from_slice(&preview.stdout).unwrap();
        assert_eq!(spec["openapi"], "3.1.0");
        let paths = spec["paths"].as_object().unwrap();
        assert_eq!(paths.len(), 4);
        assert!(!paths.contains_key("/api/ignored"));
        let team = &paths["/api/team"]["get"];
        assert_eq!(team["description"], "Greeting 🌿.\nOne \\<name\\> and \\[a link\\](example).");
        assert_eq!(team["operationId"], "get_team");
        assert_eq!(team["parameters"][0]["name"], "first");
        assert_eq!(team["parameters"][1]["name"], "last");
        assert_eq!(team["parameters"][1]["required"], true);
        assert_eq!(team["parameters"][1]["allowEmptyValue"], true);
        for (code, key) in [("200","message"),("400","error")] {
            let schema = &team["responses"][code]["content"]["application/json"]["schema"];
            assert_eq!(schema["required"][0], key);
            assert_eq!(schema["properties"][key]["type"], "string");
        }
        assert!(paths["/api/status"]["get"]["responses"].get("400").is_none());
        assert!(!String::from_utf8_lossy(&preview.stdout).contains("Private helper"));
        let create = || invoke(&root, &["project","openapi","-o","openapi.json"]);
        let check = || invoke(&root, &["project","openapi","--check","openapi.json"]);
        assert!(create().status.success());
        assert!(check().status.success());
        assert!(!create().status.success());
        assert!(!invoke(&root, &["project","openapi","-o","client.ts"]).status.success());
        fs::write(&extra, source.replace("Greeting", "New greeting")).unwrap();
        assert_eq!(check().status.code(), Some(1));
        fs::write(&extra, source.replace("/api/team","/api/status")).unwrap();
        let invalid = invoke(&root, &["project","openapi","-o","bad.json"]);
        assert_eq!(invalid.status.code(), Some(1));
        assert!(!root.join("bad.json").exists());
        assert_eq!(fs::read(root.join("openapi.json")).unwrap(), preview.stdout);
        assert!(!root.join("uc_routes.py").exists());
    }
}

#[test]
fn api_client_checks_project_and_preserves_existing_files() {
    let dir = sandbox();
    assert!(invoke(&dir, &["project", "init", "plain"]).status.success());
    assert!(!invoke(&dir.join("plain"), &["project", "api-client"]).status.success());
    let mut previous = None;
    for fw in ["flask", "fastapi"] {
        assert!(invoke(&dir, &["project", "init", fw, "--framework", fw, "--source-root", "lib"]).status.success());
        let root = dir.join(fw);
        let preview = invoke(&dir, &["project", "api-client", &format!("{fw}/uc.project")]);
        assert!(preview.status.success(), "{}", String::from_utf8_lossy(&preview.stderr));
        if let Some(first) = previous.replace(preview.stdout.clone()) { assert_eq!(first, preview.stdout); }
        let path = root.join("client.ts");
        assert!(!path.exists());
        assert!(!root.join("uc_routes.py").exists());
        let create = || invoke(&root, &["project", "api-client", "-o", "client.ts"]);
        let check = || invoke(&root, &["project", "api-client", "--check", "client.ts"]);
        assert!(create().status.success());
        assert_eq!(fs::read(&path).unwrap(), preview.stdout);
        assert!(check().status.success());
        assert!(!create().status.success());
        for bad in ["../bad.ts", "client.d.ts", "uc.project", "missing/new.ts"] {
            assert!(!invoke(&root, &["project", "api-client", "-o", bad]).status.success());
        }
        let extra = root.join("lib/team.uc");
        fs::write(&extra, r#"@api("/api/team") fn team(region: String) -> String { return region; }"#).unwrap();
        assert_eq!(check().status.code(), Some(1));
        let edited = invoke(&root, &["project", "api-client"]);
        assert!(String::from_utf8_lossy(&edited.stdout).contains(r#""/api/team": (query: { "region": string }"#));
        let reviewed_export = |bytes: &[u8]| {
            let mut child = Command::new(env!("CARGO_BIN_EXE_uc")).current_dir(&root)
                .args(["project","api-client","-o","reviewed.ts","--reviewed-stdin"])
                .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
            child.stdin.take().unwrap().write_all(bytes).unwrap();
            child.wait_with_output().unwrap()
        };
        let stale = reviewed_export(&preview.stdout);
        assert!(!stale.status.success());
        assert!(String::from_utf8_lossy(&stale.stderr).contains("changed since preview"));
        assert!(!root.join("reviewed.ts").exists());
        assert!(reviewed_export(&edited.stdout).status.success());
        assert_eq!(fs::read(root.join("reviewed.ts")).unwrap(), edited.stdout);
        assert!(!reviewed_export(&edited.stdout).status.success());
        assert_eq!(fs::read(&path).unwrap(), preview.stdout);
        fs::write(&path, "custom").unwrap();
        assert!(!create().status.success());
        assert_eq!(fs::read_to_string(&path).unwrap(), "custom");
        fs::write(&extra, r#"@api("/api/status") fn other() -> String { return ""; }"#).unwrap();
        let invalid = invoke(&root, &["project", "api-client", "-o", "invalid.ts"]);
        assert_eq!(invalid.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&invalid.stderr).contains("UC2081"));
        assert!(!root.join("invalid.ts").exists());
        fs::write(&extra, "").unwrap();
        fs::write(root.join("lib/main.uc"), "fn main() {}").unwrap();
        let missing = invoke(&root, &["project", "api-client"]);
        assert!(missing.stdout.is_empty());
        assert!(String::from_utf8_lossy(&missing.stderr).contains("UC4001"));
        fs::write(root.join("lib/main.uc"), "fn main() {} fn greet(x: String) -> String { return x; }").unwrap();
        let empty = invoke(&root, &["project", "api-client"]);
        assert!(!empty.status.success() && empty.stdout.is_empty());
        assert!(String::from_utf8_lossy(&empty.stderr).contains("no active @api"));
    }
}

#[test]
fn web_framework_update_only_replaces_reviewed_greeting_adapter() {
    let dir = sandbox();
    for adapter in ["flask", "fastapi"] {
        assert!(invoke(&dir, &["project","init",adapter,"--framework",adapter]).status.success());
        let root = dir.join(adapter);
        let app = root.join("app.py");
        let latest = fs::read_to_string(&app).unwrap();
        let old = latest.split("\n\ndef register(").next().unwrap()
            .replace("import uc_routes\n", "")
            .replace("FastAPI, Request", "FastAPI")
            .replace("from fastapi.responses import JSONResponse\n", "");
        let review = || {
            let result = invoke(&root, &["project","framework-plan",adapter,"--json","--review"]);
            assert!(result.status.success());
            serde_json::from_slice::<serde_json::Value>(&result.stdout).unwrap()
        };
        let apply = |plan: &serde_json::Value, path: &str| {
            let mut child = Command::new(env!("CARGO_BIN_EXE_uc")).current_dir(&root)
                .args(["project","framework-switch",adapter,"--reviewed-stdin","--accept",path,"--json"])
                .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
            child.stdin.take().unwrap().write_all(plan.to_string().as_bytes()).unwrap();
            child.wait_with_output().unwrap()
        };
        fs::write(root.join("test_app.py"), "# user tests\n").unwrap();
        let state = || ["uc.project","requirements.txt","test_app.py","src/main.uc","README.md",".gitignore"]
            .map(|path| fs::read(root.join(path)).unwrap());
        let before = state();
        fs::write(&app, &old).unwrap();
        let plan = review();
        assert_eq!(plan["canSwitch"], true, "{plan}");
        assert_eq!(plan["review"]["changes"], serde_json::json!([{"path":"app.py","before":old,"after":latest}]));
        assert!(!apply(&plan, "uc.project").status.success());
        assert_eq!(fs::read_to_string(&app).unwrap(), old);
        let custom = format!("{old}# keep this route\n");
        fs::write(&app, &custom).unwrap();
        assert_eq!(review()["canSwitch"], false);
        assert!(!apply(&plan,"app.py").status.success());
        assert_eq!(fs::read_to_string(&app).unwrap(), custom);
        fs::write(&app, &old).unwrap();
        let result = apply(&plan,"app.py");
        assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
        assert_eq!(fs::read_to_string(&app).unwrap(), latest);
        assert_eq!(state(), before);
        assert_eq!(review()["canSwitch"], false);
        assert!(!apply(&plan,"app.py").status.success());
        let routes = latest.split_once("\n\n# UC JSON request handlers").unwrap().0;
        let (_, tail) = latest.rsplit_once("\n\n@app.get(\"/ui\"").unwrap();
        let forms = include_str!("../src/web_ui_v2.py").replace("UC_FORM_SCRIPT",
            &include_str!("../src/web_ui_v2.js").replace('$', "$$"));
        let previous = format!("{routes}{forms}\n\n@app.get(\"/ui\"{tail}");
        fs::write(&app, &previous).unwrap();
        let previous_plan = review();
        assert_eq!(previous_plan["canSwitch"], true, "{previous_plan}");
        assert!(apply(&previous_plan, "app.py").status.success());
        assert_eq!(fs::read_to_string(&app).unwrap(), latest);
        // Recreate the prior string-only FastAPI adapter, before model support.
        let routes_only = if adapter == "fastapi" {
            let from = routes.find("    schema = getattr(handler").unwrap();
            let to = routes.find("\n\n\nfor route in").unwrap();
            format!("{}{}{}", &routes[..from], r#"    app.add_api_route(path, endpoint, methods=["GET"], name=handler.__name__,
                      response_model=dict[str, str], openapi_extra={"parameters": params},
                      responses={400: {"description": "Missing or repeated query parameter"}})"#, &routes[to..])
        } else {
            routes.to_owned()
        };
        let legacy_forms = format!("{routes_only}{forms}\n\n@app.get(\"/ui\"{tail}").replace(
            &include_str!("../src/web_ui_v2.js").replace('$', "$$"),
            &include_str!("../src/web_ui_v1.js").replace('$', "$$"));
        fs::write(&app, &legacy_forms).unwrap();
        let form_plan = review();
        assert_eq!(form_plan["canSwitch"], true, "{form_plan}");
        fs::write(&app, format!("{legacy_forms}# local edit\n")).unwrap();
        assert!(!apply(&form_plan, "app.py").status.success());
        assert_eq!(review()["canSwitch"], false);
        assert!(fs::read_to_string(&app).unwrap().ends_with("# local edit\n"));
        fs::write(&app, &legacy_forms).unwrap();
        assert!(apply(&form_plan, "app.py").status.success());
        assert_eq!(fs::read_to_string(&app).unwrap(), latest);
        assert_eq!(state(), before);
        fs::write(&app, &routes_only).unwrap();
        let second = review();
        assert_eq!(second["canSwitch"], true, "{second}");
        assert!(!apply(&plan,"app.py").status.success());
        assert_eq!(fs::read_to_string(&app).unwrap(), routes_only);
        assert!(apply(&second,"app.py").status.success());
        assert_eq!(fs::read_to_string(&app).unwrap(), latest);
        assert_eq!(state(), before);
    }
}

#[test]
fn web_framework_switch_requires_current_review_and_preserves_uc() {
    let dir = sandbox();
    let init = invoke(&dir, &["project", "init", "web", "--framework", "flask", "--source-root", "lib"]);
    assert!(init.status.success());
    let root = dir.join("web");
    let manifest = root.join("uc.project");
    let config = fs::read_to_string(&manifest).unwrap()
        .replace("framework=flask", "# framework=flask\nframework=  flask  ").replace('\n', "\r\n");
    fs::write(&manifest, &config).unwrap();
    let source = root.join("lib/main.uc");
    let code = fs::read_to_string(&source).unwrap() + "// 🌿 custom\n";
    fs::write(&source, &code).unwrap();
    fs::write(root.join(".gitignore"), "private/\n").unwrap();
    fs::write(root.join("extra.py"), "# mine").unwrap();
    assert!(invoke(&root, &["project","build"]).status.success());
    let paths = ["app.py","requirements.txt","test_app.py","README.md","uc.project"];
    let state = || paths.map(|file| fs::read(root.join(file)).unwrap());
    let initial = state();
    let keep = || ["lib/main.uc","extra.py",".gitignore","uc_routes.py","uc_routes.py.ucmanifest"]
        .map(|file| fs::read(root.join(file)).unwrap());
    let untouched = keep();
    let review = |adapter: &str| {
        let out = invoke(&root, &["project","framework-plan",adapter,"--json","--review"]);
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        out.stdout
    };
    let apply = |adapter: &str, data: &[u8], files: &[&str]| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_uc"));
        cmd.current_dir(&root).args(["project","framework-switch",adapter,"--reviewed-stdin","--json"]);
        for file in files { cmd.args(["--accept",file]); }
        let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        let _ = child.stdin.take().unwrap().write_all(data);
        child.wait_with_output().unwrap()
    };
    let plan = review("fastapi");
    assert!(!apply("fastapi", &plan, &paths[..4]).status.success());
    assert!(!apply("fastapi", &plan, &["../app.py","requirements.txt","test_app.py","README.md","uc.project"]).status.success());
    assert!(!apply("fastapi", b"{}", &paths).status.success());
    assert!(!apply("flask", &plan, &paths).status.success());
    fs::write(&source, format!("{code}// changed\n")).unwrap();
    assert!(!apply("fastapi", &plan, &paths).status.success());
    fs::write(&source, &code).unwrap();
    fs::write(&manifest, format!("{config}# changed\n")).unwrap();
    assert!(!apply("fastapi", &plan, &paths).status.success());
    fs::write(&manifest, &config).unwrap();
    fs::write(root.join("app.py"), "# my route").unwrap();
    for data in [&plan, &review("fastapi")] {
        assert!(!apply("fastapi", data, &paths).status.success());
        assert_eq!(fs::read_to_string(root.join("app.py")).unwrap(), "# my route");
    }
    fs::write(root.join("app.py"), &initial[0]).unwrap();
    assert_eq!(state(), initial);
    for (adapter, variable) in [("fastapi","UC_TEST_FASTAPI_PYTHON"), ("flask","UC_TEST_FLASK_PYTHON")] {
        let out = apply(adapter, &review(adapter), &paths);
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&out.stdout).unwrap()["written"].as_array().unwrap().len(), 5);
        assert_eq!(keep(), untouched);
        assert_eq!(fs::read_to_string(&manifest).unwrap(), config.replace("  flask  ", &format!("  {adapter}  ")));
        assert!(!apply(adapter, &plan, &paths).status.success());
        if let Some(py) = std::env::var_os(variable) {
            let result = Command::new(py).args(["-E","-s","-B","-m","unittest","test_app"]).current_dir(&root).output().unwrap();
            assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
        } else { eprintln!("skipped switch HTTP tests: set {variable}"); }
    }
    assert_eq!(state(), initial);
}

#[test]
fn web_framework_comparison_is_read_only_and_detects_native_edits() {
    let dir = sandbox();
    for (from, to) in [("flask","fastapi"), ("fastapi","flask")] {
        assert!(invoke(&dir, &["project", "init", from, "--framework", from]).status.success());
        let root = dir.join(from);
        let plan = || invoke(&root, &["project", "framework-plan", to, "--json"]);
        let pristine = plan();
        assert!(pristine.status.success(), "{}", String::from_utf8_lossy(&pristine.stderr));
        let report: serde_json::Value = serde_json::from_slice(&pristine.stdout).unwrap();
        assert_eq!(report["from"], from);
        assert_eq!(report["to"], to);
        assert_eq!(report["bindingCompatible"], true);
        assert_eq!(report["writes"], false);
        assert_eq!(report["nativeCodeValidated"], false);
        let files = report["files"].as_array().unwrap();
        assert!(files.iter().all(|f| f["status"] == "template"));
        assert_eq!(files.iter().filter(|f| f["templateChanges"] == true).count(), 4);
        let manifest = fs::read(root.join("uc.project")).unwrap();
        fs::write(root.join("app.py"), "# private custom route").unwrap();
        fs::remove_file(root.join("README.md")).unwrap();
        fs::write(root.join("src/main.uc"), "fn main() {}").unwrap();
        let invalid = plan();
        assert!(!invalid.status.success());
        let report: serde_json::Value = serde_json::from_slice(&invalid.stdout).unwrap();
        assert_eq!(report["bindingCompatible"], false);
        assert_eq!(report["diagnostics"][0]["code"], "UC4001");
        let files = report["files"].as_array().unwrap();
        assert!(files.iter().any(|f| f["path"] == "app.py" && f["status"] == "modified"));
        assert!(files.iter().any(|f| f["path"] == "README.md" && f["status"] == "missing"));
        assert!(!report.to_string().contains("private custom route"));
        assert_eq!(fs::read(root.join("uc.project")).unwrap(), manifest);
        assert_eq!(fs::read_to_string(root.join("app.py")).unwrap(), "# private custom route");
        assert!(!root.join("README.md").exists());
        assert!(!root.join("uc_routes.py").exists());
        assert!(!invoke(&root, &["project", "framework-plan", "unknown"]).status.success());
    }
}

#[test]
fn web_framework_fastapi_and_flask_serve_the_same_uc_function() {
    let dir = sandbox();
    let mut previous = None;
    for (adapter, variable, request) in [
        ("fastapi", "UC_TEST_FASTAPI_PYTHON", r#"import asyncio, httpx, uvicorn
from app import app
async def check():
    async with httpx.AsyncClient(transport=httpx.ASGITransport(app=app), base_url='http://test') as client:
        assert (await client.get('/?name=Leaf')).json() == {'message':'Welcome Leaf'}
        assert (await client.get('/?name=A&name=B')).json() == {'message':'Welcome B'}
        assert (await client.get('/api/greeting?name=Leaf')).json() == {'message':'Welcome Leaf'}
        assert (await client.get('/api/team/show?region=EU&first=Fern')).json() == {'message':'EU:Fern'}
        assert (await client.get('/api/team/show?region=&first=')).json() == {'message':':'}
        assert (await client.get('/api/team/show?region=X')).json() == {'error':'Expected one value for first'}
        assert (await client.get('/api/team/show?region=X&first=a&first=b')).status_code == 400
        assert (await client.post('/api/team/show')).status_code == 405
        assert (await client.get('/api/status')).status_code == 404
        assert '/api/team/show' in (await client.get('/openapi.json')).json()['paths']
        page = await client.get('/ui')
        assert page.headers['content-type'].startswith('text/html')
        assert 'action="/api/team/show"' in page.text and '/api/status' not in page.text
        assert page.text.index('name="first"') < page.text.index('name="region"')
        assert page.headers['content-security-policy'] != (await client.get('/ui')).headers['content-security-policy']
        assert "form-action 'self'" in page.headers['content-security-policy']
asyncio.run(check())"#),
        ("flask", "UC_TEST_FLASK_PYTHON", r#"from app import app
client = app.test_client()
assert client.get('/?name=Leaf').json == {'message':'Welcome Leaf'}
assert client.get('/?name=A&name=B').json == {'message':'Welcome A'}
assert client.get('/api/greeting?name=Leaf').json == {'message':'Welcome Leaf'}
assert client.get('/api/team/show?region=EU&first=Fern').json == {'message':'EU:Fern'}
assert client.get('/api/team/show?region=&first=').json == {'message':':'}
assert client.get('/api/team/show?region=X').json == {'error':'Expected one value for first'}
assert client.get('/api/team/show?region=X&first=a&first=b').status_code == 400
assert client.post('/api/team/show').status_code == 405
assert client.get('/api/status').status_code == 404
page = client.get('/ui')
assert page.content_type.startswith('text/html')
assert 'action="/api/team/show"' in page.text and '/api/status' not in page.text
assert page.text.index('name="first"') < page.text.index('name="region"')
assert page.headers['content-security-policy'] != client.get('/ui').headers['content-security-policy']
assert "form-action 'self'" in page.headers['content-security-policy']"#),
    ] {
        let root = dir.join(adapter);
        let init = invoke(&dir, &["project", "init", adapter, "--framework", adapter, "--source-root", "lib/uc"]);
        assert!(init.status.success(), "{}", String::from_utf8_lossy(&init.stderr));
        let build = || {
            let result = invoke(&root, &["project", "build"]);
            assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
        };
        let run = |args: &[&str]| {
            let Some(py) = std::env::var_os(variable) else {
                eprintln!("skipped {adapter} HTTP check: set {variable}");
                return;
            };
            let result = Command::new(py).args(["-E","-s","-B"]).args(args).current_dir(&root).output().unwrap();
            assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
        };
        build();
        run(&["-m", "unittest", "test_app"]);
        let source = root.join("lib/uc/main.uc");
        let edited = fs::read_to_string(&source).unwrap().replace("Hello, ", "Welcome ")
            .replace("@api(\"/api/status\")", "");
        fs::write(&source, &edited).unwrap();
        let extra = root.join("lib/uc/team.uc");
        fs::write(&extra, r#"@api("/api/team/show")
fn show(first: String, region: String) -> String { return region + ":" + first; }"#).unwrap();
        build();
        let module = fs::read(root.join("uc_routes.py")).unwrap();
        if let Some(first) = previous.replace(module.clone()) { assert_eq!(module, first); }
        run(&["-c", request]);
        fs::write(extra, "@api(\"/api/greeting\") fn show() -> String { return \"duplicate\"; }").unwrap();
        let duplicate = invoke(&root, &["project", "build", "--json"]);
        assert!(!duplicate.status.success());
        assert!(String::from_utf8_lossy(&duplicate.stdout).contains("UC2081"));
        assert_eq!(fs::read(root.join("uc_routes.py")).unwrap(), module);
        fs::write(source, "fn main() {} fn greet() {}").unwrap();
        let error = invoke(&root, &["project", "build", "--json"]);
        assert!(!error.status.success());
        assert!(String::from_utf8_lossy(&error.stdout).contains("UC4002"));
        assert_eq!(fs::read(root.join("uc_routes.py")).unwrap(), module);
    }
}

#[test]
fn flask_contract_persists_and_protects_outputs_across_rebuilds() {
    let dir = sandbox();
    for (name, flags) in [("single", vec![]), ("multi", vec!["--source-root", "src"])] {
        let mut args = vec!["project", "init", name, "--framework", "flask"];
        args.extend(flags);
        assert!(invoke(&dir, &args).status.success());
        let root = dir.join(name);
        let manifest = fs::read_to_string(root.join("uc.project")).unwrap();
        assert!(manifest.starts_with("UC-PROJECT 6\nframework=flask\n"));
        if name == "multi" {
            fs::write(root.join("src/a.uc"), "// unrelated 🌿\n\nfn other() {}\n").unwrap();
        }
        for action in ["sources", "plan"] {
            let result = invoke(&root, &["project", action, "--json"]);
            assert!(result.status.success());
            assert_eq!(serde_json::from_slice::<serde_json::Value>(&result.stdout).unwrap()["framework"], "flask");
        }
        assert!(invoke(&root, &["project", "build"]).status.success());
        let state = || ["uc_routes.py", "uc_routes.py.ucmanifest", "app.py"].map(|file| fs::read(root.join(file)).unwrap());
        let initial = state();
        for (binding, code, line) in [
            ("", "UC4001", 1),
            ("fn greet() -> String { return \"ok\"; }", "UC4002", 2),
            ("fn greet(n: Int) -> String { return \"ok\"; }", "UC4002", 2),
            ("fn greet(n: String) -> Int { return 7; }", "UC4002", 2),
            ("fn greet(a: String, b: String) -> String { return a; }", "UC4002", 2),
            ("@target(javascript) fn greet(n: String) -> String { return n; }", "UC4001", 1),
        ] {
            fs::write(root.join("src/main.uc"), format!("fn main() {{}}\n{binding}\n")).unwrap();
            for action in ["plan", "build"] {
                let result = invoke(&root, &["project", action, "--json"]);
                assert!(!result.status.success());
                let issues: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
                assert_eq!(issues[0]["code"], code, "{issues}");
                assert_eq!(issues[0]["line"], line);
                assert_eq!(issues[0]["column"], 4);
                assert!(issues[0]["path"].as_str().unwrap().replace('\\', "/").ends_with("/src/main.uc"));
                assert_eq!(state(), initial);
            }
        }
        fs::write(root.join("src/main.uc"), "fn main() {}\nfn greet(who: String) -> String { return who; }").unwrap();
        for invalid in [
            manifest.replace("framework=flask\n", ""), manifest.replace("flask", "unknown"),
            manifest.replace("flask", "flask\nframework=flask"), manifest.replace("single", "function"),
            manifest.replace("uc_routes.py", "other.py"), manifest.replace("python", "javascript"),
            manifest.replace("UC-PROJECT 6", "UC-PROJECT 3"),
        ] {
            fs::write(root.join("uc.project"), invalid).unwrap();
            assert!(!invoke(&root, &["project", "build"]).status.success());
            assert_eq!(state(), initial);
        }
        fs::write(root.join("uc.project"), manifest).unwrap();
        assert!(invoke(&root, &["project", "build"]).status.success());
        assert_ne!(state()[0], initial[0]);
    }
}

#[test]
fn flask_scaffold_preserves_routes_and_runs_with_real_framework() {
    let dir = sandbox();
    for (name, flags, source) in [
        ("simple", vec![], "src/main.uc"),
        ("custom", vec!["--source-root", "lib/uc"], "lib/uc/main.uc"),
        ("excluded", vec!["--source-root", "lib", "--exclude", "lib/other.uc"], "lib/main.uc"),
    ] {
        let mut args = vec!["project", "init", name, "--framework", "flask"];
        args.extend(flags);
        let init = invoke(&dir, &args);
        assert!(init.status.success(), "{}", String::from_utf8_lossy(&init.stderr));
        let root = dir.join(name);
        let app = root.join("app.py");
        let native = fs::read_to_string(&app).unwrap() + "\n# Handwritten route extension\n";
        fs::write(&app, &native).unwrap();
        assert!(!invoke(&dir, &args).status.success());
        assert!(!root.join("uc_routes.py").exists());
        let build = || {
            let result = invoke(&root, &["project", "build"]);
            assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
            assert_eq!(fs::read_to_string(&app).unwrap(), native);
            let binding = uc_core::python_function_binding("greet");
            assert!(native.contains(&format!("import {binding} as greet")));
            assert!(fs::read_to_string(root.join("uc_routes.py")).unwrap().contains(&format!("def {binding}(")));
        };
        build();
        let run = |args: &[&str]| {
            let Some(py) = std::env::var_os("UC_TEST_FLASK_PYTHON") else {
                eprintln!("skipped Flask HTTP check: set UC_TEST_FLASK_PYTHON");
                return;
            };
            let result = Command::new(py).args(["-E", "-s", "-B"]).args(args).current_dir(&root).output().unwrap();
            assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
            assert!(result.stdout.is_empty());
        };
        run(&["-m", "unittest", "test_app"]);
        let src = root.join(source);
        let edited = fs::read_to_string(&src).unwrap().replace("Hello, ", "Hi from UC, ");
        fs::write(src, edited).unwrap();
        build();
        run(&["-c", "from app import app; assert app.test_client().get('/?name=Maple').json == {'message':'Hi from UC, Maple'}"]);
        fs::write(root.join("uc_routes.py"), "# local change").unwrap();
        assert!(!invoke(&root, &["project", "build"]).status.success());
        assert_eq!(fs::read_to_string(root.join("uc_routes.py")).unwrap(), "# local change");
    }
}

#[test]
fn flask_rejects_incompatible_layouts_before_creation() {
    let dir = sandbox();
    for flags in [
        vec!["--framework", "unknown"], vec!["--framework", "flask", "--framework", "flask"],
        vec!["--framework", "flask", "--target", "rust"],
        vec!["--framework", "flask", "--targets", "python,javascript"],
        vec!["--framework", "flask", "--split", "function"],
        vec!["--framework", "flask", "--source-root", "app.py/src"],
        vec!["--framework", "flask", "--source-root", "src", "--exclude", "src/main.uc"],
    ] {
        let mut args = vec!["project", "init", "invalid"];
        args.extend(flags);
        assert!(!invoke(&dir, &args).status.success());
        assert!(!dir.join("invalid").exists());
    }
}

#[test]
fn project_init_creates_editable_scaffold_and_project_build_generates_output() {
    let directory = sandbox();
    let initialized = invoke(&directory, &["project", "init", "leafy paw", "--target", "python"]);
    assert!(initialized.status.success(), "{}", String::from_utf8_lossy(&initialized.stderr));

    let project_root = directory.join("leafy paw");
    let manifest = fs::read_to_string(project_root.join("uc.project")).unwrap();
    assert!(manifest.starts_with("UC-PROJECT 1\n"));
    assert!(manifest.contains("source=src/main.uc\n"));
    assert!(project_root.join("src/main.uc").exists());

    let preview = invoke(&directory, &["project", "plan", "leafy paw/uc.project", "--json"]);
    assert!(preview.status.success(), "{}", String::from_utf8_lossy(&preview.stderr));
    let preview_text = String::from_utf8_lossy(&preview.stdout);
    assert!(preview_text.contains("\"status\":\"new-parent\""));
    assert!(preview_text.contains("\"writes\":false"));
    assert!(!project_root.join("build").exists());

    let built = invoke(&directory, &["project", "build", "leafy paw/uc.project"]);
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    assert!(project_root.join("build/main.py").exists());
    assert!(project_root.join("build/main.py.ucmanifest").exists());

    let unchanged = invoke(&directory, &["project", "build", "leafy paw/uc.project"]);
    assert!(unchanged.status.success(), "{}", String::from_utf8_lossy(&unchanged.stderr));

    let managed = invoke(&directory, &["project", "plan", "leafy paw/uc.project", "--json"]);
    assert!(managed.status.success(), "{}", String::from_utf8_lossy(&managed.stderr));
    assert!(String::from_utf8_lossy(&managed.stdout).contains("\"status\":\"managed\""));

    fs::write(project_root.join("src/main.uc"), "fn main() { print(\"changed source\"); }\n").unwrap();
    let stale = invoke(&directory, &["project", "plan", "leafy paw/uc.project", "--json"]);
    assert!(stale.status.success(), "{}", String::from_utf8_lossy(&stale.stderr));
    assert!(String::from_utf8_lossy(&stale.stdout).contains("\"status\":\"stale\""));
    let refreshed = invoke(&directory, &["project", "build", "leafy paw/uc.project"]);
    assert!(refreshed.status.success(), "{}", String::from_utf8_lossy(&refreshed.stderr));
    assert!(fs::read_to_string(project_root.join("build/main.py")).unwrap().contains("changed source"));

    fs::write(project_root.join("build/main.py"), "manual edit\n").unwrap();
    let conflict = invoke(&directory, &["project", "plan", "leafy paw/uc.project", "--json"]);
    assert_eq!(conflict.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&conflict.stdout).contains("\"status\":\"conflict\""));
    assert_eq!(fs::read_to_string(project_root.join("build/main.py")).unwrap(), "manual edit\n");
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn live_project_resolution_tracks_disk_changes_and_matches_cli() {
    let root = sandbox();
    let manifest = root.join("uc.project");
    fs::create_dir(root.join("src")).unwrap();
    fs::write(root.join("src/main.uc"), "fn main() {}").unwrap();
    let header = "UC-PROJECT 5\ntarget=python\ntargets=python,javascript,rust\nsourceRoot=src\noutput=build\n";
    fs::write(&manifest, format!("{header}split=single\n")).unwrap();
    let direct = || {
        let project = uc_project::resolve_project(manifest.clone()).unwrap();
        let outputs = project.config.targets.iter().map(|&target| {
            (target.name(), uc_project::manifest_path_string(&project.output_for(target)))
        }).collect::<std::collections::BTreeMap<_, _>>();
        (project.source_paths(), serde_json::json!(outputs))
    };
    let subprocess = || {
        let result = invoke(&root, &["project", "sources", "uc.project", "--json"]);
        assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
        let mut data: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
        let paths: Vec<String> = serde_json::from_value(data["sources"].take()).unwrap();
        (paths, data["outputPaths"].take())
    };
    assert_eq!(direct(), subprocess());
    assert_eq!(direct().1["python"], "build/python/main.py");
    if std::env::var_os("UC_BENCH_RESOLUTION").is_some() {
        for count in [1, 128] {
            for index in 1..count {
                fs::write(root.join(format!("src/extra{index}.uc")), "").unwrap();
            }
            let expected = direct();
            assert_eq!(expected.0.len(), count);
            let mut samples = [Vec::new(), Vec::new()];
            for i in 0..32 {
                for mode in [i % 2, 1 - i % 2] {
                    let start = std::time::Instant::now();
                    let result = if mode == 0 { direct() } else { subprocess() };
                    let elapsed = start.elapsed();
                    assert_eq!(result, expected);
                    if i >= 2 { samples[mode].push(elapsed); }
                }
            }
            for (name, mut times) in ["direct", "subprocess"].into_iter().zip(samples) {
                times.sort_unstable();
                eprintln!("{count} sources {name} median {:?}, p95 {:?}", (times[14] + times[15]) / 2, times[28]);
            }
            for index in 1..count {
                fs::remove_file(root.join(format!("src/extra{index}.uc"))).unwrap();
            }
        }
    }
    fs::write(root.join("src/a.uc"), "fn a() {}").unwrap();
    assert_eq!(direct().0, ["src/a.uc", "src/main.uc"]);
    fs::write(&manifest, format!("{header}split=function\nexclude=src/a.uc\n")).unwrap();
    assert_eq!(direct(), subprocess());
    assert_eq!(direct().0, ["src/main.uc"]);
    assert_eq!(direct().1["rust"], "build/rust");
    fs::write(&manifest, format!("{header}split=invalid\n")).unwrap();
    assert!(uc_project::resolve_project(manifest).is_err());
    assert!(!root.join("build").exists());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn project_sources_lists_resolved_inputs_even_when_uc_is_invalid() {
    let directory = sandbox();
    let initialized = invoke(
        &directory,
        &[
            "project", "init", "source metadata", "--target", "javascript", "--source-root", "src",
            "--exclude", "src/ignored.uc",
        ],
    );
    assert!(initialized.status.success(), "{}", String::from_utf8_lossy(&initialized.stderr));
    let project_root = directory.join("source metadata");
    fs::write(project_root.join("src/main.uc"), "fn main() { print(missing); }").unwrap();
    fs::write(project_root.join("src/ignored.uc"), "not valid UC").unwrap();

    let listed = invoke(&directory, &["project", "sources", "source metadata/uc.project", "--json"]);
    assert!(listed.status.success(), "{}", String::from_utf8_lossy(&listed.stderr));
    let metadata: serde_json::Value = serde_json::from_slice(&listed.stdout).unwrap();
    assert_eq!(metadata["target"], "javascript");
    assert_eq!(metadata["outputPaths"]["javascript"], "build/main.js");
    assert_eq!(metadata["split"], "single");
    assert_eq!(metadata["sourceRoot"], "src");
    assert_eq!(metadata["sources"], serde_json::json!(["src/main.uc"]));
    assert_eq!(metadata["excluded"], serde_json::json!(["src/ignored.uc"]));
    assert_eq!(metadata["writes"], false);
    assert!(!project_root.join("build").exists());
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn project_plan_can_include_generated_file_contents_without_writing() {
    let directory = sandbox();
    for (name, split) in [("single", "single"), ("functions", "function")] {
        let initialized = invoke(
            &directory,
            &["project", "init", name, "--target", "javascript", "--split", split],
        );
        assert!(initialized.status.success(), "{}", String::from_utf8_lossy(&initialized.stderr));
        let project_root = directory.join(name);
        if split == "function" {
            fs::write(
                project_root.join("src/main.uc"),
                "fn helper(value: Int) -> Int { return value; }\nfn main() { print(\"split preview\"); }\n",
            )
            .unwrap();
        }

        let preview = invoke(
            &directory,
            &["project", "plan", &format!("{name}/uc.project"), "--json", "--include-generated"],
        );
        assert!(preview.status.success(), "{}", String::from_utf8_lossy(&preview.stderr));
        let json: serde_json::Value = serde_json::from_slice(&preview.stdout).unwrap();
        assert_eq!(json["sourceRoot"], serde_json::Value::Null);
        assert_eq!(json["writes"], false);
        let outputs = json["outputs"].as_array().unwrap();
        assert!(!outputs.is_empty());
        assert!(outputs.iter().all(|output| output["contents"].as_str().is_some_and(|text| !text.is_empty())));
        if split == "single" {
            assert!(outputs[0]["contents"].as_str().unwrap().contains("Hello from UC"));
            assert!(!project_root.join("build").exists());

            fs::create_dir_all(project_root.join("build")).unwrap();
            fs::write(project_root.join("build/main.js"), "manual edit\n").unwrap();
            let conflict = invoke(
                &directory,
                &["project", "plan", &format!("{name}/uc.project"), "--json", "--include-generated"],
            );
            assert_eq!(conflict.status.code(), Some(1));
            let conflict_json: serde_json::Value = serde_json::from_slice(&conflict.stdout).unwrap();
            assert_eq!(conflict_json["outputs"][0]["status"], "conflict");
            assert!(conflict_json["outputs"][0]["conflict"].as_str().is_some());
            assert_eq!(fs::read_to_string(project_root.join("build/main.js")).unwrap(), "manual edit\n");
        } else {
            assert!(outputs.len() >= 3);
            assert!(outputs.iter().any(|output| output["contents"].as_str().unwrap().contains("split preview")));
            assert!(!project_root.join("build").exists());
        }
    }
    let without_json = invoke(&directory, &["project", "plan", "single/uc.project", "--include-generated"]);
    assert_eq!(without_json.status.code(), Some(2));
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn reverse_project_finishes_only_the_reviewed_target_and_allows_next_build() {
    let directory = sandbox();
    assert!(invoke(&directory, &["project", "init", "demo", "--source-root", "src",
        "--targets", "python,javascript,rust"]).status.success());
    let root = directory.join("demo");
    let source = root.join("src/main.uc");
    let outputs = ["build/python/main.py", "build/javascript/main.js", "build/rust/main.rs"];
    for (index, output) in outputs.iter().copied().enumerate() {
        let main = "fn main() { print(\"first\"); print(\"second\"); }";
        fs::write(&source, main).unwrap();
        assert!(invoke(&root, &["project", "build", "--reverse-baseline"]).status.success());
        let path = root.join(output);
        let native = fs::read_to_string(&path).unwrap().replace("\"second\"", "\"edited\"");
        fs::write(&path, &native).unwrap();
        if index != 0 { fs::write(&source, main.replace("first", "local")).unwrap(); }
        let other = root.join(outputs[(index + 1) % outputs.len()]);
        let untouched = fs::read(&other).unwrap();
        let apply = invoke(&root, &["reverse", "apply", "uc.project", output, "--accept", "src/main.uc"]);
        assert!(apply.status.success(), "{}", String::from_utf8_lossy(&apply.stderr));
        let applied = fs::read(&source).unwrap();
        let tree = snapshot_tree(&root);
        let preview = invoke(&root, &["reverse", "preview-finish", "uc.project", "--json"]);
        assert!(preview.status.success(), "{}", String::from_utf8_lossy(&preview.stderr));
        let mut plan: serde_json::Value = serde_json::from_slice(&preview.stdout).unwrap();
        assert_eq!(plan["action"], "finish");
        assert_eq!(plan["output_changed"], index != 0);
        assert_eq!(plan["consumes_checkpoint"], true);
        assert_eq!(plan["changes"][0]["before"], native);
        let expected = if index == 0 { native.clone() } else { native.replace("\"first\"", "\"local\"") };
        assert_eq!(plan["changes"][0]["after"], expected);
        let finish = |input: &[u8], accepted: &str| {
            let mut child = Command::new(env!("CARGO_BIN_EXE_uc"))
                .args(["reverse", "finish", "uc.project", "--reviewed-stdin", "--accept", accepted])
                .current_dir(&root).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped())
                .spawn().unwrap();
            child.stdin.take().unwrap().write_all(input).unwrap();
            child.wait_with_output().unwrap()
        };
        assert!(!invoke(&root, &["reverse", "finish", "uc.project", "--accept", output]).status.success());
        assert!(!finish(&preview.stdout, "src/main.uc").status.success());
        plan["changes"][0]["after"] = "different".into();
        assert!(!finish(&serde_json::to_vec(&plan).unwrap(), output).status.success());
        assert_eq!(snapshot_tree(&root), tree);
        fs::write(&path, native.replace("edited", "later")).unwrap();
        let changed = snapshot_tree(&root);
        assert!(!finish(&preview.stdout, output).status.success());
        assert_eq!(snapshot_tree(&root), changed);
        fs::write(&path, native).unwrap();
        let done = finish(&preview.stdout, output);
        assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
        assert_eq!(fs::read(&source).unwrap(), applied);
        assert_eq!(fs::read(&other).unwrap(), untouched);
        assert_eq!(fs::read_to_string(&path).unwrap(), expected);
        assert!(!invoke(&root, &["reverse", "preview-undo", "uc.project"]).status.success());
        let sidecar = root.join(format!("{output}.ucmanifest"));
        let refreshed = fs::read(&sidecar).unwrap();
        assert!(invoke(&root, &["project", "build"]).status.success());
        assert_eq!(fs::read(&sidecar).unwrap(), refreshed);
        assert_eq!(fs::read_to_string(&path).unwrap(), expected);
    }
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn reverse_project_requires_reviewed_content_when_requested() {
    let directory = sandbox();
    assert!(invoke(&directory, &["project", "init", "demo", "--source-root", "src", "--target", "python"]).status.success());
    let root = directory.join("demo");
    let source = root.join("src/main.uc");
    let native = root.join("build/main.py");
    fs::write(&source, "fn main() { print(\"first\"); }").unwrap();
    fs::write(root.join("src/lib.uc"), "// original").unwrap();
    assert!(invoke(&root, &["project", "build", "--reverse-baseline"]).status.success());
    let edited = fs::read_to_string(&native).unwrap().replace("\"first\"", "\"second\"");
    fs::write(&native, &edited).unwrap();
    let preview = invoke(&root, &["reverse", "preview", "uc.project", "build/main.py", "--json"]);
    assert!(preview.status.success());
    let reviewed = |action: &str, input: &[u8], accepted: &str| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_uc"))
            .args(["reverse", action, "uc.project", "build/main.py", "--reviewed-stdin", "--accept", accepted])
            .current_dir(&root).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped())
            .spawn().unwrap();
        child.stdin.take().unwrap().write_all(input).unwrap();
        child.wait_with_output().unwrap()
    };
    let refuse = |input: &[u8], path: &str| {
        let before = snapshot_tree(&root);
        assert!(!reviewed("apply", input, path).status.success());
        assert_eq!(snapshot_tree(&root), before);
    };
    refuse(b"{}", "src/main.uc");
    refuse(b"invalid", "src/main.uc");
    refuse(&preview.stdout, "src/lib.uc");
    let mut plan: serde_json::Value = serde_json::from_slice(&preview.stdout).unwrap();
    plan["changes"][0]["after"] = "fn main() {}".into();
    refuse(&serde_json::to_vec(&plan).unwrap(), "src/main.uc");
    fs::write(&native, edited.replace("second", "third")).unwrap();
    refuse(&preview.stdout, "src/main.uc");
    fs::write(&native, &edited).unwrap();
    fs::write(root.join("src/lib.uc"), "// changed").unwrap();
    refuse(&preview.stdout, "src/main.uc");
    fs::write(root.join("src/lib.uc"), "// original").unwrap();
    let result = reviewed("apply", &preview.stdout, "src/main.uc");
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    assert_eq!(fs::read_to_string(&source).unwrap(), "fn main() { print(\"second\"); }");
    let inspect = || invoke(&root, &["reverse", "preview-undo", "uc.project", "--json"]);
    let applied = snapshot_tree(&root);
    let undo = inspect();
    assert!(undo.status.success(), "{}", String::from_utf8_lossy(&undo.stderr));
    let plan: serde_json::Value = serde_json::from_slice(&undo.stdout).unwrap();
    assert_eq!(plan["action"], "undo");
    assert_eq!(plan["native"], "build/main.py");
    assert_eq!(plan["writes"], false);
    assert_eq!(plan["changes"][0]["before"], fs::read_to_string(&source).unwrap());
    assert_eq!(plan["changes"][0]["after"], "fn main() { print(\"first\"); }");
    assert!(!reviewed("undo", &preview.stdout, "src/main.uc").status.success());
    assert!(!reviewed("undo", &undo.stdout, "src/lib.uc").status.success());
    assert_eq!(snapshot_tree(&root), applied);
    let checkpoint = root.join(".uc-reverse.ucundo");
    let bytes = fs::read(&checkpoint).unwrap();
    for (field, value) in [("output", "../foreign.py"), ("project", "altered")] {
        let mut bad: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        bad[field] = value.into();
        fs::write(&checkpoint, serde_json::to_vec(&bad).unwrap()).unwrap();
        let before = snapshot_tree(&root);
        assert!(!inspect().status.success());
        assert_eq!(snapshot_tree(&root), before);
    }
    fs::write(&checkpoint, bytes).unwrap();
    fs::write(&source, "// later edit\nfn main() { print(\"second\"); }").unwrap();
    let later = snapshot_tree(&root);
    assert!(!inspect().status.success());
    assert!(!reviewed("undo", &undo.stdout, "src/main.uc").status.success());
    assert_eq!(snapshot_tree(&root), later);
    fs::write(&source, plan["changes"][0]["before"].as_str().unwrap()).unwrap();
    assert!(reviewed("undo", &undo.stdout, "src/main.uc").status.success());
    assert_eq!(fs::read_to_string(&source).unwrap(), "fn main() { print(\"first\"); }");
    assert!(!inspect().status.success());
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn reverse_project_merges_concurrent_edits_and_preserves_local_work_on_undo() {
    let directory = sandbox();
    assert!(invoke(&directory, &["project", "init", "demo", "--targets", "python,javascript,rust", "--source-root", "src"]).status.success());
    let root = directory.join("demo");
    let lib = "export fn pair(a: String, b: String) -> String { return a + b; }\n";
    let main = "import \"src/lib.uc\";\r\nfn main() { print(pair(\"left\", \"right\")); }\r\n";
    fs::write(root.join("src/lib.uc"), lib).unwrap();
    fs::write(root.join("src/main.uc"), main).unwrap();
    for _ in 0..2 {
        let result = invoke(&root, &["project", "build", "--reverse-baseline"]);
        assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    }
    assert_eq!(fs::read_dir(&root).unwrap().filter(|e| e.as_ref().unwrap().path().extension()
        .is_some_and(|ext| ext == "ucbaseline")).count(), 1);
    let local_lib = format!("// 🌿\n\n{lib}");
    let local_main = main.replace("left", "local");
    fs::write(root.join("src/lib.uc"), &local_lib).unwrap();
    for output in ["build/python/main.py", "build/javascript/main.js", "build/rust/main.rs"] {
        let path = root.join(output);
        let native = fs::read_to_string(&path).unwrap();
        let edited = native.replace("\"right\"", "\"native\"");
        let preview = || {
            let result = invoke(&root, &["reverse", "preview", "uc.project", output, "--json"]);
            assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
            serde_json::from_slice::<serde_json::Value>(&result.stdout).unwrap()
        };
        let run = |op| invoke(&root, &["reverse", op, "uc.project", output, "--accept", "src/main.uc"]);
        fs::write(root.join("src/main.uc"), &local_main).unwrap();
        assert_eq!(preview()["state"], "uc_changed");
        fs::write(&path, &edited).unwrap();
        let conflicting = main.replace("right", "local");
        fs::write(root.join("src/main.uc"), &conflicting).unwrap();
        let conflict = preview();
        assert_eq!(conflict["conflicts"][0]["path"], "src/main.uc", "{conflict}");
        assert_eq!(conflict["conflicts"][0]["source_line"], 2);
        assert!(!run("apply").status.success());
        assert_eq!(fs::read_to_string(root.join("src/main.uc")).unwrap(), conflicting);
        fs::write(root.join("src/main.uc"), &local_main).unwrap();
        let expected = local_main.replace("right", "native");
        let plan = preview();
        assert_eq!(plan["changes"][0]["after"], expected, "{plan}");
        assert_eq!(plan["changes"].as_array().unwrap().len(), 1);
        let apply = run("apply");
        assert!(apply.status.success(), "{}", String::from_utf8_lossy(&apply.stderr));
        assert_eq!(fs::read_to_string(root.join("src/main.uc")).unwrap(), expected);
        assert_eq!(preview()["already_present"], true);
        let reverse = invoke(&root, &["reverse", "preview-undo", "uc.project", "--json"]);
        let restore: serde_json::Value = serde_json::from_slice(&reverse.stdout).unwrap();
        assert_eq!(restore["native"], output);
        assert_eq!(restore["changes"][0]["before"], expected);
        assert_eq!(restore["changes"][0]["after"], local_main);
        fs::write(root.join("src/lib.uc"), lib).unwrap();
        assert!(!run("undo").status.success());
        fs::write(root.join("src/lib.uc"), &local_lib).unwrap();
        let undo = run("undo");
        assert!(undo.status.success(), "{}", String::from_utf8_lossy(&undo.stderr));
        assert_eq!(fs::read_to_string(root.join("src/main.uc")).unwrap(), local_main);
        assert_eq!(fs::read_to_string(root.join("src/lib.uc")).unwrap(), local_lib);
        assert_eq!(fs::read_to_string(&path).unwrap(), edited);
        fs::write(path, native).unwrap();
    }
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn reverse_project_refuses_modified_snapshot_and_changed_source_set() {
    let directory = sandbox();
    assert!(invoke(&directory, &["project", "init", "demo", "--source-root", "src", "--target", "python"]).status.success());
    let root = directory.join("demo");
    let build = || invoke(&root, &["project", "build", "--reverse-baseline"]);
    assert!(build().status.success());
    let snapshot = fs::read_dir(&root).unwrap().map(|e| e.unwrap().path())
        .find(|path| path.extension().is_some_and(|ext| ext == "ucbaseline")).unwrap();
    let bytes = fs::read(&snapshot).unwrap();
    fs::write(&snapshot, "unrelated").unwrap();
    assert!(!build().status.success());
    assert_eq!(fs::read_to_string(&snapshot).unwrap(), "unrelated");
    let native = root.join("build/main.py");
    let edited = fs::read_to_string(&native).unwrap().replace("Hello", "Changed");
    fs::write(&native, &edited).unwrap();
    let apply = || invoke(&root, &["reverse", "apply", "uc.project", "build/main.py", "--accept", "src/main.uc"]);
    let original = fs::read_to_string(root.join("src/main.uc")).unwrap();
    let local = format!("// local\n{original}");
    fs::write(root.join("src/main.uc"), &local).unwrap();
    assert!(!apply().status.success());
    fs::write(&snapshot, bytes).unwrap();
    fs::write(root.join("src/new.uc"), "// new").unwrap();
    assert!(!apply().status.success());
    assert_eq!(fs::read_to_string(root.join("src/main.uc")).unwrap(), local);
    assert_eq!(fs::read_to_string(native).unwrap(), edited);
    assert!(!root.join(".uc-reverse.ucundo").exists());
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn reverse_project_checks_other_targets_before_writing() {
    let directory = sandbox();
    assert!(invoke(&directory, &["project", "init", "demo", "--targets", "python,rust", "--source-root", "src"]).status.success());
    let root = directory.join("demo");
    let source = "@target(python)\nfn special() -> Int { return 7; }\nfn main() { print(1); }\n";
    fs::write(root.join("src/main.uc"), source).unwrap();
    assert!(invoke(&root, &["project", "build"]).status.success());
    let native = root.join("build/python/main.py");
    let original = fs::read_to_string(&native).unwrap();
    let function = original.lines().find(|line| line.ends_with("_special():")).unwrap()
        .strip_prefix("def ").unwrap().strip_suffix(':').unwrap();
    let edited = original.replace("_uc_print(1)", &format!("_uc_print({function})"));
    assert_ne!(original, edited);
    fs::write(&native, &edited).unwrap();
    let apply = invoke(&root, &["reverse", "apply", "uc.project", "build/python/main.py", "--accept", "src/main.uc"]);
    assert!(!apply.status.success());
    assert!(String::from_utf8_lossy(&apply.stderr).contains("rust"), "{}", String::from_utf8_lossy(&apply.stderr));
    assert_eq!(fs::read_to_string(root.join("src/main.uc")).unwrap(), source);
    assert!(!root.join(".uc-reverse.ucundo").exists());
    assert_eq!(fs::read_to_string(&native).unwrap(), edited);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn reverse_project_routes_changes_to_imported_files_and_guards_the_batch() {
    let directory = sandbox();
    let init = invoke(&directory, &["project", "init", "demo", "--targets", "python,javascript,rust", "--source-root", "src"]);
    assert!(init.status.success(), "{}", String::from_utf8_lossy(&init.stderr));
    let root = directory.join("demo");
    let main = "import \"src/lib.uc\";\r\nfn main() { print(greet(\"Paw\")); }\r\n";
    let lib = "// 🌿\nexport fn greet(name: String) -> String { return \"Hello \" + name; }";
    let untouched = "// not part of the edit\n";
    fs::write(root.join("src/main.uc"), main).unwrap();
    fs::write(root.join("src/lib.uc"), lib).unwrap();
    fs::write(root.join("src/a.uc"), untouched).unwrap();
    let built = invoke(&root, &["project", "build"]);
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    for output in ["build/python/main.py", "build/javascript/main.js", "build/rust/main.rs"] {
        let native = root.join(output);
        let original = fs::read_to_string(&native).unwrap();
        let edited = original.replace("Hello ", "Hi ").replace("Paw", "Leaf");
        fs::write(&native, &edited).unwrap();
        let preview = invoke(&root, &["reverse", "preview", "uc.project", output, "--json"]);
        assert!(preview.status.success(), "{}", String::from_utf8_lossy(&preview.stderr));
        let json: serde_json::Value = serde_json::from_slice(&preview.stdout).unwrap();
        assert_eq!(json["proposal_edit_count"], 2, "{json}");
        assert_eq!(json["changes"][0]["path"], "src/lib.uc");
        assert_eq!(json["changes"][1]["path"], "src/main.uc");
        assert_eq!(json["writes"], false);
        let run = |op| invoke(&root, &["reverse", op, "uc.project", output, "--accept", "src/main.uc", "--accept", "src/lib.uc"]);
        assert!(!invoke(&root, &["reverse", "apply", "uc.project", output, "--accept", "src/lib.uc"]).status.success());
        assert!(!invoke(&root, &["reverse", "preview", "uc.project", "../main.py"]).status.success());
        fs::write(root.join("src/a.uc"), "// drift").unwrap();
        assert!(!run("apply").status.success());
        fs::write(root.join("src/a.uc"), untouched).unwrap();
        assert_eq!(fs::read_to_string(root.join("src/main.uc")).unwrap(), main);
        assert_eq!(fs::read_to_string(root.join("src/lib.uc")).unwrap(), lib);
        let applied = run("apply");
        assert!(applied.status.success(), "{}", String::from_utf8_lossy(&applied.stderr));
        assert_eq!(fs::read_to_string(root.join("src/main.uc")).unwrap(), main.replace("Paw", "Leaf"));
        assert_eq!(fs::read_to_string(root.join("src/lib.uc")).unwrap(), lib.replace("Hello ", "Hi "));
        assert_eq!(fs::read_to_string(&native).unwrap(), edited);
        fs::write(&native, &original).unwrap();
        assert!(!run("undo").status.success());
        fs::write(&native, &edited).unwrap();
        fs::write(root.join("src/main.uc"), main).unwrap();
        assert!(!run("undo").status.success());
        assert_eq!(fs::read_to_string(root.join("src/lib.uc")).unwrap(), lib.replace("Hello ", "Hi "));
        fs::write(root.join("src/main.uc"), main.replace("Paw", "Leaf")).unwrap();
        let undone = run("undo");
        assert!(undone.status.success(), "{}", String::from_utf8_lossy(&undone.stderr));
        assert_eq!(fs::read_to_string(root.join("src/main.uc")).unwrap(), main);
        assert_eq!(fs::read_to_string(root.join("src/lib.uc")).unwrap(), lib);
        assert_eq!(fs::read_to_string(root.join("src/a.uc")).unwrap(), untouched);
        assert!(!run("undo").status.success());
        fs::write(&native, original).unwrap();
    }
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn multi_source_project_compiles_sorted_sources_and_maps_diagnostics_to_their_file() {
    let directory = sandbox();
    let initialized = invoke(
        &directory,
        &["project", "init", "multi source", "--target", "python", "--source-root", "src"],
    );
    assert!(initialized.status.success(), "{}", String::from_utf8_lossy(&initialized.stderr));

    let project_root = directory.join("multi source");
    let manifest = fs::read_to_string(project_root.join("uc.project")).unwrap();
    assert!(manifest.starts_with("UC-PROJECT 3\n"));
    assert!(manifest.contains("sourceRoot=src\n"));
    fs::create_dir_all(project_root.join("src/lib")).unwrap();
    fs::write(
        project_root.join("src/main.uc"),
        "import \"src/lib/greeting.uc\";\nfn main() {\n    print(greet(\"Milo\"));\n}\n",
    )
    .unwrap();
    fs::write(
        project_root.join("src/lib/greeting.uc"),
        "export fn greet(name: String) -> String {\n    return \"Hello, \" + name;\n}\n",
    )
    .unwrap();

    let preview = invoke(&directory, &["project", "plan", "multi source/uc.project", "--json"]);
    assert!(preview.status.success(), "{}", String::from_utf8_lossy(&preview.stderr));
    let preview_text = String::from_utf8_lossy(&preview.stdout);
    assert!(preview_text.contains("\"sources\":[\"src/lib/greeting.uc\",\"src/main.uc\"]"));
    let preview_json: serde_json::Value = serde_json::from_slice(&preview.stdout).unwrap();
    assert_eq!(preview_json["sourceRoot"], "src");
    assert!(preview_text.contains("\"writes\":false"));
    assert!(!project_root.join("build").exists());

    let built = invoke(&directory, &["project", "build", "multi source/uc.project"]);
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let output_path = project_root.join("build/main.py");
    let generated = fs::read_to_string(&output_path).unwrap();
    assert!(generated.contains("Hello, "));
    if let Some(python) = test_python::python_command() {
        let run = Command::new(python)
            .arg("main.py")
            .current_dir(project_root.join("build"))
            .output()
            .expect("run generated multi-source Python project");
        assert!(run.status.success(), "stderr: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(String::from_utf8_lossy(&run.stdout).replace("\r\n", "\n"), "Hello, Milo\n");
    }

    fs::write(
        project_root.join("src/lib/greeting.uc"),
        "export fn greet(name: String) -> String {\n    return \"Hi, \" + name;\n}\n",
    )
    .unwrap();
    let stale = invoke(&directory, &["project", "plan", "multi source/uc.project", "--json"]);
    assert!(stale.status.success(), "{}", String::from_utf8_lossy(&stale.stderr));
    assert!(String::from_utf8_lossy(&stale.stdout).contains("\"status\":\"stale\""));
    let refreshed = invoke(&directory, &["project", "build", "multi source/uc.project"]);
    assert!(refreshed.status.success(), "{}", String::from_utf8_lossy(&refreshed.stderr));
    let refreshed_output = fs::read_to_string(&output_path).unwrap();
    assert!(refreshed_output.contains("Hi, "));

    fs::write(
        project_root.join("src/lib/greeting.uc"),
        "export fn greet(name: String) -> String {\n    return 3;\n}\n",
    )
    .unwrap();
    let invalid = invoke(&directory, &["project", "build", "multi source/uc.project", "--json"]);
    assert_eq!(invalid.status.code(), Some(1));
    let diagnostics = String::from_utf8_lossy(&invalid.stdout);
    assert!(diagnostics.contains("greeting.uc"), "{diagnostics}");
    assert!(diagnostics.contains("\"line\":2"), "{diagnostics}");
    assert_eq!(fs::read_to_string(output_path).unwrap(), refreshed_output);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn multi_source_project_reports_duplicate_functions_in_the_defining_file() {
    let directory = sandbox();
    let initialized = invoke(
        &directory,
        &["project", "init", "duplicate functions", "--target", "python", "--source-root", "src"],
    );
    assert!(initialized.status.success(), "{}", String::from_utf8_lossy(&initialized.stderr));
    let project_root = directory.join("duplicate functions");
    fs::create_dir_all(project_root.join("src/lib")).unwrap();
    fs::write(
        project_root.join("src/main.uc"),
        "import \"src/lib/first.uc\";\nimport \"src/lib/second.uc\";\nfn main() { print(value()); }\n",
    )
    .unwrap();
    fs::write(project_root.join("src/lib/first.uc"), "export fn value() -> Int { return 1; }\n").unwrap();
    fs::write(project_root.join("src/lib/second.uc"), "export fn value() -> Int { return 2; }\n").unwrap();

    let result = invoke(&directory, &["project", "build", "duplicate functions/uc.project", "--json"]);
    assert_eq!(result.status.code(), Some(1));
    let diagnostics: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(diagnostics.as_array().unwrap().len(), 1, "{}", String::from_utf8_lossy(&result.stdout));
    assert_eq!(diagnostics[0]["code"], "UC2002");
    assert_eq!(diagnostics[0]["line"], 1);
    assert!(diagnostics[0]["path"].as_str().unwrap().replace('\\', "/").ends_with("/src/lib/second.uc"));
    assert!(!project_root.join("build/main.py").exists());
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn multi_source_project_source_rename_updates_imports_and_staleness() {
    let directory = sandbox();
    let initialized = invoke(
        &directory,
        &["project", "init", "renamed source", "--target", "python", "--source-root", "src"],
    );
    assert!(initialized.status.success(), "{}", String::from_utf8_lossy(&initialized.stderr));
    let project_root = directory.join("renamed source");
    fs::create_dir_all(project_root.join("src/lib")).unwrap();
    let main_path = project_root.join("src/main.uc");
    let original_library_path = project_root.join("src/lib/greeting.uc");
    let renamed_library_path = project_root.join("src/lib/welcome.uc");
    fs::write(
        &main_path,
        "import \"src/lib/greeting.uc\";\nfn main() { print(greet(\"Milo\")); }\n",
    )
    .unwrap();
    fs::write(
        &original_library_path,
        "export fn greet(name: String) -> String { return \"Hello, \" + name; }\n",
    )
    .unwrap();
    let manifest = "renamed source/uc.project";
    let first = invoke(&directory, &["project", "build", manifest]);
    assert!(first.status.success(), "{}", String::from_utf8_lossy(&first.stderr));
    let output_path = project_root.join("build/main.py");
    let original_output = fs::read(&output_path).unwrap();

    fs::rename(&original_library_path, &renamed_library_path).unwrap();
    let updated_main = fs::read_to_string(&main_path).unwrap().replace("src/lib/greeting.uc", "src/lib/welcome.uc");
    fs::write(&main_path, updated_main).unwrap();
    let plan = invoke(&directory, &["project", "plan", manifest, "--json"]);
    assert!(plan.status.success(), "{}", String::from_utf8_lossy(&plan.stderr));
    let plan_json: serde_json::Value = serde_json::from_slice(&plan.stdout).unwrap();
    assert_eq!(plan_json["outputs"][0]["status"], "stale");
    assert_eq!(plan_json["sources"], serde_json::json!(["src/lib/welcome.uc", "src/main.uc"]));

    let rebuilt = invoke(&directory, &["project", "build", manifest]);
    assert!(rebuilt.status.success(), "{}", String::from_utf8_lossy(&rebuilt.stderr));
    let updated_output = fs::read(&output_path).unwrap();
    assert_eq!(updated_output, original_output, "renaming a source changed generated code bytes");
    assert!(renamed_library_path.is_file());
    assert!(!original_library_path.exists());
    let managed = invoke(&directory, &["project", "plan", manifest, "--json"]);
    assert!(managed.status.success(), "{}", String::from_utf8_lossy(&managed.stderr));
    let managed_json: serde_json::Value = serde_json::from_slice(&managed.stdout).unwrap();
    assert_eq!(managed_json["outputs"][0]["status"], "managed");
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn multi_source_project_rejects_source_root_nested_directory_and_file_symlinks() {
    for link_kind in ["source_root", "nested_directory", "source_file"] {
        let directory = sandbox();
        let initialized = invoke(
            &directory,
            &["project", "init", "symlink source", "--target", "python", "--source-root", "src"],
        );
        assert!(initialized.status.success(), "{}", String::from_utf8_lossy(&initialized.stderr));
        let project_root = directory.join("symlink source");
        let source_root = project_root.join("src");
        let link_result = match link_kind {
            "source_root" => {
                let real_source_root = project_root.join("real-src");
                fs::rename(&source_root, &real_source_root).unwrap();
                create_test_directory_symlink(&real_source_root, &source_root)
            }
            "nested_directory" => {
                let outside_source = project_root.join("shared");
                fs::create_dir_all(&outside_source).unwrap();
                fs::write(outside_source.join("helper.uc"), "export fn helper() { }\n").unwrap();
                create_test_directory_symlink(&outside_source, &source_root.join("shared"))
            }
            "source_file" => {
                let outside_source = project_root.join("shared.uc");
                fs::write(&outside_source, "export fn helper() { }\n").unwrap();
                create_test_file_symlink(&outside_source, &source_root.join("shared.uc"))
            }
            _ => unreachable!(),
        };
        if let Err(error) = link_result {
            fs::remove_dir_all(&directory).unwrap();
            if error.kind() == std::io::ErrorKind::PermissionDenied || error.raw_os_error() == Some(1314) {
                eprintln!("skipped multi-source symlink case '{link_kind}': creating symlinks is not permitted: {error}");
                return;
            }
            panic!("cannot create {link_kind} symlink: {error}");
        }

        let result = invoke(&directory, &["project", "build", "symlink source/uc.project"]);
        assert_eq!(result.status.code(), Some(2), "{link_kind}: {}", String::from_utf8_lossy(&result.stderr));
        assert!(String::from_utf8_lossy(&result.stderr).to_lowercase().contains("symlink"), "{link_kind}: {}", String::from_utf8_lossy(&result.stderr));
        assert!(!project_root.join("build/main.py").exists());
        fs::remove_dir_all(directory).unwrap();
    }
}

#[test]
fn multi_source_project_requires_at_least_one_uc_file() {
    let directory = sandbox();
    let initialized = invoke(
        &directory,
        &["project", "init", "empty source", "--source-root", "src"],
    );
    assert!(initialized.status.success(), "{}", String::from_utf8_lossy(&initialized.stderr));
    let project_root = directory.join("empty source");
    fs::remove_file(project_root.join("src/main.uc")).unwrap();
    fs::write(project_root.join("src/README.md"), "not a UC source\n").unwrap();

    let result = invoke(&directory, &["project", "plan", "empty source/uc.project"]);
    assert_eq!(result.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&result.stderr).contains("contains no included .uc files"));
    assert!(!project_root.join("build").exists());
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn project_v4_excludes_exact_sources_before_parsing_and_reports_them_in_the_plan() {
    let directory = sandbox();
    let initialized = invoke(
        &directory,
        &[
            "project", "init", "exclude demo", "--target", "python", "--source-root", "src",
            "--exclude", "src/generated.uc",
        ],
    );
    assert!(initialized.status.success(), "{}", String::from_utf8_lossy(&initialized.stderr));
    let project_root = directory.join("exclude demo");
    let manifest = fs::read_to_string(project_root.join("uc.project")).unwrap();
    assert!(manifest.starts_with("UC-PROJECT 4\n"));
    assert!(manifest.contains("exclude=src/generated.uc\n"));
    fs::write(project_root.join("src/generated.uc"), "fn broken() { let x: Int = unknown; }").unwrap();

    let preview = invoke(&directory, &["project", "plan", "exclude demo/uc.project", "--json"]);
    assert!(preview.status.success(), "{}", String::from_utf8_lossy(&preview.stderr));
    let preview = String::from_utf8_lossy(&preview.stdout);
    assert!(preview.contains("\"sources\":[\"src/main.uc\"]"));
    assert!(preview.contains("\"excluded\":[\"src/generated.uc\"]"));

    let built = invoke(&directory, &["project", "build", "exclude demo/uc.project"]);
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let output_path = project_root.join("build/main.py");
    let original_output = fs::read(&output_path).unwrap();
    fs::write(
        project_root.join("src/main.uc"),
        "import \"src/generated.uc\"; fn main() { hidden(); }",
    )
    .unwrap();
    fs::write(project_root.join("src/generated.uc"), "export fn hidden() { }").unwrap();
    let refused = invoke(&directory, &["project", "build", "exclude demo/uc.project"]);
    assert_eq!(refused.status.code(), Some(1));
    let diagnostics = String::from_utf8_lossy(&refused.stderr);
    assert!(diagnostics.contains("UC2062"), "{diagnostics}");
    assert!(diagnostics.contains("main.uc"), "{diagnostics}");
    assert_eq!(fs::read(&output_path).unwrap(), original_output);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn project_target_selects_only_matching_target_functions() {
    let directory = sandbox();
    let initialized = invoke(
        &directory,
        &["project", "init", "target demo", "--target", "javascript", "--source-root", "src"],
    );
    assert!(initialized.status.success(), "{}", String::from_utf8_lossy(&initialized.stderr));
    let project_root = directory.join("target demo");
    fs::write(
        project_root.join("src/main.uc"),
        "@target(python)\nfn greeting() -> String { return \"Python\"; }\n@target(javascript)\nfn greeting() -> String { return \"JavaScript\"; }\nfn main() { print(greeting()); }",
    )
    .unwrap();
    let built = invoke(&directory, &["project", "build", "target demo/uc.project"]);
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let generated = fs::read_to_string(project_root.join("build/main.js")).unwrap();
    assert!(generated.contains("JavaScript"));
    assert!(!generated.contains("Python"));
    if Command::new("node").arg("--version").output().is_ok() {
        let run = Command::new("node")
            .arg("main.js")
            .current_dir(project_root.join("build"))
            .output()
            .expect("run target-selected JavaScript output");
        assert!(run.status.success(), "stderr: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(String::from_utf8_lossy(&run.stdout).replace("\r\n", "\n"), "JavaScript\n");
    } else {
        eprintln!("skipped target-selected JavaScript runtime check: Node.js is unavailable");
    }
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn multi_target_project_plans_and_builds_isolated_outputs_for_every_target() {
    let directory = sandbox();
    let initialized = invoke(
        &directory,
        &[
            "project", "init", "multi target", "--targets", "python,javascript,rust",
            "--source-root", "src",
        ],
    );
    assert!(initialized.status.success(), "{}", String::from_utf8_lossy(&initialized.stderr));
    let project_root = directory.join("multi target");
    let manifest = fs::read_to_string(project_root.join("uc.project")).unwrap();
    assert!(manifest.starts_with("UC-PROJECT 5\n"));
    assert!(manifest.contains("target=python\n"));
    assert!(manifest.contains("targets=python,javascript,rust\n"));
    assert!(manifest.contains("sourceRoot=src\n"));
    assert!(manifest.contains("output=build\n"));

    fs::write(
        project_root.join("src/main.uc"),
        "@target(python)\nfn greeting() -> String { return \"Python\"; }\n@target(javascript)\nfn greeting() -> String { return \"JavaScript\"; }\n@target(rust)\nfn greeting() -> String { return \"Rust\"; }\nfn main() { print(greeting()); }\n",
    ).unwrap();

    let preview = invoke(&directory, &["project", "plan", "multi target/uc.project", "--json", "--include-generated"]);
    assert!(preview.status.success(), "{}", String::from_utf8_lossy(&preview.stderr));
    let preview: serde_json::Value = serde_json::from_slice(&preview.stdout).unwrap();
    assert_eq!(preview["targets"], serde_json::json!(["python", "javascript", "rust"]));
    assert_eq!(preview["writes"], false);
    let outputs = preview["outputs"].as_array().unwrap();
    for (target, path, text) in [
        ("python", "build/python/main.py", "Python"),
        ("javascript", "build/javascript/main.js", "JavaScript"),
        ("rust", "build/rust/main.rs", "Rust"),
    ] {
        let output = outputs.iter().find(|output| output["path"] == path).expect("target output is planned");
        assert_eq!(output["target"], target);
        assert_eq!(output["status"], "new-parent");
        assert!(output["contents"].as_str().unwrap().contains(text));
    }
    assert!(!project_root.join("build").exists());

    let built = invoke(&directory, &["project", "build", "multi target/uc.project", "--json"]);
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let built: serde_json::Value = serde_json::from_slice(&built.stdout).unwrap();
    assert_eq!(built["builtTargets"], serde_json::json!(["python", "javascript", "rust"]));
    for path in [
        "build/python/main.py",
        "build/javascript/main.js",
        "build/rust/main.rs",
    ] {
        assert!(project_root.join(path).is_file(), "missing {path}");
        assert!(project_root.join(format!("{path}.ucmanifest")).is_file(), "missing sidecar for {path}");
    }
    let managed = invoke(&directory, &["project", "plan", "multi target/uc.project", "--json"]);
    assert!(managed.status.success(), "{}", String::from_utf8_lossy(&managed.stderr));
    let managed: serde_json::Value = serde_json::from_slice(&managed.stdout).unwrap();
    assert!(managed["outputs"].as_array().unwrap().iter().all(|output| output["status"] == "managed"));
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn multi_target_build_reports_all_target_errors_before_writing_any_output() {
    let directory = sandbox();
    let initialized = invoke(
        &directory,
        &["project", "init", "multi error", "--targets", "python,javascript", "--source-root", "src"],
    );
    assert!(initialized.status.success(), "{}", String::from_utf8_lossy(&initialized.stderr));
    let project_root = directory.join("multi error");
    fs::write(
        project_root.join("src/main.uc"),
        "@target(python)\nfn main() { print(\"Python\"); }\n@target(javascript)\nfn main() { print(\"JavaScript\"); }\n@target(javascript)\nfn duplicate() { }\n@target(javascript)\nfn duplicate() { }\n",
    ).unwrap();

    let built = invoke(&directory, &["project", "build", "multi error/uc.project", "--json"]);
    assert_eq!(built.status.code(), Some(1));
    let diagnostics: serde_json::Value = serde_json::from_slice(&built.stdout).unwrap();
    assert!(diagnostics.as_array().unwrap().iter().any(|item| item["target"] == "javascript"));
    assert!(!project_root.join("build").exists(), "valid target output was written before all targets passed diagnostics");
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn build_report_tracks_committed_changes_for_all_project_layouts() {
    let directory = sandbox();
    for (name, args) in [
        ("direct", vec![]),
        ("root", vec!["--source-root", "src"]),
        ("split", vec!["--split", "function"]),
        ("multi", vec!["--targets", "python,rust"]),
        ("both", vec!["--targets", "python,rust", "--split", "function"]),
    ] {
        let mut init = vec!["project", "init", name];
        init.extend(args);
        let created = invoke(&directory, &init);
        assert!(created.status.success(), "{}", String::from_utf8_lossy(&created.stderr));
        let root = directory.join(name);
        let manifest = format!("{name}/uc.project");
        let build = || {
            let result = invoke(&directory, &["project", "build", &manifest, "--report"]);
            assert!(result.status.success(), "{name}: {}", String::from_utf8_lossy(&result.stderr));
            let report: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
            let rows = report["changes"].as_array().unwrap();
            assert!(!rows.is_empty());
            for row in rows {
                let path = row["path"].as_str().unwrap();
                assert!(path.starts_with("build/") && !path.contains('\\'), "{path}");
                assert_eq!(root.join(path).is_file(), row["change"] != "removed");
            }
            rows.clone()
        };
        let source = root.join("src/main.uc");
        let original = "fn helper() { print(\"kept\"); }\nfn main() { print(\"Hello from UC\"); }\n";
        fs::write(&source, original).unwrap();
        assert!(build().iter().all(|row| row["change"] == "created"));
        assert!(build().iter().all(|row| row["change"] == "unchanged"));
        fs::write(&source, format!("{original}\n")).unwrap();
        assert!(build().iter().all(|row| row["change"] == "manifestOnly"), "{name}");
        fs::write(&source, original.replace("UC", "UC xD")).unwrap();
        let targets = if matches!(name, "multi" | "both") { 2 } else { 1 };
        assert_eq!(build().iter().filter(|row| row["change"] == "updated").count(), targets);
        fs::write(&source, "fn main() { print(\"Hello from UC xD\"); }\n").unwrap();
        let removed = if matches!(name, "split" | "both") { targets } else { 0 };
        assert_eq!(build().iter().filter(|row| row["change"] == "removed").count(), removed);
        fs::write(&source, "fn main( {").unwrap();
        let error = invoke(&directory, &["project", "build", &manifest, "--report"]);
        assert!(!error.status.success());
        assert!(error.stdout.is_empty());
    }
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn split_rebuild_preserves_unchanged_files_and_refreshes_main_for_every_target() {
    let directory = sandbox();
    let init = invoke(&directory, &[
        "project", "init", "demo", "--targets", "python,javascript,rust",
        "--source-root", "src", "--split", "function",
    ]);
    assert!(init.status.success(), "{}", String::from_utf8_lossy(&init.stderr));
    let root = directory.join("demo");
    let output = root.join("build");
    let source = root.join("src/main.uc");
    let original = "fn unchanged() { print(\"kept\"); }\nfn main() { print(\"Hello from UC\"); }\n";
    fs::write(&source, original).unwrap();
    let build = || {
        let result = invoke(&directory, &["project", "build", "demo/uc.project", "--json"]);
        assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    };
    build();
    let before = snapshot_tree(&output);
    let stamp = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000);
    for (path, _) in &before {
        fs::File::options().write(true).open(output.join(path)).unwrap().set_modified(stamp).unwrap();
    }
    let modified = |path: &Path| fs::metadata(output.join(path)).unwrap().modified().unwrap();
    build();
    assert_eq!(snapshot_tree(&output), before);
    for (path, _) in &before {
        assert_eq!(modified(path), stamp, "unexpected rewrite of {}", path.display());
    }
    fs::write(&source, original.replace("Hello from UC", "Hello from UC xD")).unwrap();
    build();
    let after = snapshot_tree(&output);
    assert_eq!(before.len(), after.len());
    let mut changed = Vec::new();
    for ((path, old), (new_path, new)) in before.iter().zip(&after) {
        assert_eq!(path, new_path);
        let extension = path.extension().unwrap().to_str().unwrap();
        if extension == "ucmanifest" {
            assert_ne!(old, new, "missing project fingerprint update for {}", path.display());
        } else if old == new {
            assert_eq!(modified(path), stamp);
        } else {
            assert!(String::from_utf8_lossy(new).contains("Hello from UC xD"));
            changed.push(extension);
        }
    }
    changed.sort_unstable();
    assert_eq!(changed, ["cjs", "py", "rs"]);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn multi_target_function_split_builds_into_separate_target_roots() {
    let directory = sandbox();
    let initialized = invoke(
        &directory,
        &[
            "project", "init", "multi split", "--targets", "python,javascript", "--source-root", "src",
            "--split", "function",
        ],
    );
    assert!(initialized.status.success(), "{}", String::from_utf8_lossy(&initialized.stderr));
    let project_root = directory.join("multi split");
    fs::write(
        project_root.join("src/main.uc"),
        "@target(python)\nfn greeting() -> String { return \"Python\"; }\n@target(javascript)\nfn greeting() -> String { return \"JavaScript\"; }\nfn main() { print(greeting()); }\n",
    ).unwrap();
    let preview = invoke(&directory, &["project", "plan", "multi split/uc.project", "--json"]);
    assert!(preview.status.success(), "{}", String::from_utf8_lossy(&preview.stderr));
    let preview: serde_json::Value = serde_json::from_slice(&preview.stdout).unwrap();
    let outputs = preview["outputs"].as_array().unwrap();
    assert!(outputs.iter().any(|output| output["path"].as_str().unwrap().starts_with("build/python/")));
    assert!(outputs.iter().any(|output| output["path"].as_str().unwrap().starts_with("build/javascript/")));
    assert_eq!(outputs.iter().filter(|output| output["source"] == "src/main.uc"
        && output["symbol"].as_str().is_some_and(|s| s.starts_with("fn:greeting:"))).count(), 2);
    assert!(!project_root.join("build").exists());

    let built = invoke(&directory, &["project", "build", "multi split/uc.project"]);
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    assert!(project_root.join("build/python/main.py").is_file());
    assert!(project_root.join("build/python/uc_manifest.py").is_file());
    assert!(project_root.join("build/javascript/main.cjs").is_file());
    assert!(project_root.join("build/javascript/uc_manifest.cjs").is_file());
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn project_init_rejects_exclusions_without_a_source_root_before_creating_the_project() {
    let directory = sandbox();
    let result = invoke(
        &directory,
        &["project", "init", "invalid exclusion", "--exclude", "src/ignored.uc"],
    );
    assert_eq!(result.status.code(), Some(2));
    assert!(!directory.join("invalid exclusion").exists());
    let glob = invoke(
        &directory,
        &["project", "init", "glob exclusion", "--source-root", "src", "--exclude", "src/*.uc"],
    );
    assert_eq!(glob.status.code(), Some(2));
    assert!(!directory.join("glob exclusion").exists());
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn project_import_diagnostics_point_to_the_importing_source_file() {
    let directory = sandbox();
    let initialized = invoke(
        &directory,
        &["project", "init", "broken import", "--source-root", "src"],
    );
    assert!(initialized.status.success(), "{}", String::from_utf8_lossy(&initialized.stderr));
    let project_root = directory.join("broken import");
    fs::write(
        project_root.join("src/main.uc"),
        "import \"src/lib/missing.uc\";\nfn main() { }\n",
    )
    .unwrap();

    let result = invoke(&directory, &["project", "build", "broken import/uc.project", "--json"]);
    assert_eq!(result.status.code(), Some(1));
    let diagnostics = String::from_utf8_lossy(&result.stdout);
    assert!(diagnostics.contains("UC2062"), "{diagnostics}");
    assert!(diagnostics.contains("main.uc"), "{diagnostics}");
    assert!(diagnostics.contains("\"line\":1"), "{diagnostics}");
    assert!(!project_root.join("build/main.py").exists());
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn multi_source_function_split_tracks_input_and_owner_files() {
    let directory = sandbox();
    let initialized = invoke(
        &directory,
        &[
            "project", "init", "multi split", "--target", "python", "--split", "function",
            "--source-root", "src",
        ],
    );
    assert!(initialized.status.success(), "{}", String::from_utf8_lossy(&initialized.stderr));
    let project_root = directory.join("multi split");
    assert!(fs::read_to_string(project_root.join("uc.project")).unwrap().starts_with("UC-PROJECT 3\n"));
    fs::create_dir_all(project_root.join("src/lib")).unwrap();
    fs::write(
        project_root.join("src/main.uc"),
        "import \"src/lib/greeting.uc\";\nfn main() { print(greet(\"Milo\")); }\n",
    )
    .unwrap();
    fs::write(
        project_root.join("src/lib/greeting.uc"),
        "@file(\"services/greeting.py\")\nexport fn greet(name: String) -> String { return \"Hello, \" + name; }\n",
    )
    .unwrap();

    let preview = invoke(&directory, &["project", "plan", "multi split/uc.project", "--json"]);
    assert!(preview.status.success(), "{}", String::from_utf8_lossy(&preview.stderr));
    let plan = String::from_utf8_lossy(&preview.stdout);
    assert!(plan.contains("\"sources\":[\"src/lib/greeting.uc\",\"src/main.uc\"]"));
    let parsed: serde_json::Value = serde_json::from_str(&plan).unwrap();
    assert!(parsed["outputs"].as_array().unwrap().iter().any(|file|
        file["source"] == "src/lib/greeting.uc" && file["path"] == "build/services/greeting.py"));
    assert!(plan.contains("\"writes\":false"));

    let built = invoke(&directory, &["project", "build", "multi split/uc.project"]);
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let inventory = fs::read_to_string(project_root.join("build/uc_manifest.py")).unwrap();
    assert!(inventory.contains("# input=src/lib/greeting.uc\n"));
    assert!(inventory.contains("# input=src/main.uc\n"));
    assert!(inventory.contains("# source_file=src/lib/greeting.uc\n"));
    assert!(inventory.contains("# source_file=src/main.uc\n"));
    assert!(inventory.contains("# file=services/greeting.py\n"));
    assert!(project_root.join("build/services/__init__.py").is_file());

    if let Some(python) = test_python::python_command() {
        let run = Command::new(python)
            .arg("main.py")
            .current_dir(project_root.join("build"))
            .output()
            .expect("run generated multi-source split Python project");
        assert!(run.status.success(), "stderr: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(String::from_utf8_lossy(&run.stdout).replace("\r\n", "\n"), "Hello, Milo\n");
    }
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn function_split_project_previews_dependencies_and_builds_python_package() {
    let directory = sandbox();
    let initialized = invoke(
        &directory,
        &["project", "init", "split demo", "--target", "python", "--split", "function"],
    );
    assert!(initialized.status.success(), "{}", String::from_utf8_lossy(&initialized.stderr));

    let project_root = directory.join("split demo");
    let project_manifest = fs::read_to_string(project_root.join("uc.project")).unwrap();
    assert!(project_manifest.starts_with("UC-PROJECT 2\n"));
    assert!(project_manifest.contains("split=function\n"));
    fs::write(
        project_root.join("src/main.uc"),
        "fn greet(name: String) -> String { return \"Hello, \" + name; } fn main() { print(greet(\"Milo\")); }",
    )
    .unwrap();

    let preview = invoke(&directory, &["project", "plan", "split demo/uc.project", "--json"]);
    assert!(preview.status.success(), "{}", String::from_utf8_lossy(&preview.stderr));
    let preview_text = String::from_utf8_lossy(&preview.stdout);
    assert!(preview_text.contains("\"split\":\"function\""));
    assert!(preview_text.contains("\"dependencies\":[\"_uc_generated/function_"));
    assert!(preview_text.contains("\"writes\":false"));
    assert!(!project_root.join("build").exists());

    let built = invoke(&directory, &["project", "build", "split demo/uc.project"]);
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    assert!(project_root.join("build/main.py").is_file());
    assert!(project_root.join("build/_uc_generated/__init__.py").is_file());
    assert!(project_root.join("build/uc_manifest.py").is_file());
    let inventory = fs::read_to_string(project_root.join("build/uc_manifest.py")).unwrap();
    assert!(inventory.contains("# UC-GENERATED-PROJECT 1"));
    assert!(inventory.contains("# symbol=fn:greet:"));
    assert!(project_root.join("build/uc_manifest.py.ucmanifest").is_file());
    let obsolete_module = inventory
        .lines()
        .find_map(|line| line.strip_prefix("# file=_uc_generated/function_"))
        .map(|tail| format!("_uc_generated/function_{tail}"))
        .expect("inventory contains the greet module");
    let obsolete_path = project_root.join("build").join(&obsolete_module);
    let obsolete_sidecar = PathBuf::from(format!("{}.ucmanifest", obsolete_path.display()));

    let managed = invoke(&directory, &["project", "plan", "split demo/uc.project", "--json"]);
    assert!(managed.status.success(), "{}", String::from_utf8_lossy(&managed.stderr));
    assert!(!String::from_utf8_lossy(&managed.stdout).contains("\"status\":\"conflict\""));

    if let Some(python) = test_python::python_command() {
        let run = Command::new(python)
            .arg("main.py")
            .current_dir(project_root.join("build"))
            .output()
            .expect("run generated split Python project");
        assert!(run.status.success(), "stderr: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(String::from_utf8_lossy(&run.stdout).replace("\r\n", "\n"), "Hello, Milo\n");
    }

    fs::write(project_root.join("src/main.uc"), "fn main() { print(\"updated\"); }").unwrap();
    let removal_preview = invoke(&directory, &["project", "plan", "split demo/uc.project", "--json"]);
    assert!(removal_preview.status.success(), "{}", String::from_utf8_lossy(&removal_preview.stderr));
    let removal_plan = String::from_utf8_lossy(&removal_preview.stdout);
    assert!(removal_plan.contains("\"obsolete\":[{"));
    assert!(removal_plan.contains("\"status\":\"obsolete\""));
    let rebuilt = invoke(&directory, &["project", "build", "split demo/uc.project"]);
    assert!(rebuilt.status.success(), "{}", String::from_utf8_lossy(&rebuilt.stderr));
    assert!(!obsolete_path.exists());
    assert!(!obsolete_sidecar.exists());
    let updated_inventory = fs::read_to_string(project_root.join("build/uc_manifest.py")).unwrap();
    assert!(!updated_inventory.contains("# symbol=fn:greet:"));
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn clean_function_split_project_rebuilds_preserve_output_bytes_for_every_target() {
    let directory = sandbox();
    for target in ["python", "javascript", "rust"] {
        let project_name = format!("clean {target}");
        let initialized = invoke(
            &directory,
            &[
                "project", "init", project_name.as_str(), "--target", target, "--split", "function",
            ],
        );
        assert!(initialized.status.success(), "{target}: {}", String::from_utf8_lossy(&initialized.stderr));
        let project_root = directory.join(&project_name);
        let extension = match target {
            "python" => "py",
            "javascript" => "cjs",
            "rust" => "rs",
            _ => unreachable!(),
        };
        fs::write(
            project_root.join("src/main.uc"),
            format!(
                "@folder(\"packages\")\n@file(\"services/helper.{extension}\")\nfn helper() -> Int {{ return 7; }}\nfn main() {{ print(helper()); }}\n"
            ),
        )
        .unwrap();
        let manifest = format!("{project_name}/uc.project");
        let first = invoke(&directory, &["project", "build", &manifest]);
        assert!(first.status.success(), "{target}: {}", String::from_utf8_lossy(&first.stderr));
        let build_root = project_root.join("build");
        let first_snapshot = snapshot_tree(&build_root);
        assert!(!first_snapshot.is_empty(), "{target} produced no output files");

        let plan = invoke(&directory, &["project", "plan", &manifest, "--json"]);
        assert!(plan.status.success(), "{target}: {}", String::from_utf8_lossy(&plan.stderr));
        assert_eq!(snapshot_tree(&build_root), first_snapshot, "{target} plan changed output bytes");

        let second = invoke(&directory, &["project", "build", &manifest]);
        assert!(second.status.success(), "{target}: {}", String::from_utf8_lossy(&second.stderr));
        assert_eq!(snapshot_tree(&build_root), first_snapshot, "{target} clean rebuild changed output bytes");
    }
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn clean_multi_source_project_plans_and_rebuilds_preserve_output_bytes_for_every_target() {
    let directory = sandbox();
    for target in ["python", "javascript", "rust"] {
        let project_name = format!("multi source {target}");
        let initialized = invoke(
            &directory,
            &[
                "project", "init", project_name.as_str(), "--target", target, "--source-root", "src",
            ],
        );
        assert!(initialized.status.success(), "{target}: {}", String::from_utf8_lossy(&initialized.stderr));
        let project_root = directory.join(&project_name);
        fs::create_dir_all(project_root.join("src/lib")).unwrap();
        fs::write(
            project_root.join("src/main.uc"),
            "import \"src/lib/math.uc\";\nfn main() { print(add(2, 3)); }\n",
        )
        .unwrap();
        fs::write(
            project_root.join("src/lib/math.uc"),
            "export fn add(left: Int, right: Int) -> Int { return left + right; }\n",
        )
        .unwrap();
        let manifest = format!("{project_name}/uc.project");
        let first = invoke(&directory, &["project", "build", &manifest]);
        assert!(first.status.success(), "{target}: {}", String::from_utf8_lossy(&first.stderr));
        let build_root = project_root.join("build");
        let first_snapshot = snapshot_tree(&build_root);
        assert!(!first_snapshot.is_empty(), "{target} produced no output files");

        let plan = invoke(&directory, &["project", "plan", &manifest, "--json"]);
        assert!(plan.status.success(), "{target}: {}", String::from_utf8_lossy(&plan.stderr));
        assert!(String::from_utf8_lossy(&plan.stdout).contains("\"writes\":false"));
        assert_eq!(snapshot_tree(&build_root), first_snapshot, "{target} plan changed output bytes");

        let second = invoke(&directory, &["project", "build", &manifest]);
        assert!(second.status.success(), "{target}: {}", String::from_utf8_lossy(&second.stderr));
        assert_eq!(snapshot_tree(&build_root), first_snapshot, "{target} clean rebuild changed output bytes");
    }
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn excluded_source_changes_preserve_generated_bytes_for_single_and_multitarget_split_projects() {
    let directory = sandbox();
    let variants = [
        (
            "excluded single output",
            vec!["--target", "python"],
            vec!["src/ignored.uc"],
        ),
        (
            "excluded multi split",
            vec!["--targets", "python,javascript,rust", "--split", "function"],
            vec!["src/generated/hidden.uc", "src/ignored.uc"],
        ),
    ];

    for (project_name, options, excluded_paths) in variants {
        let mut init_args = vec!["project", "init", project_name, "--source-root", "src"];
        init_args.extend(options);
        for excluded_path in &excluded_paths {
            init_args.extend(["--exclude", *excluded_path]);
        }
        let initialized = invoke(&directory, &init_args);
        assert!(initialized.status.success(), "{project_name}: {}", String::from_utf8_lossy(&initialized.stderr));

        let project_root = directory.join(project_name);
        fs::create_dir_all(project_root.join("src/lib")).unwrap();
        fs::write(
            project_root.join("src/main.uc"),
            "import \"src/lib/value.uc\";\n\
             @target(python)\nfn greeting() -> String { return \"Python\"; }\n\
             @target(javascript)\nfn greeting() -> String { return \"JavaScript\"; }\n\
             @target(rust)\nfn greeting() -> String { return \"Rust\"; }\n\
             fn main() { print(value()); print(greeting()); }\n",
        )
        .unwrap();
        fs::write(project_root.join("src/lib/value.uc"), "export fn value() -> Int { return 7; }\n").unwrap();
        for excluded_path in &excluded_paths {
            let path = project_root.join(excluded_path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, "fn excluded() { let broken: Int = unresolved; }\n").unwrap();
        }

        let manifest = format!("{project_name}/uc.project");
        let first = invoke(&directory, &["project", "build", &manifest]);
        assert!(first.status.success(), "{project_name}: {}", String::from_utf8_lossy(&first.stderr));
        let build_root = project_root.join("build");
        let first_snapshot = snapshot_tree(&build_root);
        assert!(!first_snapshot.is_empty(), "{project_name} produced no output files");

        for (index, excluded_path) in excluded_paths.iter().enumerate() {
            fs::write(
                project_root.join(excluded_path),
                format!("fn changed_excluded_{index}( {{ syntax still invalid\n"),
            )
            .unwrap();
        }

        let sources = invoke(&directory, &["project", "sources", &manifest, "--json"]);
        assert!(sources.status.success(), "{project_name}: {}", String::from_utf8_lossy(&sources.stderr));
        let sources: serde_json::Value = serde_json::from_slice(&sources.stdout).unwrap();
        assert_eq!(sources["excluded"], serde_json::json!(excluded_paths));

        let plan = invoke(&directory, &["project", "plan", &manifest, "--json"]);
        assert!(plan.status.success(), "{project_name}: {}", String::from_utf8_lossy(&plan.stderr));
        let plan: serde_json::Value = serde_json::from_slice(&plan.stdout).unwrap();
        assert_eq!(plan["writes"], false, "{project_name} plan unexpectedly reports writes");
        assert_eq!(snapshot_tree(&build_root), first_snapshot, "{project_name} plan changed generated bytes");

        let second = invoke(&directory, &["project", "build", &manifest]);
        assert!(second.status.success(), "{project_name}: {}", String::from_utf8_lossy(&second.stderr));
        assert_eq!(snapshot_tree(&build_root), first_snapshot, "{project_name} excluded-source edits changed generated bytes");
    }

    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn function_split_plan_reports_invalid_and_colliding_explicit_paths_as_json_diagnostics() {
    let directory = sandbox();
    let initialized = invoke(
        &directory,
        &["project", "init", "path diagnostics", "--split", "function"],
    );
    assert!(initialized.status.success(), "{}", String::from_utf8_lossy(&initialized.stderr));
    let project_root = directory.join("path diagnostics");
    let source_path = project_root.join("src/main.uc");

    fs::write(
        &source_path,
        "@file(\"../outside.py\")\nfn helper() { }\nfn main() { helper(); }\n",
    )
    .unwrap();
    let invalid = invoke(&directory, &["project", "plan", "path diagnostics/uc.project", "--json"]);
    assert_eq!(invalid.status.code(), Some(1));
    let diagnostics: serde_json::Value = serde_json::from_slice(&invalid.stdout).unwrap();
    assert_eq!(diagnostics.as_array().unwrap().len(), 1);
    assert_eq!(diagnostics[0]["code"], "UC3001");
    assert!(diagnostics[0]["message"].as_str().unwrap().contains("not a normalized project-relative path"));
    assert_eq!(diagnostics[0]["line"], 1);
    assert!(diagnostics[0]["path"].as_str().unwrap().replace('\\', "/").ends_with("/src/main.uc"));
    assert!(!project_root.join("build").exists());

    fs::write(
        &source_path,
        "@file(\"same.py\")\nfn first() { }\n@file(\"same.py\")\nfn second() { }\nfn main() { first(); second(); }\n",
    )
    .unwrap();
    let collision = invoke(&directory, &["project", "plan", "path diagnostics/uc.project", "--json"]);
    assert_eq!(collision.status.code(), Some(1));
    let diagnostics: serde_json::Value = serde_json::from_slice(&collision.stdout).unwrap();
    assert_eq!(diagnostics.as_array().unwrap().len(), 1);
    assert_eq!(diagnostics[0]["code"], "UC3001");
    let message = diagnostics[0]["message"].as_str().unwrap();
    assert!(message.contains("same.py") && message.contains("collid"), "{message}");
    assert!(diagnostics[0]["path"].as_str().unwrap().replace('\\', "/").ends_with("/src/main.uc"));
    assert!(!project_root.join("build").exists());
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn folder_directive_builds_and_runs_functions_from_the_selected_package() {
    let directory = sandbox();
    let initialized = invoke(
        &directory,
        &["project", "init", "folder demo", "--target", "python", "--split", "function"],
    );
    assert!(initialized.status.success(), "{}", String::from_utf8_lossy(&initialized.stderr));
    let project_root = directory.join("folder demo");
    fs::write(
        project_root.join("src/main.uc"),
        "@folder(\"services\")\nfn greet() -> String { return \"Hello, Milo\"; }\nfn main() { print(greet()); }",
    )
    .unwrap();

    let preview = invoke(&directory, &["project", "plan", "folder demo/uc.project", "--json"]);
    assert!(preview.status.success(), "{}", String::from_utf8_lossy(&preview.stderr));
    assert!(String::from_utf8_lossy(&preview.stdout).contains("\"dependencies\":[\"services/function_"));

    let built = invoke(&directory, &["project", "build", "folder demo/uc.project"]);
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let build_root = project_root.join("build");
    assert!(build_root.join("services/__init__.py").is_file());
    let inventory = fs::read_to_string(build_root.join("uc_manifest.py")).unwrap();
    assert!(inventory.contains("# file=services/function_"));

    if let Some(python) = test_python::python_command() {
        let run = Command::new(python)
            .arg("main.py")
            .current_dir(&build_root)
            .output()
            .expect("run generated project using @folder output paths");
        assert!(run.status.success(), "stderr: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(String::from_utf8_lossy(&run.stdout).replace("\r\n", "\n"), "Hello, Milo\n");
    } else {
        eprintln!("skipped generated Python runtime check: Python is unavailable");
    }
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn function_split_preserves_edited_obsolete_files_even_with_force() {
    let directory = sandbox();
    let initialized = invoke(
        &directory,
        &["project", "init", "split conflict", "--split", "function"],
    );
    assert!(initialized.status.success(), "{}", String::from_utf8_lossy(&initialized.stderr));
    let project_root = directory.join("split conflict");
    fs::write(
        project_root.join("src/main.uc"),
        "fn helper() { print(\"helper\"); } fn main() { helper(); }",
    )
    .unwrap();
    let built = invoke(&directory, &["project", "build", "split conflict/uc.project"]);
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let inventory = fs::read_to_string(project_root.join("build/uc_manifest.py")).unwrap();
    let helper_path = inventory
        .lines()
        .find_map(|line| line.strip_prefix("# file=_uc_generated/function_"))
        .map(|tail| project_root.join("build/_uc_generated").join(format!("function_{tail}")))
        .expect("inventory contains the helper module");
    fs::write(&helper_path, "# manual edit\n").unwrap();
    fs::write(project_root.join("src/main.uc"), "fn main() { print(\"new\"); }").unwrap();

    let preview = invoke(&directory, &["project", "plan", "split conflict/uc.project", "--json"]);
    assert_eq!(preview.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&preview.stdout).contains("\"status\":\"conflict\""));
    let build = invoke(&directory, &["project", "build", "split conflict/uc.project", "--force"]);
    assert_eq!(build.status.code(), Some(2));
    assert_eq!(fs::read_to_string(helper_path).unwrap(), "# manual edit\n");
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn models_split_matches_all_targets() {
    for output in run_optimized_split(include_str!("../../../examples/models.uc")) {
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        assert_eq!(String::from_utf8(output.stdout).unwrap().replace("\r\n", "\n"), "title\nleft\nright\nMaple leaf\n7\n9\ntitle\nM\n");
    }
}

#[test]
fn model_comparison_matrix_matches_all_targets() {
    // All eight catalogs are distinct, including the two Unicode spellings
    // and adjacent i64 values above JavaScript's safe integer range.
    let values = [
        "[]", r#"[Entry("abc", [0, 1])]"#, r#"[Entry("abc", [1, 0])]"#,
        r#"[Entry("ä", [])]"#, "[Entry(\"a\u{308}\", [])]",
        r#"[Entry("🌿", [9223372036854775807])]"#,
        r#"[Entry("🌿", [9223372036854775806])]"#,
        r#"[Entry("abc", [0, 1]), Entry("abc", [0, 1])]"#,
    ];
    let mut source = String::from("model Entry { label: String; tags: Array<Int> }
        model Catalog { entries: Array<Entry> }
        fn compare(a: Catalog, b: Catalog, same: Bool) {
            assert((a == b) == same);
            assert(([a] != [b]) == !same);
        }
        fn main() {\n");
    for (i, left) in values.iter().enumerate() {
        for (j, right) in values.iter().enumerate() {
            source.push_str(&format!("compare(Catalog({left}), Catalog({right}), {});\n", i == j));
        }
    }
    source.push_str("print(\"ok\"); }");
    for output in run_optimized_split(&source) {
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        assert_eq!(String::from_utf8(output.stdout).unwrap().trim(), "ok");
    }
}

#[test]
fn array_equality_optimized_split_matches_all_targets() {
    for output in run_optimized_split(include_str!("../../../examples/array_equality.uc")) {
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        assert_eq!(String::from_utf8(output.stdout).unwrap().replace("\r\n", "\n"), "left\nright\nok\n");
    }
}

#[test]
fn split_string_iteration_matches_across_all_three_targets() {
    let results = run_optimized_split(include_str!("../../../examples/string_iteration.uc"));
    for output in results {
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        assert_eq!(String::from_utf8(output.stdout).unwrap().replace("\r\n", "\n"), "A\n🌱\ne\n\u{301}\ntrue\n");
    }
}

#[test]
fn optimized_split_assertions_remain_enabled_on_all_targets() {
    let example = include_str!("../../../examples/assertions.uc");
    for output in run_optimized_split(example) {
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "Checks passed");
    }
    for output in run_optimized_split(&example.replace("A🌱", "AB")) {
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        assert!(String::from_utf8_lossy(&output.stderr).contains("UC assertion failed"));
    }
}

fn run_optimized_split(source: &str) -> [Output; 3] {
    let directory = sandbox();
    let init = invoke(&directory, &["project", "init", "scalars", "--target", "python",
        "--targets", "python,javascript,rust", "--split", "function"]);
    assert!(init.status.success(), "{}", String::from_utf8_lossy(&init.stderr));
    let project = directory.join("scalars");
    fs::write(project.join("src/main.uc"), source).unwrap();
    let build = invoke(&project, &["project", "build", "uc.project"]);
    assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
    let root = project.join("build");
    let python = test_python::python_command().expect("Python 3 required");
    let executable = directory.join("scalars-test.exe");
    let compiled = Command::new("rustc").args(["--edition=2021", "-O"]).arg(root.join("rust/main.rs"))
        .arg("-o").arg(&executable).output().unwrap();
    assert!(compiled.status.success(), "{}", String::from_utf8_lossy(&compiled.stderr));
    let results = [
        Command::new(python).arg("-O").env("PYTHONIOENCODING", "cp1252").arg(root.join("python/main.py")).output().unwrap(),
        Command::new("node").arg(root.join("javascript/main.cjs")).output().unwrap(),
        Command::new(executable).output().unwrap(),
    ];
    fs::remove_dir_all(directory).unwrap();
    results
}

#[test]
fn rust_function_split_compiles_mutual_dependencies() {
    let directory = sandbox();
    let initialized = invoke(
        &directory,
        &["project", "init", "rust split", "--target", "rust", "--split", "function"],
    );
    assert!(initialized.status.success(), "{}", String::from_utf8_lossy(&initialized.stderr));
    let project_root = directory.join("rust split");
    fs::write(
        project_root.join("src/main.uc"),
        "@file(\"calculations/is_even.rs\")\nfn is_even(n: Int) -> Bool { if (n == 0) { return true; } return is_odd(n - 1); } fn is_odd(n: Int) -> Bool { if (n == 0) { return false; } return is_even(n - 1); } fn main() { print(is_even(4)); }",
    )
    .unwrap();

    let preview = invoke(&directory, &["project", "plan", "rust split/uc.project", "--json"]);
    assert!(preview.status.success(), "{}", String::from_utf8_lossy(&preview.stderr));
    let plan = String::from_utf8_lossy(&preview.stdout);
    assert!(plan.contains("\"target\":\"rust\""));
    assert!(plan.contains("\"dependencies\":[\"_uc_generated/function_"));

    let built = invoke(&directory, &["project", "build", "rust split/uc.project"]);
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let build_root = project_root.join("build");
    assert!(build_root.join("main.rs").is_file());
    assert!(build_root.join("calculations/is_even.rs").is_file());
    assert!(build_root.join("_uc_generated/mod.rs").is_file());
    assert!(build_root.join("uc_manifest.rs").is_file());

    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let executable = build_root.join(format!("split_test_{}_{}.exe", std::process::id(), nonce));
    let compilation = Command::new("rustc")
        .args(["--edition=2021"])
        .arg(build_root.join("main.rs"))
        .arg("-o")
        .arg(&executable)
        .output()
        .expect("compile generated Rust project");
    assert!(compilation.status.success(), "rustc stderr: {}", String::from_utf8_lossy(&compilation.stderr));
    let run = Command::new(&executable).output().expect("run generated Rust project");
    assert!(run.status.success(), "stderr: {}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(String::from_utf8_lossy(&run.stdout).replace("\r\n", "\n"), "true\n");
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn javascript_function_split_builds_and_runs_commonjs_modules() {
    let directory = sandbox();
    let initialized = invoke(
        &directory,
        &[
            "project",
            "init",
            "javascript split",
            "--target",
            "javascript",
            "--split",
            "function",
        ],
    );
    assert!(initialized.status.success(), "{}", String::from_utf8_lossy(&initialized.stderr));
    let project_root = directory.join("javascript split");
    fs::write(
        project_root.join("src/main.uc"),
        "@file(\"services/greeting.cjs\")\nfn greet(name: String) -> String { return \"Hello, \" + name; } fn main() { print(greet(\"Milo\")); }",
    )
    .unwrap();

    let preview = invoke(&directory, &["project", "plan", "javascript split/uc.project", "--json"]);
    assert!(preview.status.success(), "{}", String::from_utf8_lossy(&preview.stderr));
    let plan = String::from_utf8_lossy(&preview.stdout);
    assert!(plan.contains("\"target\":\"javascript\""));
    assert!(plan.contains("\"dependencies\":[\"_uc_generated/function_"));
    assert!(plan.contains("\"writes\":false"));
    assert!(!project_root.join("build").exists());

    let built = invoke(&directory, &["project", "build", "javascript split/uc.project"]);
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let build_root = project_root.join("build");
    assert!(build_root.join("main.cjs").is_file());
    assert!(build_root.join("uc_manifest.cjs").is_file());
    assert!(build_root.join("uc_manifest.cjs.ucmanifest").is_file());
    let inventory = fs::read_to_string(build_root.join("uc_manifest.cjs")).unwrap();
    assert!(inventory.contains("// UC-GENERATED-PROJECT 1"));
    assert!(inventory.contains("// symbol=fn:greet:"));
    assert!(inventory.contains("// file=services/greeting.cjs"));
    assert!(build_root.join("services/greeting.cjs").is_file());
    assert!(inventory.contains("// file=_uc_generated/function_"));
    let module_count = fs::read_dir(build_root.join("_uc_generated"))
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| entry.path().extension().is_some_and(|extension| extension == "cjs"))
        .count();
    assert_eq!(module_count, 1);

    if Command::new("node").arg("--version").output().is_ok() {
        let run = Command::new("node")
            .arg("main.cjs")
            .current_dir(&build_root)
            .output()
            .expect("run generated split JavaScript project");
        assert!(run.status.success(), "stderr: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(String::from_utf8_lossy(&run.stdout).replace("\r\n", "\n"), "Hello, Milo\n");
    } else {
        eprintln!("skipped generated JavaScript runtime check: Node.js is unavailable");
    }
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn project_manifest_rejects_traversal_before_creating_output() {
    let directory = sandbox();
    let project_root = directory.join("project");
    fs::create_dir(&project_root).unwrap();
    fs::write(
        project_root.join("uc.project"),
        "UC-PROJECT 1\ntarget=python\nsource=../outside.uc\noutput=../outside.py\n",
    )
    .unwrap();

    let result = invoke(&directory, &["project", "build", "project/uc.project"]);
    assert_eq!(result.status.code(), Some(2));
    assert!(!directory.join("outside.py").exists());
    assert!(!project_root.join("build").exists());
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn project_init_does_not_replace_an_existing_manifest() {
    let directory = sandbox();
    let project_root = directory.join("existing");
    fs::create_dir(&project_root).unwrap();
    let original = b"user-owned project settings\n";
    fs::write(project_root.join("uc.project"), original).unwrap();

    let result = invoke(&directory, &["project", "init", "existing"]);
    assert_eq!(result.status.code(), Some(2));
    assert_eq!(fs::read(project_root.join("uc.project")).unwrap(), original);
    assert!(!project_root.join("src/main.uc").exists());
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn lsp_stdio_handles_initialize_diagnostics_shutdown_and_exit() {
    let directory = sandbox();
    let mut child = Command::new(env!("CARGO_BIN_EXE_uc"))
        .arg("lsp")
        .current_dir(&directory)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start LSP server");
    let mut input = child.stdin.take().unwrap();
    let messages = [
        serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}}),
        serde_json::json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": {"textDocument": {"uri": "file:///sample.uc", "version": 1, "text": "fn main() { print(unknown); }"}}
        }),
        serde_json::json!({"jsonrpc": "2.0", "id": 2, "method": "shutdown"}),
        serde_json::json!({"jsonrpc": "2.0", "method": "exit"}),
    ];
    for message in messages {
        let body = serde_json::to_vec(&message).unwrap();
        write!(input, "Content-Length: {}\r\n\r\n", body.len()).unwrap();
        input.write_all(&body).unwrap();
    }
    drop(input);
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let protocol = String::from_utf8_lossy(&output.stdout);
    assert!(protocol.contains("uc-language-server"));
    assert!(protocol.contains("textDocument/publishDiagnostics"));
    assert!(protocol.contains("UC2031"));
    assert!(protocol.contains("\"id\":2"));
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn sqlite_python_adapter_roundtrips_generated_api_values_and_rolls_back() {
    let dir = sandbox();
    assert!(invoke(&dir, &["project", "init", "web", "--framework", "flask", "--source-root", "lib"]).status.success());
    let root = dir.join("web");
    fs::write(root.join("lib/main.uc"), include_str!("../../../examples/api_models.uc").to_string()
        + "\nmodel Shelf { select: Catalog; codes: Array<Int> }\nmodel Only { data: Array<Bool> }").unwrap();
    for args in [
        &["project", "build"][..],
        &["project", "sqlite-schema", "-o", "schema.sql"],
        &["project", "sqlite-python", "-o", "uc_db.py"],
        &["project", "sqlite-python", "--check", "uc_db.py"],
    ] {
        let run = invoke(&root, args);
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    }
    for path in ["uc_db.py", "sqlite3.py", "../uc_db.py", "uc_db.py.exe"] {
        assert!(!invoke(&root, &["project", "sqlite-python", "-o", path]).status.success());
    }
    let python = test_python::python_command().expect("CPython with sqlite3");
    let run = Command::new(python).current_dir(&root).args(["-I","-B","-c", r#"
import sqlite3, pathlib, runpy, json
api = runpy.run_path("uc_routes.py")
adapter = runpy.run_path("uc_db.py")
insert, get, page = map(adapter.get, ("insert","get","page"))
def reject(error, func, *args, **kwargs):
    try:
        func(*args, **kwargs)
    except error:
        return
    raise AssertionError("Expected failure")
db = sqlite3.connect("example.db")
db.executescript(pathlib.Path("schema.sql").read_text(encoding="utf-8"))
product = dict(id="9223372036854775807", name="x'); DROP TABLE foo;--\u2603", price=2.5, tags=["a","a"])
payload = dict(products=[product,product], available=True)
catalog = api["_uc_decode_request"]("Catalog", json.dumps(payload).encode())
value = (catalog, (1, -2**63))
reject(ValueError, insert, db, "Shelf", value)
db.execute("BEGIN")
k = insert(db,"Shelf",value)
assert page(db,"Product",limit=1)[0][0] == 1
assert len(page(db,"Product",after=1)) == 1
reject(ValueError,insert,db,"Shelf",(catalog,(1,True)))
reject(ValueError,insert,db,"Product",(0,"bad",float("inf"),()))
assert len(page(db,"Product")) == 2 and len(page(db,"Shelf")) == 1
assert db.in_transaction
b = insert(db,"Only",((False,True),))
db.commit()
db.close()
db = sqlite3.connect("example.db")
reject(ValueError,get,db,"Shelf",k)
db.execute("PRAGMA foreign_keys = ON")
assert get(db,"Only",b)[0][0] is False
assert get(db,"Shelf",k) == value
assert api["_uc_wire_value"]("Catalog",get(db,"Shelf",k)[0]) == payload
reject(ValueError,page,db,"Shelf",limit=1001)
reject(ValueError,page,db,"Shelf; DROP TABLE foo")
reject(KeyError,get,db,"Shelf",k+1)
assert not db.in_transaction
db.execute("BEGIN")
insert(db,"Only",((),))
assert len(page(db,"Only")) == 2
db.rollback()
assert len(page(db,"Only")) == 1
db.execute('DELETE FROM uc_array_5_Shelf_codes WHERE "uc$position"=0')
reject(ValueError,get,db,"Shelf",k)
db.rollback()
update, delete, conflict = map(adapter.get, ("update", "delete", "ConflictError"))
reject(ValueError,update,db,"Only",b,((),),expected=((False,True),))
reject(ValueError,delete,db,"Shelf",k,expected=value)
other = sqlite3.connect("example.db")
other.execute("PRAGMA foreign_keys=ON")
original = get(other,"Shelf",k)
db.execute("BEGIN IMMEDIATE")
changed = (catalog,(0,1,1))
update(db,"Shelf",k,changed,expected=value)
assert len(page(db,"Catalog")) == 1
assert get(db,"Shelf",k) == changed
db.commit()
other.execute("BEGIN IMMEDIATE")
reject(conflict,update,other,"Shelf",k,value,expected=original)
reject(conflict,delete,other,"Shelf",k,expected=original)
assert get(other,"Shelf",k) == changed
other.rollback()
other.close()
db.execute("BEGIN IMMEDIATE")
reject(conflict,delete,db,"Only",b,expected=((0,1),))
reject(ValueError,update,db,"Only",b,((0,1),),expected=((False,True),))
update(db,"Only",b,((),),expected=((False,True),))
assert get(db,"Only",b) == ((),)
reject(sqlite3.IntegrityError,delete,db,"Catalog",1,expected=catalog)
reject(sqlite3.IntegrityError,delete,db,"Product",1,expected=catalog[0][0])
assert get(db,"Shelf",k) == changed
replacement = ((catalog[0][:1],False),())
reject(ValueError,update,db,"Shelf",k,(replacement[0],(1,False)),expected=changed)
assert get(db,"Shelf",k) == changed
assert len(page(db,"Catalog")) == 1 and len(page(db,"Product")) == 2
assert get(db,"Only",b) == ((),)
update(db,"Shelf",k,replacement,expected=changed)
assert get(db,"Shelf",k) == replacement
assert get(db,"Catalog",1) == catalog
assert len(page(db,"Catalog")) == 2
db.rollback()
assert get(db,"Shelf",k) == changed
assert get(db,"Only",b) == ((False,True),)
db.execute("BEGIN")
db.execute("PRAGMA defer_foreign_keys=ON")
reject(ValueError,delete,db,"Shelf",k,expected=changed)
db.rollback()
db.execute("BEGIN")
delete(db,"Shelf",k,expected=changed)
assert not db.execute("SELECT * FROM uc_array_5_Shelf_codes").fetchall()
reject(KeyError,delete,db,"Shelf",k,expected=changed)
assert get(db,"Catalog",1) == catalog
delete(db,"Catalog",1,expected=catalog)
assert len(page(db,"Product")) == 2
db.commit()
db.close()
db = sqlite3.connect("example.db")
db.execute("PRAGMA foreign_keys=ON")
assert page(db,"Shelf") == () and page(db,"Catalog") == ()
assert not db.execute("PRAGMA foreign_key_check").fetchall()
db.close()
"#]).output().unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn database_reads_are_typed_and_require_an_explicit_python_context() {
    let dir = sandbox();
    assert!(invoke(&dir, &["project", "init", "web", "--framework", "flask", "--source-root", "lib"]).status.success());
    let root = dir.join("web");
    let source = include_str!("../../../examples/database.uc").to_string() + r#"
model Internal { note: String }
fn greet(name: String) -> String { return name; }
@api("/api/products")
fn products() -> Array<Product> { return dbPage("Product", 2, 1); }
@api("/api/keyed")
fn keyed() -> String {
    let ids = dbKeys("Product", 2, 1);
    return dbGet("Product", ids[1]).name;
}
@api("/api/private_keys")
fn private_keys() -> String {
    let ids = dbKeys("Internal", 4);
    return "private";
}
@api("/api/first")
fn first() -> String { return dbGet("Product", 1).tags[0]; }
@api("/api/missing")
fn missing() -> String { return dbGet("Product", 99).name; }
@api("/api/private")
fn private_data() -> Array<Internal> { return dbPage("Internal", 5); }
@api("/api/large")
fn large_page() -> Array<Product> { return dbPage("Product", 1001); }
"#;
    fs::write(root.join("lib/main.uc"), source).unwrap();
    for args in [
        &["project","build"][..],
        &["project","sqlite-schema","-o","schema.sql"],
        &["project","sqlite-python","-o","uc_db.py"],
        &["project","openapi"],
    ] {
        let run = invoke(&root,args);
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    }
    let python = test_python::python_command().expect("CPython with sqlite3");
    let run = Command::new(python).current_dir(&root).args(["-I","-B","-c", r#"
import sqlite3, contextlib, contextvars, io, pathlib, sys, types
sys.path.insert(0,str(pathlib.Path.cwd()))
import uc_db, uc_routes as uc
routes = {path:handler for path, names, handler in uc._uc_api_routes}
def reject(error, func):
    try:
        func()
    except error:
        return
    raise AssertionError("Expected failure")
db = sqlite3.connect(":memory:")
db.executescript(pathlib.Path("schema.sql").read_text(encoding="utf-8"))
db.execute("BEGIN")
for name in ("Elm","Pine","Maple","Oak"):
    uc_db.insert(db,"Product",(name,("green","tall")))
db.commit()
db.execute("PRAGMA query_only=ON")
first = routes["/api/first"]
reject(PermissionError,first)
def mismatched():
    with uc.uc_database(db,types.SimpleNamespace(_models={}),models={"Product"}):
        raise AssertionError()
reject(ValueError,mismatched)
with uc.uc_database(db,uc_db,models={"Product"}):
    assert first() == "green"
    assert routes["/api/keyed"]() == "Maple"
    reject(PermissionError,routes["/api/private_keys"])
    assert uc_db.keys(db, "Product", limit=2) == (1, 2)
    assert uc_db.keys(db, "Product", after=4) == ()
    reject(ValueError, lambda: uc_db.keys(db, "Product", limit=0))
    reject(ValueError, lambda: uc_db.keys(db, "Product", limit=1001))
    assert routes["/api/products"]() == [{"name":n,"tags":["green","tall"]} for n in ("Pine","Maple")]
    reject(PermissionError,routes["/api/private"])
    reject(KeyError,routes["/api/missing"])
    reject(ValueError,routes["/api/large"])
    with uc.uc_database(db,uc_db,models={"Internal"}):
        reject(PermissionError,first)
        assert routes["/api/private"]() == []
    assert first() == "green"
    captured = contextvars.copy_context()
    out = io.StringIO()
    with contextlib.redirect_stdout(out):
        uc.uc_main()
    assert out.getvalue().splitlines() == ["Elm","Pine","Maple","Oak"]
reject(PermissionError,first)
reject(PermissionError,lambda: captured.run(first))
assert not db.in_transaction
db.close()
"#]).output().unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    if let Some(flask) = std::env::var_os("UC_TEST_FLASK_PYTHON") {
        let request = r#"
import sqlite3, pathlib, uc_db, uc_routes
from app import app
db = sqlite3.connect(":memory:")
db.executescript(pathlib.Path("schema.sql").read_text(encoding="utf-8"))
db.execute("BEGIN")
uc_db.insert(db,"Product",("Maple",("fresh",)))
db.commit()
client = app.test_client()
with uc_routes.uc_database(db,uc_db,models={"Product"}):
    assert client.get("/api/first").get_json() == {"message":"fresh"}
    assert client.get("/api/products").get_json() == {"message":[]}
db.close()
"#;
        let result = Command::new(flask).args(["-E","-s","-B","-c",request]).current_dir(&root).output().unwrap();
        assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    } else { eprintln!("skipped Flask database route check"); }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn database_reads_reject_unsupported_targets_and_invalid_calls_before_writing() {
    let dir = sandbox();
    for (name,target,split) in [("js","javascript","single"),("rs","rust","single"),("split","python","function"),("py","python","single")] {
        assert!(invoke(&dir,&["project","init",name,"--target",target,"--source-root","src","--split",split]).status.success());
        let root = dir.join(name);
        let invalid = if name == "py" { vec![
            (r#"dbKeys("Missing", 2)"#, "UC2099"),
            (r#"dbKeys("Product", true)"#, "UC2098"),
            (r#"dbKeys("Product", 1, "key")"#, "UC2098"),
            (r#"dbKeys("Product")"#, "UC2098"),
            (r#"dbPage("Missing", 2)"#, "UC2099"),
            (r#"dbPage("Prod" + "uct", 2)"#, "UC2099"),
            (r#"dbGet("Product", false)"#, "UC2098"),
            (r#"dbPage("Product", 1, "key")"#, "UC2098"),
            (r#"dbGet("Product")"#, "UC2098"),
        ] } else { vec![(r#"dbPage("Product", 1)"#, "UC3004"), (r#"dbKeys("Product", 1)"#, "UC3004")] };
        for (call, code) in invalid {
            fs::write(root.join("src/main.uc"), format!("model Product {{ id: Int }} fn main() {{ let rows = {call}; }}")).unwrap();
            let result = invoke(&root,&["project","build"]);
            let stderr = String::from_utf8_lossy(&result.stderr);
            assert!(!result.status.success() && stderr.contains(code), "{name} {call}: {stderr}");
            assert!(!invoke(&root,&["project","sqlite-schema","-o","schema.sql"]).status.success());
            assert!(!root.join("schema.sql").exists());
        }
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn database_writes_require_explicit_grants_and_roll_back_the_scope() {
    let dir = sandbox();
    assert!(invoke(&dir,&["project","init","web","--framework","flask","--source-root","src"]).status.success());
    let root = dir.join("web");
    let source = include_str!("../../../examples/database_writes.uc").to_string() + r#"
model Catalog { products: Array<Product> }
fn greet(name: String) -> String { return name; }
@post("/api/save")
fn save(item: Product) -> Product {
    let key = dbInsert("Product", item);
    return dbGet("Product", key);
}
@post("/api/catalog")
fn save_catalog(item: Catalog) -> Catalog {
    let key = dbInsert("Catalog", item);
    return dbGet("Catalog", key);
}
@post("/api/stale")
fn stale(item: Product) -> Product {
    let key = dbInsert("Product", item);
    dbUpdate("Product", key, item, Product("Updated", []));
    dbDelete("Product", key, item);
    return item;
}
"#;
    fs::write(root.join("src/main.uc"),source).unwrap();
    for args in [
        &["project","build"][..],
        &["project","sqlite-schema","-o","schema.sql"],
        &["project","sqlite-python","-o","uc_db.py"],
    ] {
        let run = invoke(&root,args);
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    }
    let python = test_python::python_command().expect("CPython with sqlite3");
    let run = Command::new(python).current_dir(&root).args(["-I","-B","-c", r#"
import sqlite3, contextvars, pathlib, sys
sys.path.insert(0,str(pathlib.Path.cwd()))
import uc_db, uc_routes as uc
db = sqlite3.connect(":memory:")
db.executescript(pathlib.Path("schema.sql").read_text(encoding="utf-8"))
handlers = {path:handler for path, kind, handler in uc._uc_post_routes}
save = handlers["/api/save"]
item = ("A", ("one","two"))
allowed = {"Product","Catalog"}
def scope(*write):
    return uc.uc_database(db,uc_db,models=allowed,write_models=write)
def reject(error, func):
    try:
        func()
    except error:
        return
    raise AssertionError("Expected failure")
def enter(*write):
    with scope(*write):
        pass
reject(PermissionError,lambda: save(item))
reject(ValueError,lambda: enter("Product"))
db.execute("BEGIN")
reject(ValueError,lambda: enter("Catalog"))
reject(ValueError,lambda: enter("Unknown"))
with scope():
    reject(PermissionError,lambda: save(item))
with scope("Product"):
    uc.uc_main()
    assert uc_db.page(db,"Product") == ()
    reject(PermissionError,lambda: handlers["/api/catalog"](((item,),)))
    with scope():
        reject(PermissionError,lambda: save(item))
    assert save(item) == {"name":"A","tags":["one","two"]}
    old_context = contextvars.copy_context()
reject(PermissionError,lambda: old_context.run(save,item))
assert db.in_transaction
original = uc_db.page(db,"Product")
assert len(original) == 1
try:
    with scope("Product","Catalog"):
        handlers["/api/catalog"](((item,),))
        handlers["/api/stale"](item)
except uc_db.ConflictError:
    pass
else:
    raise AssertionError("Expected conflict")
assert db.in_transaction and uc_db.page(db,"Product") == original
assert uc_db.page(db,"Catalog") == ()
with scope("Product","Catalog"):
    handlers["/api/catalog"](((item,),))
assert len(uc_db.page(db,"Catalog")) == 1
db.rollback()
assert uc_db.page(db,"Product") == () and uc_db.page(db,"Catalog") == ()
db.close()
"#]).output().unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    if let Some(flask) = std::env::var_os("UC_TEST_FLASK_PYTHON") {
        let request = r#"
import sqlite3, pathlib, uc_db, uc_routes
from app import app
db = sqlite3.connect(":memory:")
db.executescript(pathlib.Path("schema.sql").read_text(encoding="utf-8"))
client = app.test_client()
db.execute("BEGIN")
with uc_routes.uc_database(db,uc_db,models={"Product"},write_models={"Product"}):
    value = {"name":"Elm","tags":["new"]}
    response = client.post("/api/save",json=value)
    assert response.status_code == 200 and response.get_json() == {"message":value}
db.commit()
assert uc_db.get(db,"Product",1) == ("Elm",("new",))
db.close()
"#;
        let result = Command::new(flask).args(["-E","-s","-B","-c",request]).current_dir(&root).output().unwrap();
        assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    } else { eprintln!("skipped Flask database write check"); }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn database_writes_check_nominal_types_and_reject_transitive_get_effects() {
    let dir = sandbox();
    assert!(invoke(&dir,&["project","init","py","--target","python","--source-root","src"]).status.success());
    let root = dir.join("py");
    for (body,code) in [
        (r#"fn main() { dbInsert("A", B(1)); }"#,"UC2098"),
        (r#"fn main() { dbDelete("A", 1); }"#,"UC2098"),
        (r#"fn main() { dbUpdate("A", 1, A(1), B(1)); }"#,"UC2098"),
        (r#"fn main() { dbUpdate("A", true, A(1), A(2)); }"#,"UC2098"),
        (r#"fn main() { dbDelete("A", 1, B(1)); }"#,"UC2098"),
        (r#"@api("/api/bad") fn bad() -> String { dbInsert("A", A(1)); return "ok"; } fn main() {}"#,"UC2100"),
        (r#"fn helper() -> Int { return dbInsert("A", A(1)); }
            fn nested() -> A { return A(helper()); }
            @api("/api/bad") fn bad() -> A { return nested(); } fn main() {}"#,"UC2100"),
        (r#"fn write_one() { recurse(); dbDelete("A", 1, A(2)); }
            fn recurse() { write_one(); }
            @api("/api/bad") fn bad() -> String { recurse(); return "ok"; } fn main() {}"#,"UC2100"),
    ] {
        fs::write(root.join("src/main.uc"),format!("model A {{ id: Int }} model B {{ id: Int }} {body}")).unwrap();
        let run = invoke(&root,&["project","build"]);
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(!run.status.success() && stderr.contains(code),"{body} {stderr}");
        assert!(!root.join("build/main.py").exists());
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn framework_root_get_cannot_reach_a_write_even_without_an_api_annotation() {
    let dir = sandbox();
    for fw in ["flask","fastapi"] {
        assert!(invoke(&dir,&["project","init",fw,"--framework",fw,"--source-root","src"]).status.success());
        let root = dir.join(fw);
        fs::write(root.join("src/main.uc"), r#"
model Visitor { name: String }
fn save(name: String) { dbInsert("Visitor", Visitor(name)); }
fn greet(name: String) -> String { save(name); return name; }
fn main() {}
"#).unwrap();
        for args in [
            &["project","build"][..],
            &["project","sqlite-schema","-o","schema.sql"],
            &["project","sqlite-python","-o","uc_db.py"],
        ] {
            let result = invoke(&root,args);
            let stderr = String::from_utf8_lossy(&result.stderr);
            assert!(!result.status.success() && stderr.contains("UC4003"),"{fw} {args:?} {stderr}");
        }
        for file in ["uc_routes.py","schema.sql","uc_db.py"] { assert!(!root.join(file).exists()); }
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn catalog_init_rejects_bad_options_before_creating_projects() {
    let dir = sandbox();
    for extra in [
        &["--template", "catalog"][..],
        &["--framework", "flask", "--template"],
        &["--framework", "flask", "--template", "unknown"],
        &["--framework", "flask", "--template", "catalog", "--template", "catalog"],
        &["--framework", "fastapi", "--template", "catalog", "--target", "rust"],
        &["--framework", "flask", "--template", "catalog", "--source-root", "Catalog.HTML/src"],
        &["--framework", "fastapi", "--template", "catalog", "--source-root", "uc_db.py"],
    ] {
        let mut args = vec!["project", "init", "bad"];
        args.extend_from_slice(extra);
        assert!(!invoke(&dir, &args).status.success(), "{args:?}");
        assert!(!dir.join("bad").exists());
    }
    fs::create_dir(dir.join("existing")).unwrap();
    let host = dir.join("existing/catalog_host.py");
    fs::write(&host, "# mine").unwrap();
    assert!(!invoke(&dir, &["project", "init", "existing", "--template", "catalog", "--framework", "flask"]).status.success());
    assert_eq!(fs::read_to_string(host).unwrap(), "# mine");
    assert!(!dir.join("existing/uc.project").exists());
}

#[test]
fn catalog_serves_persistent_uc_models_over_loopback_on_both_frameworks() {
    let dir = sandbox();
    for (fw, env) in [("flask","UC_TEST_FLASK_PYTHON"), ("fastapi","UC_TEST_FASTAPI_PYTHON")] {
        let mut init = vec!["project", "init", fw, "--framework", fw, "--template", "catalog"];
        if fw == "fastapi" { init.extend(["--source-root", "lib"]); }
        assert!(invoke(&dir, &init).status.success());
        let root = dir.join(fw);
        let guide = fs::read_to_string(root.join("CATALOG.md")).unwrap();
        assert!(guide.contains("catalog_host.py serve demo.db") && !guide.contains("project init"));
        assert!(fs::read_to_string(root.join(".gitignore")).unwrap().contains("*.db-*"));
        for name in ["demo.db", "uc_db.py", "schema.sql", "uc_routes.py"] {
            assert!(!root.join(name).exists());
        }
        let other = if fw == "flask" { "fastapi" } else { "flask" };
        let assets = || ["catalog_host.py", "catalog.html", "catalog.js", "style.css", "CATALOG.md", ".gitignore"]
            .map(|name| fs::read(root.join(name)).unwrap());
        let before = assets();
        for adapter in [other, fw] {
            let plan = invoke(&root, &["project", "framework-plan", adapter, "--json", "--review"]);
            assert!(plan.status.success(), "{}", String::from_utf8_lossy(&plan.stderr));
            let mut cmd = Command::new(env!("CARGO_BIN_EXE_uc"));
            cmd.current_dir(&root).args(["project", "framework-switch", adapter, "--reviewed-stdin", "--json"]);
            for name in ["app.py", "requirements.txt", "test_app.py", "README.md", "uc.project"] {
                cmd.args(["--accept", name]);
            }
            let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
            child.stdin.take().unwrap().write_all(&plan.stdout).unwrap();
            let switched = child.wait_with_output().unwrap();
            assert!(switched.status.success(), "{}", String::from_utf8_lossy(&switched.stderr));
            assert_eq!(assets(), before);
        }
        for args in [
            &["project","build"][..],
            &["project","sqlite-schema","-o","schema.sql"],
            &["project","sqlite-python","-o","uc_db.py"],
        ] {
            let run = invoke(&root,args);
            assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        }
        let Some(python) = std::env::var_os(env) else { eprintln!("skipped {fw} live SQLite catalog"); continue };
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/catalog_http.py");
        let run = Command::new(python).args(["-I","-B"]).arg(script).arg(fw)
            .current_dir(&root).output().unwrap();
        assert!(run.status.success(), "{fw} {}", String::from_utf8_lossy(&run.stderr));
        eprintln!("verified {fw} live SQLite catalog");
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn migrate_reports_native_code_and_checks_frozen_schemas_without_executing_modules() {
    let Some(python) = test_python::python_command() else { eprintln!("skipped migration: missing Python"); return };
    let exe = Command::new(python).args(["-I","-S","-c","import sys; print(sys.executable)"]).output().unwrap();
    let exe = String::from_utf8(exe.stdout).unwrap();
    let dir = sandbox();
    let models = "from dataclasses import dataclass\n@dataclass(frozen=True)\nclass Product:\n    name: str\n    price: float\n@dataclass(frozen=True)\nclass Page:\n    items: list[Product]\n    more: bool\n";
    fs::write(dir.join("models.py"),models).unwrap();
    let native = "from fastapi import FastAPI\nopen('EXECUTED', 'w')\n@app.get('/items')\ndef items(): return []\n";
    fs::write(dir.join("api.py"),native).unwrap();
    fs::create_dir(dir.join("src")).unwrap();
    fs::write(dir.join("src/copy.py"),native).unwrap();
    fs::write(dir.join("src/client.ts"),"").unwrap();
    fs::write(dir.join("broken.py"),"class").unwrap();
    fs::write(dir.join("ast.py"),"raise Exception()").unwrap();
    fs::write(dir.join("mutable.py"),models.replace("frozen=True","frozen=False")).unwrap();
    fs::write(dir.join("defaults.py"),models.replace("price: float","price: float = 1.0")).unwrap();
    fs::write(dir.join(".env"),"PRIVATE").unwrap();
    let run = |models_only: bool| {
        let mut args = vec!["migrate",".","--python",exe.trim()];
        if models_only { args.push("--models"); }
        invoke(&dir,&args)
    };
    let out = run(false);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let file = |path:&str| report["files"].as_array().unwrap().iter().find(|f| f["path"] == path).unwrap();
    assert_eq!(report["frameworkHints"][0],"fastapi");
    assert_eq!(report["matchingFunctions"][0].as_array().unwrap().len(),2);
    assert_eq!(file("api.py")["routeHints"][0]["path"],"/items");
    assert_eq!(file("models.py")["status"],"schema-candidate");
    assert_eq!(file("mutable.py")["status"],"native");
    assert_eq!(file("defaults.py")["status"],"native");
    assert_eq!(file("broken.py")["reason"],"SyntaxError");
    assert_eq!(file("src/client.ts")["language"],"TypeScript");
    assert_eq!(file(".env")["reason"],"hidden");
    let draft = run(true);
    assert!(draft.status.success(), "{}",String::from_utf8_lossy(&out.stdout));
    let uc = String::from_utf8(draft.stdout).unwrap();
    assert_eq!(report["models"],uc);
    assert!(uc.contains("items: Array<Product>"));
    assert!(uc.contains("price: Float"));
    assert!(!dir.join("EXECUTED").exists());
    assert!(!dir.join("__pycache__").exists());
    assert_eq!(fs::read_to_string(dir.join("models.py")).unwrap(),models);
    fs::write(dir.join("duplicate.py"),models).unwrap();
    let conflict: serde_json::Value = serde_json::from_slice(&run(false).stdout).unwrap();
    assert!(conflict["models"].is_null());
    assert!(!conflict["diagnostics"].as_array().unwrap().is_empty());
    let refused = run(true);
    assert!(!refused.status.success() && refused.stdout.is_empty());
    assert!(!invoke(&dir,&["migrate",".","--python","python"]).status.success());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn migrate_checked_logic_matches_python_and_keeps_unsupported_functions_native() {
    let Some(python) = test_python::python_command() else { eprintln!("skipped migration: missing Python"); return };
    let exe = Command::new(python).args(["-I","-S","-c","import sys; print(sys.executable)"]).output().unwrap();
    let exe = String::from_utf8(exe.stdout).unwrap();
    let dir = sandbox();
    let native = r#"def label(name: str, score: int, muted: bool) -> str:
    allowed: bool = score >= -1 and not muted
    if allowed or name == "admin":
        return "ok: " + name
    else:
        return "wait"
def bigger(x: int, y: int) -> int:
    if x > y:
        return x
    return y
def update(x: int) -> int:
    return x + 1
def truth(s: str) -> bool:
    return s and True
def dynamic() -> str:
    return str(1)
def external() -> int:
    return global_count
def default(x: int = 0) -> int:
    return x
"#;
    fs::write(dir.join("logic.py"),native).unwrap();
    let report = invoke(&dir,&["migrate",".","--python",exe.trim()]);
    assert!(report.status.success(), "{}", String::from_utf8_lossy(&report.stderr));
    let data: serde_json::Value = serde_json::from_slice(&report.stdout).unwrap();
    assert_eq!(data["functionCount"],2);
    assert_eq!(data["files"][0]["status"],"function-candidate");
    assert_eq!(data["files"][0]["symbols"][3]["conversion"],"Python truthiness");
    assert!(data["models"].is_null());
    let out = invoke(&dir,&["migrate",".","--python",exe.trim(),"--source"]);
    assert!(out.status.success(), "{}", data);
    let source = String::from_utf8(out.stdout).unwrap();
    assert_eq!(data["source"],source);
    assert!(source.contains("export fn label") && source.contains("export fn bigger"));
    let cases = r#"print(label("Ada", -1, false));
print(label("Nina", 9, true));
print(label("admin", -2, true));
print(bigger(1, 5));
print(bigger(6, 2));"#;
    let reference = Command::new(python).args(["-I","-S","-c",&format!("{native}\n{}",
        cases.replace("true","True").replace("false","False"))]).output().unwrap();
    assert!(reference.status.success());
    fs::write(dir.join("logic.uc"),format!("{source}\nfn main() {{\n{cases}\n}}\n")).unwrap();
    let build = invoke(&dir,&["build","logic.uc","-o","generated.py"]);
    assert!(build.status.success(), "{}",String::from_utf8_lossy(&build.stderr));
    let generated = Command::new(python).current_dir(&dir).args(["-I","-S","generated.py"]).output().unwrap();
    assert!(generated.status.success());
    assert_eq!(reference.stdout,generated.stdout);
    fs::write(dir.join("other.py"),native).unwrap();
    fs::write(dir.join("types.py"),"from dataclasses import dataclass\n@dataclass(frozen=True)\nclass User:\n    name: str\n").unwrap();
    let conflict = invoke(&dir,&["migrate",".","--python",exe.trim(),"--source"]);
    assert!(!conflict.status.success() && conflict.stdout.is_empty());
    let schema = invoke(&dir,&["migrate",".","--python",exe.trim(),"--models"]);
    assert!(schema.status.success());
    assert!(String::from_utf8_lossy(&schema.stdout).contains("model User"));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn migrate_proves_guarded_integer_operations_and_refuses_unsafe_intermediates() {
    let Some(python) = test_python::python_command() else { eprintln!("skipped migration: missing Python"); return };
    let exe = Command::new(python).args(["-I","-S","-c","import sys; print(sys.executable)"]).output().unwrap();
    let exe = String::from_utf8(exe.stdout).unwrap();
    let dir = sandbox();
    let original = r#"def total(count: int, price: int) -> int:
    if count < 0 or count > 100 or price < 0 or price > 10000:
        return -1
    subtotal = count * price
    return subtotal + subtotal // 5

def balance(n: int) -> int:
    if -30 <= n <= 40:
        return -n * 3 - 10
    return 0

def safe_mod(n: int, d: int) -> int:
    if n >= 0 and d > 0:
        return n % d
    return -1

def can_add(n: int) -> bool:
    return n < 9223372036854775807 and n + 1 > 0

def absolute(n: int) -> int:
    if n == -9223372036854775808:
        return 0
    if n < 0:
        return -n
    return n

def subtract(n: int) -> int:
    if not (n > -9223372036854775808):
        return 0
    return n - 1

def overflow(n: int) -> int:
    return (n + 1) - 1
def invalid_guard(n: int) -> int:
    if n >= 0 or n <= 100:
        return n * 2
    return 0
def upper(n: int) -> int:
    if n <= 9223372036854775807:
        return n + 1
    return 0
def divide(n: int) -> int:
    return n // 2
def zero(n: int) -> int:
    return 42 % n
def neg(n: int) -> int:
    return -n
def wrong_order(n: int) -> bool:
    return n + 1 > 0 and n < 100
def sign(n: int) -> int:
    if -3037000500 <= n <= 3037000499:
        return n * n
    return 0
def rounded(n: int) -> int:
    return n / 2
"#;
    fs::write(dir.join("maths.py"),original).unwrap();
    let out = invoke(&dir,&["migrate",".","--python",exe.trim()]);
    assert!(out.status.success(), "{}",String::from_utf8_lossy(&out.stderr));
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["functionCount"],6,"{report}");
    let symbols = report["files"][0]["symbols"].as_array().unwrap();
    for symbol in &symbols[..6] {
        assert_eq!(symbol["conversion"],"function-candidate","{symbol}");
    }
    for symbol in &symbols[6..] {
        assert_ne!(symbol["conversion"],"function-candidate","{symbol}");
    }
    assert_eq!(symbols[6]["conversion"],"possible signed 64-bit overflow");
    let draft = report["source"].as_str().unwrap_or_else(|| panic!("{report}"));
    let calls = r#"print(total(100, 10000));
print(total(101, 10000));
print(total(3, 7));
print(balance(-31));
print(balance(-30));
print(balance(40));
print(balance(41));
print(safe_mod(9, 4));
print(safe_mod(1, 0));
print(safe_mod(-1, 7));
print(absolute(-9223372036854775808));
print(absolute(-9223372036854775807));
print(subtract(-9223372036854775807));
print(subtract(-9223372036854775808));"#;
    let reference = Command::new(python).args(["-I","-S","-c",&format!("{original}\n{calls}")]).output().unwrap();
    assert!(reference.status.success());
    fs::write(dir.join("maths.uc"),format!("{draft}\nfn main() {{\n{calls}\n    assert(!can_add(9223372036854775807));\n    assert(can_add(0));\n}}\n")).unwrap();
    let build = invoke(&dir,&["build","maths.uc","-o","generated.py"]);
    assert!(build.status.success(), "{}",String::from_utf8_lossy(&build.stderr));
    let generated = Command::new(python).current_dir(&dir).args(["-I","-S","generated.py"]).output().unwrap();
    assert!(generated.status.success(), "{}",String::from_utf8_lossy(&generated.stderr));
    assert_eq!(reference.stdout,generated.stdout);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn migrate_checks_binary64_bounds_and_preserves_signed_zero_and_rounding() {
    let Some(python) = test_python::python_command() else { eprintln!("skipped migration: missing Python"); return };
    let exe = Command::new(python).args(["-I","-S","-c","import sys; print(sys.executable)"]).output().unwrap();
    let exe = String::from_utf8(exe.stdout).unwrap();
    let dir = sandbox();
    let original = r#"def amount(price: float, rate: float) -> float:
    if price < 0 or price > 1000000 or rate < -1.0 or rate > 2:
        return -0.0
    tax = price * rate
    return price + tax

def fraction(n: float, d: float) -> float:
    if -12 <= n <= 12 and 0.125 <= d <= 4:
        return n / d
    return -1.0

def half(n: float) -> float:
    return n / 2

def difference(n: float) -> float:
    if 0 < n <= 1.0:
        return 5e-324 / n
    return -n

def scaled(n: float) -> float:
    if n < -100.0 or n > 100.0:
        return 0.0
    return 3 * n - 0.125

def floor_value() -> float:
    return 5e-324

def signed_zero() -> float:
    return -0.0

def overflow(x: float) -> float:
    return x * 2
def intermediate(x: float) -> float:
    return (x + 1e308) - 1e308
def zero(x: float) -> float:
    return 0.5 / x
def signed(x: float) -> float:
    return x / -0.0
def tiny(x: float) -> float:
    if x > 0.0:
        return 1.0 / x
    return 0.0
def lost(x: float) -> bool:
    return x == 9007199254740993
def mix(x: float, y: int) -> float:
    return x + y
def remainder(x: float) -> float:
    return x % 2.0
def too_big() -> float:
    return 1e400
def too_small(x: float) -> float:
    return x / 1e-500
def negative(x: float) -> float:
    if -1.0 <= x <= 1.0:
        return 2.0 / x
    return 0.0
"#;
    fs::write(dir.join("rates.py"),original).unwrap();
    let out = invoke(&dir,&["migrate",".","--python",exe.trim()]);
    assert!(out.status.success(), "{}",String::from_utf8_lossy(&out.stderr));
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["functionCount"],7,"{report}");
    let symbols = report["files"][0]["symbols"].as_array().unwrap();
    for (i, symbol) in symbols.iter().enumerate() {
        assert_eq!(symbol["conversion"] == "function-candidate", i < 7, "{symbol}");
    }
    assert_eq!(symbols[7]["conversion"],"possible non-finite Float result");
    assert_eq!(symbols[9]["conversion"],"possible Float division by zero");
    assert_eq!(symbols[12]["conversion"],"integer literal loses precision as Float");
    let draft = report["source"].as_str().unwrap_or_else(|| panic!("{report}"));
    let calls = r#"print(amount(100.0, 0.19));
print(amount(0.1, 0.2));
print(amount(-1.0, 0.2));
print(fraction(12.0, 0.125));
print(fraction(-1.0, 3.0));
print(fraction(1.0, -0.0));
print(half(-5e-324));
print(half(1.7976931348623157e308));
print(difference(5e-324));
print(difference(0.0));
print(scaled(-10.0));
print(floor_value());
print(signed_zero());"#;
    let reference = Command::new(python).args(["-I","-S","-c",&format!("{original}\n{calls}")]).output().unwrap();
    assert!(reference.status.success());
    fs::write(dir.join("rates.uc"),format!("{draft}\nfn main() {{\n{calls}\n}}\n")).unwrap();
    let build = invoke(&dir,&["build","rates.uc","-o","generated.py"]);
    assert!(build.status.success(), "{}",String::from_utf8_lossy(&build.stderr));
    let generated = Command::new(python).current_dir(&dir).args(["-I","-S","generated.py"]).output().unwrap();
    assert!(generated.status.success(), "{}",String::from_utf8_lossy(&generated.stderr));
    let bits = |out: Output| String::from_utf8(out.stdout).unwrap().lines()
        .map(|line| line.parse::<f64>().unwrap().to_bits()).collect::<Vec<_>>();
    let expected = bits(reference);
    assert_eq!(expected.len(),13);
    assert_eq!(expected[12],(-0.0f64).to_bits());
    assert_eq!(bits(generated),expected);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn migrate_resolves_only_checked_static_calls_and_preserves_return_bounds() {
    let Some(python) = test_python::python_command() else { eprintln!("skipped migration: missing Python"); return };
    let exe = Command::new(python).args(["-I","-S","-c","import sys; print(sys.executable)"]).output().unwrap();
    let exe = String::from_utf8(exe.stdout).unwrap();
    let dir = sandbox();
    fs::write(dir.join("limits.py"),r#"def clamp(n: int) -> int:
    if n < 0:
        return 0
    if n > 100:
        return 100
    return n

def enabled(n: int) -> bool:
    return clamp(n) > 0
"#).unwrap();
    fs::write(dir.join("billing.py"),r#"from limits import clamp as bound
import limits as rules

def charge(n: int) -> int:
    if rules.enabled(n):
        return twice(bound(n))
    return 0

def twice(n: int) -> int:
    return bound(n) * 2

def wrong(n: str) -> int:
    return bound(n)
def missing() -> int:
    return bound()
def shadow(bound: int) -> int:
    return bound(5)
def keyword() -> int:
    return bound(n=1)
def unsafe(n: int) -> int:
    return n + 1
def depends(n: int) -> int:
    return unsafe(n)
def cycle_a() -> int:
    return cycle_b()
def cycle_b() -> int:
    return cycle_a()
def library() -> int:
    return ord("x")
def assigned_later() -> int:
    value = bound(1)
    bound = 2
    return value
"#).unwrap();
    fs::create_dir(dir.join("pkg")).unwrap();
    fs::write(dir.join("pkg/__init__.py"),"").unwrap();
    fs::write(dir.join("pkg/a.py"),"from .b import title\ndef greeting(s: str) -> str:\n    return title(s) + \"!\"\n").unwrap();
    fs::write(dir.join("pkg/b.py"),"def title(s: str) -> str:\n    return \"Hello \" + s\n").unwrap();
    fs::write(dir.join("alias.py"),"from limits import clamp as f\nfrom limits import enabled as f\ndef ambiguous() -> int:\n    return f(1)\n").unwrap();
    fs::write(dir.join("effects.py"),"from limits import clamp\nopen('EXECUTED', 'w')\ndef changed() -> int:\n    return clamp(1)\n").unwrap();
    let out = invoke(&dir,&["migrate",".","--python",exe.trim()]);
    assert!(out.status.success(), "{}",String::from_utf8_lossy(&out.stderr));
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["functionCount"],6,"{report}");
    let file = |path:&str| report["files"].as_array().unwrap().iter().find(|f| f["path"] == path).unwrap();
    let symbols = file("billing.py")["symbols"].as_array().unwrap();
    assert_eq!(symbols[0]["calls"][0]["path"],"limits.py");
    assert_eq!(symbols[0]["calls"][0]["name"],"enabled");
    assert_eq!(symbols[1]["calls"][0]["targetLine"],1);
    assert_eq!(symbols[2]["conversion"],"argument type mismatch: clamp");
    assert_eq!(symbols[3]["conversion"],"argument count mismatch: clamp");
    assert_eq!(symbols[7]["conversion"],"callee stays native: unsafe");
    assert_eq!(symbols[8]["conversion"],"recursive or deep call chain");
    for symbol in &symbols[2..] { assert_ne!(symbol["conversion"],"function-candidate","{symbol}"); }
    assert_eq!(file("alias.py")["status"],"native");
    assert_eq!(file("effects.py")["status"],"native");
    assert!(!dir.join("EXECUTED").exists());
    let source = report["source"].as_str().unwrap_or_else(|| panic!("{report}"));
    assert!(source.contains("twice(clamp(n))"));
    assert!(source.contains("enabled(n)"));
    let calls = "print(charge(-1)); print(charge(21)); print(charge(700)); print(greeting(\"Ada\"));";
    let reference = Command::new(python).current_dir(&dir).args(["-I","-S","-B","-c",
        &format!("import sys; sys.path.insert(0, '.'); from billing import charge; from pkg.a import greeting; {calls}")])
        .output().unwrap();
    assert!(reference.status.success(), "{}", String::from_utf8_lossy(&reference.stderr));
    fs::write(dir.join("billing.uc"),format!("{source}\nfn main() {{ {calls} }}\n")).unwrap();
    let build = invoke(&dir,&["build","billing.uc","-o","generated.py"]);
    assert!(build.status.success(), "{}",String::from_utf8_lossy(&build.stderr));
    let generated = Command::new(python).current_dir(&dir).args(["-I","-S","generated.py"]).output().unwrap();
    assert!(generated.status.success(), "{}",String::from_utf8_lossy(&generated.stderr));
    assert_eq!(reference.stdout,generated.stdout);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn migrate_updates_scalar_locals_and_merges_only_initialized_live_branches() {
    let Some(python) = test_python::python_command() else { eprintln!("skipped migration: missing Python"); return };
    let exe = Command::new(python).args(["-I","-S","-c","import sys; print(sys.executable)"]).output().unwrap();
    let exe = String::from_utf8(exe.stdout).unwrap();
    let dir = sandbox();
    let original = r#"def invoice(n: int, sale: bool) -> int:
    if n < 0:
        n = 0
    elif n > 100:
        n = 100
    price = n * 4
    if sale:
        price -= n
    price += 2
    return price

def greeting(name: str, formal: bool) -> str:
    if formal:
        prefix = "Hello "
    else:
        prefix = "Hi "
    prefix += name
    return prefix

def rating(n: int, enabled: bool) -> int:
    if not enabled:
        return -1
    else:
        value = 2
    if n > 0:
        value *= 10
    return value + 1

def factor(x: float, active: bool) -> float:
    x /= 2
    if active:
        x *= 1.5
    return x

def capped(n: int) -> int:
    input_n = 3
    if n < 0 or n > 100:
        n = 0
    n += input_n
    return n // 2 if n > 10 else n

def flag(toggle: bool) -> bool:
    current = False
    if toggle:
        current = not current
    return current

def missing(flagged: bool) -> int:
    if flagged:
        n = 1
    return n
def partial(flagged: bool) -> int:
    if flagged:
        n = 1
    n += 1
    return n
def changing(x: int) -> str:
    x = "no"
    return x
def overflow(n: int, toggle: bool) -> int:
    subtotal = 0
    if toggle:
        subtotal = n
    subtotal += 1
    return subtotal
def stale(n: int, other: int) -> int:
    if n < 0 or n > 10:
        return -1
    n = other
    return n * 2
def conflict(test: bool) -> int:
    if test:
        a = 1
    else:
        a = "bad"
    return a
def wrong(x: int) -> int:
    x /= 2
    return x
def indirect(x: int) -> int:
    x.attr = 3
    return x
"#;
    fs::write(dir.join("locals.py"),original).unwrap();
    let out = invoke(&dir,&["migrate",".","--python",exe.trim()]);
    assert!(out.status.success(), "{}",String::from_utf8_lossy(&out.stderr));
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["functionCount"],6,"{report}");
    let symbols = report["files"][0]["symbols"].as_array().unwrap();
    for (i,symbol) in symbols.iter().enumerate() {
        assert_eq!(symbol["conversion"] == "function-candidate", i < 6, "{symbol}");
    }
    assert_eq!(symbols[7]["conversion"],"update before initialization: n");
    assert_eq!(symbols[8]["conversion"],"assignment changes type: x");
    assert_eq!(symbols[9]["conversion"],"possible signed 64-bit overflow");
    assert_eq!(symbols[10]["conversion"],"possible signed 64-bit overflow");
    let draft = report["source"].as_str().unwrap_or_else(|| panic!("{report}"));
    assert!(draft.contains("var n = input_n_;"));
    assert!(draft.contains("let input_n = 3;"));
    assert!(draft.contains("var price = (n * 4);"));
    let calls = r#"print(invoice(-5, True));
print(invoice(10, False));
print(invoice(200, True));
print(greeting("Ada", True));
print(greeting("Ben", False));
print(rating(1, True));
print(rating(0, True));
print(rating(1, False));
print(factor(8.5, True));
print(factor(-9.0, False));
print(capped(100));
print(capped(0));"#;
    let reference = Command::new(python).args(["-I","-S","-c",&format!("{original}\n{calls}")]).output().unwrap();
    assert!(reference.status.success());
    let uc_calls = calls.replace("True","true").replace("False","false");
    fs::write(dir.join("locals.uc"),format!("{draft}\nfn main() {{\n{uc_calls}\n    assert(flag(true));\n    assert(!flag(false));\n}}\n")).unwrap();
    let build = invoke(&dir,&["build","locals.uc","-o","generated.py"]);
    assert!(build.status.success(), "{}",String::from_utf8_lossy(&build.stderr));
    let generated = Command::new(python).current_dir(&dir).args(["-I","-S","generated.py"]).output().unwrap();
    assert!(generated.status.success(), "{}",String::from_utf8_lossy(&generated.stderr));
    assert_eq!(reference.stdout,generated.stdout);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn migrate_list_and_string_loops_preserve_control_flow_and_initialization() {
    let Some(python) = test_python::python_command() else { eprintln!("skipped migration: missing Python"); return };
    let exe = Command::new(python).args(["-I","-S","-c","import sys; print(sys.executable)"]).output().unwrap();
    let exe = String::from_utf8(exe.stdout).unwrap();
    let dir = sandbox();
    let original = r#"def positives(values: list[int]) -> int:
    count = 0
    for value in values:
        if value <= 0:
            continue
        count += 1
    return count

def up_to(words: list[str], stop: str) -> str:
    text = ""
    for word in words:
        if word == stop:
            break
        for char in word:
            if char == "-":
                continue
            text += char
    return text

def last(values: list[int], fallback: int) -> int:
    for fallback in values:
        pass
    return fallback

def spin(n: int) -> int:
    while n < 4:
        n += 1
        if n == 1:
            continue
        if n == 3:
            break
    return n

def empty() -> list[str]:
    words: list[str] = []
    return words

def tags(flag: bool) -> list[str]:
    if flag:
        return ["one", "two"]
    return []

def size(words: list[str]) -> int:
    return len(words)

def letters(text: str) -> int:
    return len(text)

def found(values: list[bool]) -> bool:
    for value in values:
        if value:
            return True
    return False

def double_update(values: list[int]) -> int:
    result = 0
    for item in values:
        item = 50
        result = item
    return result

def leaked(values: list[int]) -> int:
    for n in values:
        pass
    return n
def partial(values: list[str]) -> str:
    for word in values:
        value = word
    return value
def stale(values: list[int]) -> int:
    n = 0
    for item in values:
        n += 2
    return n
def nested(rows: list[str]) -> int:
    n = 0
    for row in rows:
        for char in row:
            n += 1
    return n
def mutation(values: list[int]) -> int:
    values.append(1)
    return 0
def changed(values: list[int]) -> int:
    values[0] = 3
    return 0
def shadow(len: int) -> int:
    return len("x")
def mixed() -> list[int]:
    return [1, True]
def bad_exit(values: list[int]) -> int:
    for value in values:
        break
    else:
        return 0
    return 1
def stale_while(n: int) -> int:
    x = 0
    while n > 0:
        x += 2
        n -= 1
    return x
"#;
    fs::write(dir.join("loops.py"),original).unwrap();
    let out = invoke(&dir,&["migrate",".","--python",exe.trim()]);
    assert!(out.status.success(), "{}",String::from_utf8_lossy(&out.stderr));
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["functionCount"],10,"{report}");
    let symbols = report["files"][0]["symbols"].as_array().unwrap();
    for (i,symbol) in symbols.iter().enumerate() {
        assert_eq!(symbol["conversion"] == "function-candidate", i < 10, "{symbol}");
    }
    for i in [12,13,19] { assert_eq!(symbols[i]["conversion"],"possible signed 64-bit overflow"); }
    let source = report["source"].as_str().unwrap_or_else(|| panic!("{report}"));
    assert!(source.contains("for item_fallback in values"));
    assert!(source.contains("return length(text);"));
    let calls = r#"print(positives([]));
print(positives([-1, 0, 3, 5]));
print(up_to(["u-c", "st-udio", "stop", "ignored"], "stop"));
print(last([], 44));
print(last([1, 6, 9], 44));
print(spin(0));
print(spin(9));
print(size(empty()));
print(size(tags(true)));
print(size(tags(false)));
print(letters("🐾é"));
print(double_update([]));
print(double_update([3, 4]));"#;
    let py_calls = calls.replace("true","True").replace("false","False");
    fs::write(dir.join("reference.py"),format!("{original}\n{py_calls}")).unwrap();
    let reference = Command::new(python).current_dir(&dir).args(["-I","-S","reference.py"]).output().unwrap();
    assert!(reference.status.success(), "{}", String::from_utf8_lossy(&reference.stderr));
    fs::write(dir.join("loops.uc"),format!("{source}\nfn main() {{\n{calls}\n    assert(found([false, true]));\n    assert(!found([]));\n}}\n")).unwrap();
    let build = invoke(&dir,&["build","loops.uc","-o","generated.py"]);
    assert!(build.status.success(), "{}",String::from_utf8_lossy(&build.stderr));
    let generated = Command::new(python).current_dir(&dir).args(["-I","-S","generated.py"]).output().unwrap();
    assert!(generated.status.success(), "{}",String::from_utf8_lossy(&generated.stderr));
    assert_eq!(reference.stdout,generated.stdout);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn migrate_range_captures_arguments_and_preserves_python_indexing() {
    let Some(python) = test_python::python_command() else { eprintln!("skipped migration: missing Python"); return };
    let exe = Command::new(python).args(["-I","-S","-c","import sys; print(sys.executable)"]).output().unwrap();
    let exe = String::from_utf8(exe.stdout).unwrap();
    let dir = sandbox();
    let original = r#"def reverse_order(text: str) -> str:
    out = ""
    for i in range(len(text) - 1, -1, -1):
        out += text[i]
    return out

def every_other(words: list[str]) -> str:
    result = ""
    for i in range(0, len(words), 2):
        if i == 2:
            continue
        result += words[i]
    return result

def at(values: list[int], i: int) -> int:
    return values[i]

def end(values: list[int]) -> int:
    return values[-1]

def letter(text: str, i: int) -> str:
    return text[i]

def stride(n: int, step: int) -> int:
    if step <= 0:
        return -1
    count = 0
    for i in range(0, n, step):
        n = 0
        count += 1
    return count

def prior(n: int) -> int:
    range_cursor = 42
    for range_cursor in range(n):
        if range_cursor == 3:
            break
    return range_cursor

def top() -> int:
    n = 0
    for i in range(9223372036854775806, 9223372036854775807, 2):
        n += 1
    return n

def bottom() -> int:
    n = 0
    for i in range(-9223372036854775807, -9223372036854775808, -2):
        n += 1
    return n

def python_index_int_list(value: int) -> int:
    return value

def zero() -> int:
    for i in range(1, 2, 0):
        return i
    return 0
def unchecked(step: int) -> int:
    for i in range(0, 5, step):
        return i
    return 0
def leaked(n: int) -> int:
    for i in range(n):
        pass
    return i
def shadow(range: int) -> int:
    for i in range(5):
        return i
    return 0
def wrapped() -> int:
    count = 0
    for i in range(-9223372036854775808, 9223372036854775807):
        count += 1
    return count
def slice_value(s: str) -> str:
    return s[1:]
def stale(n: int) -> int:
    for n in range(0):
        pass
    return n + 1
def invalid_index(s: str) -> str:
    return s[1.0]
"#;
    fs::write(dir.join("ranges.py"),original).unwrap();
    let out = invoke(&dir,&["migrate",".","--python",exe.trim()]);
    assert!(out.status.success(), "{}",String::from_utf8_lossy(&out.stderr));
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["functionCount"],10,"{report}");
    assert_eq!(report["helperCount"],2);
    let symbols = report["files"][0]["symbols"].as_array().unwrap();
    for (i,symbol) in symbols.iter().enumerate() {
        assert_eq!(symbol["conversion"] == "function-candidate", i < 10, "{symbol}");
    }
    assert_eq!(symbols[10]["conversion"],"range step may be zero");
    assert_eq!(symbols[14]["conversion"],"possible signed 64-bit overflow");
    let source = report["source"].as_str().unwrap_or_else(|| panic!("{report}"));
    assert!(source.contains("fn python_index_int_list_("));
    assert!(source.contains("var range_cursor_ = 0;"));
    let calls = r#"print(reverse_order("abc"));
print(reverse_order(""));
print(every_other(["a", "b", "c", "d", "e"]));
print(at([4, 7, 9], -3));
print(at([4, 7, 9], 1));
print(end([42, 17]));
print(letter("word", -1));
print(stride(10, 3));
print(stride(3, -1));
print(prior(0));
print(prior(12));
print(top());
print(bottom());"#;
    fs::write(dir.join("reference.py"),format!("{original}\n{calls}")).unwrap();
    let reference = Command::new(python).current_dir(&dir).args(["-I","-S","reference.py"]).output().unwrap();
    assert!(reference.status.success(), "{}",String::from_utf8_lossy(&reference.stderr));
    fs::write(dir.join("ranges.uc"),format!("{source}\nfn main() {{\n{calls}\n    assert(reverse_order(\"🐾ä\") == \"ä🐾\");\n    assert(letter(\"🐾ä\", -2) == \"🐾\");\n}}\n")).unwrap();
    let build = invoke(&dir,&["build","ranges.uc","-o","generated.py"]);
    assert!(build.status.success(), "{}",String::from_utf8_lossy(&build.stderr));
    let generated = Command::new(python).current_dir(&dir).args(["-I","-S","generated.py"]).output().unwrap();
    assert!(generated.status.success(), "{}",String::from_utf8_lossy(&generated.stderr));
    assert_eq!(reference.stdout,generated.stdout);
    fs::write(dir.join("invalid.uc"),format!("{source}\nfn main() {{ print(at([1, 2], -3)); }}\n")).unwrap();
    assert!(invoke(&dir,&["build","invalid.uc","-o","invalid.py"]).status.success());
    let invalid = Command::new(python).current_dir(&dir).args(["-I","-S","invalid.py"]).output().unwrap();
    assert!(!invalid.status.success());
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("UC index out of bounds"));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn reverse_rust_recovers_precedence_from_helper_calls_and_boolean_operands() {
    let dir = sandbox();
    let source = r#"fn main() {
    let total = (2 + 3) * 4;
    print(20 - (8 - 1));
    print(!(true || false));
    print((false || true) && false);
    print((1 < 2) == (3 < 4));
    print(-1.5);
}"#;
    let revised = source.replace("2 + 3", "2 + 5")
        .replace("8 - 1", "8 - 6")
        .replace("true || false", "true || true")
        .replace("false || true", "false || false")
        .replace("3 < 4", "3 < 5")
        .replace("-1.5", "-2.5");
    for (text, path) in [(&revised[..], "new.rs"), (source, "out.rs")] {
        fs::write(dir.join("app.uc"),text).unwrap();
        let build = invoke(&dir,&["build","app.uc","--target","rust","-o",path]);
        assert!(build.status.success(),"{}",String::from_utf8_lossy(&build.stderr));
    }
    let generated = fs::read_to_string(dir.join("out.rs")).unwrap();
    assert!(generated.contains("_uc_print(!(true || false));"));
    assert!(generated.contains("_uc_print((false || true) && false);"));
    let changed = fs::read_to_string(dir.join("new.rs")).unwrap();
    fs::write(dir.join("out.rs"),changed.replace("(false || false) && false","false || false && false")).unwrap();
    assert!(!invoke(&dir,&["reverse","apply","app.uc","out.rs","--accept"]).status.success());
    assert_eq!(fs::read_to_string(dir.join("app.uc")).unwrap(),source);
    fs::write(dir.join("out.rs"),&changed).unwrap();
    let review = invoke(&dir,&["reverse","preview","app.uc","out.rs","--json"]);
    let json: serde_json::Value = serde_json::from_slice(&review.stdout).unwrap();
    assert_eq!(json["proposal"],revised,"{json}");
    assert!(invoke(&dir,&["reverse","apply","app.uc","out.rs","--accept"]).status.success());
    assert_eq!(fs::read_to_string(dir.join("app.uc")).unwrap(),revised);
    assert!(invoke(&dir,&["build","app.uc","--target","rust","-o","check.rs"]).status.success());
    assert_eq!(fs::read_to_string(dir.join("check.rs")).unwrap(),changed);
    assert!(invoke(&dir,&["reverse","undo","app.uc","out.rs"]).status.success());
    assert_eq!(fs::read_to_string(dir.join("app.uc")).unwrap(),source);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn migrate_appends_only_to_fresh_unaliased_local_lists() {
    let Some(python) = test_python::python_command() else { eprintln!("skipped migration: missing Python"); return };
    let exe = Command::new(python).args(["-I","-S","-c","import sys; print(sys.executable)"]).output().unwrap();
    let exe = String::from_utf8(exe.stdout).unwrap();
    let dir = sandbox();
    let original = r#"def positive(values: list[int]) -> list[int]:
    out: list[int] = []
    for value in values:
        if value > 0:
            out.append(value)
    return out
def labels() -> list[str]:
    words = ["a"]
    words.append(words[0])
    return words
def alias() -> list[int]:
    out = [1]
    other = out
    out.append(2)
    return other
def iterate() -> list[int]:
    out = [1]
    for v in out:
        out.append(v)
    return out
def parameter(out: list[int]) -> list[int]:
    out.append(1)
    return out
def mismatch() -> list[int]:
    out = [1]
    out.append(False)
    return out
def escape() -> list[int]:
    out = [1]
    other = positive(out)
    out.append(2)
    return out
"#;
    fs::write(dir.join("lists.py"), original).unwrap();
    let out = invoke(&dir, &["migrate",".","--python",exe.trim()]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["functionCount"], 2, "{report}");
    let source = report["source"].as_str().unwrap();
    assert!(source.contains("out = arrayAppend(out, value);"), "{source}");
    assert!(source.contains("words = arrayAppend(words,"), "{source}");
    assert_eq!(fs::read_to_string(dir.join("lists.py")).unwrap(), original);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn reverse_array_append_merges_operands_and_rejects_noncanonical_mutation() {
    let source = r#"fn extra() -> Int { return 12; }
fn main() {
    var values = arrayAppend(arrayAppend([11], extra()), 13);
    values = arrayAppend(values, 14);
    print(length(arrayAppend([], "x + (, ; _uc_values.push(, }")));
    print(values[1]);
}"#;
    let revised = source.replace("13)", "23)").replace("14)", "24)").replace("x + (", "y + (");
    for (target, native, from, to) in [
        ("python", "app.py", " + (23,)", " + (23, 24)"),
        ("javascript", "app.js", "... ", "..."),
        ("rust", "app.rs", "_uc_values.push(23i64)", "_uc_values.clear()"),
    ] {
        let dir = sandbox();
        let uc = dir.join("app.uc");
        let path = dir.join(native);
        let other = format!("other-{native}");
        for (text, output) in [(revised.as_str(), other.as_str()), (source, native)] {
            fs::write(&uc, text).unwrap();
            let build = invoke(&dir, &["build", "app.uc", "--target", target, "-o", output]);
            assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
        }
        let edited = fs::read_to_string(dir.join(other)).unwrap();
        let invalid = edited.replace(from, to);
        assert_ne!(invalid, edited);
        fs::write(&path, &invalid).unwrap();
        let apply = || invoke(&dir, &["reverse", "apply", "app.uc", native, "--accept"]);
        assert!(!apply().status.success(), "{target}");
        assert_eq!(fs::read_to_string(&uc).unwrap(), source);
        fs::write(&path, &edited).unwrap();
        let preview = || {
            let result = invoke(&dir, &["reverse", "preview", "app.uc", native, "--json"]);
            serde_json::from_slice::<serde_json::Value>(&result.stdout).unwrap()
        };
        let clean = preview();
        assert_eq!(clean["proposal"], revised, "{target} {clean}");
        fs::write(&uc, source.replace("13)", "33)")).unwrap();
        assert_eq!(preview()["conflicts"].as_array().unwrap().len(), 1);
        assert!(!apply().status.success());
        let current = source.replace("[11]", "[21]");
        fs::write(&uc, &current).unwrap();
        let merged = preview();
        assert_eq!(merged["proposal"], revised.replace("[11]", "[21]"), "{target} {merged}");
        assert!(apply().status.success());
        assert_eq!(fs::read_to_string(&uc).unwrap(), merged["proposal"]);
        assert_eq!(fs::read_to_string(&path).unwrap(), edited);
        assert!(invoke(&dir, &["reverse", "undo", "app.uc", native]).status.success());
        assert_eq!(fs::read_to_string(&uc).unwrap(), current);
        fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn migrate_list_comprehensions_preserve_scope_filter_order_and_nested_iteration() {
    let Some(python) = test_python::python_command() else { eprintln!("skipped migration: missing Python"); return };
    let exe = Command::new(python).args(["-I","-S","-c","import sys; print(sys.executable)"]).output().unwrap();
    let exe = String::from_utf8(exe.stdout).unwrap();
    let dir = sandbox();
    let original = r#"def squares(values: list[int]) -> list[int]:
    return [x * x for x in values if x >= 0 if x < 100]
def pairs(text: str) -> list[str]:
    return [a + b for a in text if a != "!" for b in text if a != b]
def shadow(x: str) -> str:
    collected: list[str] = [x for x in x if x != "!"]
    return x + collected[0]
def steps() -> list[int]:
    return [j for i in range(4, 0, -1) if i > 1 for j in range(i) if j > 0]
def heads(words: list[str]) -> list[str]:
    return [word[0] for word in words if len(word) > 0]
def repeated() -> list[int]:
    return [i for i in range(3) for i in range(i)]
def reassigned(values: list[int]) -> list[int]:
    values = [v for v in values if v > 1]
    return values
def bad_truth(values: list[int]) -> list[int]:
    return [x for x in values if x]
def leaking(values: list[int]) -> int:
    result = [x for x in values]
    return x
def unsafe(values: list[int]) -> list[int]:
    return [x + 1 for x in values]
def nested(values: list[int]) -> list[int]:
    return [[x] for x in values]
def invalid(values: list[int]) -> list[str]:
    return [x for x in values]
def unpack(values: list[str]) -> list[str]:
    return [x for x, y in values]
"#;
    fs::write(dir.join("builders.py"), original).unwrap();
    let out = invoke(&dir, &["migrate",".","--python",exe.trim()]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["functionCount"], 7, "{report}");
    for (i, symbol) in report["files"][0]["symbols"].as_array().unwrap().iter().enumerate() {
        assert_eq!(symbol["conversion"] == "function-candidate", i < 7, "{symbol}");
    }
    let source = report["source"].as_str().unwrap();
    let calls = r#"print(squares([-1, 0, 7, 100])[1]);
print(pairs("!ab")[2]);
print(shadow("!az"));
print(steps()[4]);
print(heads(["", "abc", "def"])[1]);
print(repeated()[2]);
print(reassigned([0, 1, 2])[0]);"#;
    fs::write(dir.join("reference.py"),format!("{original}\n{calls}")).unwrap();
    fs::write(dir.join("builders.uc"),format!("{source}\nfn main() {{\n{calls}\nassert(squares([]) == []);\nassert(shadow(\"!🐾ä\") == \"!🐾ä🐾\");\n}}\n")).unwrap();
    let build = invoke(&dir,&["build","builders.uc","-o","generated.py"]);
    assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
    let run = |file: &str| {
        let result = Command::new(python).current_dir(&dir).args(["-I","-S",file]).output().unwrap();
        assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
        result.stdout
    };
    assert_eq!(run("reference.py"),run("generated.py"));
    assert_eq!(fs::read_to_string(dir.join("builders.py")).unwrap(), original);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn migrate_boolean_generators_short_circuit_across_nested_loops_and_keep_lists_eager() {
    let Some(python) = test_python::python_command() else { eprintln!("skipped migration: missing Python"); return };
    let exe = Command::new(python).args(["-I","-S","-c","import sys; print(sys.executable)"]).output().unwrap();
    let exe = String::from_utf8(exe.stdout).unwrap();
    let dir = sandbox();
    let original = r#"def found(words: list[str]) -> bool:
    return any(word[0] == "a" for word in words)
def every(words: list[str]) -> bool:
    return all(word[0] != "a" for word in words)
def nested(words: list[str]) -> bool:
    return any(word[i] == "a" for word in words for i in range(2))
def nested_all(words: list[str]) -> bool:
    return all(word[i] != "a" for word in words for i in range(2))
def filtered(words: list[str]) -> bool:
    matched = any(word[0] == "b" for word in words if len(word) > 0)
    return matched
def eager(words: list[str]) -> bool:
    return any([word[0] == "a" for word in words])
def flags(values: list[bool]) -> bool:
    if not any(values):
        return all([])
    return all(values)
def clear(values: list[bool]) -> bool:
    visited = False
    while any(flag for flag in values):
        if visited:
            return False
        visited = True
        values = []
        continue
    return not any(values)
def guarded(text: str) -> bool:
    if all(c != "!" for c in text):
        return True
    return False
def bad_truth(values: list[int]) -> bool:
    return any(x for x in values)
def wrong_list(values: list[str]) -> bool:
    return all(values)
def wrong_count() -> bool:
    return any([], [])
def shadow(any: bool) -> bool:
    return any([True])
def escape(values: list[bool]) -> bool:
    ok = all(x for x in values)
    return x
def unsupported(values: list[bool]) -> bool:
    return True and any(values)
"#;
    fs::write(dir.join("flags.py"), original).unwrap();
    let out = invoke(&dir, &["migrate",".","--python",exe.trim()]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["functionCount"], 9, "{report}");
    for (i, symbol) in report["files"][0]["symbols"].as_array().unwrap().iter().enumerate() {
        assert_eq!(symbol["conversion"] == "function-candidate", i < 9, "{symbol}");
    }
    let source = report["source"].as_str().unwrap();
    assert_eq!(source.matches("arrayAppend(").count(), 1);
    let calls = r#"print(found(["a", ""]));
print(found([]));
print(every(["a", ""]));
print(every([]));
print(nested(["a", ""]));
print(nested_all(["a", ""]));
print(filtered(["", "b"]));
print(eager(["b", "c"]));
print(flags([]));
print(clear([]));
print(guarded("ab"));
print(guarded("a!"));"#;
    fs::write(dir.join("reference.py"),format!("{original}\n{calls}\nprint(clear([True]))\nprint(flags([True,False]))")).unwrap();
    fs::write(dir.join("flags.uc"),format!("{source}\nfn main() {{\n{calls}\nprint(clear([true]));\nprint(flags([true,false]));\n}}\n")).unwrap();
    let build = invoke(&dir,&["build","flags.uc","-o","generated.py"]);
    assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
    let run = |file: &str| Command::new(python).current_dir(&dir).args(["-I","-S",file]).output().unwrap();
    let reference = run("reference.py");
    let actual = run("generated.py");
    assert!(reference.status.success());
    assert!(actual.status.success(), "{}", String::from_utf8_lossy(&actual.stderr));
    assert_eq!(reference.stdout.to_ascii_lowercase(), actual.stdout.to_ascii_lowercase());
    fs::write(dir.join("trap.uc"),format!("{source}\nfn main() {{ print(eager([\"a\", \"\"])); }}")).unwrap();
    assert!(invoke(&dir,&["build","trap.uc","-o","trap.py"]).status.success());
    let trap = run("trap.py");
    assert!(!trap.status.success());
    assert!(String::from_utf8_lossy(&trap.stderr).contains("UC index out of bounds"));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn migrate_reports_declarations_without_following_references_or_copying_private_urls() {
    let Some(python) = test_python::python_command() else { eprintln!("skipped migration: missing Python"); return };
    let exe = Command::new(python).args(["-I","-S","-c","import sys; print(sys.executable); print(int(sys.version_info >= (3,11)))"]).output().unwrap();
    let output = String::from_utf8(exe.stdout).unwrap();
    let mut lines = output.lines();
    let exe = lines.next().unwrap();
    let toml = lines.next() == Some("1");
    let dir = sandbox();
    let requirements = r#"# dependencies
FastAPI[standard]>=0.110, <1 ; python_version >= "3.10"
widget @ https://example.invalid/widget.whl?key=DO_NOT_COPY
--extra-index-url https://example.invalid/DO_NOT_COPY/
-r ../DO_NOT_COPY.txt
requests==2.32.0 # DO_NOT_COPY
./DO_NOT_COPY
"#;
    let metadata = r#"[project]
dependencies = ["httpx~=0.27", "name @ https://example.invalid/DO_NOT_COPY"]
[project.optional-dependencies]
tests = ["pytest>=8"]
[dependency-groups]
lint = ["ruff", {include-group = "other"}]
"#;
    fs::create_dir(dir.join("sub")).unwrap();
    let inputs = [
        ("requirements-dev.txt", requirements),
        ("pyproject.toml", metadata),
        ("sub/pyproject.toml", "[invalid"),
        ("logic.py", "def answer() -> int:\n    return 42\n"),
    ];
    for (name, body) in inputs { fs::write(dir.join(name), body).unwrap(); }
    let out = invoke(&dir, &["migrate",".","--python",exe]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(!String::from_utf8_lossy(&out.stdout).contains("DO_NOT_COPY"));
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["functionCount"], 1);
    let file = |path: &str| report["files"].as_array().unwrap().iter().find(|f| f["path"] == path).unwrap();
    let req = file("requirements-dev.txt");
    assert_eq!(req["dependencies"].as_array().unwrap().len(), 3, "{req}");
    assert_eq!(req["dependencies"][0], serde_json::json!({
        "name":"FastAPI", "extras":["standard"], "constraint":">=0.110,<1",
        "conditional":true, "line":2, "group":"requirements"
    }));
    assert_eq!(req["dependencies"][1]["directReference"], true);
    assert_eq!(req["dependencies"][2]["name"], "requests");
    assert_eq!(req["unparsedDependencies"], 3);
    let pyproject = file("pyproject.toml");
    if toml {
        let deps = &pyproject["dependencies"];
        assert_eq!(deps[0]["constraint"], "~=0.27");
        assert_eq!(deps[1]["directReference"], true);
        assert_eq!(deps[2]["group"], "extra/tests");
        assert_eq!(deps[3]["group"], "group/lint");
        assert_eq!(pyproject["unparsedDependencies"], 1);
        assert_eq!(file("sub/pyproject.toml")["dependencyNotes"][0], "invalid TOML");
    } else {
        assert_eq!(pyproject["dependencyNotes"][0], "TOML review requires Python 3.11+");
    }
    for (name, body) in inputs { assert_eq!(fs::read_to_string(dir.join(name)).unwrap(), body); }
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 4);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn migrate_mixed_project_reports_node_groups_and_unique_workspace_hints_without_scripts() {
    let Some(python) = test_python::python_command() else { eprintln!("skipped migration: missing Python"); return };
    let exe = Command::new(python).args(["-I","-S","-c","import sys; print(sys.executable)"]).output().unwrap();
    let exe = String::from_utf8(exe.stdout).unwrap();
    let dir = sandbox();
    let inputs = [
        ("backend.py", "def answer() -> int:\n    return 42\n"),
        ("requirements.txt", "fastapi>=0.100\n"),
        ("web/package.json", r#"{
            "name":"@demo/web",
            "dependencies":{"react":"^19.0.0","@demo/shared":"workspace:*","duplicate":"workspace:^",
                            "remote":"https://example.invalid/DO_NOT_COPY","invalid/name":"1"},
            "devDependencies":{"typescript":"~5.9.0","alias":"npm:DO_NOT_COPY"},
            "peerDependencies":{"@angular/core":">=17 <20"},
            "optionalDependencies":{"extra":"file:DO_NOT_COPY"},
            "scripts":{"install":"DO_NOT_COPY"}
        }"#),
        ("shared/package.json", r#"{"name":"@demo/shared"}"#),
        ("one/package.json", r#"{"name":"duplicate"}"#),
        ("two/package.json", r#"{"name":"duplicate"}"#),
        ("broken/package.json", r#"{"dependencies":{},"dependencies":{}}"#),
        ("wrong/package.json", r#"{"devDependencies":[]}"#),
        ("node_modules/private/package.json", r#"{"name":"DO_NOT_COPY"}"#),
    ];
    for (name, body) in inputs {
        let path = dir.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap();
    }
    let out = invoke(&dir, &["migrate",".","--python",exe.trim()]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(!String::from_utf8_lossy(&out.stdout).contains("DO_NOT_COPY"));
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["functionCount"], 1);
    let file = |path: &str| report["files"].as_array().unwrap().iter().find(|f| f["path"] == path).unwrap();
    let web = file("web/package.json");
    assert_eq!(web["packageName"], "@demo/web");
    assert_eq!(web["declaredFrameworks"], serde_json::json!(["Angular", "React"]));
    assert_eq!(web["unparsedDependencies"], 1);
    let packages = web["dependencies"].as_array().unwrap();
    assert_eq!(packages.len(), 8);
    assert_eq!(packages[0]["constraint"], "^19.0.0");
    assert_eq!(packages[1]["matchingManifest"], "shared/package.json");
    assert!(packages[2]["matchingManifest"].is_null());
    assert_eq!(packages[3]["directReference"], true);
    assert_eq!(packages[4]["group"], "development");
    assert_eq!(packages[5]["specOmitted"], true);
    assert_eq!(packages[6]["group"], "peer");
    assert_eq!(packages[7]["group"], "optional");
    assert_eq!(file("broken/package.json")["dependencyNotes"][0], "invalid JSON or duplicate keys");
    assert_eq!(file("wrong/package.json")["dependencyNotes"][0], "invalid devDependencies");
    assert_eq!(file("requirements.txt")["dependencies"][0]["name"], "fastapi");
    for (name, body) in inputs { assert_eq!(fs::read_to_string(dir.join(name)).unwrap(), body); }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn migrate_typescript_dynamic_indices_require_integrality_and_matching_bounds() {
    let Some(python) = test_python::python_command() else { eprintln!("skipped migration: missing Python"); return };
    let exe = Command::new(python).args(["-I","-S","-c","import sys; print(sys.executable)"]).output().unwrap();
    let exe = String::from_utf8(exe.stdout).unwrap();
    let dir = sandbox();
    fs::write(dir.join("data.ts"), r#"
export interface Row { tags: string[] }
export function pick(items: readonly string[], i: number): string {
  if (!Number.isInteger(i) || i < 0 || i >= items.length) return "missing";
  return items[i];
}
export function other(items: string[], i: number): string {
  return items.length > i && 0 <= i && Number.isSafeInteger(i) ? items[i] : "missing";
}
export function last(items: string[]): string {
  return items.length > 0 ? items[items.length - 1] : "empty";
}
export function tail(rows: Row[], i: number): string {
  if (Number.isInteger(i) && i >= 0 && i < rows.length && rows[i].tags.length >= 2)
    return rows[i].tags[rows[i].tags.length - 2];
  return "short";
}
export function unsafeIndex(xs: string[], i: number): string {
  return i >= 0 && i < xs.length ? xs[i] : "bad";
}
export function unsafeMin(xs: string[], i: number): string {
  return Number.isInteger(i) && i < xs.length ? xs[i] : "bad";
}
export function unsafeMax(xs: string[], i: number): string {
  return Number.isInteger(i) && i >= 0 && i <= xs.length ? xs[i] : "bad";
}
export function wrongList(xs: string[], ys: string[], i: number): string {
  return Number.isInteger(i) && i >= 0 && i < ys.length ? xs[i] : "bad";
}
export function wrongLength(xs: string[], ys: string[]): string {
  return xs.length > 0 ? xs[ys.length - 1] : "bad";
}
export function tooShort(xs: string[]): string {
  return xs.length > 0 ? xs[xs.length - 2] : "bad";
}
export function zero(xs: string[]): string {
  return xs.length > 0 ? xs[xs.length - 0] : "bad";
}
export function shadowIndex(xs: string[], i: number, j: number): string {
  if (Number.isInteger(i) && i >= 0 && i < xs.length) { const i = j; return xs[i]; }
  return "bad";
}
export function shadowList(xs: string[], i: number, ys: string[]): string {
  if (Number.isInteger(i) && i >= 0 && i < xs.length) { const xs = ys; return xs[i]; }
  return "bad";
}
export function safe(i: number): boolean { return Number.isSafeInteger(i); }
"#).unwrap();
    let output = invoke(&dir, &["migrate", ".", "--python", exe.trim()]);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let source = report["source"].as_str().unwrap_or_else(|| panic!("{report}"));
    assert_eq!(report["helperCount"], 2);
    assert_eq!(report["functionCount"], 5);
    let symbols = report["files"][0]["symbols"].as_array().unwrap();
    for (name, reason) in [
        ("unsafeIndex", "integer check"), ("unsafeMin", "nonnegative check"),
        ("unsafeMax", "below this array"), ("wrongList", "below this array"),
        ("wrongLength", "same array"), ("tooShort", "sufficient length"),
        ("zero", "sufficient length"), ("shadowIndex", "integer check"),
        ("shadowList", "below this array"),
    ] {
        let symbol = symbols.iter().find(|f| f["name"] == name).unwrap();
        assert!(symbol["conversion"].as_str().unwrap().contains(reason), "{symbol}");
        assert!(!source.contains(&format!("fn {name}(")));
    }
    let program = source.to_owned() + r#"fn main() {
    let names = ["left", "right", "end"];
    let empty: Array<String> = [];
    assert(last(names) == "end");
    assert(last(empty) == "empty");
    assert(pick(names, 0.0) == "left");
    assert(pick(names, 1.0) == "right");
    assert(other(names, 2.0) == "end");
    assert(pick(names, -0.0) == "left");
    assert(pick(names, -1.0) == "missing");
    assert(pick(names, 0.5) == "missing");
    assert(other(names, 1.5) == "missing");
    assert(pick(names, 3.0) == "missing");
    assert(pick(empty, 0.0) == "missing");
    assert(pick(names, 4294967295.0) == "missing");
    assert(tail([Row(empty), Row(names)], 1.0) == "right");
    assert(tail([Row(empty)], 0.0) == "short");
    assert(tail([Row(names)], 1.0) == "short");
    assert(safe(9007199254740991.0) && !safe(9007199254740992.0));
    assert(safe(-9007199254740991.0) && !safe(-9007199254740992.0));
    print("checked");
}"#;
    for output in run_optimized_split(&program) {
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        assert_eq!(String::from_utf8(output.stdout).unwrap().trim(), "checked");
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn migrate_typescript_array_reads_require_proven_bounds_for_the_same_binding() {
    let Some(python) = test_python::python_command() else { eprintln!("skipped migration: missing Python"); return };
    let exe = Command::new(python).args(["-I","-S","-c","import sys; print(sys.executable)"]).output().unwrap();
    let exe = String::from_utf8(exe.stdout).unwrap();
    let dir = sandbox();
    fs::write(dir.join("data.ts"), r#"
export interface Row { tags: string[]; active: boolean }
export interface Page { rows: ReadonlyArray<Row> }
export function first(xs: readonly string[]): string {
    if (xs.length === 0) return "empty";
    return xs[0];
}
export function second(xs: Array<string>): string {
    return 2 <= xs.length ? xs[1] : "short";
}
export function count(xs: number[]): number { return xs.length; }
export function allClear(flags: boolean[]): boolean { return flags.length === 0 || !flags[0]; }
export function hasRow(page: Page): boolean { return page.rows.length > 0 && page.rows[0].active; }
export function tag(page: Page): string {
    const rows: ReadonlyArray<Row> = page.rows;
    if (rows.length >= 1 && rows[0].tags.length !== 0) return rows[0].tags[0];
    return "none";
}
export function viaCall(page: Page): string {
    if (page.rows.length > 0) { return first(page.rows[0].tags); }
    return "none";
}
export function shadow(xs: string[], ys: string[]): string {
    if (xs.length > 0) { const xs = ys; return xs[0]; }
    return "none";
}
export function missing(xs: string[]): string { return xs[0]; }
export function wrong(xs: string[], ys: string[]): string { return xs.length > 0 ? ys[0] : "none"; }
export function weak(xs: string[]): string { return xs.length >= 1 ? xs[1] : "none"; }
export function unsafeOr(xs: string[], yes: boolean): string { return yes || xs.length > 0 ? xs[0] : "none"; }
export function afterBranch(xs: string[]): string { if (xs.length > 0) return xs[0]; return xs[0]; }
export function text(value: string): number { return value.length; }
export function identity(xs: string[], ys: string[]): boolean { return xs === ys; }
export function nested(page: Page): string { return page.rows.length > 0 ? page.rows[0].tags[0] : "none"; }
"#).unwrap();
    let output = invoke(&dir, &["migrate", ".", "--python", exe.trim()]);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let source = report["source"].as_str().unwrap_or_else(|| panic!("{report}"));
    assert_eq!(report["helperCount"], 1);
    let symbols = report["files"][0]["symbols"].as_array().unwrap();
    for name in ["shadow", "missing", "wrong", "weak", "unsafeOr", "afterBranch", "nested"] {
        let symbol = symbols.iter().find(|f| f["name"] == name).unwrap();
        assert_eq!(symbol["conversion"], "array index needs a length guard", "{name}");
        assert!(!source.contains(&format!("fn {name}(")));
    }
    assert!(!source.contains("fn text(") && !source.contains("fn identity("));
    let program = source.to_owned() + r#"fn main() {
        let row = Row(["leaf", "paw"], true);
        let empty: Array<Row> = [];
        let flags: Array<Bool> = [];
        let names: Array<String> = [];
        assert(first(names) == "empty");
        assert(first(row.tags) == "leaf");
        assert(second(["one"]) == "short");
        assert(second(row.tags) == "paw");
        assert(count([1.0, 3.0, 5.0, 7.0, 9.0]) == 5.0);
        assert(allClear(flags) && allClear([false]) && !allClear([true]));
        assert(!hasRow(Page(empty)) && hasRow(Page([row])));
        assert(tag(Page(empty)) == "none");
        assert(tag(Page([Row(names, false)])) == "none");
        assert(tag(Page([row])) == "leaf");
        assert(viaCall(Page([row])) == "leaf");
        print("checked");
    }"#;
    for output in run_optimized_split(&program) {
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        assert_eq!(String::from_utf8(output.stdout).unwrap().trim(), "checked");
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn migrate_typescript_consumers_preserve_wire_model_identity_and_decimal_text() {
    let Some(python) = test_python::python_command() else { eprintln!("skipped migration: missing Python"); return };
    let exe = Command::new(python).args(["-I","-S","-c","import sys; print(sys.executable)"]).output().unwrap();
    let exe = String::from_utf8(exe.stdout).unwrap();
    let dir = sandbox();
    assert!(invoke(&dir, &["project", "init", "original"]).status.success());
    let root = dir.join("original");
    fs::write(root.join("src/main.uc"), "model Entry { id: Int; text: String } model Page { first: Entry } fn main() {}").unwrap();
    let export = invoke(&root, &["project", "typescript-models"]);
    assert!(export.status.success());
    let folder = dir.join("web");
    fs::create_dir_all(folder.join("types")).unwrap();
    let path = folder.join("types/index.d.ts");
    fs::write(&path, &export.stdout).unwrap();
    fs::write(folder.join("label.ts"), r#"import type { UcModel_Entry as Item } from './types';
export function label(item: Item): string { return item.text + item.id; }
export function same(item: Item): boolean { return item.id === "0"; }
"#).unwrap();
    fs::write(folder.join("view.ts"), r#"import { type UcModel_Page as Screen } from "./types/index.js";
import { label } from "./label";
export type View = { current: Screen; history: ReadonlyArray<Screen> };
export function heading(view: View): string { return label(view.current.first); }
"#).unwrap();
    fs::write(folder.join("invalid.ts"), "import { UcModel_Entry } from './types'; export function bad(): string {return 'ignored';}").unwrap();
    fs::write(folder.join("missing.ts"), "import type { Entry } from './types'; export interface Missing { row: Entry }").unwrap();
    let scan = || {
        let output = invoke(&folder, &["migrate", ".", "--python", exe.trim()]);
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap()
    };
    let report = scan();
    let file = |name| report["files"].as_array().unwrap().iter().find(|f| f["path"] == name).unwrap();
    assert_eq!(file("label.ts")["typeImports"][0]["ucName"], "Entry", "{report}");
    assert_eq!(file("view.ts")["typeImports"][0]["path"], "types/index.d.ts");
    assert_eq!(file("invalid.ts")["status"], "native");
    assert_eq!(file("missing.ts")["status"], "native");
    assert_eq!(report["helperCount"], 1);
    assert_eq!(report["functionCount"], 3);
    let schema = report["models"].as_str().unwrap();
    assert!(schema.contains("current: Page\n    history: Array<Page>"));
    assert!(!schema.contains("ucWireDecimal"));
    let source = report["source"].as_str().unwrap_or_else(|| panic!("{report}"));
    assert!(source.contains("label(item: Entry) -> String"));
    let program = source.to_owned() + r#"fn main() {
        let page = Page(Entry(-9223372036854775808, "ID="));
        print(heading(View(page, [page])));
        print(label(Entry(9223372036854775807, "ID=")));
        print(label(Entry(0, "ID=")));
        assert(same(Entry(0, "")));
        assert(!same(Entry(-1, "")));
    }"#;
    for output in run_optimized_split(&program) {
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        assert_eq!(String::from_utf8(output.stdout).unwrap().replace("\r\n", "\n"),
                   "ID=-9223372036854775808\nID=9223372036854775807\nID=0\n");
    }
    fs::write(folder.join("types/index.ts"), "export interface Other { n: number }").unwrap();
    let ambiguous = scan();
    assert_eq!(ambiguous["functionCount"], 0);
    assert_eq!(ambiguous["helperCount"], 0);
    assert!(!ambiguous["models"].as_str().unwrap().contains("model View"));
    fs::remove_file(folder.join("types/index.ts")).unwrap();
    fs::write(&path, [export.stdout, b"// changed".to_vec()].concat()).unwrap();
    let changed = scan();
    assert_eq!(changed["functionCount"], 0);
    assert!(changed["models"].is_null());
    assert!(changed["source"].is_null());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn migrate_uc_wire_declarations_round_trip_and_reject_ambiguous_types() {
    let Some(python) = test_python::python_command() else { eprintln!("skipped migration: missing Python"); return };
    let exe = Command::new(python).args(["-I","-S","-c","import sys; print(sys.executable)"]).output().unwrap();
    let exe = String::from_utf8(exe.stdout).unwrap();
    let dir = sandbox();
    for name in ["original", "restored"] {
        assert!(invoke(&dir, &["project", "init", name]).status.success());
    }
    let root = dir.join("original");
    let restored = dir.join("restored");
    let transfer = dir.join("transfer");
    fs::create_dir(&transfer).unwrap();
    let path = transfer.join("transfer.d.ts");
    fs::write(root.join("src/main.uc"), r#"
model UcModel_Entry { id: Int; text: String; tags: Array<String>; enabled: Bool; price: Float }
model List { items: Array<UcModel_Entry>; ids: Array<Int>; first: UcModel_Entry; scores: Array<Float> }
fn main() {}
"#).unwrap();
    let export = |project: &PathBuf| {
        let output = invoke(project, &["project", "typescript-models"]);
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        String::from_utf8(output.stdout).unwrap()
    };
    let original = export(&root);
    let scan = || {
        let output = invoke(&transfer, &["migrate", ".", "--python", exe.trim()]);
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap()
    };
    fs::write(&path, original.replace('\n', "\r\n")).unwrap();
    let report = scan();
    let file = &report["files"][0];
    assert_eq!(file["wireVersion"], 1, "{report}");
    assert_eq!(file["symbols"][0]["line"], 3);
    let models = report["models"].as_str().unwrap();
    assert!(models.contains("id: Int\n    text: String\n    tags: Array<String>"));
    assert!(models.contains("items: Array<UcModel_Entry>\n    ids: Array<Int>"));
    fs::write(restored.join("src/main.uc"), format!("{models}\nfn main() {{}}")).unwrap();
    assert_eq!(export(&restored), original);
    let with_digest = |body: &str| {
        let digest = body.bytes().fold(0xcbf29ce484222325u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3));
        format!("// UC wire models v1 fnv1a64={digest:016x}\n{body}")
    };
    let body = original.split_once('\n').unwrap().1;
    for invalid in [
        original.replace(" // UC:Int", ""),
        format!("// UC wire models. Int values use signed decimal strings.\n{body}"),
        with_digest(&body.replace("string; // UC:Int", "number; // UC:Int")),
        with_digest(&body.replace("Array<UcModel_UcModel_Entry>", "Array<UcModel_Missing>")),
        with_digest(&body.replace("Array<string>", "Array<Array<string>>")),
        with_digest(&format!("{body}export const execute = run();\n")),
        with_digest(&format!("{body}{body}")),
    ] {
        assert_ne!(invalid, original);
        fs::write(&path, &invalid).unwrap();
        let report = scan();
        assert_eq!(report["files"][0]["status"], "native", "{report}");
        assert!(report["files"][0]["reason"].is_string());
        assert!(report["models"].is_null());
        assert_eq!(fs::read_to_string(&path).unwrap(), invalid);
    }
}

#[test]
fn migrate_typescript_record_modules_preserve_order_and_reject_partial_models() {
    let Some(python) = test_python::python_command() else { eprintln!("skipped migration: missing Python"); return };
    let exe = Command::new(python).args(["-I","-S","-c","import sys; print(sys.executable)"]).output().unwrap();
    let exe = String::from_utf8(exe.stdout).unwrap();
    let dir = sandbox();
    let original = r#"// export interface NotAModel { bad: unknown }
export interface Catalog {
    readonly items: ReadonlyArray<Product>
    flags: boolean[]
    current: Product
}
/* Forward reference above. */
export type Product = {
    readonly "name": string;
    tags: readonly string[],
    active: boolean;
    prices: Array<number>;
};
"#;
    fs::write(dir.join("models.ts"), original).unwrap();
    let rejected = [
        "export interface Bad { x?: string }",
        "export type Bad = { x: string | null }",
        "export interface Bad extends Catalog { x: string }",
        "export interface Bad { x: Remote }",
        "export interface Bad { x: string[][] }",
        "export interface Bad { x: number; x: string }",
        "export interface Bad { x(): string }",
        "export interface Bad { x: string } export interface Bad { y: string }",
        "export interface Bad { x: number } export function run() { return 1 }",
        "export type Bad<T> = { x: T }",
        "export interface Bad { x: string } /* unterminated",
        "export interface Bad { x: string } // hidden\u{2028}const value = 2",
        "export interface Bad { x: boolean } export type More = { value?: string }",
    ];
    for (i, code) in rejected.iter().enumerate() {
        fs::write(dir.join(format!("bad{i}.ts")), code).unwrap();
    }
    fs::write(dir.join("ambient.d.ts"), "export interface Global { x: string }").unwrap();
    let scan = || invoke(&dir, &["migrate",".","--python",exe.trim()]);
    let result = scan();
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    let report: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    let files = report["files"].as_array().unwrap();
    let model = files.iter().find(|f| f["path"] == "models.ts").unwrap();
    assert_eq!(model["status"], "schema-candidate", "{report}");
    assert_eq!(model["symbols"][0]["line"], 2);
    assert_eq!(model["symbols"][1]["kind"], "type");
    for file in files.iter().filter(|f| f["path"] != "models.ts") {
        assert_eq!(file["status"], "native", "{file}");
        if file["path"] != "ambient.d.ts" { assert!(file["reason"].is_string(), "{file}"); }
    }
    let models = report["models"].as_str().unwrap();
    assert_eq!(models.matches("model ").count(), 2);
    assert!(models.contains("items: Array<Product>\n    flags: Array<Bool>\n    current: Product"));
    assert!(models.contains("name: String\n    tags: Array<String>\n    active: Bool\n    prices: Array<Float>"));
    let source = models.to_owned() + r#"fn main() {
    let product = Product("Maple", ["leaf"], true, [2.5]);
    let catalog = Catalog([product], [true], product);
    assert(catalog.current == catalog.items[0]);
    assert(catalog.flags[0] && catalog.current.active);
    assert(catalog.items[0].prices[0] == 2.5);
    print(catalog.current.name + " " + catalog.current.tags[0]);
}"#;
    fs::write(dir.join("app.uc"), source).unwrap();
    for (target, path) in [("python","app.py"),("javascript","app.js"),("rust","app.rs")] {
        let out = invoke(&dir, &["build","app.uc","--target",target,"-o",path]);
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    }
    fs::write(dir.join("cycle.ts"), "export interface Tree { child: Tree }").unwrap();
    let invalid: serde_json::Value = serde_json::from_slice(&scan().stdout).unwrap();
    assert!(invalid["models"].is_null() && invalid["source"].is_null());
    assert!(!invalid["diagnostics"].as_array().unwrap().is_empty());
    assert_eq!(fs::read_to_string(dir.join("models.ts")).unwrap(), original);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn migrate_typescript_resolves_named_type_imports_and_propagates_missing_dependencies() {
    let Some(python) = test_python::python_command() else { eprintln!("skipped migration: missing Python"); return };
    let exe = Command::new(python).args(["-I","-S","-c","import sys; print(sys.executable)"]).output().unwrap();
    let exe = String::from_utf8(exe.stdout).unwrap();
    let dir = sandbox();
    let inputs = [
        ("models/index.ts", "// types\nexport interface Label { text: string }\nexport type Price = { amount: number }"),
        ("ui/card.ts", "import type { Label as Title, Price, } from '../models';\nexport interface Card { title: Title; price: Price }"),
        ("page.ts", "import { type Card as Tile } from \"./ui/card.js\"\nexport type Page = { cards: ReadonlyArray<Tile> }"),
        ("data.ts", "import type { Page } from './page.ts'; export interface Data { page: Page }"),
        ("one.ts", "import type { Two } from './two'; export interface One { enabled: boolean }"),
        ("two.ts", "import type { One } from './one'; export interface Two { previous: One }"),
        ("ambiguous.ts", "export type Standalone = { input: string }"),
        ("ambiguous/index.ts", "export type Inside = { output: string }"),
        ("bad.ts", "import type { Missing } from './models'; export interface Bad { value: Missing }"),
        ("down.ts", "import type { Bad } from './bad'; export type Down = { value: Bad }"),
        ("further.ts", "import type { Down } from './down'; export type Further = { value: Down }"),
        ("mismatch.ts", "import type { Inside } from './ambiguous'; export type Wrong = { value: Inside }"),
        ("outside.ts", "import type { Label } from '../models'; export interface Escape { value: Label }"),
        ("package.ts", "import type { Label } from 'models'; export interface External { value: Label }"),
        ("shadow.ts", "import type { Label as Price } from './models'; export type Price = { value: string }"),
        ("value.ts", "import { Label } from './models'; export type Runtime = { value: Label }"),
        ("broken.ts", "export interface Broken { maybe?: string }"),
        ("blocked.ts", "import type { Broken } from './broken'; export type Blocked = { value: Broken }"),
    ];
    for (name, body) in inputs {
        let path = dir.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap();
    }
    let scan = || {
        let out = invoke(&dir, &["migrate",".","--python",exe.trim()]);
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        serde_json::from_slice::<serde_json::Value>(&out.stdout).unwrap()
    };
    let report = scan();
    let files = report["files"].as_array().unwrap();
    let file = |path: &str| files.iter().find(|f| f["path"] == path).unwrap();
    assert_eq!(file("ui/card.ts")["typeImports"][0], serde_json::json!({
        "name":"Label", "local":"Title", "line":1, "path":"models/index.ts", "targetLine":2
    }));
    assert_eq!(file("page.ts")["typeImports"][0]["path"], "ui/card.ts");
    for (path, body) in &inputs[8..] {
        assert_eq!(file(path)["status"], "native", "{path}");
        assert!(file(path)["reason"].is_string(), "{path}");
        assert_eq!(fs::read_to_string(dir.join(path)).unwrap(), *body);
    }
    assert_eq!(file("bad.ts")["reason"], "L1 missing exported type Missing");
    assert_eq!(file("further.ts")["reason"], "L1 imported type Down stays native");
    let draft = report["models"].as_str().unwrap_or_else(|| panic!("{report}"));
    assert_eq!(draft.matches("model ").count(), 9);
    assert!(draft.contains("title: Label\n    price: Price"));
    assert!(draft.contains("cards: Array<Card>"));
    assert!(draft.contains("page: Page"));
    assert!(draft.contains("previous: One"));
    fs::write(dir.join("ui/card.js"), "throw new Error('must never run')").unwrap();
    let changed = scan();
    let draft = changed["models"].as_str().unwrap();
    assert!(!draft.contains("model Page ") && !draft.contains("model Data "));
    assert!(draft.contains("model Card "));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn migrate_typescript_functions_check_nested_field_types_and_keep_reference_operations_native() {
    let Some(python) = test_python::python_command() else { eprintln!("skipped migration: missing Python"); return };
    let exe = Command::new(python).args(["-I","-S","-c","import sys; print(sys.executable)"]).output().unwrap();
    let exe = String::from_utf8(exe.stdout).unwrap();
    let dir = sandbox();
    let inputs = [
        ("label.ts", r#"export interface Label { name: string; price: number }"#),
        ("card.ts", r#"import type { Label as Caption } from './label'; export interface Card { visible: boolean; label: Caption }"#),
        ("logic.ts", r#"import type { Card as Entry } from "./card";
export function display(item: Entry, prefix: string): string {
  return item.visible && item.label.price >= 2.5 ? prefix + ": " + item.label.name : "hidden";
}
export function ready(item: Entry, blocked: boolean): boolean {
  return !blocked && (item.visible || item.label.name === "sample");
}
export function eligible(n: number): boolean { return n > -1 && n <= 20 || n === 99; }
export function price(item: Entry): number { return item.label.price; }
export function different(s: string): boolean { return s !== "none"; }
"#),
        ("unsafe.ts", r#"import type { Card } from "./card";
export function same(a: Card, b: Card): boolean { return a === b; }
export function mixed(a: string, b: number): string { return a + b; }
export function sum(a: number, b: number): number { return a + b; }
export function bad(a: Card): string { return a.label.missing; }
export function truth(a: string): boolean { return !a; }
export function order(a: string, b: string): boolean { return a < b; }
export function missing(a: Remote): boolean { return true; }
export function outside(): string { return globalValue; }
export function mismatch(): string { return false; }
export function wrong(a: number): string { return a ? "yes" : "no"; }
"#),
        ("asi.ts", "export function newline(): boolean { return\ntrue; }"),
        ("script.ts", "export function invoke(): string { return run(); }"),
        ("loose.ts", "export function loose(a: number): boolean { return a == 1; }"),
        ("untyped.ts", "export function untyped(x) { return x; }"),
    ];
    for (name, body) in inputs { fs::write(dir.join(name), body).unwrap(); }
    let result = invoke(&dir, &["migrate",".","--python",exe.trim()]);
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    let report: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(report["functionCount"], 5, "{report}");
    let files = report["files"].as_array().unwrap();
    let file = |path: &str| files.iter().find(|f| f["path"] == path).unwrap();
    for (name, body) in &inputs[3..] {
        assert_eq!(file(name)["status"], "native", "{name}");
        assert_eq!(fs::read_to_string(dir.join(name)).unwrap(), *body);
    }
    assert_eq!(file("unsafe.ts")["symbols"][0]["conversion"], "coercion or reference comparison");
    assert_eq!(file("logic.ts")["symbols"][0]["line"], 2);
    let source = report["source"].as_str().unwrap_or_else(|| panic!("{report}"));
    assert!(source.contains("export fn display(item: Card, prefix: String) -> String"));
    assert!(!report["models"].as_str().unwrap().contains("export fn"));
    fs::write(dir.join("app.uc"), source.to_owned() + r#"fn main() {
    let a = Card(true, Label("Maple", 2.5));
    let b = Card(false, Label("sample", 2.49));
    print(display(a, "Name"));
    print(display(b, "Name"));
    print(ready(a, true));
    print(ready(b, false));
    print(price(a) == 2.5);
    print(different("none"));
    print(different("None"));
    for n in [-1.0, -0.5, 0.0, 20.0, 20.1, 99.0] { print(eligible(n)); }
}"#).unwrap();
    let build = invoke(&dir, &["build","app.uc","-o","app.py"]);
    assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
    let run = Command::new(python).current_dir(&dir).args(["-I","-S","app.py"]).output().unwrap();
    assert!(run.status.success());
    assert_eq!(String::from_utf8(run.stdout).unwrap().lines().collect::<Vec<_>>(),
        ["Name: Maple","hidden","false","true","true","false","true","false","true","true","true","false","true"]);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn migrate_typescript_blocks_preserve_scope_control_flow_and_initialization() {
    let Some(python) = test_python::python_command() else { eprintln!("skipped migration: missing Python"); return };
    let exe = Command::new(python).args(["-I","-S","-c","import sys; print(sys.executable)"]).output().unwrap();
    let exe = String::from_utf8(exe.stdout).unwrap();
    let dir = sandbox();
    for (name, body) in [
        ("rules.ts", r#"export interface Entry { score: number; name: string }
export const ok = (score: number): boolean => score > 0"#),
        ("ui.ts", r#"import { ok as allowed, type Entry as Row } from "./rules.ts"
export function describe(row: Row): string {
  const item: Row = row
  const label = item.name
  if (!allowed(item.score)) return "hidden"
  const premium: boolean = item.score > 10
  if (premium) {
    const label = "gold"
    if (item.score > 20) return label + "!"
  } else if (item.score === 1) {
    return "new"
  } else {
    return "standard-" + label
  }
  return label
}
export const badge = (value: number): string => {
  const active = allowed(value);
  if (active) { return value > 5 ? "A" : "B" } else return "C";
}"#),
        ("bad.ts", r#"export function missing(n: boolean): string { if (n) return "a"; }
export function early(): string { const a = b; const b = "b"; return a; }
export function duplicate(x: string): string { const x = "no"; return x; }
export function wrong(): string { const a: number = "x"; return a; }
export function dead(): string { return "a"; return "b"; }
export function leaked(x: boolean): string { if (x) { const only = "x"; } return only; }
export function before(x: string): string { if (true) { const x = x; return x; } return x; }
export function truthy(x: number): string { if (x) return "yes"; return "no"; }
export function collides(): boolean { const ok = false; return ok; }
export function wrongBranch(x: boolean): string { if (x) return "x"; else return false; }"#),
        ("mutable.ts", "export function mutate(): boolean { let b = true; b = false; return b; }"),
        ("broken.ts", "export function broken(): boolean { const b = true return b; }"),
        ("split.ts", "export function split(): boolean { if (true) return\nfalse; return true; }"),
    ] { fs::write(dir.join(name), body).unwrap(); }
    let scan = invoke(&dir, &["migrate",".","--python",exe.trim()]);
    assert!(scan.status.success(), "{}", String::from_utf8_lossy(&scan.stderr));
    let report: serde_json::Value = serde_json::from_slice(&scan.stdout).unwrap();
    assert_eq!(report["functionCount"], 3, "{report}");
    let files = report["files"].as_array().unwrap();
    let file = |path: &str| files.iter().find(|f| f["path"] == path).unwrap();
    for name in ["mutable.ts","broken.ts","split.ts"] {
        assert_eq!(file(name)["status"], "native");
    }
    let bad = &file("bad.ts")["symbols"];
    for (index, reason) in [
        "missing return path", "read before initialization of b", "duplicate local x",
        "local type mismatch for a", "unreachable statement", "unresolved local only",
        "read before initialization of x", "implicit truthiness", "local conflicts with UC function ok",
        "incompatible return type",
    ].iter().enumerate() {
        assert_eq!(bad[index]["conversion"], *reason, "{bad}");
    }
    assert_eq!(file("ui.ts")["symbols"][0]["calls"][0]["line"], 5);
    let source = report["source"].as_str().unwrap_or_else(|| panic!("{report}"));
    assert!(source.contains("let item = row;") && source.contains("ok(item.score)"));
    fs::write(dir.join("app.uc"), source.to_owned() + r#"fn main() {
    print(describe(Entry(0.0, "A")));
    print(describe(Entry(1.0, "B")));
    print(describe(Entry(5.0, "C")));
    print(describe(Entry(11.0, "D")));
    print(describe(Entry(21.0, "E")));
    print(badge(6.0));
    print(badge(5.0));
    print(badge(0.0));
}"#).unwrap();
    let build = invoke(&dir, &["build","app.uc","-o","app.py"]);
    assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
    let run = Command::new(python).current_dir(&dir).args(["-I","-S","app.py"]).output().unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(String::from_utf8(run.stdout).unwrap().lines().collect::<Vec<_>>(),
        ["hidden","new","standard-C","D","gold!","A","B","C"]);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn migrate_typescript_const_arrows_validate_separators_and_nested_branches() {
    let Some(python) = test_python::python_command() else { eprintln!("skipped migration: missing Python"); return };
    let exe = Command::new(python).args(["-I","-S","-c","import sys; print(sys.executable)"]).output().unwrap();
    let exe = String::from_utf8(exe.stdout).unwrap();
    let dir = sandbox();
    for (name, body) in [
        ("rules.ts", r#"const above = (x: number): boolean => x > 0
export const grade = (n: number): string =>
    (above(n) ? n > 10 ? "high" : "low" : n === 0 ? "zero" : "negative")
export const wrong = (x: boolean): string => x ? "yes" : false
export const truthy = (x: number): boolean => x ? true : false
export const inner = (ok: boolean): string => "prefix" + (ok ? "yes" : "no")"#),
        ("ui.ts", r#"import { grade as label } from "./rules.ts";
export const title = (n: number): string => { return "[" + label(n) + "]"; };"#),
        ("newline.ts", "export const broken = (): string /*\n*/ => 'bad'"),
        ("split.ts", "export const split = (): boolean = > true"),
        ("join.ts", "export const joined = (): boolean => true export function f(): boolean { return false }"),
        ("side.ts", "export const side = (): boolean => { run(); return true }"),
        ("mutable.ts", "export let changed = (): boolean => false"),
        ("untyped.ts", "export const infer = (x: number) => x"),
        ("asi.ts", "export const asi = (): boolean => { return\ntrue }"),
    ] { fs::write(dir.join(name), body).unwrap(); }
    let scan = invoke(&dir, &["migrate",".","--python",exe.trim()]);
    assert!(scan.status.success(), "{}", String::from_utf8_lossy(&scan.stderr));
    let report: serde_json::Value = serde_json::from_slice(&scan.stdout).unwrap();
    assert_eq!(report["functionCount"], 3, "{report}");
    let files = report["files"].as_array().unwrap();
    let file = |path: &str| files.iter().find(|f| f["path"] == path).unwrap();
    for name in ["newline","split","join","side","mutable","untyped","asi"] {
        assert_eq!(file(&format!("{name}.ts"))["status"], "native", "{name}");
    }
    let rules = &file("rules.ts")["symbols"];
    assert_eq!(rules[2]["conversion"], "incompatible return type");
    assert_eq!(rules[3]["conversion"], "implicit truthiness");
    assert_eq!(rules[4]["conversion"], "conditional requires a return position");
    assert_eq!(file("ui.ts")["symbols"][0]["calls"][0]["targetLine"], 2);
    let source = report["source"].as_str().unwrap_or_else(|| panic!("{report}"));
    assert!(source.contains("export fn grade") && !source.contains("export fn above"));
    fs::write(dir.join("app.uc"), source.to_owned() + r#"fn main() {
    print(title(11.0));
    print(title(10.0));
    print(title(0.0));
    print(title(-1.0));
}"#).unwrap();
    let build = invoke(&dir, &["build","app.uc","-o","app.py"]);
    assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
    let run = Command::new(python).current_dir(&dir).args(["-I","-S","app.py"]).output().unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(String::from_utf8(run.stdout).unwrap().lines().collect::<Vec<_>>(),
        ["[high]","[low]","[zero]","[negative]"]);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn migrate_typescript_calls_preserve_aliases_private_helpers_and_dependency_rejections() {
    let Some(python) = test_python::python_command() else { eprintln!("skipped migration: missing Python"); return };
    let exe = Command::new(python).args(["-I","-S","-c","import sys; print(sys.executable)"]).output().unwrap();
    let exe = String::from_utf8(exe.stdout).unwrap();
    let dir = sandbox();
    let inputs = [
        ("models.ts", r#"export interface Label { name: string; score: number }"#),
        ("rules.ts", r#"import type { Label } from "./models";
export function allowed(row: Label, floor: number): boolean {
  return positive(row.score) && row.score >= floor;
}
function positive(value: number): boolean { return value > 0; }
export function decorate(text: string): string { return "[" + text + "]"; }"#),
        ("ui.ts", r#"import { allowed as accept, decorate } from "./rules.ts";
import type { Label as Item } from "./models";
export function describe(row: Item): string {
  return accept(row, 2.5) ? decorate(row.name) : "hidden";
}
export function both(row: Item): string { return decorate(describe(row)); }"#),
        ("extra.ts", r#"function positive(text: string): string { return "other-" + text; }
export function other(text: string): string { return positive(text); }"#),
        ("bad.ts", r#"import type { Label } from './models';
import { allowed as accept } from './rules.ts';
export function invalid(value: number): number { return value + 1; }
export function dependent(value: number): number { return invalid(value); }
export function indirect(value: number): number { return dependent(value); }
export function wrong(row: Label): boolean { return accept(row, "wrong"); }
export function fewer(row: Label): boolean { return accept(row); }
export function shadow(accept: boolean, row: Label): boolean { return accept(row, 2); }
export function cycleA(): boolean { return cycleB(); }
export function cycleB(): boolean { return cycleA(); }
export function global(): boolean { return unknownCall(); }
export function independent(value: boolean): boolean { return !value; }"#),
        ("private.ts", r#"import { positive } from './rules.ts'; export function leak(): boolean { return positive(0); }"#),
        ("mixed.ts", r#"import { type Label as Model } from "./models.ts";
import { allowed } from "./rules.ts";
export function checkRow(item: Model): boolean { return allowed(item, 0); }"#),
    ];
    for (name, body) in inputs { fs::write(dir.join(name), body).unwrap(); }
    let scan = || invoke(&dir, &["migrate",".","--python",exe.trim()]);
    let result = scan();
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    assert_eq!(scan().stdout, result.stdout);
    let report: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(report["functionCount"], 9, "{report}");
    let files = report["files"].as_array().unwrap();
    let file = |path: &str| files.iter().find(|f| f["path"] == path).unwrap();
    assert_eq!(file("ui.ts")["symbols"][0]["calls"][0],serde_json::json!({
        "name":"allowed", "local":"accept", "line":4, "path":"rules.ts", "targetLine":2
    }));
    assert_ne!(file("extra.ts")["symbols"][0]["ucName"],file("rules.ts")["symbols"][1]["ucName"]);
    assert_eq!(file("private.ts")["status"],"native");
    let bad = file("bad.ts")["symbols"].as_array().unwrap();
    assert_eq!(bad[1]["conversion"], "callee stays native: invalid");
    assert_eq!(bad[2]["conversion"], "callee stays native: dependent");
    assert_eq!(bad[3]["conversion"], "argument type mismatch for accept");
    assert_eq!(bad[4]["conversion"], "argument count mismatch for accept");
    assert_eq!(bad[5]["conversion"], "parameter shadows call target accept");
    assert_eq!(bad[6]["conversion"], "recursive or deep call chain");
    assert_eq!(bad[7]["conversion"], "recursive or deep call chain");
    assert_eq!(bad[8]["conversion"], "unresolved function unknownCall");
    let source = report["source"].as_str().unwrap_or_else(|| panic!("{report}"));
    assert!(source.contains("allowed(row, 2.5)") && source.contains("decorate(describe(row))"));
    assert!(!source.contains("fn invalid(") && !source.contains("fn indirect("));
    fs::write(dir.join("app.uc"), source.to_owned() + r#"fn main() {
    let a = Label("Maple", 2.5);
    let b = Label("Oak", 0.0);
    print(describe(a));
    print(both(b));
    print(other("test"));
    print(independent(false));
    print(checkRow(a));
    print(checkRow(b));
}"#).unwrap();
    let build = invoke(&dir, &["build","app.uc","-o","app.py"]);
    assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
    let run = Command::new(python).current_dir(&dir).args(["-I","-S","app.py"]).output().unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(String::from_utf8(run.stdout).unwrap().lines().collect::<Vec<_>>(),
        ["[Maple]","[hidden]","other-test","true","true","false"]);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn plugin_lints_saved_targets_without_writing_and_can_gate_ci() {
    let root = sandbox();
    fs::create_dir(root.join("src")).unwrap();
    fs::write(root.join("uc.project"), "UC-PROJECT 5\ntarget=python\ntargets=python,javascript,rust\nsourceRoot=src\noutput=build\nsplit=function\n").unwrap();
    fs::write(root.join("src/main.uc"), "fn main() {}\n").unwrap();
    fs::write(root.join("src/helper.uc"), "\nfn tmpWork() {}").unwrap();
    let init = ["plugin","init","style"];
    assert!(invoke(&root,&init).status.success());
    assert!(!invoke(&root,&init).status.success());
    let path = "style.ucplugin.json";
    let out = invoke(&root,&["plugin","test",path]);
    assert!(out.status.success(), "{}",String::from_utf8_lossy(&out.stderr));
    let out = invoke(&root,&["plugin","lint",path]);
    assert!(out.status.success(), "{}",String::from_utf8_lossy(&out.stderr));
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["total"],3);
    for f in report["findings"].as_array().unwrap() {
        assert_eq!(f["line"],2);
        assert_eq!(f["source"],"src/helper.uc");
        assert_eq!(f["symbol"],"tmpWork");
    }
    assert_eq!(invoke(&root,&["plugin","lint",path,"uc.project","--deny-warnings"]).status.code(),Some(1));
    fs::write(root.join("src/helper.uc"), "fn broken(").unwrap();
    let failed = invoke(&root,&["plugin","lint",path]);
    assert!(!failed.status.success() && failed.stdout.is_empty());
    assert!(!root.join("build").exists());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn plugin_rejects_bad_contracts_and_missing_coverage() {
    let root = sandbox();
    assert!(!invoke(&root,&["plugin","init","../escape"]).status.success());
    let template = include_str!("../src/team-lint.ucplugin.json");
    for invalid in [
        template.replace("\"permissions\": []", "\"permissions\": [\"network\"]"),
        template.replace("\"api\": 1", "\"api\": 2"),
        template.replace("\"lint\": [", "\"script\": \"run\", \"lint\": ["),
        template.replace("function-prefix","execute"),
        template.replace("temp-name:tmpWork","wrong"),
        template.replace("tmpWork","realWork").replace("\"temp-name:realWork\"",""),
        " ".repeat(65537),
    ] {
        fs::write(root.join("bad.json"),invalid).unwrap();
        assert_eq!(invoke(&root,&["plugin","test","bad.json"]).status.code(),Some(2));
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn direct_run_executes_without_a_target_runtime_or_file_writes() {
    let root = sandbox();
    for (name, expected) in [
        ("hello", "Hello, LeafyPaw\nHello, LeafyPaw\n"),
        ("models", "title\nleft\nright\nMaple leaf\n7\n9\ntitle\nM\n"),
        ("array_equality", "left\nright\nok\n"),
        ("loop_control", "1\n3\n4\n11\n13\n31\n33\n"),
        ("string_iteration", "A\n🌱\ne\n\u{301}\ntrue\n"),
        ("unicode_index", "true\ntrue\ntrue\n1\n"),
        ("unicode_length", "3\n2\n3\n"),
        ("assertions", "Checks passed\n"),
        ("arrays", "Fern\n3\n0\n"),
        ("array_iteration","8\n13\n21\n"),
        ("api_models", "Maple\n"),
        ("api", "Hello, UC\n"),
    ] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples").join(format!("{name}.uc"));
        fs::copy(path, root.join("sample.uc")).unwrap();
        let before = snapshot_tree(&root);
        let out = Command::new(env!("CARGO_BIN_EXE_uc")).current_dir(&root)
            .env("PATH","").args(["run","sample.uc"]).output().unwrap();
        assert!(out.status.success(), "{name}: {}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(String::from_utf8(out.stdout).unwrap().replace("\r\n","\n"),expected,"{name}");
        assert_eq!(snapshot_tree(&root),before);
    }
}

#[test]
fn direct_run_preserves_order_scopes_and_numeric_semantics() {
    let root = sandbox();
    fs::write(root.join("main.uc"),r#"
fn trace(n: Int) -> Int { print(n); return n; }
fn factorial(n: Int) -> Int { if (n <= 1) { return 1; } return n * factorial(n - 1); }
fn main() {
    assert(true || trace(99) == 1);
    assert(!(false && trace(98) == 2));
    print(trace(3) - trace(1));
    print(factorial(5));
    print(-7 / 3);
    print(-7 % 3);
    print(-0.0);
    print(1.0e-7);
    print(1.0e21);
    print(-7.5 % 3.0);
    let initial = [1, 2];
    let full = arrayAppend(initial, 3);
    print(length(initial));
    print(full[2]);
    for value in full { if (value == 2) { return; } print(value); }
}"#).unwrap();
    let out = invoke(&root,&["run","main.uc"]);
    assert!(out.status.success(),"{}",String::from_utf8_lossy(&out.stderr));
    assert_eq!(String::from_utf8(out.stdout).unwrap().replace("\r\n","\n"),
        "3\n1\n2\n120\n-2\n-1\n-0\n1e-7\n1e+21\n-1.5\n2\n3\n1\n");
}

#[test]
fn direct_run_checks_projects_and_localizes_runtime_failures() {
    let root = sandbox();
    fs::create_dir(root.join("src")).unwrap();
    fs::write(root.join("uc.project"),"UC-PROJECT 5\ntarget=python\ntargets=python,rust\nsourceRoot=src\noutput=build\nsplit=function\n").unwrap();
    fs::write(root.join("src/main.uc"),"import \"src/lib.uc\";\nfn main() { greet(); }\n").unwrap();
    fs::write(root.join("src/lib.uc"),"@target(python) export fn greet() { print(1); }\r\n@target(rust) export fn greet() { print(2); }\r\n@test fn broken() {\r\n    assert(false, \"here\");\r\n}\r\n").unwrap();
    let before = snapshot_tree(&root);
    for (target,text) in [("python","1"),("rust","2")] {
        let out = invoke(&root,&["run","uc.project","--target",target]);
        assert!(out.status.success(),"{}",String::from_utf8_lossy(&out.stderr));
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(),text);
    }
    let out = invoke(&root,&["run","uc.project","--test","broken"]);
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("src/lib.uc:4:5:") && err.contains("UC assertion failed: here"),"{err}");
    assert!(out.stdout.is_empty());
    for tail in [["--target","javascript"],["--test","greet"],["--steps","0"],["-o","out.py"]] {
        assert_eq!(invoke(&root,&["run","uc.project",tail[0],tail[1]]).status.code(),Some(2));
    }
    assert_eq!(snapshot_tree(&root),before);
}

#[test]
fn direct_run_rejects_errors_before_execution_and_traps_at_the_source() {
    let root = sandbox();
    for (body,expected) in [
        ("print(0); missing();","UC20"),
        ("print(9223372036854775807 + 1);","Int overflow"),
        ("print(1 / 0);","invalid division"),
        ("print(2 % 0);","invalid remainder"),
        ("print(2.0 / -0.0);","Float division by zero"),
        ("print(1.0e308 * 10.0);","not finite"),
        ("print(\"🌱\"[1]);","index out of bounds"),
        ("let a = [1]; print(a[-1]);","index out of bounds"),
        ("while (true) {}","step limit"),
    ] {
        fs::write(root.join("a.uc"),format!("fn main() {{\n{body}\n}}")).unwrap();
        let out = invoke(&root,&["run","a.uc","--steps","1000"]);
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(out.stdout.is_empty() && out.status.code() == Some(1) &&
            error.contains(expected) && error.contains("a.uc:2:"),"{body}: {error}");
    }
    fs::write(root.join("a.uc"),"fn recurse() { recurse(); } fn main() { recurse(); }").unwrap();
    let out = invoke(&root,&["run","a.uc"]);
    assert!(String::from_utf8_lossy(&out.stderr).contains("depth limit"),"{out:?}");
    fs::write(root.join("a.uc"),include_str!("../../../examples/database.uc")).unwrap();
    let out = invoke(&root,&["run","a.uc"]);
    assert!(out.stdout.is_empty() && String::from_utf8_lossy(&out.stderr).contains("database adapter"));
}

#[test]
fn direct_run_matches_all_generated_runtimes() {
    let source = r#"
model Item { id: Int }
fn main() {
    let values = arrayAppend([Item(1)], Item(2));
    print(values == [Item(1),Item(2)]);
    for item in values { print(item.id); }
    print(-0.0);
    print(1.0e21);
    print(-3.5 % 2.0);
    print("🌱"[0]);
    print(9223372036854775807 / 3);
}
"#;
    let root = sandbox();
    fs::write(root.join("main.uc"),source).unwrap();
    let direct = invoke(&root,&["run","main.uc"]);
    assert!(direct.status.success(),"{}",String::from_utf8_lossy(&direct.stderr));
    for output in run_optimized_split(source) {
        assert!(output.status.success(),"{}",String::from_utf8_lossy(&output.stderr));
        assert_eq!(String::from_utf8_lossy(&output.stdout).replace("\r\n","\n"),
                   String::from_utf8_lossy(&direct.stdout).replace("\r\n","\n"));
    }
}
