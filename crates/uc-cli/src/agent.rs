use std::{
    env,
    ffi::OsString,
    io::{self, BufRead, BufReader, BufWriter, Write},
    path::PathBuf,
};

use serde_json::{json, Value};

use crate::{project, VERSION};

const MODERN_PROTOCOL_VERSION: &str = "2026-07-28";
const LEGACY_PROTOCOL_VERSIONS: &[&str] = &[
    "2025-11-25",
    "2025-06-18",
    "2025-03-26",
    "2024-11-05",
];
const MAX_MCP_FRAME_BYTES: usize = 4 * 1024 * 1024;
const MAX_MCP_RESPONSE_BYTES: usize = 8 * 1024 * 1024;
const MCP_INSTRUCTIONS: &str = "Read-only UC project tools. The server reads only the explicitly selected UC project and included .uc sources, validates UC without writing files, and never executes generated code. The MCP host controls whether returned project text is shared with a model or service.";

#[derive(Clone)]
struct AgentContext {
    manifest_path: PathBuf,
}

#[derive(Default)]
struct ConnectionState {
    legacy_protocol_version: Option<String>,
}

pub fn run(args: &[OsString]) -> Result<i32, String> {
    if args.is_empty() || args.first().is_some_and(|argument| argument == "--help" || argument == "-h") {
        print_agent_help();
        return Ok(0);
    }
    if args[0] == "apply" {
        return apply_proposal(&args[1..]);
    }
    if args[0] == "preview" {
        return preview_proposal(&args[1..]);
    }
    if args[0] == "undo" {
        return undo_last_apply(&args[1..]);
    }
    if args[0] == "audit" {
        return show_audit_history(&args[1..]);
    }
    Err(format!("unknown agent command '{}'; choose preview, apply, undo, audit, or use 'uc agent --help'", args[0].to_string_lossy()))
}

fn apply_proposal(args: &[OsString]) -> Result<i32, String> {
    if args.first().is_some_and(|argument| argument == "--help" || argument == "-h") {
        print_apply_help();
        return Ok(0);
    }
    let mut proposal_path: Option<PathBuf> = None;
    let mut manifest_path = PathBuf::from("uc.project");
    let mut manifest_seen = false;
    let mut accepted_paths = Vec::new();
    let mut index = 0;
    while index < args.len() {
        match args[index].to_string_lossy().as_ref() {
            "--project" => {
                index += 1;
                let value = args.get(index).ok_or("--project requires a manifest path")?;
                if manifest_seen {
                    return Err("--project may be specified only once".to_owned());
                }
                manifest_path = PathBuf::from(value);
                manifest_seen = true;
            }
            "--accept" => {
                index += 1;
                let value = args.get(index).ok_or("--accept requires an exact included source path")?;
                let value = value.to_str().ok_or("--accept path must be valid UTF-8")?;
                accepted_paths.push(value.to_owned());
            }
            option if option.starts_with('-') => return Err(format!("unknown option '{option}'")),
            _ if proposal_path.is_none() => proposal_path = Some(PathBuf::from(&args[index])),
            _ => return Err("uc agent apply accepts one proposal file; use --project for the manifest".to_owned()),
        }
        index += 1;
    }
    let proposal_path = proposal_path.ok_or("usage: uc agent apply <proposal.json> --accept <source/path> [--accept <source/path> ...] [--project uc.project]")?;
    let result = project::agent_apply_proposal(&manifest_path, &proposal_path, &accepted_paths)?;
    println!("{}", serde_json::to_string_pretty(&result).map_err(|error| format!("cannot serialize apply result: {error}"))?);
    Ok(0)
}

fn preview_proposal(args: &[OsString]) -> Result<i32, String> {
    if args.first().is_some_and(|argument| argument == "--help" || argument == "-h") {
        print_preview_help();
        return Ok(0);
    }
    let mut proposal_path: Option<PathBuf> = None;
    let mut manifest_path = PathBuf::from("uc.project");
    let mut manifest_seen = false;
    let mut json = false;
    let mut index = 0;
    while index < args.len() {
        match args[index].to_string_lossy().as_ref() {
            "--project" => {
                index += 1;
                let value = args.get(index).ok_or("--project requires a manifest path")?;
                if manifest_seen {
                    return Err("--project may be specified only once".to_owned());
                }
                manifest_path = PathBuf::from(value);
                manifest_seen = true;
            }
            "--json" => json = true,
            option if option.starts_with('-') => return Err(format!("unknown option '{option}'")),
            _ if proposal_path.is_none() => proposal_path = Some(PathBuf::from(&args[index])),
            _ => return Err("uc agent preview accepts one proposal file; use --project for the manifest".to_owned()),
        }
        index += 1;
    }
    let proposal_path = proposal_path.ok_or("usage: uc agent preview <proposal.json> [--project uc.project]")?;
    let result = project::agent_preview_proposal(&manifest_path, &proposal_path)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&result).map_err(|error| format!("cannot serialize preview result: {error}"))?);
        return Ok(0);
    }
    let proposal_schema = result["proposalSchemaVersion"].as_str().unwrap_or("unknown");
    let targets = result["validatedTargets"].as_array().into_iter().flatten()
        .filter_map(Value::as_str).collect::<Vec<_>>().join(", ");
    println!("Valid {proposal_schema} proposal for {targets}; writes=false");
    if let Some(changes) = result["changes"].as_array() {
        for change in changes {
            let path = change["path"].as_str().unwrap_or("<invalid path>");
            println!("\n--- {path}");
            if let Some(edits) = change["edits"].as_array() {
                for edit in edits {
                    println!("@@ {}:{} @@", edit["line"].as_u64().unwrap_or(0), edit["column"].as_u64().unwrap_or(0));
                    println!("- {:?}", edit["oldText"].as_str().unwrap_or_default());
                    println!("+ {:?}", edit["newText"].as_str().unwrap_or_default());
                }
            }
        }
    }
    println!("\nTo apply after reviewing, run `uc agent apply <proposal.json>` with one `--accept <path>` per changed file.");
    Ok(0)
}

fn undo_last_apply(args: &[OsString]) -> Result<i32, String> {
    if args.first().is_some_and(|argument| argument == "--help" || argument == "-h") {
        print_undo_help();
        return Ok(0);
    }
    let mut manifest_path = PathBuf::from("uc.project");
    let mut manifest_seen = false;
    let mut accepted_paths = Vec::new();
    let mut index = 0;
    while index < args.len() {
        match args[index].to_string_lossy().as_ref() {
            "--project" => {
                index += 1;
                let value = args.get(index).ok_or("--project requires a manifest path")?;
                if manifest_seen {
                    return Err("--project may be specified only once".to_owned());
                }
                manifest_path = PathBuf::from(value);
                manifest_seen = true;
            }
            "--accept" => {
                index += 1;
                let value = args.get(index).ok_or("--accept requires an exact included source path")?;
                let value = value.to_str().ok_or("--accept path must be valid UTF-8")?;
                accepted_paths.push(value.to_owned());
            }
            option if option.starts_with('-') => return Err(format!("unknown option '{option}'")),
            _ => return Err("uc agent undo accepts no proposal file; use --accept for each changed source path".to_owned()),
        }
        index += 1;
    }
    let result = project::agent_undo_last_apply(&manifest_path, &accepted_paths)?;
    println!("{}", serde_json::to_string_pretty(&result).map_err(|error| format!("cannot serialize undo result: {error}"))?);
    Ok(0)
}

fn show_audit_history(args: &[OsString]) -> Result<i32, String> {
    if args.first().is_some_and(|argument| argument == "--help" || argument == "-h") {
        println!("Usage: uc agent audit [--project uc.project] [--json]\n\nRead and validate the project's .uc-agent-audit.jsonl log. This command does not write files.");
        return Ok(0);
    }
    let mut manifest_path = PathBuf::from("uc.project");
    let mut manifest_seen = false;
    let mut json = false;
    let mut index = 0;
    while index < args.len() {
        match args[index].to_string_lossy().as_ref() {
            "--project" => {
                index += 1;
                let value = args.get(index).ok_or("--project requires a manifest path")?;
                if manifest_seen {
                    return Err("--project may be specified only once".to_owned());
                }
                manifest_path = PathBuf::from(value);
                manifest_seen = true;
            }
            "--json" => json = true,
            option if option.starts_with('-') => return Err(format!("unknown option '{option}'")),
            _ => return Err("uc agent audit accepts no positional arguments".to_owned()),
        }
        index += 1;
    }
    let result = project::agent_audit_history(&manifest_path)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&result).map_err(|error| format!("cannot serialize audit history: {error}"))?);
        return Ok(0);
    }
    let records = result["records"].as_array().ok_or("audit history returned no records array")?;
    if records.is_empty() {
        println!("No agent audit records.");
        return Ok(0);
    }
    println!("{} agent audit records:", records.len());
    for (index, record) in records.iter().enumerate() {
        let operation = record["operation"].as_str().unwrap_or("unknown");
        let timestamp = record["timestampUnixMillis"].as_u64().unwrap_or_default();
        let schema = record["proposalSchemaVersion"].as_str().unwrap_or("-");
        let paths = record["files"].as_array().into_iter().flatten()
            .filter_map(|file| file["path"].as_str()).collect::<Vec<_>>().join(", ");
        println!("{}. {operation} at {timestamp} ms ({schema}) — {paths}", index + 1);
    }
    Ok(0)
}

