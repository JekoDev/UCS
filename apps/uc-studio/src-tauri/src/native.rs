use std::{
    collections::HashMap, env, fs, io::{Read, Write}, path::{Component, Path, PathBuf},
    process::Stdio, sync::mpsc, thread, time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use serde::Serialize;
use tauri::State;
use uc_core::{Target, SourceUnit};
use super::{StudioState, current_workspace, load_editor_sources, source_metadata, toolchains};
use std::sync::atomic::{AtomicU64, Ordering};

const CANCELLED: &str = "Native validation cancelled.";

#[derive(Default)]
pub(super) struct Validations {
    python: AtomicU64,
    javascript: AtomicU64,
    rust: AtomicU64,
}

impl Validations {
    pub(super) fn job(&self, target: &str, ticket: u64) -> Result<Job<'_>, String> {
        let job = Job { slot: self.slot(target)?, ticket };
        job.check()?;
        Ok(job)
    }

    fn slot(&self, target: &str) -> Result<&AtomicU64, String> {
        match target {
            "python" => Ok(&self.python),
            "javascript" => Ok(&self.javascript),
            "rust" => Ok(&self.rust),
            _ => Err("Unknown validation target".into()),
        }
    }

    pub(super) fn begin(&self, target: &str) -> Result<u64, String> {
        Ok(self.slot(target)?.fetch_add(1, Ordering::SeqCst) + 1)
    }

    pub(super) fn cancel(&self, target: &str, ticket: u64) -> Result<bool, String> {
        Ok(self.slot(target)?.compare_exchange(ticket, ticket.wrapping_add(1),
            Ordering::SeqCst, Ordering::SeqCst).is_ok())
    }
}

// Reserve before dispatching blocking work so even cancellation during IPC is observed.
#[tauri::command]
pub(crate) fn begin_validation(state: State<'_, StudioState>, target: String) -> Result<u64, String> {
    state.validations.begin(&target)
}

#[tauri::command]
pub(crate) fn cancel_validation(state: State<'_, StudioState>, target: String, ticket: u64) -> Result<bool, String> {
    state.validations.cancel(&target, ticket)
}

pub(super) struct Job<'a> {
    slot: &'a AtomicU64,
    ticket: u64,
}

impl Job<'_> {
    pub(super) fn check(&self) -> Result<(), String> {
        if self.ticket == 0 || self.slot.load(Ordering::SeqCst) != self.ticket {
            Err(CANCELLED.into())
        } else { Ok(()) }
    }
}

struct Scratch(PathBuf);

impl Scratch {
    fn create() -> Result<Self, String> {
        let nonce = SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_| "Clock unavailable")?.as_nanos();
        let dir = env::temp_dir().join(format!("uc-validation-{}-{nonce}", std::process::id()));
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            fs::DirBuilder::new().mode(0o700).create(&dir)
                .map_err(|e| format!("Cannot create validation directory: {e}"))?;
        }
        #[cfg(not(unix))]
        fs::create_dir(&dir).map_err(|e| format!("Cannot create validation directory: {e}"))?;
        Ok(Self(dir))
    }

    fn stage(&self, name: &str, text: &str) -> Result<PathBuf, String> {
        let path = Path::new(name);
        if name.is_empty() || name.contains([':', '\\']) || path.components().any(|c| !matches!(c, Component::Normal(_))) {
            return Err("Invalid generated validation path".into());
        }
        let file = self.0.join(path);
        fs::create_dir_all(file.parent().ok_or("Missing validation directory")?)
            .and_then(|_| fs::File::create_new(&file))
            .and_then(|mut out| out.write_all(text.as_bytes()))
            .map_err(|e| format!("Cannot stage {name}: {e}"))?;
        Ok(file)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
}

#[derive(Serialize, Debug)]
pub(crate) struct Report {
    success: bool,
    count: usize,
    detail: String,
    #[serde(skip)]
    generated: Option<(String, usize)>,
    origin: Option<serde_json::Value>,
}

