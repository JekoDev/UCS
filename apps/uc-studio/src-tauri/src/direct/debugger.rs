//! Direct UC debugging. The controller only accepts data and fixed stepping commands.
use super::{Console, LIMIT, Session};
use crate::StudioState;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    cmp::Ordering,
    collections::{HashMap, HashSet},
    io::{self, Write},
    sync::{
        Mutex,
        atomic::Ordering as Atomic,
        mpsc::{self, Receiver, SyncSender},
    },
    time::{Duration, Instant},
};
use uc_core::{
    DebugFrame, DebugScalar, SourceUnit, TestSuite,
    semantic::{TypedStatement, TypedStatementKind as Kind},
};

#[derive(Deserialize)]
pub(crate) struct Point {
    path: String,
    line: usize,
    condition: String,
}
struct Rule {
    name: String,
    op: String,
    expected: Value,
}

impl Rule {
    fn parse(text: &str) -> Result<Option<Self>, String> {
        if text.is_empty() {
            return Ok(None);
        }
        let invalid = "Use a local name, a comparison and a JSON scalar.";
        if text.len() > 512 {
            return Err(invalid.into());
        }
        let re =
            regex::Regex::new(r"^([\p{L}_][\p{L}\p{N}_]*)\s*(==|!=|>=|<=|>|<)\s*(.+)$").unwrap();
        let m = re.captures(text).ok_or(invalid)?;
        let expected: Value = serde_json::from_str(&m[3]).map_err(|_| invalid)?;
        if !expected.is_number()
            && !(matches!(&m[2], "==" | "!=") && (expected.is_boolean() || expected.is_string()))
        {
            return Err(invalid.into());
        }
        Ok(Some(Self {
            name: m[1].into(),
            op: m[2].into(),
            expected,
        }))
    }

    fn matches(&self, frame: &DebugFrame) -> bool {
        let v = &self.expected;
        let order = match frame.scalar(&self.name) {
            Some(DebugScalar::Int(n)) => v.as_i64().map(|r| n.cmp(&r)),
            Some(DebugScalar::Float(n)) => v.as_f64().and_then(|r| n.partial_cmp(&r)),
            Some(DebugScalar::Bool(b)) => v.as_bool().map(|r| b.cmp(&r)),
            Some(DebugScalar::Text(s)) => v.as_str().map(|r| s.cmp(r)),
            _ => None,
        };
        let Some(order) = order else {
            return false;
        };
        match self.op.as_str() {
            "==" => order == Ordering::Equal,
            "!=" => order != Ordering::Equal,
            ">" => order.is_gt(),
            "<" => order.is_lt(),
            ">=" => !order.is_lt(),
            "<=" => !order.is_gt(),
            _ => false,
        }
    }
}

type Points = HashMap<String, HashMap<usize, Option<Rule>>>;
pub(super) enum Message {
    Control(Command),
    Watch {
        stop: u64,
        frame: usize,
        expression: String,
        reply: mpsc::Sender<Result<String, String>>,
    },
}
pub(super) struct Command {
    mode: String,
    points: Points,
}
#[derive(Default)]
pub(super) struct Controls(Mutex<Option<(u64, SyncSender<Message>)>>);

impl Controls {
    pub(super) fn connect(&self, id: u64) -> Result<Receiver<Message>, String> {
        let (tx, rx) = mpsc::sync_channel(4);
        *self.0.lock().map_err(|_| "Debugger unavailable")? = Some((id, tx));
        Ok(rx)
    }
    pub(super) fn clear(&self, id: Option<u64>) {
        if let Ok(mut slot) = self.0.lock() {
            if id.is_none() || slot.as_ref().is_some_and(|(key, _)| Some(*key) == id) {
                *slot = None;
            }
        }
    }
}

#[tauri::command(async)]
pub(crate) fn control_direct(
    state: tauri::State<'_, StudioState>,
    id: u64,
    mode: String,
    points: Vec<Point>,
) -> Result<(), String> {
    if !matches!(
        mode.as_str(),
        "continue" | "stepIn" | "stepOut" | "next" | "pause" | "verify"
    ) || points.len() > 128
    {
        return Err("Invalid command or too many breakpoints (maximum 128).".into());
    }
    let mut parsed = Points::new();
    for point in points {
        let rule = Rule::parse(&point.condition)?;
        parsed
            .entry(point.path)
            .or_default()
            .insert(point.line, rule);
    }
    let slot = state
        .direct
        .controls
        .0
        .lock()
        .map_err(|_| "Debugger unavailable")?;
    let (_, tx) = slot
        .as_ref()
        .filter(|(key, _)| *key == id)
        .ok_or("Debug session expired")?;
    if mode == "verify" {
        return Ok(());
    }
    tx.try_send(Message::Control(Command {
        mode,
        points: parsed,
    }))
    .map_err(|_| "Debugger unavailable".into())
}