fn print_agent_help() {
    println!("Usage: uc agent <preview|apply|undo|audit|help>\n\nPreview and validate saved proposals, apply with exact per-source-path acceptance and audit logging, undo the latest apply, or review the audit history.");
}

fn print_preview_help() {
    println!("Usage: uc agent preview <proposal.json> [--project uc.project] [--json]\n\nShow a reviewable diff for a supported saved proposal after checking exact source bytes and validating every configured target. Preview does not write files or execute generated code. Use --json to print the validated preview object.");
}

fn print_apply_help() {
    println!("Usage: uc agent apply <proposal.json> --accept <source/path> [--accept <source/path> ...] [--project uc.project]\n\nApply a saved structuredContent proposal from symbol.rename, function.create, function.delete, or function.update. Each --accept value must exactly match one changed included .uc path, and every changed path must be accepted. The proposal is rechecked against current source bytes and compiled for every configured target before any write. Source files, .uc-agent-audit.jsonl, and a one-step .uc-agent-undo.json checkpoint are published in one rollback-backed transaction. Generated code is never executed.");
}

fn print_undo_help() {
    println!("Usage: uc agent undo --accept <source/path> [--accept <source/path> ...] [--project uc.project]\n\nRestore the previous source text from the latest .uc-agent-undo.json checkpoint. Every path changed by the latest agent apply must be accepted exactly. Undo refuses if any changed source is stale or the restored project fails validation for a configured target. It appends an audit record and marks the checkpoint as used. Generated code is never executed.");
}

/// Serve the MCP endpoint. Every exposed tool computes read-only results.
pub fn run_mcp(args: &[OsString]) -> Result<i32, String> {
    if args.len() > 1 {
        return Err("uc mcp accepts at most one project manifest path".to_owned());
    }
    if args.first().is_some_and(|argument| argument == "--help" || argument == "-h") {
        print_mcp_help();
        return Ok(0);
    }
    if args.first().is_some_and(|argument| argument.to_string_lossy().starts_with('-')) {
        return Err("usage: uc mcp [uc.project]".to_owned());
    }
    let requested_manifest = args
        .first()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("uc.project"));
    let manifest_path = if requested_manifest.is_absolute() {
        requested_manifest
    } else {
        env::current_dir()
            .map_err(|error| format!("cannot resolve current directory: {error}"))?
            .join(requested_manifest)
    };
    project::agent_project_inspect(&manifest_path)?;

    let context = AgentContext { manifest_path };
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = BufReader::new(stdin.lock());
    let mut writer = BufWriter::new(stdout.lock());
    let mut state = ConnectionState::default();

    while let Some(frame) = read_mcp_frame(&mut reader).map_err(|error| format!("MCP stdio input failed: {error}"))? {
        let response = handle_frame(&context, &mut state, &frame);
        if let Some(response) = response {
            write_mcp_response(&mut writer, &response)
                .map_err(|error| format!("MCP stdio output failed: {error}"))?;
        }
    }
    Ok(0)
}

fn print_mcp_help() {
    println!("Usage: uc mcp [uc.project]\n\nServe read-only UC project inspection, validation, typed symbol, symbol search, and compiler-validated rename/function-addition/function-update/function-removal proposal tools using MCP stdio. The selected project is fixed when the server starts. No project files are written and generated code is never executed.");
}

fn read_mcp_frame<R: BufRead>(reader: &mut R) -> io::Result<Option<Vec<u8>>> {
    let mut frame = Vec::new();
    loop {
        let buffer = reader.fill_buf()?;
        if buffer.is_empty() {
            if frame.is_empty() {
                return Ok(None);
            }
            return Err(io::Error::new(io::ErrorKind::InvalidData, "unterminated MCP line"));
        }
        let newline = buffer.iter().position(|byte| *byte == b'\n');
        let consumed = newline.map_or(buffer.len(), |index| index + 1);
        let payload_length = newline.map_or(consumed, |index| index);
        if frame.len().saturating_add(payload_length) > MAX_MCP_FRAME_BYTES {
            reader.consume(consumed);
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("MCP line exceeds the {} MiB limit", MAX_MCP_FRAME_BYTES / (1024 * 1024)),
            ));
        }
        frame.extend_from_slice(&buffer[..payload_length]);
        reader.consume(consumed);
        if newline.is_some() {
            if frame.last() == Some(&b'\r') {
                frame.pop();
            }
            return Ok(Some(frame));
        }
    }
}

fn write_mcp_response<W: Write>(writer: &mut W, response: &Value) -> io::Result<()> {
    let bytes = serde_json::to_vec(response)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    if bytes.len() > MAX_MCP_RESPONSE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("MCP response exceeds the {} MiB limit", MAX_MCP_RESPONSE_BYTES / (1024 * 1024)),
        ));
    }
    writer.write_all(&bytes)?;
    writer.write_all(b"\n")?;
    writer.flush()
}

fn handle_frame(context: &AgentContext, state: &mut ConnectionState, frame: &[u8]) -> Option<Value> {
    let message: Value = match serde_json::from_slice(frame) {
        Ok(message) => message,
        Err(error) => return Some(error_response(Value::Null, -32700, format!("parse error: {error}"), None)),
    };
    handle_message(context, state, message)
}

fn handle_message(context: &AgentContext, state: &mut ConnectionState, message: Value) -> Option<Value> {
    if message.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return Some(error_response(Value::Null, -32600, "invalid JSON-RPC request", None));
    }
    let request_id = message.get("id").cloned().unwrap_or(Value::Null);
    let method = match message.get("method").and_then(Value::as_str) {
        Some(method) => method,
        None => return Some(error_response(request_id, -32600, "request method must be a string", None)),
    };
    let id = message.get("id");
    if id.is_none() {
        return handle_notification(method, state);
    }
    let id = id.unwrap();
    if !valid_request_id(id) {
        return Some(error_response(Value::Null, -32600, "request id must be a string or integer", None));
    }
    let params = message.get("params").unwrap_or(&Value::Null);
    if !params.is_null() && !params.is_object() {
        return Some(error_response(id.clone(), -32602, "request params must be an object", None));
    }

    match method {
        "server/discover" => {
            let version = match modern_request_version(params) {
                Ok(version) => version,
                Err(error) => return Some(error_response(id.clone(), error.code, error.message, error.data)),
            };
            if version != MODERN_PROTOCOL_VERSION {
                return Some(unsupported_version_response(id.clone(), version));
            }
            Some(success_response(id.clone(), discover_result(), true))
        }
        "initialize" => Some(handle_initialize(id.clone(), params, state)),
        "ping" => {
            let modern = match protocol_for_request(params, state) {
                Ok(modern) => modern,
                Err(error) => return Some(error_response(id.clone(), error.code, error.message, error.data)),
            };
            Some(success_response(id.clone(), json!({}), modern))
        }
        "tools/list" => {
            let modern = match protocol_for_request(params, state) {
                Ok(modern) => modern,
                Err(error) => return Some(error_response(id.clone(), error.code, error.message, error.data)),
            };
            let tools = tool_definitions(state.legacy_protocol_version.as_deref(), modern);
            let result = if modern {
                json!({"tools": tools, "ttlMs": 300_000, "cacheScope": "public"})
            } else {
                json!({"tools": tools})
            };
            Some(success_response(id.clone(), result, modern))
        }
        "tools/call" => {
            let modern = match protocol_for_request(params, state) {
                Ok(modern) => modern,
                Err(error) => return Some(error_response(id.clone(), error.code, error.message, error.data)),
            };
            Some(handle_tool_call(context, id.clone(), params, state, modern))
        }
        _ => Some(error_response(id.clone(), -32601, format!("method not found: {method}"), None)),
    }
}

fn handle_notification(method: &str, state: &mut ConnectionState) -> Option<Value> {
    match method {
        "notifications/initialized" if state.legacy_protocol_version.is_some() => None,
        "notifications/cancelled" => None,
        _ => None,
    }
}

