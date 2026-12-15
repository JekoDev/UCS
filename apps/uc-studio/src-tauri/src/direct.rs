pub(crate) mod debugger;
use super::{
    StudioState, checked_tests, current_workspace, native::TestSnapshot, recovery_content_hash,
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{self, Write},
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use tauri::State;
use uc_core::{SourceUnit, TestSuite};

const LIMIT: usize = 64 * 1024;
const STALE: &str = "Sources changed. Review the project again.";

#[derive(Default)]
pub(super) struct Session {
    snapshot: Mutex<Option<TestSnapshot>>,
    active: AtomicU64,
    controls: debugger::Controls,
}

impl Session {
    pub(super) fn clear(&self, id: Option<u64>) -> Result<(), String> {
        let mut slot = self.snapshot.lock().map_err(|_| STALE)?;
        if id.is_none() || slot.as_ref().is_some_and(|s| Some(s.id) == id) {
            self.active.store(0, Ordering::SeqCst);
            self.controls.clear(id);
            *slot = None;
        }
        Ok(())
    }
}

#[tauri::command(async)]
pub(crate) fn review_direct(
    state: State<'_, StudioState>,
    workspace: String,
    target: String,
    overrides: HashMap<String, String>,
) -> Result<Value, String> {
    let (suite, sources) = checked_tests(&state, &workspace, &target, overrides)?;
    let snapshot = TestSnapshot::new(workspace.clone(), target, sources);
    let id = snapshot.id;
    let mut slot = state.direct.snapshot.lock().map_err(|_| STALE)?;
    if current_workspace(&state)?.to_string_lossy() != workspace {
        return Err(STALE.into());
    }
    state.direct.active.store(0, Ordering::SeqCst);
    state.direct.controls.clear(None);
    *slot = Some(snapshot);
    Ok(json!({"id":id,"tests":suite.cases().iter().map(|case| &case.name).collect::<Vec<_>>()}))
}

#[tauri::command]
pub(crate) fn cancel_direct(state: State<'_, StudioState>, id: u64) -> Result<(), String> {
    state.direct.clear(Some(id))
}

#[tauri::command(async)]
pub(crate) fn run_direct(
    state: State<'_, StudioState>,
    workspace: String,
    target: String,
    overrides: HashMap<String, String>,
    id: u64,
    test: Option<String>,
) -> Result<Value, String> {
    launch(state, workspace, target, overrides, id, test, None)
}

#[tauri::command(async)]
pub(crate) fn debug_direct(
    state: State<'_, StudioState>,
    workspace: String,
    target: String,
    overrides: HashMap<String, String>,
    id: u64,
    test: Option<String>,
    progress: tauri::ipc::Channel<Value>,
) -> Result<Value, String> {
    launch(
        state,
        workspace,
        target,
        overrides,
        id,
        test,
        Some(progress),
    )
}

fn launch(
    state: State<'_, StudioState>,
    workspace: String,
    target: String,
    overrides: HashMap<String, String>,
    id: u64,
    test: Option<String>,
    progress: Option<tauri::ipc::Channel<Value>>,
) -> Result<Value, String> {
    let (suite, sources) = checked_tests(&state, &workspace, &target, overrides)?;
    let session = &state.direct;
    let control;
    {
        let slot = session.snapshot.lock().map_err(|_| STALE)?;
        if !slot
            .as_ref()
            .is_some_and(|s| s.matches(id, &workspace, &target, &sources))
        {
            return Err(STALE.into());
        }
        session
            .active
            .compare_exchange(0, id, Ordering::SeqCst, Ordering::SeqCst)
            .map_err(|_| "Already running")?;
        control = if let Some(channel) = progress {
            match session.controls.connect(id) {
                Ok(rx) => Some((channel, rx)),
                Err(error) => {
                    session.active.store(0, Ordering::SeqCst);
                    return Err(error);
                }
            }
        } else {
            None
        };
    }
    let result = thread::scope(|scope| {
        thread::Builder::new()
            .stack_size(32 * 1024 * 1024)
            .spawn_scoped(scope, move || {
                if let Some((channel, rx)) = control {
                    return debugger::debug(
                        &suite,
                        &sources,
                        test.as_deref(),
                        id,
                        session,
                        rx,
                        |event| channel.send(event).is_ok(),
                    );
                }
                let deadline = Instant::now() + Duration::from_secs(10);
                evaluate(&suite, &sources, test.as_deref(), || {
                    if session.active.load(Ordering::SeqCst) != id {
                        Some("Cancelled")
                    } else if Instant::now() >= deadline {
                        Some("Execution timed out.")
                    } else {
                        None
                    }
                })
            })
            .map_err(|e| e.to_string())?
            .join()
            .map_err(|_| "UC execution failed".to_owned())
    });
    session.controls.clear(Some(id));
    session
        .active
        .compare_exchange(id, 0, Ordering::SeqCst, Ordering::SeqCst)
        .map_err(|_| "Cancelled")?;
    result
}

#[derive(Default)]
struct Console(Vec<u8>);
impl Write for Console {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if data.len() > LIMIT - self.0.len() {
            return Err(io::Error::other("Output exceeds 64 KiB."));
        }
        self.0.extend_from_slice(data);
        Ok(data.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn evaluate(
    suite: &TestSuite,
    sources: &[SourceUnit],
    test: Option<&str>,
    interrupt: impl Fn() -> Option<&'static str>,
) -> Value {
    let mut out = Console::default();
    let result = uc_core::interpret(suite, test, 10_000_000, &mut out, &interrupt);
    let output = String::from_utf8_lossy(&out.0);
    match result {
        Ok(()) => json!({"output":output}),
        Err((span, mut message)) => {
            if message.len() > LIMIT {
                let mut cut = LIMIT;
                while !message.is_char_boundary(cut) {
                    cut -= 1;
                }
                message.truncate(cut);
                message.push('…');
            }
            let (path, local) = suite.location(span);
            let origin = sources.iter().find(|s| s.path == path).and_then(|s| {
                let prefix = s.source.get(..local.start.offset)?;
                let character = prefix.rsplit('\n').next()?.encode_utf16().count();
                Some(
                    json!({"path":path,"line":local.start.line-1,"character":character,
                    "hash":recovery_content_hash(s.source.as_bytes())}),
                )
            });
            json!({"output":output,"error":format!("{}:{}:{} · {}",path,local.start.line,local.start.column,message),"origin":origin})
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn run(source: &str, test: Option<&str>, stop: bool) -> Value {
        let sources = [SourceUnit {
            path: "src/main.uc".into(),
            source: source.into(),
        }];
        let (suite, issues) = TestSuite::discover(&sources, false, uc_core::Target::Rust);
        let suite = suite.unwrap_or_else(|| panic!("{issues:?}"));
        evaluate(&suite, &sources, test, || stop.then_some("Cancelled"))
    }

    #[test]
    fn run_main_or_named_test_and_map_traps() {
        let src = "fn main() { print(7); }\r\n@test fn bad() { print(\"🌿\"); assert(false); }";
        assert_eq!(run(src, None, false)["output"], "7\n");
        let failure = run(src, Some("bad"), false);
        assert_eq!(failure["output"], "🌿\n");
        assert_eq!(failure["origin"]["line"], 1);
        assert_eq!(
            failure["origin"]["character"],
            "@test fn bad() { print(\"🌿\"); ".encode_utf16().count()
        );
        assert_eq!(
            failure["origin"]["hash"],
            recovery_content_hash(src.as_bytes())
        );
        assert!(
            failure["error"]
                .as_str()
                .unwrap()
                .contains("UC assertion failed")
        );
    }

    #[test]
    fn stop_and_output_bound() {
        assert!(
            run("fn main() { while (true) {} }", None, true)["error"]
                .as_str()
                .unwrap()
                .contains("Cancelled")
        );
        let report = run(
            "fn main() { while (true) { print(\"1234567\"); } }",
            None,
            false,
        );
        assert_eq!(report["output"].as_str().unwrap().len(), LIMIT);
        assert!(report["error"].as_str().unwrap().contains("64 KiB"));
    }

    #[test]
    fn stale_close_does_not_cancel_next_session() {
        let state = Session::default();
        let snapshot = TestSnapshot::new("root".into(), "rust".into(), vec![]);
        let id = snapshot.id;
        *state.snapshot.lock().unwrap() = Some(snapshot);
        state.active.store(id, Ordering::SeqCst);
        state.clear(Some(id + 1)).unwrap();
        assert_eq!(state.active.load(Ordering::SeqCst), id);
        state.clear(Some(id)).unwrap();
        assert_eq!(state.active.load(Ordering::SeqCst), 0);
        assert!(state.snapshot.lock().unwrap().is_none());
    }
}