#[tauri::command(async)]
pub(crate) fn watch_direct(
    state: tauri::State<'_, StudioState>,
    id: u64,
    stop: u64,
    frame: usize,
    expression: String,
) -> Result<String, String> {
    if expression.len() > 512 {
        return Err("Watch exceeds 512 bytes".into());
    }
    let (reply, result) = mpsc::channel();
    {
        let slot = state
            .direct
            .controls
            .0
            .lock()
            .map_err(|_| "Debugger unavailable")?;
        let (_, tx) = slot
            .as_ref()
            .filter(|(key, _)| *key == id)
            .ok_or("Debug session expired")?;
        tx.try_send(Message::Watch {
            stop,
            frame,
            expression,
            reply,
        })
        .map_err(|_| "Debugger unavailable")?;
    }
    result
        .recv_timeout(Duration::from_secs(2))
        .map_err(|_| "Debug stop expired")?
}

fn lines(suite: &TestSuite, body: &[TypedStatement], map: &mut HashMap<String, HashSet<usize>>) {
    for stmt in body {
        let (path, span) = suite.location(stmt.span);
        map.entry(path.into()).or_default().insert(span.start.line);
        match &stmt.kind {
            Kind::If {
                then_branch,
                else_branch,
                ..
            } => {
                lines(suite, then_branch, map);
                if let Some(other) = else_branch {
                    lines(suite, other, map);
                }
            }
            Kind::While { body, .. } | Kind::For { body, .. } => lines(suite, body, map),
            _ => (),
        }
    }
}

fn frames(suite: &TestSuite, sources: &[SourceUnit], stack: &[DebugFrame]) -> Vec<Value> {
    let mut remaining = 256 * 1024usize;
    stack.iter().rev().enumerate().map(|(index,frame)|{
        let (path,span)=suite.location(frame.span);
        let source=sources.iter().find(|s|s.path==path).unwrap();
        let before=&source.source[..span.start.offset];
        let column=before.rsplit('\n').next().unwrap().encode_utf16().count()+1;
        let mut locals=Vec::new();
        let mut seen=HashSet::new();
        for (name,value) in frame.bindings() {
            if !seen.insert(name) {continue;}
            if locals.len()>=128 || name.len()+value.len()>remaining {
                locals.push(json!({"name":"…","value":"more locals omitted"}));break;
            }
            remaining-=name.len()+value.len();
            locals.push(json!({"name":name,"value":value}));
        }
        json!({"id":index,"name":frame.name,"path":path,"line":span.start.line,"column":column,"locals":locals})
    }).collect()
}

