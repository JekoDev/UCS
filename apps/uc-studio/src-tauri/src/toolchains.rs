use std::{
    env, fs, io::Read, path::{Path, PathBuf}, process::{Command, Stdio},
    sync::mpsc, thread, time::{Duration, Instant},
};
use serde::Serialize;
use tauri::State;
use super::{native::Job, StudioState};

struct Tool {
    id: &'static str,
    names: &'static [&'static str],
    minimum: [u32; 3],
    args: &'static [&'static str],
    prefix: &'static str,
}

const TOOLS: [Tool; 3] = [
    Tool {
        id: "python", names: &["python3", "python"], minimum: [3, 12, 0],
        args: &["-I", "-S", "-c", "import sys; print(sys.implementation.name, sys.version.split()[0])"],
        prefix: "cpython ",
    },
    Tool { id: "javascript", names: &["node"], minimum: [24, 0, 0], args: &["--version"], prefix: "v" },
    Tool { id: "rust", names: &["rustc"], minimum: [1, 85, 0], args: &["--version"], prefix: "rustc " },
];

#[derive(Serialize)]
pub(crate) struct Candidate {
    target: &'static str,
    minimum: [u32; 3],
    paths: Vec<PathBuf>,
}

#[derive(Serialize, Debug)]
pub(crate) struct Version {
    version: String,
    supported: bool,
}

fn candidates(tool: &Tool, dirs: &[PathBuf], workspace: Option<&Path>) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for dir in dirs {
        if !dir.is_absolute() || dir.components().any(|c| c.as_os_str().eq_ignore_ascii_case("WindowsApps")) {
            continue;
        }
        for name in tool.names {
            let path = dir.join(format!("{name}{}", env::consts::EXE_SUFFIX));
            let Ok(metadata) = fs::metadata(&path) else { continue };
            if !metadata.is_file() { continue; }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if metadata.permissions().mode() & 0o111 == 0 { continue; }
            }
            let Ok(resolved) = path.canonicalize() else { continue };
            if workspace.is_some_and(|root| resolved.starts_with(root)
                || dir.canonicalize().is_ok_and(|parent| parent.starts_with(root))) {
                continue;
            }
            // Retain the launcher name for rustup shims and virtual environments.
            if !paths.contains(&path) { paths.push(path); }
        }
    }
    paths
}

fn inventory(state: &StudioState) -> Result<Vec<Candidate>, String> {
    let root = state.workspace.lock().map_err(|_| "Workspace unavailable")?.clone();
    let root = root.map(fs::canonicalize).transpose().map_err(|_| "Cannot verify the open workspace")?;
    let dirs = env::split_paths(&env::var_os("PATH").unwrap_or_default()).collect::<Vec<_>>();
    Ok(TOOLS.iter().map(|tool| Candidate {
        target: tool.id, minimum: tool.minimum, paths: candidates(tool, &dirs, root.as_deref()),
    }).collect())
}

#[tauri::command(async)]
pub(crate) fn find_toolchains(state: State<'_, StudioState>) -> Result<Vec<Candidate>, String> {
    inventory(&state)
}

fn parse_version(tool: &Tool, text: &str) -> Result<Version, String> {
    let version = text.trim().strip_prefix(tool.prefix).and_then(|s| s.split_whitespace().next())
        .ok_or("Unexpected version response. Check the selected executable.")?;
    let numbers: [u32; 3] = version.split('.').map(str::parse).collect::<Result<Vec<_>, _>>()
        .map_err(|_| "Expected a stable version. Preview releases are unverified.")?
        .try_into().map_err(|_| "Expected a three-part version number.")?;
    Ok(Version { version: version.into(), supported: numbers >= tool.minimum })
}

pub(super) fn tool_command(path: &Path) -> Result<Command, String> {
    let mut command = Command::new(path);
    command.current_dir(path.parent().ok_or("Invalid executable path")?)
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .env_remove("NODE_OPTIONS").env_remove("NODE_PATH").env_remove("RUSTC_WRAPPER")
        .env("RUSTUP_AUTO_INSTALL", "0");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    Ok(command)
}