fn generate(sources: &[SourceUnit], target: Target, split: bool) -> Result<uc_core::source_map::MappedOutput<'_>, String> {
    uc_core::source_map::compile(sources, target, split).map_err(|diagnostics| {
        let Some(entry) = diagnostics.iter().find(|d| d.diagnostic.severity == uc_core::diagnostic::Severity::Error) else {
            return "No generated files to check".to_owned();
        };
        let d = &entry.diagnostic;
        format!("{}:{}:{} {} {}", entry.path, d.span.start.line, d.span.start.column, d.code, d.message)
    })
}

// Only the first primary location can describe the error displayed by this check.
// Match a path inside this job's private directory, never a basename from stderr.
fn checker_position(target: Target, root: &Path, detail: &str) -> Option<(String, usize)> {
    let (path, line) = match target {
        Target::Python => {
            let frame = detail.lines().map(str::trim_start)
                .filter_map(|line| line.strip_prefix("File \""))
                .find(|line| !line.starts_with("<string>\""))?;
            let (path, rest) = frame.rsplit_once("\", line ")?;
            (path, rest.split(',').next()?)
        }
        Target::JavaScript => detail.lines().next()?.rsplit_once(':')?,
        Target::Rust => {
            let frame = detail.lines().find_map(|line| line.trim_start().strip_prefix("--> "))?;
            let (location, column) = frame.rsplit_once(':')?;
            column.parse::<usize>().ok()?;
            location.rsplit_once(':')?
        }
    };
    let relative = Path::new(path).strip_prefix(root).ok()?;
    if relative.components().any(|c| !matches!(c, Component::Normal(_))) { return None; }
    let number = line.parse::<usize>().ok()?;
    (number > 0).then(|| (uc_project::manifest_path_string(relative), number))
}

fn mapped_origin(output: &uc_core::source_map::MappedOutput<'_>, sources: &[SourceUnit], report: &Report) -> Option<serde_json::Value> {
    let (path, line) = report.generated.as_ref()?;
    super::statement_location(output, sources, path, *line)
}

fn check_file(tool: &Path, target: Target, file: &Path, deadline: Instant, job: &Job) -> Result<Option<String>, String> {
    let mut cmd = toolchains::tool_command(tool)?;
    match target {
        Target::Python => cmd.args(["-I", "-S", "-c",
            "import sys; p=sys.argv[1]; compile(open(p,'rb').read(),p,'exec',dont_inherit=True)"]).arg(file),
        Target::JavaScript => cmd.arg("--check").arg(file),
        Target::Rust => cmd.args(["--edition=2021", "--emit=metadata", "--color=never", "-Awarnings"])
            .arg(file).arg("-o").arg(file.with_extension("rmeta")),
    };
    job.check()?;
    let child = cmd.stderr(Stdio::piped()).spawn().map_err(|e| format!("Cannot start native check: {e}"))?;
    wait_checker(child, deadline, job)
}

fn wait_checker(mut child: std::process::Child, deadline: Instant, job: &Job) -> Result<Option<String>, String> {
    let mut stream = child.stderr.take().ok_or("Native diagnostics unavailable")?;
    let (send, receive) = mpsc::channel();
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let mut buffer = [0; 4096];
        while let Ok(n) = stream.read(&mut buffer) {
            if n == 0 { break; }
            bytes.extend_from_slice(&buffer[..n.min(16384 - bytes.len())]);
        }
        let _ = send.send(String::from_utf8_lossy(&bytes).into_owned());
    });
    loop {
        if let Err(error) = job.check() {
            let _ = child.kill();
            child.wait().map_err(|e| format!("Cannot confirm checker exit: {e}"))?;
            return Err(error);
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                if status.success() { return Ok(None); }
                let detail = receive.recv_timeout(Duration::from_secs(1)).unwrap_or_default();
                return Ok(Some(if detail.is_empty() { format!("Native checker exited with {status}") } else { detail }));
            }
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(15)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Native validation timed out or stopped responding".into());
            }
        }
    }
}

