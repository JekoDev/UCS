//! Explicit, one-use reviews for local model requests. No workspace access.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, Shutdown, SocketAddr, TcpStream},
    sync::Mutex,
    time::{Duration, Instant},
};
use tauri::State;

const RESPONSE_LIMIT: usize = 1024 * 1024;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Message {
    role: String,
    content: String,
}

struct Request {
    port: u16,
    path: &'static str,
    body: String,
}

#[derive(Default)]
struct Session {
    ticket: u64,
    request: Option<Request>,
    socket: Option<TcpStream>,
    sending: bool,
}

#[derive(Default)]
pub(crate) struct Chat(Mutex<Session>);

impl Chat {
    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Session>, String> {
        self.0.lock().map_err(|_| "Chat unavailable.".into())
    }

    pub(crate) fn cancel(&self, ticket: Option<u64>) {
        if let Ok(mut s) = self.lock() {
            if ticket.is_some_and(|id| id != s.ticket) {
                return;
            }
            s.ticket += 1;
            s.request = None;
            s.sending = false;
            if let Some(socket) = s.socket.take() {
                let _ = socket.shutdown(Shutdown::Both);
            }
        }
    }

    fn review(
        &self,
        provider: &str,
        port: u16,
        model: &str,
        messages: Vec<Message>,
    ) -> Result<Value, String> {
        let path = match provider {
            "ollama" => "/api/chat",
            "lmstudio" | "llamacpp" | "compatible" => "/v1/chat/completions",
            _ => return Err("Choose a local provider.".into()),
        };
        if port < 1024
            || model.trim().is_empty()
            || model.len() > 256
            || model.chars().any(char::is_control)
        {
            return Err("Check the model and local port.".into());
        }
        if messages.is_empty()
            || messages.len() > 17
            || messages.len() % 2 == 0
            || messages.iter().enumerate().any(|(i, m)| {
                m.content.trim().is_empty()
                    || m.role != if i % 2 == 0 { "user" } else { "assistant" }
            })
        {
            return Err("Invalid chat history.".into());
        }
        let body = serde_json::to_string_pretty(
            &json!({"model":model,"messages":messages,"stream":false}),
        )
        .unwrap();
        if body.len() > 65536 {
            return Err("Request exceeds 64 KiB. Reduce the selection or omit history.".into());
        }
        let mut s = self.lock()?;
        if s.sending {
            return Err("A request is in progress.".into());
        }
        s.ticket += 1;
        let result = json!({"ticket":s.ticket, "endpoint":format!("http://127.0.0.1:{port}{path}"), "body":body});
        s.request = Some(Request { port, path, body });
        Ok(result)
    }

    fn send(&self, ticket: u64) -> Result<Value, String> {
        let req = {
            let mut s = self.lock()?;
            if s.ticket != ticket {
                return Err("Review the request again.".into());
            }
            let request = s.request.take().ok_or("Review the request again.")?;
            s.sending = true;
            request
        };
        let result = self.exchange(ticket, &req);
        let mut s = self.lock()?;
        if ticket != s.ticket {
            return Err("Stopped.".into());
        }
        s.socket = None;
        s.sending = false;
        result
    }

    fn exchange(&self, ticket: u64, req: &Request) -> Result<Value, String> {
        let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, req.port));
        let mut socket = TcpStream::connect_timeout(&addr, Duration::from_secs(3))
            .map_err(|_| "Cannot connect to the local model server. Check the port.")?;
        {
            let mut s = self.lock()?;
            if ticket != s.ticket {
                return Err("Stopped.".into());
            }
            s.socket = Some(
                socket
                    .try_clone()
                    .map_err(|_| "Cannot monitor local request.")?,
            );
        }
        socket
            .set_write_timeout(Some(Duration::from_secs(5)))
            .map_err(|_| "Cannot configure connection.")?;
        write!(socket,"POST {} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nContent-Type: application/json\r\nAccept: application/json\r\nContent-Length: {}\r\n\r\n{}",
            req.path,req.body.len(),req.body).map_err(|_| "Failed to send to local model.")?;
        let mut reader =
            BufReader::new(Deadline(socket, Instant::now() + Duration::from_secs(180)));
        let bytes = response(&mut reader).map_err(|_| {
            "Incomplete, oversized or unsupported HTTP reply, or local server timed out."
        })?;
        parse_reply(&bytes, req.path == "/api/chat")
    }
}

// Read only bounded, uncompressed replies to a single POST. No redirects,
// proxies, DNS, authentication, cookies, retry or connection reuse.
struct Deadline(TcpStream, Instant);
impl Read for Deadline {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let remaining = self.1.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        self.0.set_read_timeout(Some(remaining))?;
        self.0.read(buf)
    }
}

fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

fn line(input: &mut impl BufRead, budget: &mut usize) -> io::Result<String> {
    let mut buf = Vec::new();
    let n = input.take(*budget as u64).read_until(b'\n', &mut buf)?;
    *budget -= n;
    if !buf.ends_with(b"\r\n") {
        return Err(invalid());
    }
    buf.truncate(n - 2);
    String::from_utf8(buf).map_err(|_| invalid())
}

fn response(input: &mut impl BufRead) -> io::Result<Vec<u8>> {
    let mut budget = 16384;
    let status = line(input, &mut budget)?;
    let mut parts = status.split_whitespace();
    if !matches!(parts.next(), Some("HTTP/1.0" | "HTTP/1.1")) || parts.next() != Some("200") {
        return Err(invalid());
    }
    let mut size = None;
    let mut chunked = false;
    loop {
        let header = line(input, &mut budget)?;
        if header.is_empty() {
            break;
        }
        let (name, value) = header.split_once(':').ok_or_else(invalid)?;
        match name.to_ascii_lowercase().as_str() {
            "content-length" if size.is_none() => {
                size = Some(value.trim().parse::<usize>().map_err(|_| invalid())?)
            }
            "transfer-encoding" if !chunked && value.trim().eq_ignore_ascii_case("chunked") => {
                chunked = true
            }
            "transfer-encoding" | "content-length" | "content-encoding" => return Err(invalid()),
            _ => {}
        }
    }
    let mut data = Vec::new();
    if chunked {
        if size.is_some() {
            return Err(invalid());
        }
        let mut framing = 65536;
        loop {
            let text = line(input, &mut framing)?;
            let n = usize::from_str_radix(text.split(';').next().unwrap(), 16)
                .map_err(|_| invalid())?;
            if n == 0 {
                if !line(input, &mut framing)?.is_empty() {
                    return Err(invalid());
                }
                break;
            }
            let offset = data.len();
            if n > RESPONSE_LIMIT - offset {
                return Err(invalid());
            }
            data.resize(offset + n, 0);
            input.read_exact(&mut data[offset..])?;
            if !line(input, &mut framing)?.is_empty() {
                return Err(invalid());
            }
        }
    } else if let Some(n) = size {
        if n > RESPONSE_LIMIT {
            return Err(invalid());
        }
        data.resize(n, 0);
        input.read_exact(&mut data)?;
    } else {
        input
            .take(RESPONSE_LIMIT as u64 + 1)
            .read_to_end(&mut data)?;
        if data.len() > RESPONSE_LIMIT {
            return Err(invalid());
        }
    }
    Ok(data)
}