fn probe(tool: &Tool, path: &Path, job: &Job) -> Result<Version, String> {
    job.check()?;
    let mut child = tool_command(path)?.args(tool.args).stdout(Stdio::piped())
        .spawn().map_err(|e| format!("Cannot start version check: {e}"))?;
    let stdout = child.stdout.take().ok_or("Cannot read version output")?;
    let (send, receive) = mpsc::channel();
    thread::spawn(move || {
        let mut output = String::new();
        let _ = send.send(stdout.take(4097).read_to_string(&mut output).map(|_| output));
    });
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Err(error) = job.check() {
            let _ = child.kill();
            child.wait().map_err(|e| format!("Cannot confirm version checker exit: {e}"))?;
            return Err(error);
        }
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) => return Err("Version check failed. Verify the installation.".into()),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Version check timed out or stopped responding.".into());
            }
        }
    }
    let output = loop {
        job.check()?;
        let remaining = deadline.saturating_duration_since(Instant::now());
        match receive.recv_timeout(remaining.min(Duration::from_millis(20))) {
            Ok(result) => break result.map_err(|_| "Invalid version output")?,
            Err(mpsc::RecvTimeoutError::Timeout) if !remaining.is_zero() => continue,
            Err(_) => return Err("Version output timed out".into()),
        }
    };
    if output.len() > 4096 { return Err("Unexpectedly long version response".into()); }
    parse_version(tool, &output)
}

pub(super) fn selected_tool(state: &StudioState, target: &str, path: &Path) -> Result<PathBuf, String> {
    inventory(state)?.into_iter().find(|c| c.target == target)
        .and_then(|c| c.paths.into_iter().find(|p| p == path))
        .ok_or_else(|| "Tool location changed. Scan again.".into())
}

#[tauri::command(async)]
pub(crate) fn check_tool_version(state: State<'_, StudioState>, target: String, path: PathBuf, ticket: u64) -> Result<Version, String> {
    let job = state.validations.job(&target, ticket)?;
    let tool = TOOLS.iter().find(|t| t.id == target).ok_or("Unknown toolchain")?;
    let selected = selected_tool(&state, &target, &path)?;
    probe(tool, &selected, &job)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_compared_numerically_and_require_the_correct_tool() {
        for (i, old, minimum) in [
            (0, "cpython 3.9.20", "cpython 3.12.0\r\n"),
            (1, "v23.11.0", "v24.0.0"),
            (2, "rustc 1.84.1 (hash)", "rustc 1.85.0 (hash date)"),
        ] {
            assert!(!parse_version(&TOOLS[i], old).unwrap().supported);
            assert!(parse_version(&TOOLS[i], minimum).unwrap().supported);
        }
        assert!(parse_version(&TOOLS[0], "pypy 3.12.0").is_err());
        assert!(parse_version(&TOOLS[2], "rustc 1.90.0-nightly").is_err());
        assert!(parse_version(&TOOLS[1], "v24").is_err());
    }

    #[test]
    #[ignore = "runs an explicitly selected local Python interpreter"]
    fn stopping_version_probe_interrupts_a_slow_process() {
        let jobs = super::super::native::Validations::default();
        let ticket = jobs.begin("python").unwrap();
        let job = jobs.job("python", ticket).unwrap();
        let path = PathBuf::from(env::var_os("UC_TEST_PYTHON").unwrap());
        let slow = Tool {
            args: &["-I", "-S", "-c", "import time; time.sleep(20)"],
            ..TOOLS[0]
        };
        let started = Instant::now();
        thread::scope(|scope| {
            scope.spawn(|| {
                thread::sleep(Duration::from_millis(150));
                assert!(jobs.cancel("python", ticket).unwrap());
            });
            let result = probe(&slow, &path, &job);
            assert!(result.unwrap_err().contains("cancelled"));
        });
        assert!(started.elapsed() < Duration::from_secs(4));
        assert!(jobs.job("python", ticket).is_err());
    }

    #[test]
    #[ignore = "runs the three explicitly selected local executables"]
    fn installed_toolchain_versions() {
        let inventory = inventory(&StudioState::default()).unwrap();
        for (tool, row) in TOOLS.iter().zip(inventory) {
            let key = format!("UC_TEST_{}", tool.id.to_ascii_uppercase());
            let path = PathBuf::from(env::var_os(&key).expect("set the three UC_TEST_* executable paths"));
            assert!(row.paths.contains(&path), "{key} is not in the discovered paths");
            let jobs = super::super::native::Validations::default();
            let ticket = jobs.begin(tool.id).unwrap();
            let job = jobs.job(tool.id, ticket).unwrap();
            let result = probe(tool, &path, &job).unwrap();
            println!("{} {} supported={}", row.target, result.version, result.supported);
            assert!(result.supported, "{key} is below the supported minimum: {}", result.version);
        }
    }

    #[test]
    fn discovery_excludes_workspace_relative_paths_and_duplicates() {
        let tool = &TOOLS[1];
        let dir = env::temp_dir().join(format!("uc-toolchain-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join(format!("node{}", env::consts::EXE_SUFFIX));
        fs::write(&path, "never executed").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        }
        let dirs = [PathBuf::from("."), dir.clone(), dir.clone()];
        assert_eq!(candidates(tool, &dirs, None), vec![path.clone()]);
        assert!(candidates(tool, &dirs, Some(&dir.canonicalize().unwrap())).is_empty());
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