fn validate(tool: &Path, target: Target, files: &[(String, String)], job: &Job) -> Result<Report, String> {
    job.check()?;
    let scratch = Scratch::create()?;
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut checks = Vec::new();
    for (name, contents) in files {
        job.check()?;
        let path = scratch.stage(name, contents)?;
        if target != Target::Rust || name == "main.rs" { checks.push((name, path)); }
    }
    if checks.is_empty() { return Err("Missing generated entry point".into()); }
    for (name, file) in checks {
        if Instant::now() >= deadline { return Err("Native validation timed out".into()); }
        if let Some(error) = check_file(tool, target, &file, deadline, job)? {
            let detail = error.replace(&format!("{}{}", scratch.0.display(), std::path::MAIN_SEPARATOR), "");
            let generated = checker_position(target, &scratch.0, &error);
            return Ok(Report { success: false, count: files.len(), detail: format!("{name}\n{detail}"), generated, origin: None });
        }
    }
    job.check()?;
    Ok(Report { success: true, count: files.len(), detail: String::new(), generated: None, origin: None })
}

#[tauri::command(async)]
pub(crate) fn validate_generated(
    ticket: u64,
    state: State<'_, StudioState>, target: String, path: PathBuf, overrides: HashMap<String, String>,
) -> Result<Report, String> {
    let job = state.validations.job(&target, ticket)?;
    let root = current_workspace(&state)?;
    let project = source_metadata(&root)?;
    job.check()?;
    if !project.config.targets.iter().any(|configured| configured.name() == target) {
        return Err("Target is no longer configured. Refresh the project.".into());
    }
    let tool = toolchains::selected_tool(&state, &target, &path)?;
    let target = Target::parse(&target).ok_or("Unknown target")?;
    let sources = load_editor_sources(&root, project.source_paths(), overrides)?;
    job.check()?;
    let output = generate(&sources, target, project.config.split == uc_project::SplitMode::Function)?;
    let mut report = validate(&tool, target, output.files(), &job)?;
    report.origin = mapped_origin(&output, &sources, &report);
    Ok(report)
}

#[tauri::command]
pub(crate) fn begin_test(state: State<'_, StudioState>, target: String) -> Result<u64, String> {
    state.test_runs.begin(&target)
}

#[tauri::command]
pub(crate) fn cancel_test(state: State<'_, StudioState>, target: String, ticket: u64) -> Result<bool, String> {
    state.test_runs.cancel(&target, ticket)
}

#[derive(Debug, Serialize)]
pub(crate) struct TestResult {
    #[serde(skip)]
    failure_line: Option<usize>,
    origin: Option<serde_json::Value>,
    passed: bool,
    elapsed_ms: u64,
    stdout: String,
    stderr: String,
    status: String,
}

// Keep draining both pipes after the display limit so verbose tests cannot
// block on a full pipe or grow the retained output without bound.
fn capture(mut pipe: impl Read + Send + 'static) -> mpsc::Receiver<String> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        const LIMIT: usize = 32768;
        let mut bytes = Vec::new();
        let mut buf = [0; 4096];
        let mut truncated = false;
        while let Ok(n) = pipe.read(&mut buf) {
            if n == 0 { break; }
            let take = n.min(LIMIT - bytes.len());
            bytes.extend_from_slice(&buf[..take]);
            truncated |= take != n;
        }
        let mut text = String::from_utf8_lossy(&bytes).into_owned();
        if truncated { text.push_str("\n[output truncated]"); }
        let _ = tx.send(text);
    });
    rx
}