#[derive(Default)]
struct Output(RefCell<Console>);
impl Write for &Output {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.borrow_mut().write(bytes)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
impl Output {
    fn delta(&self, from: &mut usize) -> String {
        let buf = self.0.borrow();
        let text = String::from_utf8_lossy(&buf.0[*from..]).into_owned();
        *from = buf.0.len();
        text
    }
}

pub(super) fn debug(
    suite: &TestSuite,
    sources: &[SourceUnit],
    test: Option<&str>,
    id: u64,
    session: &Session,
    rx: Receiver<Message>,
    send: impl Fn(Value) -> bool,
) -> Value {
    if sources.iter().map(|s| s.source.len()).sum::<usize>() > 16 * 1024 * 1024 {
        return json!({"error":"Debug sources exceed 16 MiB."});
    }
    let mut stops = HashMap::new();
    for f in &suite.program().functions {
        lines(suite, &f.body, &mut stops);
    }
    let inputs: Vec<_> = sources
        .iter()
        .map(|s| json!({"path":s.path,"text":s.source,"lines":stops.get(&s.path)}))
        .collect();
    if !send(json!({"type":"sources","sources":inputs})) {
        return json!({"error":"Cannot deliver UC sources."});
    }
    let mut command = Command {
        mode: "entry".into(),
        points: Points::new(),
    };
    let mut level = 0;
    let active = || session.active.load(Atomic::SeqCst) == id;
    let deadline = Cell::new(Instant::now() + Duration::from_secs(10));
    let interrupted = || {
        if !active() {
            Some("Cancelled")
        } else if Instant::now() >= deadline.get() {
            Some("Execution timed out.")
        } else {
            None
        }
    };
    let out = Output::default();
    let mut cursor = 0;
    let mut stop_id = 0u64;
    let mut observer = |stack: &[DebugFrame], error: Option<&str>| {
        if !active() {
            return false;
        }
        let top = stack.last().unwrap();
        let (path, loc) = suite.location(top.span);
        let pause = matches!(rx.try_recv(),Ok(Message::Control(c)) if c.mode=="pause");
        let hit = command
            .points
            .get(path)
            .and_then(|p| p.get(&loc.start.line))
            .is_some_and(|rule| rule.as_ref().is_none_or(|r| r.matches(top)));
        let reason = if error.is_some() {
            "exception"
        } else if pause {
            "pause"
        } else if hit {
            "breakpoint"
        } else {
            match command.mode.as_str() {
                "entry" => "entry",
                "stepIn" => "step",
                "next" if stack.len() <= level => "step",
                "stepOut" if stack.len() < level => "step",
                _ => return true,
            }
        };
        let since = Instant::now();
        stop_id += 1;
        if !send(
            json!({"type":"stopped","stop":stop_id,"reason":reason,"frames":frames(suite,sources,stack),
            "error":error.map(|e|e.chars().take(1024).collect::<String>()),"output":out.delta(&mut cursor)}),
        ) {
            return false;
        }
        loop {
            if !active() {
                return false;
            }
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(Message::Watch {
                    stop,
                    frame,
                    expression,
                    reply,
                }) => {
                    let result = stack
                        .iter()
                        .rev()
                        .nth(frame)
                        .filter(|_| stop == stop_id)
                        .ok_or_else(|| "Debug stop expired".to_string())
                        .and_then(|frame| frame.watch(&expression));
                    let _ = reply.send(result);
                }
                Ok(Message::Control(next)) if next.mode == "pause" => continue,
                Ok(Message::Control(next)) => {
                    command = next;
                    level = stack.len();
                    deadline.set(deadline.get() + since.elapsed());
                    return true;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => return false,
                Err(mpsc::RecvTimeoutError::Timeout) => (),
            }
        }
    };
    let result = uc_core::interpret_observed(
        suite,
        test,
        10_000_000,
        &mut &out,
        &interrupted,
        Some(&mut observer),
    );
    let error = result.err().map(|(span, reason)| {
        let (path, loc) = suite.location(span);
        format!(
            "{}:{}:{}: {}",
            path,
            loc.start.line,
            loc.start.column,
            reason.chars().take(LIMIT).collect::<String>()
        )
    });
    json!({"output":out.delta(&mut cursor),"error":error})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn step_into_over_out_and_conditional_stop_then_exception() {
        let src = r#"fn twice(n: Int) -> Int {
    let v = n * 2;
    return v;
}
fn main() {
    print(twice(1));
    print(twice(2));
    assert(false, "end");
}"#;
        let sources = [SourceUnit {
            path: "a.uc".into(),
            source: src.into(),
        }];
        let suite = TestSuite::discover(&sources, false, uc_core::Target::Rust)
            .0
            .unwrap();
        let state = Session::default();
        state.active.store(1, Atomic::SeqCst);
        let rx = state.controls.connect(1).unwrap();
        let events = RefCell::new(Vec::new());
        let (reply, answers) = mpsc::channel();
        let result = debug(&suite, &sources, None, 1, &state, rx, |event| {
            if event["type"] == "sources" {
                return true;
            }
            let mut events = events.borrow_mut();
            if events.len() == 4 {
                for stop in [event["stop"].as_u64().unwrap(), 1] {
                    state
                        .controls
                        .0
                        .lock()
                        .unwrap()
                        .as_ref()
                        .unwrap()
                        .1
                        .send(Message::Watch {
                            stop,
                            frame: 0,
                            expression: "n * 3".into(),
                            reply: reply.clone(),
                        })
                        .unwrap();
                }
            }
            let mode = [
                "stepIn", "next", "stepOut", "continue", "continue", "continue",
            ][events.len()];
            let mut points = Points::new();
            points
                .entry("a.uc".into())
                .or_default()
                .insert(3, Rule::parse("n == 2").unwrap());
            state
                .controls
                .0
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .1
                .send(Message::Control(Command {
                    mode: mode.into(),
                    points,
                }))
                .unwrap();
            events.push(event);
            true
        });
        assert_eq!(answers.try_recv().unwrap().unwrap(), "6");
        assert!(answers.try_recv().unwrap().is_err());
        let events = events.borrow();
        assert_eq!(
            events
                .iter()
                .map(|e| e["frames"][0]["line"].as_u64().unwrap())
                .collect::<Vec<_>>(),
            [6, 2, 3, 7, 3, 8]
        );
        assert_eq!(events[1]["frames"][1]["name"], "main");
        assert_eq!(events[3]["output"], "2\n");
        assert_eq!(events[4]["reason"], "breakpoint");
        assert_eq!(events[4]["frames"][0]["locals"][0]["value"], "4");
        assert_eq!(events[5]["reason"], "exception");
        assert_eq!(events[5]["output"], "4\n");
        assert!(
            result["error"]
                .as_str()
                .unwrap()
                .contains("UC assertion failed: end")
        );
    }
    #[test]
    fn conditions_do_not_evaluate_code() {
        for value in [
            "run()",
            "x == f()",
            "x == [1]",
            "x = 2",
            "x > true",
            "x == null",
        ] {
            assert!(Rule::parse(value).is_err());
        }
        for value in ["", "x == true", "n >= -1", "text != \"hi\""] {
            assert!(Rule::parse(value).is_ok());
        }
    }
}