fn parse_reply(bytes: &[u8], ollama: bool) -> Result<Value, String> {
    let reply: Value = serde_json::from_slice(bytes).map_err(|_| "Expected a JSON chat reply.")?;
    let (msg, input, output) = if ollama {
        (
            &reply["message"],
            &reply["prompt_eval_count"],
            &reply["eval_count"],
        )
    } else {
        (
            &reply["choices"][0]["message"],
            &reply["usage"]["prompt_tokens"],
            &reply["usage"]["completion_tokens"],
        )
    };
    let text = msg["content"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or("No text in model reply.")?;
    Ok(json!({"text":text,"input":input.as_u64(),"output":output.as_u64()}))
}

#[tauri::command]
pub(crate) fn review_chat(
    chat: State<'_, Chat>,
    provider: String,
    port: u16,
    model: String,
    messages: Vec<Message>,
) -> Result<Value, String> {
    chat.review(&provider, port, &model, messages)
}

#[tauri::command]
pub(crate) fn stop_chat(chat: State<'_, Chat>, ticket: u64) {
    chat.cancel(Some(ticket));
}

#[tauri::command]
pub(crate) async fn send_chat(app: tauri::AppHandle, ticket: u64) -> Result<Value, String> {
    use tauri::Manager;
    tauri::async_runtime::spawn_blocking(move || app.state::<Chat>().send(ticket))
        .await
        .map_err(|_| "Local request interrupted.")?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        net::TcpListener,
        sync::{mpsc, Arc},
        thread,
    };
    fn prompt() -> Vec<Message> {
        vec![Message {
            role: "user".into(),
            content: "Hallo 🌿".into(),
        }]
    }
    fn read_request(socket: &TcpStream) -> (String, String) {
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut input = BufReader::new(socket);
        let mut budget = 4096;
        let method = line(&mut input, &mut budget).unwrap();
        let mut n = 0;
        loop {
            let item = line(&mut input, &mut budget).unwrap();
            if item.is_empty() {
                break;
            }
            if let Some(len) = item.strip_prefix("Content-Length: ") {
                n = len.parse().unwrap();
            }
        }
        let mut data = vec![0; n];
        input.read_exact(&mut data).unwrap();
        (method, String::from_utf8(data).unwrap())
    }

    #[test]
    fn loopback_only_sends_reviewed_bytes_once_and_returns_text() {
        for provider in ["lmstudio", "llamacpp", "compatible", "ollama"] {
            let server = TcpListener::bind("127.0.0.1:0").unwrap();
            let port = server.local_addr().unwrap().port();
            let chat = Chat::default();
            let review = chat.review(provider, port, "test", prompt()).unwrap();
            let ticket = review["ticket"].as_u64().unwrap();
            server.set_nonblocking(true).unwrap();
            assert_eq!(
                server.accept().unwrap_err().kind(),
                io::ErrorKind::WouldBlock
            );
            server.set_nonblocking(false).unwrap();
            let responder = thread::spawn(move || {
                let (mut socket, _) = server.accept().unwrap();
                let (method, body) = read_request(&socket);
                let path = if provider == "ollama" {
                    "/api/chat"
                } else {
                    "/v1/chat/completions"
                };
                assert_eq!(method, format!("POST {path} HTTP/1.1"));
                assert_eq!(body, review["body"]);
                let data=if provider=="ollama"{
                    json!({"message":{"content":"<b>test</b>"},"eval_count":5})
                }else{json!({"choices":[{"message":{"content":"<b>test</b>"}}],"usage":{"completion_tokens":5}})}.to_string();
                write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{}\r\n0\r\n\r\n",
                    data.len(),
                    data
                )
                .unwrap();
            });
            assert_eq!(
                chat.send(ticket).unwrap(),
                json!({"text":"<b>test</b>","input":null,"output":5})
            );
            assert!(chat.send(ticket).is_err());
            responder.join().unwrap();
        }
    }

    #[test]
    fn stopping_closes_socket_and_discards_late_output() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let chat = Arc::new(Chat::default());
        let ticket = chat
            .review(
                "ollama",
                server.local_addr().unwrap().port(),
                "test",
                prompt(),
            )
            .unwrap()["ticket"]
            .as_u64()
            .unwrap();
        let (tx, rx) = mpsc::channel();
        let server = thread::spawn(move || {
            let (mut socket, _) = server.accept().unwrap();
            read_request(&socket);
            tx.send(()).unwrap();
            let result = socket.read(&mut [0u8; 1]);
            assert!(
                matches!(result, Ok(0))
                    || result.is_err_and(|e| e.kind() == io::ErrorKind::ConnectionReset)
            );
        });
        let client = chat.clone();
        let sender = thread::spawn(move || client.send(ticket));
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
        chat.cancel(Some(ticket));
        assert_eq!(sender.join().unwrap().unwrap_err(), "Stopped.");
        server.join().unwrap();
    }

    #[test]
    fn reject_invalid_reviews_and_http_framing() {
        let chat = Chat::default();
        for (provider, port, model) in [
            ("remote", 8080, "m"),
            ("ollama", 80, "m"),
            ("lmstudio", 1234, " "),
        ] {
            assert!(chat.review(provider, port, model, prompt()).is_err());
        }
        let mut big = prompt();
        big[0].content = "x".repeat(65536);
        assert!(chat.review("ollama", 11434, "model", big).is_err());
        let old = chat.review("lmstudio", 1234, "m", prompt()).unwrap()["ticket"]
            .as_u64()
            .unwrap();
        chat.cancel(Some(old));
        assert!(chat.send(old).is_err());
        for raw in [
            "302 Found\r\nLocation: http://example.invalid\r\n\r\n",
            "200 OK\r\nContent-Length: 1048577\r\n\r\n",
            "200 OK\r\nContent-Length: 3\r\n\r\nab",
            "200 OK\r\nTransfer-Encoding: chunked\r\nContent-Length: 0\r\n\r\n0\r\n\r\n",
            "200 OK\r\nTransfer-Encoding: chunked\r\n\r\nfffffff\r\n",
        ] {
            assert!(response(&mut format!("HTTP/1.1 {raw}").as_bytes()).is_err());
        }
        assert_eq!(
            response(&mut &b"HTTP/1.0 200 OK\r\nContent-Length: 2\r\n\r\n{}"[..]).unwrap(),
            b"{}"
        );
        assert!(parse_reply(br#"{"message":{"tool_calls":[]}}"#, true).is_err());
    }
}