// Accept only frames in this run's staged script. Never use a diagnostic as
// a path to open. Match the innermost UC caller of the assertion helper.
fn assertion_line(target: Target, root: &Path, stderr: &str) -> Option<usize> {
    fn positive(value: &str) -> Option<usize> {
        value.parse::<usize>().ok().filter(|n| *n > 0)
    }
    let file = root.join(match target {
        Target::Python => "case.py", Target::JavaScript => "case.cjs", Target::Rust => "case.rs",
    });
    let path = file.to_str()?;
    let frame = |value: &str| {
        let (line, column) = value.strip_prefix(path)?.strip_prefix(':')?.split_once(':')?;
        positive(column)?;
        positive(line)
    };
    match target {
        Target::Python => {
            let prefix = format!("  File \"{path}\", line ");
            let mut caller = None;
            let mut helper = false;
            for line in stderr.lines() {
                if line.starts_with("AssertionError: UC assertion failed") {
                    return helper.then_some(caller).flatten();
                }
                if !line.starts_with("  File ") { continue; }
                let (number, function) = line.strip_prefix(&prefix)?.split_once(", in ")?;
                helper = function == "_uc_assert";
                if !helper {
                    caller = if function.starts_with("_uc_fn_") { positive(number) } else { None };
                }
            }
            None
        }
        Target::JavaScript => {
            let mut lines = stderr.lines().skip_while(|line| !line.starts_with("Error: UC assertion failed"));
            lines.next()?;
            let helper = lines.find(|line| line.starts_with("    at "))?;
            frame(helper.strip_prefix("    at _uc_assert (")?.strip_suffix(')')?)?;
            let (_, site) = lines.next()?.strip_prefix("    at _uc_fn_")?.split_once(" (")?;
            frame(site.strip_suffix(')')?)
        }
        Target::Rust => {
            let mut lines = stderr.lines().filter(|line| !line.is_empty());
            let header = lines.next()?.strip_prefix("thread 'main'")?;
            let (_, site) = header.split_once(" panicked at ")?;
            lines.next()?.strip_prefix("UC assertion failed")?;
            frame(site.strip_suffix(':')?)
        }
    }
}

fn map_test_failure(report: &mut TestResult, suite: &uc_core::TestSuite, sources: &[SourceUnit], name: &str, program: &str) {
    let Some(line) = report.failure_line else { return };
    let Some(output) = uc_core::source_map::verified_test_output(suite, sources, name, program) else { return };
    if !program.lines().nth(line - 1).is_some_and(|text| text.trim_start().starts_with("_uc_assert")) { return; }
    report.origin = super::statement_location(&output, sources, "case", line);
}

fn execute_test(tool: &Path, target: Target, program: &str, job: &Job, limit: Duration) -> Result<TestResult, String> {
    job.check()?;
    let scratch = Scratch::create()?;
    let start = Instant::now();
    let mut command = toolchains::tool_command(tool)?;
    command.current_dir(&scratch.0);
    match target {
        Target::Python => {
            command.args(["-I", "-S", "-u", "-X", "utf8"]).arg(scratch.stage("case.py", program)?);
        }
        Target::JavaScript => {
            command.arg(scratch.stage("case.cjs", program)?);
        }
        Target::Rust => {
            let source = scratch.stage("case.rs", program)?;
            let exe = scratch.0.join(format!("case{}", env::consts::EXE_SUFFIX));
            job.check()?;
            let compiler = command.args(["--edition=2021", "--color=never", "-Awarnings"])
                .arg(source).arg("-o").arg(&exe).stderr(Stdio::piped()).spawn()
                .map_err(|e| format!("Cannot start Rust compiler: {e}"))?;
            if let Some(error) = wait_checker(compiler, start + Duration::from_secs(30), job)? {
                return Err(format!("Rust compilation failed: {error}"));
            }
            command = toolchains::tool_command(&exe)?;
        }
    }
    job.check()?;
    let mut child = command.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()
        .map_err(|e| format!("Cannot start test: {e}"))?;
    let stdout = capture(child.stdout.take().expect("piped stdout"));
    let stderr = capture(child.stderr.take().expect("piped stderr"));
    let deadline = Instant::now() + limit;
    let (passed, status) = loop {
        if job.check().is_err() || Instant::now() >= deadline {
            let _ = child.kill();
            child.wait().map_err(|e| format!("Cannot confirm test exit: {e}"))?;
            job.check()?;
            break (false, "Timed out".to_string());
        }
        match child.try_wait() {
            Ok(Some(exit)) => break (exit.success(), exit.to_string()),
            Ok(None) => thread::sleep(Duration::from_millis(15)),
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("Cannot observe test: {error}"));
            }
        }
    };
    let read = |rx: mpsc::Receiver<String>| rx.recv_timeout(Duration::from_secs(1))
        .unwrap_or_else(|_| "[output unavailable]".into());
    let elapsed_ms = start.elapsed().as_millis() as u64;
    let stdout = read(stdout);
    let stderr = read(stderr);
    let failure_line = if passed || status == "Timed out" { None } else { assertion_line(target, &scratch.0, &stderr) };
    Ok(TestResult { passed, status, elapsed_ms, stdout, stderr, failure_line, origin:None })
}