fn handle_initialize(id: Value, params: &Value, state: &mut ConnectionState) -> Value {
    let Some(protocol_version) = params.get("protocolVersion").and_then(Value::as_str) else {
        return error_response(id, -32602, "initialize requires protocolVersion", None);
    };
    let Some(capabilities) = params.get("capabilities").filter(|value| value.is_object()) else {
        return error_response(id, -32602, "initialize requires a capabilities object", None);
    };
    let Some(client_info) = params.get("clientInfo").filter(|value| value.is_object()) else {
        return error_response(id, -32602, "initialize requires a clientInfo object", None);
    };
    let _ = (capabilities, client_info);
    if !LEGACY_PROTOCOL_VERSIONS.contains(&protocol_version) {
        return error_response(
            id,
            -32602,
            format!("unsupported legacy protocol version '{protocol_version}'"),
            Some(json!({"supported": LEGACY_PROTOCOL_VERSIONS})),
        );
    }
    state.legacy_protocol_version = Some(protocol_version.to_owned());
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": {
            "protocolVersion": protocol_version,
            "capabilities": {"tools": {"listChanged": false}},
            "serverInfo": {"name": "uc-agent", "version": VERSION},
            "instructions": MCP_INSTRUCTIONS,
        }
    })
}

struct RpcError {
    code: i64,
    message: String,
    data: Option<Value>,
}

fn protocol_for_request(params: &Value, state: &ConnectionState) -> Result<bool, RpcError> {
    if params.get("_meta").is_some() {
        let version = modern_request_version(params)?;
        if version != MODERN_PROTOCOL_VERSION {
            return Err(RpcError {
                code: -32022,
                message: "unsupported protocol version".to_owned(),
                data: Some(json!({"supported": [MODERN_PROTOCOL_VERSION], "requested": version})),
            });
        }
        Ok(true)
    } else if state.legacy_protocol_version.is_some() {
        Ok(false)
    } else {
        Err(RpcError {
            code: -32602,
            message: "request requires MCP _meta or a legacy initialize handshake".to_owned(),
            data: None,
        })
    }
}

fn modern_request_version(params: &Value) -> Result<&str, RpcError> {
    let metadata = params.get("_meta").and_then(Value::as_object).ok_or_else(|| RpcError {
        code: -32602,
        message: "modern MCP request requires a _meta object".to_owned(),
        data: None,
    })?;
    let version = metadata
        .get("io.modelcontextprotocol/protocolVersion")
        .and_then(Value::as_str)
        .ok_or_else(|| RpcError {
            code: -32602,
            message: "modern MCP request requires io.modelcontextprotocol/protocolVersion".to_owned(),
            data: None,
        })?;
    if !metadata.get("io.modelcontextprotocol/clientCapabilities").is_some_and(Value::is_object) {
        return Err(RpcError {
            code: -32602,
            message: "modern MCP request requires io.modelcontextprotocol/clientCapabilities".to_owned(),
            data: None,
        });
    }
    Ok(version)
}

fn discover_result() -> Value {
    json!({
        "supportedVersions": [MODERN_PROTOCOL_VERSION],
        "capabilities": {"tools": {}},
        "_meta": {"io.modelcontextprotocol/serverInfo": {"name": "uc-agent", "version": VERSION}},
        "instructions": MCP_INSTRUCTIONS,
        "ttlMs": 300_000,
        "cacheScope": "public",
    })
}

