//! Single local adapter. A reservation can be cancelled before the process exists.
use std::{
    collections::HashMap,
    io::{BufReader, Write},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex, mpsc::{self, SyncSender}},
    thread,
};
use serde_json::{Value, json};
use tauri::{State, ipc::Channel};
use super::{StudioState, checked_tests, current_workspace, read_lsp_message, toolchains};

const ADAPTER: &str = concat!("__name__ = 'uc_studio_embedded'\n", include_str!("../../../../scripts/uc_dap.py"));
const EXPIRED: &str = "Debug session expired";

struct Process {
    child: Child,
    input: SyncSender<Vec<u8>>,
}

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[derive(Default)]
struct Slot {
    generation: u64,
    reserved: bool,
    process: Option<Process>,
}

#[derive(Clone, Default)]
pub(super) struct Sessions(Arc<Mutex<Slot>>);

impl Sessions {
    fn reserve(&self) -> u64 {
        let mut slot = self.0.lock().unwrap_or_else(|e| e.into_inner());
        slot.process.take();
        slot.generation += 1;
        slot.reserved = true;
        slot.generation
    }

    pub(super) fn cancel(&self, ticket: Option<u64>) {
        let mut slot = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if ticket.is_none_or(|id| id == slot.generation) {
            slot.reserved = false;
            slot.process.take();
        }
    }

    fn send(&self, ticket: u64, message: &Value) -> Result<(), String> {
        if message["type"] != "request" || message["seq"].as_u64().is_none() {
            return Err("Invalid debugger request".into());
        }
        let bytes = serde_json::to_vec(message).map_err(|e| e.to_string())?;
        if bytes.len() > 1024 * 1024 { return Err("Debug request exceeds 1 MiB".into()); }
        let slot = self.0.lock().map_err(|_| EXPIRED)?;
        if ticket != slot.generation { return Err(EXPIRED.into()); }
        slot.process.as_ref().ok_or(EXPIRED)?.input.try_send(bytes)
            .map_err(|_| "Debugger input unavailable".into())
    }

    fn start(
        &self, ticket: u64, mut command: Command, snapshot: Vec<u8>,
        deliver: impl Fn(Value) -> bool + Send + 'static,
    ) -> Result<u32, String> {
        if snapshot.len() > 16 * 1024 * 1024 { return Err("Debug snapshot exceeds 16 MiB".into()); }
        let mut slot = self.0.lock().map_err(|_| EXPIRED)?;
        if ticket != slot.generation || !slot.reserved { return Err(EXPIRED.into()); }
        slot.reserved = false;
        let (input, inbox) = mpsc::sync_channel::<Vec<u8>>(32);
        let child = command.args(["-I", "-S", "-c", ADAPTER])
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null())
            .spawn().map_err(|e| format!("Cannot launch the Python debugger: {e}"))?;
        let mut process = Process { child, input };
        let mut writer = process.child.stdin.take().ok_or("Missing debugger input")?;
        let mut reader = BufReader::new(process.child.stdout.take().ok_or("Missing debugger output")?);
        // No pipe I/O while holding the session lock. Closing a blocked pipe must
        // never prevent Stop from reaching the child process.
        let owner = Arc::downgrade(&self.0);
        thread::Builder::new().name("uc-debug-write".into()).spawn(move || {
            for body in std::iter::once(snapshot).chain(inbox) {
                if write!(writer, "Content-Length: {}\r\n\r\n", body.len())
                    .and_then(|_| writer.write_all(&body)).and_then(|_| writer.flush()).is_err() {
                    if let Some(slot) = owner.upgrade() { Sessions(slot).cancel(Some(ticket)); }
                    break;
                }
            }
        }).map_err(|e| e.to_string())?;
        let owner = Arc::downgrade(&self.0);
        thread::Builder::new().name("uc-debug-read".into()).spawn(move || {
            while let Ok(message) = read_lsp_message(&mut reader) {
                if !deliver(message) { break; }
            }
            if let Some(slot) = owner.upgrade() { Sessions(slot).cancel(Some(ticket)); }
            deliver(json!({"type":"transportClosed"}));
        }).map_err(|e| e.to_string())?;
        let pid = process.child.id();
        slot.process = Some(process);
        Ok(pid)
    }
}

#[tauri::command(async)]
pub(crate) fn reserve_debug(state: State<'_, StudioState>) -> u64 {
    state.debugger.reserve()
}