pub(super) struct TestSnapshot {
    pub(super) id: u64,
    workspace: String,
    target: String,
    sources: Vec<SourceUnit>,
}

impl TestSnapshot {
    pub(super) fn new(workspace: String, target: String, sources: Vec<SourceUnit>) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self { id:NEXT.fetch_add(1, Ordering::Relaxed), workspace, target, sources }
    }

    pub(super) fn matches(&self, id: u64, workspace: &str, target: &str, sources: &[SourceUnit]) -> bool {
        self.id == id && self.workspace == workspace && self.target == target &&
            self.sources.iter().map(|s| (&s.path, &s.source)).eq(sources.iter().map(|s| (&s.path, &s.source)))
    }
}

fn run_cases(
    suite: &uc_core::TestSuite, names: &[String], job: &Job,
    mut run: impl FnMut(&str, String) -> Result<(), String>,
) -> Result<(), String> {
    let mut names_set = std::collections::HashSet::new();
    let available: std::collections::HashSet<_> = suite.cases().iter().map(|case| &case.name).collect();
    if names.is_empty() || names.iter().any(|name| !available.contains(name) || !names_set.insert(name)) {
        return Err("Invalid test selection. Refresh Tests.".into());
    }
    for name in names {
        job.check()?;
        let program = suite.emit(name).ok_or("Test unavailable")?;
        run(name, program)?;
    }
    Ok(())
}

#[tauri::command(async)]
pub(crate) fn run_test_batch(
    state: State<'_, StudioState>, workspace: String, target: String, path: PathBuf,
    ticket: u64, overrides: HashMap<String, String>, names: Vec<String>, snapshot: u64,
    progress: tauri::ipc::Channel<serde_json::Value>,
) -> Result<(), String> {
    let job = state.test_runs.job(&target, ticket)?;
    let (suite, sources) = super::checked_tests(&state, &workspace, &target, overrides)?;
    if !state.test_snapshot.lock().map_err(|_| "Test snapshot unavailable")?.as_ref()
        .is_some_and(|s| s.matches(snapshot, &workspace, &target, &sources)) {
        return Err("Sources changed. Refresh Tests before running.".into());
    }
    let language = Target::parse(&target).ok_or("Unknown target")?;
    let send = |event| progress.send(event).map_err(|_| "Cannot deliver test progress".to_owned());
    run_cases(&suite, &names, &job, |name, program| {
        if current_workspace(&state)?.to_string_lossy() != workspace { return Err("Workspace changed".into()); }
        let tool = toolchains::selected_tool(&state, &target, &path)?;
        send(serde_json::json!({"name":name}))?;
        let result = execute_test(&tool, language, &program, &job, Duration::from_secs(10));
        job.check()?;
        match result {
            Ok(mut report) => {
                map_test_failure(&mut report, &suite, &sources, name, &program);
                send(serde_json::json!({"name":name,"report":report}))
            }
            Err(error) => send(serde_json::json!({"name":name,"error":error})),
        }
    })?;
    send(serde_json::json!({"finished":true}))
}

fn reviewed_program(suite: &uc_core::TestSuite, name: &str, preview: &str) -> Result<String, String> {
    suite.emit(name).filter(|generated| generated == preview)
        .ok_or_else(|| "Test program changed. Preview it again before running.".into())
}