fn success_response(id: Value, mut result: Value, modern: bool) -> Value {
    if modern {
        if let Some(object) = result.as_object_mut() {
            object.insert("resultType".to_owned(), json!("complete"));
            object.insert(
                "_meta".to_owned(),
                json!({"io.modelcontextprotocol/serverInfo": {"name": "uc-agent", "version": VERSION}}),
            );
        }
    }
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn error_response(id: Value, code: i64, message: impl Into<String>, data: Option<Value>) -> Value {
    let mut error = json!({"code": code, "message": message.into()});
    if let Some(data) = data {
        error["data"] = data;
    }
    json!({"jsonrpc": "2.0", "id": id, "error": error})
}

fn unsupported_version_response(id: Value, requested: &str) -> Value {
    error_response(
        id,
        -32022,
        "unsupported protocol version",
        Some(json!({"supported": [MODERN_PROTOCOL_VERSION], "requested": requested})),
    )
}

fn valid_request_id(id: &Value) -> bool {
    id.as_str().is_some() || id.as_i64().is_some() || id.as_u64().is_some()
}

fn tool_definitions(legacy_version: Option<&str>, modern: bool) -> Vec<Value> {
    let mut tools = vec![
        json!({
            "name": "compiler.validate",
            "title": "Validate UC project",
            "description": "Compile all included UC sources for every configured target and return diagnostics. This operation does not write files or execute generated code.",
            "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false},
            "annotations": {
                "title": "Validate UC project",
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        }),
        json!({
            "name": "file.inspect",
            "title": "Read included UC source",
            "description": "Read one normalized project-relative path that is an included .uc source. Excluded files and all non-UC files are unavailable.",
            "inputSchema": {
                "type": "object",
                "properties": {"path": {"type": "string", "description": "Normalized project-relative .uc path using '/' separators"}},
                "required": ["path"],
                "additionalProperties": false
            },
            "annotations": {
                "title": "Read included UC source",
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        }),
        json!({
            "name": "function.create",
            "title": "Preview UC function addition",
            "description": "Propose appending exactly one parsed UC function to an included source file. Returns an insertion edit only when the complete project validates for every configured target; never writes files or executes generated code.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": {"type": "string", "minLength": 1, "maxLength": 1024, "description": "Normalized included project-relative .uc path"},
                    "source": {"type": "string", "minLength": 1, "maxLength": 65536, "description": "Exactly one complete top-level UC function, without imports"}
                },
                "required": ["path", "source"],
                "additionalProperties": false
            },
            "annotations": {
                "title": "Preview UC function addition",
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        }),
        json!({
            "name": "function.delete",
            "title": "Preview UC function removal",
            "description": "Propose removing a typed function by stable decimal function ID. Returns source-local deletions only when the changed project validates for every configured target; never writes files or executes generated code.",
            "inputSchema": {
                "type": "object",
                "properties": {"functionId": {"type": "string", "pattern": "^[0-9]+$", "maxLength": 20}},
                "required": ["functionId"],
                "additionalProperties": false
            },
            "annotations": {
                "title": "Preview UC function removal",
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        }),
        json!({
            "name": "function.update",
            "title": "Preview UC function update",
            "description": "Propose replacing a typed function declaration by stable decimal ID. The replacement must preserve its name and export visibility; edits are returned only when the changed project validates for every configured target.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "functionId": {"type": "string", "pattern": "^[0-9]+$", "maxLength": 20},
                    "source": {"type": "string", "minLength": 1, "maxLength": 65536, "description": "Exactly one complete top-level UC function without imports"}
                },
                "required": ["functionId", "source"],
                "additionalProperties": false
            },
            "annotations": {
                "title": "Preview UC function update",
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        }),
        json!({
            "name": "project.inspect",
            "title": "Inspect UC project",
            "description": "Return the resolved UC project format, targets, split mode, output root, included source paths, and exclusions. Does not compile or write files.",
            "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false},
            "annotations": {
                "title": "Inspect UC project",
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        }),
        json!({
            "name": "project.symbols",
            "title": "List UC symbols",
            "description": "Return type-checked functions, parameters, and local variables with types, stable symbol IDs, and source locations for each configured target. Targets with type errors include diagnostics and no symbols. Use compiler.validate for full project validation. Does not write files or execute generated code.",
            "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false},
            "annotations": {
                "title": "List UC symbols",
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        }),
        json!({
            "name": "symbol.inspect",
            "title": "Inspect UC symbol",
            "description": "Find a typed UC symbol by its stable decimal symbol ID. An optional target selects one configured target; without it, results are grouped by all configured targets.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "symbolId": {"type": "string", "pattern": "^[0-9]+$", "maxLength": 20},
                    "target": {"type": "string", "enum": ["python", "javascript", "rust"]}
                },
                "required": ["symbolId"],
                "additionalProperties": false
            },
            "annotations": {
                "title": "Inspect UC symbol",
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        }),
        json!({
            "name": "symbol.rename",
            "title": "Preview UC symbol rename",
            "description": "Propose renaming a typed symbol by stable decimal ID. Returns source-local edits only when the change validates for every configured target; never writes files or executes generated code.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "symbolId": {"type": "string", "pattern": "^[0-9]+$", "maxLength": 20},
                    "newName": {"type": "string", "minLength": 1, "maxLength": 256}
                },
                "required": ["symbolId", "newName"],
                "additionalProperties": false
            },
            "annotations": {
                "title": "Preview UC symbol rename",
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        }),
        json!({
            "name": "symbol.search",
            "title": "Search UC symbols",
            "description": "Search type-checked function, parameter, and local-variable names using a case-insensitive substring. Optional filters select symbol kind, included source path, and configured target. Use compiler.validate for full project validation.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": {"type": "string", "minLength": 1, "maxLength": 256},
                    "kind": {"type": "string", "enum": ["function", "parameter", "local"]},
                    "path": {"type": "string", "description": "Normalized included project-relative .uc path"},
                    "target": {"type": "string", "enum": ["python", "javascript", "rust"]}
                },
                "required": ["query"],
                "additionalProperties": false
            },
            "annotations": {
                "title": "Search UC symbols",
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        }),
    ];
    if !modern && matches!(legacy_version, Some("2024-11-05")) {
        for tool in &mut tools {
            tool.as_object_mut().unwrap().remove("annotations");
            tool.as_object_mut().unwrap().remove("title");
        }
    }
    tools
}

fn handle_tool_call(
    context: &AgentContext,
    id: Value,
    params: &Value,
    state: &ConnectionState,
    modern: bool,
) -> Value {
    let Some(name) = params.get("name").and_then(Value::as_str) else {
        return error_response(id, -32602, "tools/call requires a tool name", None);
    };
    let arguments = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
    let Some(arguments_object) = arguments.as_object() else {
        return error_response(id, -32602, "tool arguments must be an object", None);
    };
    let result = match name {
        "project.inspect" if arguments_object.is_empty() => {
            project::agent_project_inspect(&context.manifest_path)
        }
        "function.create" => {
            let allowed = ["path", "source"];
            if arguments_object.keys().any(|key| !allowed.contains(&key.as_str())) {
                Err("function.create accepts only path and source".to_owned())
            } else {
                let path = arguments.get("path").and_then(Value::as_str);
                let source = arguments.get("source").and_then(Value::as_str);
                if path.is_none() || source.is_none() {
                    Err("function.create requires string path and source arguments".to_owned())
                } else {
                    project::agent_function_create(&context.manifest_path, path.unwrap(), source.unwrap())
                }
            }
        }
        "function.delete" => {
            let allowed = ["functionId"];
            if arguments_object.keys().any(|key| !allowed.contains(&key.as_str())) {
                Err("function.delete accepts only functionId".to_owned())
            } else if let Some(function_id) = arguments.get("functionId").and_then(Value::as_str) {
                project::agent_function_delete(&context.manifest_path, function_id)
            } else {
                Err("function.delete requires a string functionId argument".to_owned())
            }
        }
        "function.update" => {
            let allowed = ["functionId", "source"];
            if arguments_object.keys().any(|key| !allowed.contains(&key.as_str())) {
                Err("function.update accepts only functionId and source".to_owned())
            } else {
                let function_id = arguments.get("functionId").and_then(Value::as_str);
                let source = arguments.get("source").and_then(Value::as_str);
                if function_id.is_none() || source.is_none() {
                    Err("function.update requires string functionId and source arguments".to_owned())
                } else {
                    project::agent_function_update(&context.manifest_path, function_id.unwrap(), source.unwrap())
                }
            }
        }
        "project.symbols" if arguments_object.is_empty() => {
            project::agent_symbols(&context.manifest_path)
        }
        "symbol.search" => {
            let allowed = ["query", "kind", "path", "target"];
            if arguments_object.keys().any(|key| !allowed.contains(&key.as_str())) {
                Err("symbol.search accepts only query, kind, path, and target".to_owned())
            } else {
                let query = arguments.get("query").and_then(Value::as_str);
                let kind = arguments.get("kind").and_then(Value::as_str);
                let path = arguments.get("path").and_then(Value::as_str);
                let target = arguments.get("target").and_then(Value::as_str);
                if query.is_none()
                    || arguments.get("kind").is_some_and(|value| !value.is_string())
                    || arguments.get("path").is_some_and(|value| !value.is_string())
                    || arguments.get("target").is_some_and(|value| !value.is_string())
                {
                    Err("symbol.search requires a string query and string optional filters".to_owned())
                } else {
                    project::agent_symbol_search(&context.manifest_path, query.unwrap(), kind, path, target)
                }
            }
        }
        "symbol.inspect" => {
            let allowed = ["symbolId", "target"];
            if arguments_object.keys().any(|key| !allowed.contains(&key.as_str())) {
                Err("symbol.inspect accepts only symbolId and target".to_owned())
            } else {
                let symbol_id = arguments.get("symbolId").and_then(Value::as_str);
                let target = arguments.get("target").and_then(Value::as_str);
                if symbol_id.is_none()
                    || arguments.get("target").is_some_and(|value| !value.is_string())
                {
                    Err("symbol.inspect requires a string symbolId and optional string target".to_owned())
                } else {
                    project::agent_symbol_inspect(&context.manifest_path, symbol_id.unwrap(), target)
                }
            }
        }
        "symbol.rename" => {
            let allowed = ["symbolId", "newName"];
            if arguments_object.keys().any(|key| !allowed.contains(&key.as_str())) {
                Err("symbol.rename accepts only symbolId and newName".to_owned())
            } else {
                let symbol_id = arguments.get("symbolId").and_then(Value::as_str);
                let new_name = arguments.get("newName").and_then(Value::as_str);
                if symbol_id.is_none() || new_name.is_none() {
                    Err("symbol.rename requires string symbolId and newName arguments".to_owned())
                } else {
                    project::agent_symbol_rename(&context.manifest_path, symbol_id.unwrap(), new_name.unwrap())
                }
            }
        }
        "compiler.validate" if arguments_object.is_empty() => {
            project::agent_validate(&context.manifest_path)
        }
        "file.inspect" => {
            if arguments_object.len() != 1 {
                Err("file.inspect accepts only the required 'path' argument".to_owned())
            } else if let Some(path) = arguments.get("path").and_then(Value::as_str) {
                project::agent_file_inspect(&context.manifest_path, path)
            } else {
                Err("file.inspect requires a string 'path' argument".to_owned())
            }
        }
        "project.inspect" | "project.symbols" | "compiler.validate" => {
            Err(format!("{name} does not accept arguments"))
        }
        _ => return error_response(id, -32602, format!("unknown tool '{name}'"), None),
    };
    let tool_result = match result {
        Ok(value) => tool_result(value, false, modern, state.legacy_protocol_version.as_deref()),
        Err(message) => tool_error_result(message, modern),
    };
    success_response(id, tool_result, modern)
}

fn tool_result(value: Value, is_error: bool, modern: bool, legacy_version: Option<&str>) -> Value {
    let text = serde_json::to_string(&value).unwrap_or_else(|_| "{}".to_owned());
    let mut result = json!({"content": [{"type": "text", "text": text}], "isError": is_error});
    if modern || legacy_version.is_some_and(|version| matches!(version, "2025-11-25" | "2025-06-18")) {
        result["structuredContent"] = value;
    }
    result
}

fn tool_error_result(message: String, modern: bool) -> Value {
    let mut result = json!({"content": [{"type": "text", "text": message}], "isError": true});
    if modern {
        result["resultType"] = json!("complete");
    }
    result
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        io::{BufReader, Cursor},
        time::{SystemTime, UNIX_EPOCH},
    };

    use super::*;

    struct TestProject {
        root: PathBuf,
    }

    impl TestProject {
        fn new(manifest: &str, sources: &[(&str, &str)]) -> Self {
            // Parallel tests can see the same Windows clock tick.
            static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let unique = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
            let root = env::temp_dir().join(format!("uc-agent-mcp-{}-{unique}-{id}", std::process::id()));
            fs::create_dir(&root).unwrap();
            fs::write(root.join("uc.project"), manifest).unwrap();
            for (relative, contents) in sources {
                let path = root.join(relative);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, contents).unwrap();
            }
            Self { root }
        }

        fn manifest(&self) -> PathBuf {
            self.root.join("uc.project")
        }
    }

    impl Drop for TestProject {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn modern_meta() -> Value {
        json!({"_meta": {
            "io.modelcontextprotocol/protocolVersion": MODERN_PROTOCOL_VERSION,
            "io.modelcontextprotocol/clientCapabilities": {},
            "io.modelcontextprotocol/clientInfo": {"name": "test-client", "version": "1.0"}
        }})
    }

    #[test]
    fn modern_discovery_and_tool_list_are_protocol_shaped_and_deterministic() {
        let project = TestProject::new(
            "UC-PROJECT 1\ntarget=python\nsource=src/main.uc\noutput=build/main.py\n",
            &[("src/main.uc", "fn main() {}\n")],
        );
        let context = AgentContext { manifest_path: project.manifest() };
        let mut state = ConnectionState::default();
        let mut discover = modern_meta();
        discover["jsonrpc"] = json!("2.0");
        discover["id"] = json!(1);
        discover["method"] = json!("server/discover");
        discover["params"] = json!({"_meta": modern_meta()["_meta"]});
        let discover_response = handle_message(&context, &mut state, discover).unwrap();
        assert_eq!(discover_response["result"]["resultType"], "complete");
        assert_eq!(discover_response["result"]["supportedVersions"][0], MODERN_PROTOCOL_VERSION);
        assert_eq!(discover_response["result"]["capabilities"]["tools"], json!({}));

        let mut list = modern_meta();
        list["jsonrpc"] = json!("2.0");
        list["id"] = json!(2);
        list["method"] = json!("tools/list");
        list["params"] = json!({"_meta": modern_meta()["_meta"]});
        let list_response = handle_message(&context, &mut state, list).unwrap();
        let names = list_response["result"]["tools"].as_array().unwrap()
            .iter().map(|tool| tool["name"].as_str().unwrap()).collect::<Vec<_>>();
        assert_eq!(names, ["compiler.validate", "file.inspect", "function.create", "function.delete", "function.update", "project.inspect", "project.symbols", "symbol.inspect", "symbol.rename", "symbol.search"]);
        assert!(list_response["result"]["tools"][0]["annotations"]["readOnlyHint"].as_bool().unwrap());
        assert_eq!(state.legacy_protocol_version, None);
    }

    #[test]
    fn modern_requests_require_protocol_and_client_capability_metadata() {
        let project = TestProject::new(
            "UC-PROJECT 1\ntarget=python\nsource=src/main.uc\noutput=build/main.py\n",
            &[("src/main.uc", "fn main() {}\n")],
        );
        let context = AgentContext { manifest_path: project.manifest() };
        let mut state = ConnectionState::default();
        let response = handle_message(&context, &mut state, json!({
            "jsonrpc": "2.0", "id": 4, "method": "tools/list", "params": {"_meta": {}}
        })).unwrap();
        assert_eq!(response["error"]["code"], -32602);
        assert!(response["error"]["message"].as_str().unwrap().contains("protocolVersion"));
    }

    #[test]
    fn legacy_handshake_supports_initialize_and_tools() {
        let project = TestProject::new(
            "UC-PROJECT 1\ntarget=python\nsource=src/main.uc\noutput=build/main.py\n",
            &[("src/main.uc", "fn main() {}\n")],
        );
        let context = AgentContext { manifest_path: project.manifest() };
        let mut state = ConnectionState::default();
        let initialized = handle_message(&context, &mut state, json!({
            "jsonrpc": "2.0", "id": "init", "method": "initialize", "params": {
                "protocolVersion": "2025-11-25",
                "capabilities": {},
                "clientInfo": {"name": "test-client", "version": "1.0"}
            }
        })).unwrap();
        assert_eq!(initialized["result"]["protocolVersion"], "2025-11-25");
        assert!(handle_message(&context, &mut state, json!({
            "jsonrpc": "2.0", "method": "notifications/initialized"
        })).is_none());
        let listed = handle_message(&context, &mut state, json!({
            "jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}
        })).unwrap();
        assert_eq!(listed["result"]["tools"].as_array().unwrap().len(), 10);
        assert!(listed["result"].get("resultType").is_none());
    }

    #[test]
    fn source_read_is_confined_to_included_uc_files() {
        let project = TestProject::new(
            "UC-PROJECT 4\ntarget=python\nsourceRoot=src\noutput=build/main.py\nsplit=single\nexclude=src/private.uc\n",
            &[
                ("src/main.uc", "fn main() { print(\"🐾\"); }\n"),
                ("src/private.uc", "fn hidden() {}\n"),
                ("notes.txt", "not UC\n"),
            ],
        );
        let included = project::agent_file_inspect(&project.manifest(), "src/main.uc").unwrap();
        assert!(included["readOnly"].as_bool().unwrap());
        assert!(included["contents"].as_str().unwrap().contains("🐾"));
        assert!(project::agent_file_inspect(&project.manifest(), "src/private.uc").is_err());
        assert!(project::agent_file_inspect(&project.manifest(), "../notes.txt").is_err());
        assert!(project::agent_file_inspect(&project.manifest(), "notes.txt").is_err());
    }

    #[test]
    fn function_create_proposes_an_all_target_split_insertion_without_writing() {
        let project = TestProject::new(
            "UC-PROJECT 5\ntarget=python\ntargets=python,javascript\nsourceRoot=src\noutput=build\nsplit=function\n",
            &[
                ("src/lib.uc", "export fn add(left: Int, right: Int) -> Int {\n    return left + right;\n}\n"),
                ("src/main.uc", "import \"src/lib.uc\";\nfn main() {\n    print(add(2, 3));\n}\n"),
            ],
        );
        let original = fs::read_to_string(project.root.join("src/lib.uc")).unwrap();
        let proposal = project::agent_function_create(
            &project.manifest(),
            "src/lib.uc",
            "export fn subtract(left: Int, right: Int) -> Int {\n    return left - right;\n}",
        ).unwrap();

        assert_eq!(proposal["schemaVersion"], "uc.agent.function-create/1");
        assert_eq!(proposal["path"], "src/lib.uc");
        assert_eq!(proposal["functionName"], "subtract");
        assert_eq!(proposal["valid"], true);
        assert_eq!(proposal["writes"], false);
        assert_eq!(proposal["executesGeneratedCode"], false);
        assert_eq!(proposal["changes"].as_array().unwrap().len(), 1);
        assert_eq!(proposal["changes"][0]["path"], "src/lib.uc");
        assert_eq!(proposal["changes"][0]["edits"][0]["startOffset"], original.len());
        assert_eq!(proposal["changes"][0]["edits"][0]["oldText"], "");
        assert_eq!(proposal["changes"][0]["edits"][0]["newText"], "\nexport fn subtract(left: Int, right: Int) -> Int {\n    return left - right;\n}\n");
        assert_eq!(proposal["diagnosticCount"], 0);
        assert_eq!(proposal["diagnosticsTruncated"], false);
        assert_eq!(proposal["diagnostics"].as_array().unwrap().len(), 0);
        assert_eq!(fs::read_to_string(project.root.join("src/lib.uc")).unwrap(), original);
        assert!(!project.root.join("build").exists());
    }

    #[test]
    fn function_create_rejects_bad_inputs_and_withholds_conflicting_edits() {
        let project = TestProject::new(
            "UC-PROJECT 4\ntarget=python\nsourceRoot=src\noutput=build/main.py\nsplit=single\nexclude=src/private.uc\n",
            &[
                ("src/main.uc", "fn main() {}\n"),
                ("src/private.uc", "fn hidden() {}\n"),
            ],
        );
        assert!(project::agent_function_create(&project.manifest(), "src/main.uc", "fn first() {}\nfn second() {}\n").is_err());
        assert!(project::agent_function_create(&project.manifest(), "src/private.uc", "fn extra() {}\n").is_err());
        assert!(project::agent_function_create(&project.manifest(), "../main.uc", "fn extra() {}\n").is_err());
        assert!(project::agent_function_create(&project.manifest(), "src/main.uc", &" ".repeat(65 * 1024)).is_err());

        let original = fs::read_to_string(project.root.join("src/main.uc")).unwrap();
        let conflict = project::agent_function_create(&project.manifest(), "src/main.uc", "fn main() {}\n").unwrap();
        assert_eq!(conflict["valid"], false);
        assert_eq!(conflict["changes"].as_array().unwrap().len(), 0);
        assert!(conflict["diagnostics"].as_array().unwrap().iter().any(|item| item["severity"] == "error"));
        assert_eq!(fs::read_to_string(project.root.join("src/main.uc")).unwrap(), original);
        assert!(!project.root.join("build").exists());
    }

    #[test]
    fn api_delete_keeps_the_next_function_private_and_update_preserves_annotations() {
        let header = "@target(python) @api(\"/api/status\") ";
        let function = "export fn status() -> String { return \"ok\"; }";
        let source = format!("{header}{function}\nfn private_value() -> String {{ return \"private\"; }}\nfn main() {{}}");
        let p = TestProject::new(
            "UC-PROJECT 1\ntarget=python\nsource=src/main.uc\noutput=main.py\n",
            &[("src/main.uc", &source)],
        );
        let symbols = project::agent_symbols(&p.manifest()).unwrap();
        let symbol = symbols["targets"][0]["symbols"].as_array().unwrap().iter().find(|f| f["name"] == "status").unwrap();
        assert_eq!(symbol["apiPath"], "/api/status");
        let id = symbol["id"].as_str().unwrap();
        let delete = project::agent_function_delete(&p.manifest(), id).unwrap();
        assert_eq!(delete["changes"][0]["edits"][0]["oldText"], format!("{header}{function}"));
        let update = project::agent_function_update(&p.manifest(), id, &function.replace("ok","ready")).unwrap();
        assert_eq!(update["changes"][0]["edits"][0]["oldText"], function);
        assert_eq!(fs::read_to_string(p.root.join("src/main.uc")).unwrap(), source);
    }

    #[test]
    fn function_delete_proposes_exported_function_removal_for_every_target() {
        let project = TestProject::new(
            "UC-PROJECT 5\ntarget=python\ntargets=python,javascript\nsourceRoot=src\noutput=build\nsplit=function\n",
            &[
                ("src/lib.uc", "export fn utility() {}\n"),
                ("src/main.uc", "import \"src/lib.uc\";\nfn main() {\n    print(\"ok\");\n}\n"),
            ],
        );
        let original = fs::read_to_string(project.root.join("src/lib.uc")).unwrap();
        let symbols = project::agent_symbols(&project.manifest()).unwrap();
        let function_id = symbols["targets"][0]["symbols"].as_array().unwrap()
            .iter()
            .find(|symbol| symbol["kind"] == "function" && symbol["name"] == "utility")
            .unwrap()["id"].as_str().unwrap();
        let proposal = project::agent_function_delete(&project.manifest(), function_id).unwrap();

        assert_eq!(proposal["schemaVersion"], "uc.agent.function-delete/1");
        assert_eq!(proposal["functionId"], function_id);
        assert_eq!(proposal["functionName"], "utility");
        assert_eq!(proposal["found"], true);
        assert_eq!(proposal["valid"], true);
        assert_eq!(proposal["writes"], false);
        assert_eq!(proposal["executesGeneratedCode"], false);
        assert_eq!(proposal["changes"].as_array().unwrap().len(), 1);
        assert_eq!(proposal["changes"][0]["path"], "src/lib.uc");
        assert_eq!(proposal["changes"][0]["edits"][0]["oldText"], "export fn utility() {}");
        assert_eq!(proposal["changes"][0]["edits"][0]["newText"], "");
        assert_eq!(proposal["diagnosticCount"], 0);
        assert_eq!(proposal["diagnosticsTruncated"], false);
        assert_eq!(fs::read_to_string(project.root.join("src/lib.uc")).unwrap(), original);
        assert!(!project.root.join("build").exists());
    }

    #[test]
    fn function_delete_rejects_invalid_ids_and_withholds_invalid_removals() {
        let project = TestProject::new(
            "UC-PROJECT 1\ntarget=python\nsource=src/main.uc\noutput=build/main.py\n",
            &[("src/main.uc", "fn helper() {}\nfn main() {\n    helper();\n}\n")],
        );
        assert!(project::agent_function_delete(&project.manifest(), "not-a-number").is_err());
        assert!(project::agent_function_delete(&project.manifest(), &"0".repeat(21)).is_err());
        let symbols = project::agent_symbols(&project.manifest()).unwrap();
        let function_id = |name: &str| {
            symbols["targets"][0]["symbols"].as_array().unwrap()
                .iter()
                .find(|symbol| symbol["kind"] == "function" && symbol["name"] == name)
                .unwrap()["id"].as_str().unwrap()
        };
        let helper = project::agent_function_delete(&project.manifest(), function_id("helper")).unwrap();
        assert_eq!(helper["found"], true);
        assert_eq!(helper["valid"], false);
        assert_eq!(helper["changes"].as_array().unwrap().len(), 0);
        assert!(helper["diagnostics"].as_array().unwrap().iter().any(|item| item["severity"] == "error"));

        let main = project::agent_function_delete(&project.manifest(), function_id("main")).unwrap();
        assert_eq!(main["found"], true);
        assert_eq!(main["valid"], false);
        assert_eq!(main["changes"].as_array().unwrap().len(), 0);
        let missing = project::agent_function_delete(&project.manifest(), "18446744073709551615").unwrap();
        assert_eq!(missing["found"], false);
        assert_eq!(missing["valid"], false);
        assert_eq!(missing["changes"].as_array().unwrap().len(), 0);
        assert_eq!(fs::read_to_string(project.root.join("src/main.uc")).unwrap(), "fn helper() {}\nfn main() {\n    helper();\n}\n");
        assert!(!project.root.join("build").exists());
    }

    #[test]
    fn function_update_proposes_same_name_replacement_for_every_target() {
        let project = TestProject::new(
            "UC-PROJECT 5\ntarget=python\ntargets=python,javascript\nsourceRoot=src\noutput=build\nsplit=function\n",
            &[
                ("src/lib.uc", "export fn add(left: Int, right: Int) -> Int {\n    return left + right;\n}\n"),
                ("src/main.uc", "import \"src/lib.uc\";\nfn main() {\n    print(add(2, 3));\n}\n"),
            ],
        );
        let original = fs::read_to_string(project.root.join("src/lib.uc")).unwrap();
        let symbols = project::agent_symbols(&project.manifest()).unwrap();
        let function_id = symbols["targets"][0]["symbols"].as_array().unwrap()
            .iter()
            .find(|symbol| symbol["kind"] == "function" && symbol["name"] == "add")
            .unwrap()["id"].as_str().unwrap();
        let proposal = project::agent_function_update(
            &project.manifest(),
            function_id,
            "export fn add(left: Int, right: Int) -> Int {\n    return left - right;\n}",
        ).unwrap();

        assert_eq!(proposal["schemaVersion"], "uc.agent.function-update/1");
        assert_eq!(proposal["functionId"], function_id);
        assert_eq!(proposal["functionName"], "add");
        assert_eq!(proposal["found"], true);
        assert_eq!(proposal["valid"], true);
        assert_eq!(proposal["writes"], false);
        assert_eq!(proposal["executesGeneratedCode"], false);
        assert_eq!(proposal["changes"].as_array().unwrap().len(), 1);
        assert_eq!(proposal["changes"][0]["path"], "src/lib.uc");
        assert!(proposal["changes"][0]["edits"][0]["oldText"].as_str().unwrap().contains("left + right"));
        assert_eq!(proposal["changes"][0]["edits"][0]["newText"], "export fn add(left: Int, right: Int) -> Int {\n    return left - right;\n}");
        assert_eq!(proposal["diagnosticCount"], 0);
        assert_eq!(fs::read_to_string(project.root.join("src/lib.uc")).unwrap(), original);
        assert!(!project.root.join("build").exists());
    }

    #[test]
    fn function_update_rejects_signature_changes_that_break_targets() {
        let project = TestProject::new(
            "UC-PROJECT 5\ntarget=python\ntargets=python,javascript\nsourceRoot=src\noutput=build\nsplit=single\n",
            &[
                ("src/lib.uc", "export fn add(value: Int) -> Int {\n    return value;\n}\n"),
                ("src/main.uc", "import \"src/lib.uc\";\nfn main() {\n    print(add(2));\n}\n"),
            ],
        );
        let original = fs::read_to_string(project.root.join("src/lib.uc")).unwrap();
        let symbols = project::agent_symbols(&project.manifest()).unwrap();
        let function_id = symbols["targets"][0]["symbols"].as_array().unwrap()
            .iter()
            .find(|symbol| symbol["kind"] == "function" && symbol["name"] == "add")
            .unwrap()["id"].as_str().unwrap();
        assert!(project::agent_function_update(&project.manifest(), function_id, "export fn other() {}\n").is_err());
        assert!(project::agent_function_update(&project.manifest(), function_id, "fn add() {}\n").is_err());
        let conflict = project::agent_function_update(
            &project.manifest(),
            function_id,
            "export fn add(value: Bool) -> Int {\n    return 1;\n}\n",
        ).unwrap();
        assert_eq!(conflict["found"], true);
        assert_eq!(conflict["valid"], false);
        assert_eq!(conflict["changes"].as_array().unwrap().len(), 0);
        assert!(conflict["diagnostics"].as_array().unwrap().iter().any(|item| item["severity"] == "error"));
        assert_eq!(fs::read_to_string(project.root.join("src/lib.uc")).unwrap(), original);
        assert!(!project.root.join("build").exists());
    }

    #[test]
    fn flask_agent_reports_binding_errors_without_writes() {
        let project = TestProject::new(
            "UC-PROJECT 6\nframework=flask\ntarget=python\nsource=src/main.uc\noutput=uc_routes.py\nsplit=single\n",
            &[("src/main.uc", "fn main() {}\n")],
        );
        assert_eq!(project::agent_project_inspect(&project.manifest()).unwrap()["framework"], "flask");
        let result = project::agent_validate(&project.manifest()).unwrap();
        assert_eq!(result["valid"], false);
        assert!(result.to_string().contains("UC4001"));
        assert!(!project.root.join("uc_routes.py").exists());
    }

    #[test]
    fn validation_covers_each_target_without_creating_outputs() {
        let project = TestProject::new(
            "UC-PROJECT 5\ntarget=python\ntargets=python,javascript,rust\nsource=src/main.uc\noutput=build\nsplit=single\n",
            &[("src/main.uc", "fn main() { print(\"ok\"); }\n")],
        );
        let result = project::agent_validate(&project.manifest()).unwrap();
        assert_eq!(result["valid"], true);
        assert_eq!(result["targets"].as_array().unwrap().len(), 3);
        assert_eq!(result["writes"], false);
        assert_eq!(result["executesGeneratedCode"], false);
        assert!(!project.root.join("build").exists());
    }

    #[test]
    fn symbol_listing_returns_typed_symbols_with_source_local_locations() {
        let mut main_source = String::from("import \"src/lib.uc\";\nfn main() {\n    let answer: Int = add(4);\n    print(answer);\n");
        for index in 0..=2_000 {
            main_source.push_str(&format!("    let bulk{index}: Int = {index};\n"));
        }
        main_source.push_str("}\n");
        let project = TestProject::new(
            "UC-PROJECT 5\ntarget=python\ntargets=python,javascript\nsourceRoot=src\noutput=build\nsplit=single\n",
            &[
                ("src/lib.uc", "export fn add(value: Int) -> Int {\n    return value;\n}\n"),
                ("src/main.uc", &main_source),
            ],
        );
        let result = project::agent_symbols(&project.manifest()).unwrap();
        assert_eq!(result["schemaVersion"], "uc.agent.symbols/1");
        assert_eq!(result["writes"], false);
        assert_eq!(result["executesGeneratedCode"], false);
        let targets = result["targets"].as_array().unwrap();
        assert_eq!(targets.len(), 2);
        for target in targets {
            assert_eq!(target["typeChecked"], true);
            assert_eq!(target["symbolCount"], 2_005);
            assert_eq!(target["symbols"].as_array().unwrap().len(), 2_000);
            assert_eq!(target["truncated"], true);
            let symbols = target["symbols"].as_array().unwrap();
            assert!(symbols.iter().any(|symbol| {
                symbol["kind"] == "function" && symbol["name"] == "add" && symbol["exported"] == true
            }));
            let parameter = symbols.iter().find(|symbol| symbol["kind"] == "parameter").unwrap();
            assert_eq!(parameter["name"], "value");
            assert_eq!(parameter["type"], "Int");
            assert_eq!(parameter["sourcePath"], "src/lib.uc");
            assert_eq!(parameter["location"]["line"], 1);
            let local = symbols.iter().find(|symbol| symbol["kind"] == "local").unwrap();
            assert_eq!(local["name"], "answer");
            assert_eq!(local["sourcePath"], "src/main.uc");
            assert_eq!(local["location"]["line"], 3);
            assert!(local["id"].as_str().is_some());
        }
        let search = project::agent_symbol_search(
            &project.manifest(),
            "ANS",
            Some("local"),
            Some("src/main.uc"),
            Some("javascript"),
        ).unwrap();
        assert_eq!(search["schemaVersion"], "uc.agent.search/1");
        assert_eq!(search["query"], "ANS");
        assert_eq!(search["targets"].as_array().unwrap().len(), 1);
        assert_eq!(search["targets"][0]["target"], "javascript");
        assert_eq!(search["targets"][0]["matchCount"], 1);
        assert_eq!(search["targets"][0]["matches"][0]["name"], "answer");
        let local_id = targets[0]["symbols"].as_array().unwrap()
            .iter()
            .find(|symbol| symbol["kind"] == "local" && symbol["name"] == "answer")
            .unwrap()["id"].as_str().unwrap();
        let inspected = project::agent_symbol_inspect(&project.manifest(), local_id, Some("python")).unwrap();
        assert_eq!(inspected["schemaVersion"], "uc.agent.symbol-inspect/1");
        assert_eq!(inspected["symbolId"], local_id);
        assert_eq!(inspected["targets"][0]["found"], true);
        assert_eq!(inspected["targets"][0]["matches"][0]["name"], "answer");
        let missing = project::agent_symbol_inspect(&project.manifest(), "18446744073709551615", Some("python")).unwrap();
        assert_eq!(missing["targets"][0]["found"], false);
        let bounded_search = project::agent_symbol_search(
            &project.manifest(),
            "BULK",
            Some("local"),
            Some("src/main.uc"),
            Some("javascript"),
        ).unwrap();
        assert_eq!(bounded_search["targets"][0]["matchCount"], 2_001);
        assert_eq!(bounded_search["targets"][0]["matches"].as_array().unwrap().len(), 2_000);
        assert_eq!(bounded_search["targets"][0]["truncated"], true);
    }

    #[test]
    fn symbol_listing_returns_diagnostics_for_invalid_sources() {
        let project = TestProject::new(
            "UC-PROJECT 1\ntarget=python\nsource=src/main.uc\noutput=build/main.py\n",
            &[("src/main.uc", "fn main() { print(missing); }\n")],
        );
        let result = project::agent_symbols(&project.manifest()).unwrap();
        let target = &result["targets"][0];
        assert_eq!(target["typeChecked"], false);
        assert_eq!(target["symbols"].as_array().unwrap().len(), 0);
        assert!(target["diagnostics"].as_array().unwrap().iter().any(|diagnostic| diagnostic["code"] == "UC2031"));
    }

    #[test]
    fn symbol_rename_proposes_cross_file_edits_for_all_targets_without_writing() {
        let project = TestProject::new(
            "UC-PROJECT 5\ntarget=python\ntargets=python,javascript\nsourceRoot=src\noutput=build\nsplit=function\n",
            &[
                ("src/lib.uc", "export fn add(value: Int) -> Int {\n    return value;\n}\n"),
                ("src/main.uc", "import \"src/lib.uc\";\nfn main() {\n    let answer: Int = add(4);\n    print(answer);\n}\n"),
            ],
        );
        let original_library = fs::read_to_string(project.root.join("src/lib.uc")).unwrap();
        let original_main = fs::read_to_string(project.root.join("src/main.uc")).unwrap();
        let symbols = project::agent_symbols(&project.manifest()).unwrap();
        let symbol_list = symbols["targets"][0]["symbols"].as_array().unwrap();
        let symbol_id = |kind: &str, name: &str| {
            symbol_list.iter()
                .find(|symbol| symbol["kind"] == kind && symbol["name"] == name)
                .unwrap()["id"].as_str().unwrap()
        };

        let function = project::agent_symbol_rename(&project.manifest(), symbol_id("function", "add"), "sum").unwrap();
        assert_eq!(function["schemaVersion"], "uc.agent.rename/1");
        assert_eq!(function["found"], true);
        assert_eq!(function["kind"], "function");
        assert_eq!(function["oldName"], "add");
        assert_eq!(function["valid"], true);
        assert_eq!(function["writes"], false);
        assert_eq!(function["executesGeneratedCode"], false);
        assert_eq!(function["changes"].as_array().unwrap().len(), 2);
        assert_eq!(function["changes"][0]["path"], "src/lib.uc");
        assert_eq!(function["changes"][0]["edits"].as_array().unwrap().len(), 1);
        assert_eq!(function["changes"][1]["path"], "src/main.uc");
        assert_eq!(function["changes"][1]["edits"].as_array().unwrap().len(), 1);
        assert_eq!(function["changes"][1]["edits"][0]["oldText"], "add");
        assert_eq!(function["changes"][1]["edits"][0]["newText"], "sum");

        let parameter = project::agent_symbol_rename(&project.manifest(), symbol_id("parameter", "value"), "item").unwrap();
        assert_eq!(parameter["valid"], true);
        assert_eq!(parameter["kind"], "parameter");
        assert_eq!(parameter["changes"][0]["path"], "src/lib.uc");
        assert_eq!(parameter["changes"][0]["edits"].as_array().unwrap().len(), 2);

        let local = project::agent_symbol_rename(&project.manifest(), symbol_id("local", "answer"), "result").unwrap();
        assert_eq!(local["valid"], true);
        assert_eq!(local["kind"], "local");
        assert_eq!(local["changes"][0]["path"], "src/main.uc");
        assert_eq!(local["changes"][0]["edits"].as_array().unwrap().len(), 2);
        assert_eq!(fs::read_to_string(project.root.join("src/lib.uc")).unwrap(), original_library);
        assert_eq!(fs::read_to_string(project.root.join("src/main.uc")).unwrap(), original_main);
        assert!(!project.root.join("build").exists());
    }

    #[test]
    fn symbol_rename_rejects_invalid_names_and_withholds_conflicting_proposals() {
        let project = TestProject::new(
            "UC-PROJECT 5\ntarget=python\ntargets=python,javascript\nsourceRoot=src\noutput=build\nsplit=single\n",
            &[("src/main.uc", "fn helper() {}\n@target(javascript)\nfn conflict() {}\nfn main() {}\n")],
        );
        let symbols = project::agent_symbols(&project.manifest()).unwrap();
        let helper_id = symbols["targets"][0]["symbols"].as_array().unwrap()
            .iter()
            .find(|symbol| symbol["kind"] == "function" && symbol["name"] == "helper")
            .unwrap()["id"].as_str().unwrap();
        assert!(project::agent_symbol_rename(&project.manifest(), helper_id, "two words").is_err());
        assert!(project::agent_symbol_rename(&project.manifest(), helper_id, "if").is_err());
        assert!(project::agent_symbol_rename(&project.manifest(), helper_id, "length").is_err());
        assert!(project::agent_symbol_rename(&project.manifest(), helper_id, "print").is_err());
        assert!(project::agent_symbol_rename(&project.manifest(), "not-a-number", "renamed").is_err());
        assert!(project::agent_symbol_rename(&project.manifest(), &"0".repeat(21), "renamed").is_err());
        let missing = project::agent_symbol_rename(&project.manifest(), "18446744073709551615", "renamed").unwrap();
        assert_eq!(missing["found"], false);
        assert_eq!(missing["valid"], false);
        let unchanged = project::agent_symbol_rename(&project.manifest(), helper_id, "helper").unwrap();
        assert_eq!(unchanged["valid"], true);
        assert_eq!(unchanged["changes"].as_array().unwrap().len(), 0);
        let conflict = project::agent_symbol_rename(&project.manifest(), helper_id, "main").unwrap();
        assert_eq!(conflict["found"], true);
        assert_eq!(conflict["valid"], false);
        assert_eq!(conflict["changes"].as_array().unwrap().len(), 0);
        assert!(conflict["diagnostics"].as_array().unwrap().iter().any(|item| item["severity"] == "error"));
        let target_conflict = project::agent_symbol_rename(&project.manifest(), helper_id, "conflict").unwrap();
        assert_eq!(target_conflict["valid"], false);
        assert_eq!(target_conflict["changes"].as_array().unwrap().len(), 0);
        assert!(target_conflict["diagnostics"].as_array().unwrap().iter().any(|item| {
            item["target"] == "javascript" && item["severity"] == "error"
        }));
        assert_eq!(fs::read_to_string(project.root.join("src/main.uc")).unwrap(), "fn helper() {}\n@target(javascript)\nfn conflict() {}\nfn main() {}\n");
        assert!(!project.root.join("build").exists());
    }

    #[test]
    fn symbol_rename_keeps_nested_shadowed_locals_separate() {
        let source = "fn main() {\n    let value: Int = 1;\n    let values: Array<Int> = [value, 2];\n    print(values[value - 1]);\n    if (true) {\n        let value: Int = 2;\n        print(value);\n    }\n    print(value);\n}\n";
        let project = TestProject::new(
            "UC-PROJECT 1\ntarget=python\nsource=src/main.uc\noutput=build/main.py\n",
            &[("src/main.uc", source)],
        );
        let symbols = project::agent_symbols(&project.manifest()).unwrap();
        let inner = symbols["targets"][0]["symbols"].as_array().unwrap()
            .iter()
            .find(|symbol| symbol["kind"] == "local" && symbol["name"] == "value" && symbol["location"]["line"] == 6)
            .unwrap();
        let result = project::agent_symbol_rename(
            &project.manifest(),
            inner["id"].as_str().unwrap(),
            "innerValue",
        ).unwrap();
        assert_eq!(result["valid"], true);
        assert_eq!(result["changes"].as_array().unwrap().len(), 1);
        assert_eq!(result["changes"][0]["edits"].as_array().unwrap().len(), 2);
        assert_eq!(result["changes"][0]["edits"][0]["line"], 6);
        assert_eq!(result["changes"][0]["edits"][1]["line"], 7);

        let outer = symbols["targets"][0]["symbols"].as_array().unwrap()
            .iter()
            .find(|symbol| symbol["kind"] == "local" && symbol["name"] == "value" && symbol["location"]["line"] == 2)
            .unwrap();
        let outer_result = project::agent_symbol_rename(
            &project.manifest(),
            outer["id"].as_str().unwrap(),
            "outerValue",
        ).unwrap();
        assert_eq!(outer_result["valid"], true);
        assert_eq!(outer_result["changes"][0]["edits"].as_array().unwrap().len(), 4);
        assert_eq!(fs::read_to_string(project.root.join("src/main.uc")).unwrap(), source);
        assert!(!project.root.join("build").exists());
    }

    #[test]
    fn symbol_rename_handles_for_loop_bindings() {
        let source = "fn main() {\n    let values: Array<Int> = [1, 2];\n    for value in values {\n        print(value);\n    }\n}\n";
        let project = TestProject::new(
            "UC-PROJECT 1\ntarget=python\nsource=src/main.uc\noutput=build/main.py\n",
            &[("src/main.uc", source)],
        );
        let symbols = project::agent_symbols(&project.manifest()).unwrap();
        let binding = symbols["targets"][0]["symbols"].as_array().unwrap()
            .iter()
            .find(|symbol| symbol["kind"] == "local" && symbol["name"] == "value")
            .unwrap();
        assert_eq!(binding["type"], "Int");
        assert_eq!(binding["location"]["line"], 3);

        let proposal = project::agent_symbol_rename(
            &project.manifest(),
            binding["id"].as_str().unwrap(),
            "score",
        ).unwrap();
        assert_eq!(proposal["valid"], true);
        assert_eq!(proposal["changes"].as_array().unwrap().len(), 1);
        let edits = proposal["changes"][0]["edits"].as_array().unwrap();
        assert_eq!(edits.len(), 2);
        assert!(edits.iter().all(|edit| edit["newText"] == "score"));
        assert_eq!(fs::read_to_string(project.root.join("src/main.uc")).unwrap(), source);
        assert!(!project.root.join("build").exists());
    }

    #[test]
    fn symbol_rename_refuses_to_return_a_truncated_edit_set() {
        let mut source = String::from("fn helper() {}\nfn main() {\n");
        for _ in 0..2_000 {
            source.push_str("    helper();\n");
        }
        source.push_str("}\n");
        let project = TestProject::new(
            "UC-PROJECT 1\ntarget=python\nsource=src/main.uc\noutput=build/main.py\n",
            &[("src/main.uc", &source)],
        );
        let symbols = project::agent_symbols(&project.manifest()).unwrap();
        let helper_id = symbols["targets"][0]["symbols"].as_array().unwrap()
            .iter()
            .find(|symbol| symbol["kind"] == "function" && symbol["name"] == "helper")
            .unwrap()["id"].as_str().unwrap();
        assert!(project::agent_symbol_rename(&project.manifest(), helper_id, "renamed")
            .unwrap_err().contains("edit limit"));
        assert_eq!(fs::read_to_string(project.root.join("src/main.uc")).unwrap(), source);
        assert!(!project.root.join("build").exists());
    }

    #[test]
    fn symbol_search_rejects_invalid_filters_and_unincluded_paths() {
        let project = TestProject::new(
            "UC-PROJECT 4\ntarget=python\nsourceRoot=src\noutput=build\nsplit=single\nexclude=src/private.uc\n",
            &[
                ("src/main.uc", "fn main() { print(\"ok\"); }\n"),
                ("src/private.uc", "fn hidden() {}\n"),
            ],
        );
        assert!(project::agent_symbol_search(&project.manifest(), "", None, None, None).is_err());
        assert!(project::agent_symbol_search(&project.manifest(), "ma", Some("module"), None, None).is_err());
        assert!(project::agent_symbol_search(&project.manifest(), "ma", None, Some("src/private.uc"), None).is_err());
        assert!(project::agent_symbol_search(&project.manifest(), "ma", None, None, Some("rust")).is_err());
        let oversized_query = "界".repeat(257);
        assert!(project::agent_symbol_search(&project.manifest(), &oversized_query, None, None, None).is_err());
        assert!(project::agent_symbol_inspect(&project.manifest(), "not-a-number", None).is_err());
        assert!(project::agent_symbol_inspect(&project.manifest(), &"0".repeat(21), None).is_err());
        assert!(project::agent_symbol_inspect(&project.manifest(), "1", Some("rust")).is_err());
    }

    #[test]
    fn stdio_frames_are_newline_delimited_and_bounded() {
        let mut reader = BufReader::new(Cursor::new(b"{\"a\":1}\r\n{\"b\":2}\n".to_vec()));
        assert_eq!(read_mcp_frame(&mut reader).unwrap().unwrap(), b"{\"a\":1}");
        assert_eq!(read_mcp_frame(&mut reader).unwrap().unwrap(), b"{\"b\":2}");
        assert!(read_mcp_frame(&mut reader).unwrap().is_none());

        let mut unterminated = BufReader::new(Cursor::new(b"{\"a\":1}".to_vec()));
        assert_eq!(read_mcp_frame(&mut unterminated).unwrap_err().kind(), io::ErrorKind::InvalidData);
    }
}