#[tauri::command(async)]
pub(crate) fn stop_debug(state: State<'_, StudioState>, ticket: u64) {
    state.debugger.cancel(Some(ticket));
}

#[tauri::command(async)]
pub(crate) fn send_debug(state: State<'_, StudioState>, ticket: u64, packet: Value) -> Result<(), String> {
    state.debugger.send(ticket, &packet)
}

#[tauri::command(async)]
pub(crate) fn launch_debug(
    state: State<'_, StudioState>, ticket: u64, workspace: String, path: PathBuf,
    overrides: HashMap<String, String>, snapshot: u64, selected: Option<String>, progress: Channel<Value>,
) -> Result<u32, String> {
    let (suite, sources) = checked_tests(&state, &workspace, "python", overrides)?;
    if !state.test_snapshot.lock().map_err(|_| "Debug snapshot unavailable")?.as_ref()
        .is_some_and(|s| s.matches(snapshot, &workspace, "python", &sources)) {
        return Err("Sources changed. Refresh Tests before debugging.".into());
    }
    let (program, marks) = uc_core::source_map::debug_program(&suite, selected.as_deref())
        .ok_or("The selected test is unavailable")?;
    let inputs: Vec<_> = sources.iter().map(|unit| json!({"path":unit.path, "text":unit.source})).collect();
    let bytes = serde_json::to_vec(&json!({"version":1,"root":workspace,"target":"python",
        "program":program,"marks":marks,"sources":inputs})).map_err(|e| e.to_string())?;
    let executable = toolchains::selected_tool(&state, "python", &path)?;
    if current_workspace(&state)?.to_string_lossy() != workspace { return Err("Workspace changed".into()); }
    state.debugger.start(ticket, toolchains::tool_command(&executable)?, bytes,
        move |packet| progress.send(packet).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn cancelled_reservation_cannot_spawn_or_cancel_its_successor() {
        let sessions = Sessions::default();
        let old = sessions.reserve();
        sessions.cancel(Some(old));
        let launch = || sessions.start(old, Command::new("not-a-real-executable"), vec![], |_| true);
        assert_eq!(launch().unwrap_err(), EXPIRED);
        let new = sessions.reserve();
        sessions.cancel(Some(old));
        assert_eq!(launch().unwrap_err(), EXPIRED);
        assert!(sessions.0.lock().unwrap().reserved);
        sessions.cancel(Some(new));
    }

    #[test]
    fn embedded_python_stops_on_draft_and_closes_its_pipe() {
        let Some(python) = std::env::var_os("UC_TEST_PYTHON") else {
            eprintln!("skipped embedded debug session without UC_TEST_PYTHON");
            return;
        };
        let sources = [uc_core::SourceUnit { path:"draft.uc".into(),
            source:"fn main() { while (true) { let x = 1; } }".into() }];
        let suite = uc_core::TestSuite::discover(&sources, false, uc_core::Target::Python).0.unwrap();
        let (program, marks) = uc_core::source_map::debug_program(&suite, None).unwrap();
        let bytes = serde_json::to_vec(&json!({"version":1,"root":std::env::temp_dir(),"target":"python",
            "program":program,"marks":marks,"sources":[{"path":"draft.uc","text":sources[0].source}]})).unwrap();
        let sessions = Sessions::default();
        let ticket = sessions.reserve();
        let (tx, rx) = mpsc::channel();
        sessions.start(ticket, toolchains::tool_command(&PathBuf::from(python)).unwrap(), bytes,
            move |msg| tx.send(msg).is_ok()).unwrap();
        let next = || rx.recv_timeout(Duration::from_secs(8)).unwrap();
        for (i, cmd) in ["initialize", "launch", "configurationDone", "continue"].iter().enumerate() {
            sessions.send(ticket, &json!({"type":"request","seq":i+1,"command":cmd,
                "arguments":{"stopOnEntry":true}})).unwrap();
            let reply = next();
            assert_eq!(reply["success"], true, "{reply}");
            if i == 1 { assert_eq!(next()["event"], "initialized"); }
            if i == 2 { assert_eq!(next()["body"]["reason"], "entry"); }
        }
        sessions.cancel(Some(ticket));
        assert_eq!(next()["type"], "transportClosed");
        assert!(sessions.0.lock().unwrap().process.is_none());
    }
}