#[tauri::command(async)]
pub(crate) fn run_test(
    state: State<'_, StudioState>, workspace: String, target: String, path: PathBuf,
    ticket: u64, overrides: HashMap<String, String>, selected: String, preview: String,
) -> Result<TestResult, String> {
    let job = state.test_runs.job(&target, ticket)?;
    let (suite, sources) = super::checked_tests(&state, &workspace, &target, overrides)?;
    let program = reviewed_program(&suite, &selected, &preview)?;
    let tool = toolchains::selected_tool(&state, &target, &path)?;
    if current_workspace(&state)?.to_string_lossy() != workspace { return Err("Workspace changed".into()); }
    let mut report = execute_test(&tool, Target::parse(&target).ok_or("Unknown target")?, &program, &job, Duration::from_secs(10))?;
    map_test_failure(&mut report, &suite, &sources, &selected, &program);
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch_snapshot_binds_every_source_and_target() {
        let source = |text: &str| SourceUnit { path:"lib.uc".into(), source:text.into() };
        let saved = TestSnapshot::new("root".into(), "python".into(), vec![source("old")]);
        assert!(saved.matches(saved.id, "root", "python", &[source("old")]));
        assert!(!saved.matches(saved.id, "root", "python", &[source("new")]));
        assert!(!saved.matches(saved.id, "root", "rust", &[source("old")]));
        assert!(!saved.matches(saved.id, "other", "python", &[source("old")]));
        assert!(!saved.matches(saved.id, "root", "python", &[]));
        assert!(!saved.matches(saved.id + 1, "root", "python", &[source("old")]));
    }

    #[test]
    fn batch_checks_selection_before_launch_and_stops_between_tests() {
        let sources = [SourceUnit { path:"main.uc".into(), source:"fn main() {} @test fn a() {} @test fn b() {}".into() }];
        let suite = uc_core::TestSuite::discover(&sources, false, Target::Python).0.unwrap();
        let slots = Validations::default();
        let job = slots.job("python", slots.begin("python").unwrap()).unwrap();
        for invalid in [vec![], vec!["a".into(), "main".into()], vec!["a".into(), "a".into()]] {
            assert!(run_cases(&suite, &invalid, &job, |_, _| panic!("started invalid batch")).is_err());
        }
        let names = ["b".into(), "a".into()];
        let mut started = Vec::new();
        let result = run_cases(&suite, &names, &job, |name, program| {
            started.push(name.to_owned());
            assert!(program.trim_end().ends_with("_b()"));
            slots.cancel("python", job.ticket).unwrap();
            Ok(())
        });
        assert_eq!(result.unwrap_err(), CANCELLED);
        assert_eq!(started, ["b"]);
    }

    #[test]
    fn assertion_frames_reject_unrelated_paths_and_missing_callers() {
        let root = env::temp_dir().join("test (frames)");
        let py = root.join("case.py").display().to_string();
        let js = root.join("case.cjs").display().to_string();
        let rs = root.join("case.rs").display().to_string();
        let python = format!("  File \"{py}\", line 7, in _uc_fn_a\n  File \"{py}\", line 4, in _uc_assert\nAssertionError: UC assertion failed");
        let node = format!("Error: UC assertion failed\n    at _uc_assert ({js}:4:5)\n    at _uc_fn_a ({js}:7:2)");
        let rust = format!("thread 'main' (123) panicked at {rs}:7:3:\nUC assertion failed");
        for (target, message) in [(Target::Python, python), (Target::JavaScript, node), (Target::Rust, rust)] {
            assert_eq!(assertion_line(target, &root, &message), Some(7));
            assert_eq!(assertion_line(target, &root.join("different"), &message), None);
            assert_eq!(assertion_line(target, &root, &message.replace("UC assertion failed", "Other")), None);
            assert_eq!(assertion_line(target, &root, "UC assertion failed"), None);
        }
    }

    #[test]
    fn test_launch_requires_exact_generated_preview_and_marked_function() {
        let sources = [SourceUnit { path:"app.uc".into(), source:"fn main() {} @test fn ok() {}".into() }];
        let suite = uc_core::TestSuite::discover(&sources, false, Target::Python).0.unwrap();
        let program = suite.emit("ok").unwrap();
        assert_eq!(reviewed_program(&suite, "ok", &program).unwrap(), program);
        assert!(reviewed_program(&suite, "main", &program).is_err());
        assert!(reviewed_program(&suite, "ok", &(program + " ")).is_err());
    }

    #[test]
    #[ignore = "runs fixed UC fixtures using explicitly selected tools"]
    fn installed_test_runners() {
        let sources = [
            SourceUnit { path:"app.uc".into(), source:
                "import \"lib.uc\";\nfn main() { print(\"app\"); } @test fn good() { print(\"🌿\"); } @test fn bad() { verify(); }".into() },
            SourceUnit { path:"lib.uc".into(), source:
                "export fn verify() {\r\n  /* 🌿 */ assert(true); assert(false, \"leaf\");\r\n}".into() },
        ];
        let jobs = Validations::default();
        for target in [Target::Python, Target::JavaScript, Target::Rust] {
            let name = target.name();
            let path = PathBuf::from(env::var_os(format!("UC_TEST_{}", name.to_ascii_uppercase())).unwrap());
            let tool = toolchains::selected_tool(&StudioState::default(), name, &path).unwrap();
            let suite = uc_core::TestSuite::discover(&sources, false, target).0.unwrap();
            let job = jobs.job(name, jobs.begin(name).unwrap()).unwrap();
            for case in ["good", "bad"] {
                let program = suite.emit(case).unwrap();
                let mut report = execute_test(&tool, target, &program, &job, Duration::from_secs(10)).unwrap();
                map_test_failure(&mut report, &suite, &sources, case, &program);
                assert_eq!(report.passed, case == "good", "{target:?} {report:?}");
                if report.passed {
                    assert_eq!(report.stdout.trim(), "🌿");
                    assert!(report.origin.is_none());
                } else {
                    assert!(report.stderr.contains("UC assertion failed: leaf"), "{report:?}");
                    let origin = report.origin.as_ref().unwrap_or_else(|| panic!("{target:?}: {report:?}"));
                    assert_eq!(origin["path"], "lib.uc");
                    assert_eq!(origin["line"], 1);
                    assert_eq!(origin["character"], "  /* 🌿 */ assert(true); ".encode_utf16().count());
                }
            }
        }
    }

    #[test]
    #[ignore = "requires selected Python executable"]
    fn test_timeout_and_cancellation_drain_bounded_output() {
        let tool = PathBuf::from(env::var_os("UC_TEST_PYTHON").unwrap());
        let jobs = Validations::default();
        let job = jobs.job("python", jobs.begin("python").unwrap()).unwrap();
        let fixture = "import sys\nprint('x'*80000)\nprint('y'*80000,file=sys.stderr)\nwhile True: pass";
        let report = execute_test(&tool, Target::Python, fixture, &job, Duration::from_secs(1)).unwrap();
        assert!(!report.passed);
        assert_eq!(report.status, "Timed out");
        for stream in [report.stdout, report.stderr] {
            assert!(stream.ends_with("[output truncated]") && stream.len() < 33000);
        }
        let start = Instant::now();
        thread::scope(|scope| {
            scope.spawn(|| {
                thread::sleep(Duration::from_millis(150));
                jobs.cancel("python", job.ticket).unwrap();
            });
            let error = execute_test(&tool, Target::Python, fixture, &job, Duration::from_secs(10)).unwrap_err();
            assert_eq!(error, CANCELLED);
        });
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn staging_rejects_escape_and_cleans_up_generated_files() {
        let stage = Scratch::create().unwrap();
        let file = stage.stage("nested/main.py", "sample").unwrap();
        for name in ["../outside.py", "/root.py", "C:\\outside.py", "nested/main.py"] {
            assert!(stage.stage(name, "new").is_err());
        }
        assert_eq!(fs::read_to_string(&file).unwrap(), "sample");
        drop(stage);
        assert!(!file.exists());
    }

    #[test]
    fn checker_positions_reject_external_paths_and_unknown_diagnostics() {
        let root = env::temp_dir().join("validation-test");
        let file = root.join("nested").join("main.rs");
        assert_eq!(checker_position(Target::Rust, &root, &format!(" --> {}:12:8", file.display())),
            Some(("nested/main.rs".into(), 12)));
        for path in [root.join("..").join("other"), env::temp_dir().join("other"), PathBuf::from("main.py")] {
            assert!(checker_position(Target::Python, &root, &format!(" File \"{}\", line 5", path.display())).is_none());
        }
        assert!(checker_position(Target::JavaScript, &root, &format!("{}:0", file.display())).is_none());
        assert!(checker_position(Target::Rust, &root, "unknown location").is_none());
    }

    #[test]
    fn invalid_uc_stops_before_native_validation() {
        let sources = [SourceUnit { path: "main.uc".into(), source: "fn main() { print(missing); }".into() }];
        for split in [false, true] {
            let error = generate(&sources, Target::Python, split).unwrap_err();
            assert!(error.contains("main.uc:1:") && error.contains("UC2031"), "{error}");
        }
    }

    #[test]
    fn cancellation_is_isolated_and_stale_tickets_cannot_cancel_replacements() {
        let jobs = Validations::default();
        let ticket = jobs.begin("python").unwrap();
        let old = Job { slot: jobs.slot("python").unwrap(), ticket };
        let rust = Job { slot: jobs.slot("rust").unwrap(), ticket: jobs.begin("rust").unwrap() };
        assert!(jobs.cancel("python", ticket).unwrap());
        assert_eq!(old.check().unwrap_err(), CANCELLED);
        let next = Job { slot: old.slot, ticket: jobs.begin("python").unwrap() };
        assert!(!jobs.cancel("python", ticket).unwrap());
        next.check().unwrap();
        rust.check().unwrap();
        assert!(jobs.begin("unknown").is_err());
    }

    #[test]
    fn cancelled_job_never_starts_an_executable() {
        let slot = AtomicU64::new(2);
        let job = Job { slot: &slot, ticket: 1 };
        let result = validate(Path::new("missing"), Target::Python, &[], &job);
        assert_eq!(result.unwrap_err(), CANCELLED);
    }

    #[test]
    #[ignore = "runs an explicitly selected local Python interpreter"]
    fn installed_checker_cancellation_stops_a_running_child() {
        let jobs = Validations::default();
        let job = Job { slot: jobs.slot("python").unwrap(), ticket: jobs.begin("python").unwrap() };
        let path = PathBuf::from(env::var_os("UC_TEST_PYTHON").unwrap());
        let mut command = toolchains::tool_command(&path).unwrap();
        let child = command.args(["-I", "-S", "-c", "import time; time.sleep(20)"])
            .stderr(Stdio::piped()).spawn().unwrap();
        let start = Instant::now();
        thread::scope(|scope| {
            scope.spawn(|| {
                thread::sleep(Duration::from_millis(100));
                assert!(jobs.cancel("python", job.ticket).unwrap());
            });
            let result = wait_checker(child, start + Duration::from_secs(8), &job);
            assert_eq!(result.unwrap_err(), CANCELLED);
        });
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    #[test]
    #[ignore = "runs the three explicitly selected local executables"]
    fn installed_native_validators() {
        let slot = AtomicU64::new(1);
        let job = Job { slot: &slot, ticket: 1 };
        let sources = [SourceUnit { path: "main.uc".into(), source:
            "fn fail() { assert(false, \"never run\"); } fn main() { fail(); }".into() }];
        for target in [Target::Python, Target::JavaScript, Target::Rust] {
            let key = format!("UC_TEST_{}", target.name().to_ascii_uppercase());
            let path = PathBuf::from(env::var_os(key).unwrap());
            let tool = toolchains::selected_tool(&StudioState::default(), target.name(), &path).unwrap();
            for split in [false, true] {
                let output = generate(&sources, target, split).unwrap();
                let mut files = output.files().to_vec();
                let result = validate(&tool, target, &files, &job).unwrap();
                assert!(result.success, "{target:?}: {result:?}");
                let function = files.iter_mut().find(|(_, text)| text.contains("never run")).unwrap();
                let start = function.1.find("never run").unwrap();
                let from = function.1[..start].rfind('\n').unwrap() + 1;
                let to = start + function.1[start..].find('\n').unwrap();
                function.1.replace_range(from..to, "    invalid syntax ;");
                let error = validate(&tool, target, &files, &job).unwrap();
                assert!(!error.success && error.detail.contains("invalid syntax"), "{target:?}: {error:?}");
                let origin = mapped_origin(&output, &sources, &error).unwrap_or_else(|| panic!("{target:?} split={split}: {error:?}"));
                assert_eq!(origin["path"], "main.uc");
                assert_eq!(origin["character"], sources[0].source.find("assert").unwrap());
                println!("{target:?} split={split} accepted valid and rejected invalid output");
            }
        }
    }
}
