use std::{
    collections::{HashMap, HashSet},
    io::{self, BufRead, BufReader, Write},
};

use serde_json::{Value, json};
use uc_core::{
    ast,
    compile, compile_function_split_sources, compile_sources,
    diagnostic::{Diagnostic, Severity, Span},
    lexer::{self, TokenKind},
    parser,
    semantic::{self, SymbolId, TypedExpression, TypedExpressionKind, TypedFunction, TypedStatement, TypedStatementKind},
    SourceUnit, Target,
};

const MAX_MESSAGE_BYTES: usize = 16 * 1024 * 1024;
const MAX_HEADER_BYTES: usize = 8 * 1024;

pub fn run() -> Result<i32, String> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = BufReader::new(stdin.lock());
    let mut writer = stdout.lock();
    let mut session = Session::default();

    while !session.exit_requested {
        let message = read_message(&mut reader)
            .map_err(|error| format!("invalid LSP message: {error}"))?;
        let Some(message) = message else { break };
        for response in session.handle(message) {
            write_message(&mut writer, &response)
                .map_err(|error| format!("cannot write LSP response: {error}"))?;
        }
    }
    Ok(if session.shutdown_requested { 0 } else { 1 })
}

fn read_message<R: BufRead>(reader: &mut R) -> io::Result<Option<Value>> {
    let mut content_length = None;
    let mut header_bytes = 0;
    loop {
        let mut line = String::new();
        let bytes_read = reader.read_line(&mut line)?;
        if bytes_read == 0 {
            if content_length.is_none() {
                return Ok(None);
            }
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "message ended inside headers"));
        }
        header_bytes += bytes_read;
        if header_bytes > MAX_HEADER_BYTES {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "headers exceed 8 KiB limit"));
        }
        if line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("content-length") {
                if content_length.is_some() {
                    return Err(io::Error::new(io::ErrorKind::InvalidData, "duplicate Content-Length header"));
                }
                content_length = Some(value.trim().parse::<usize>().map_err(|_| {
                    io::Error::new(io::ErrorKind::InvalidData, "invalid Content-Length header")
                })?);
            }
        }
    }
    let length = content_length
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "missing Content-Length header"))?;
    if length > MAX_MESSAGE_BYTES {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "message exceeds 16 MiB limit"));
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    serde_json::from_slice(&body)
        .map(Some)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

fn write_message<W: Write>(writer: &mut W, message: &Value) -> io::Result<()> {
    let body = serde_json::to_vec(message).map_err(io::Error::other)?;
    write!(writer, "Content-Length: {}\r\n\r\n", body.len())?;
    writer.write_all(&body)?;
    writer.flush()
}

#[derive(Default)]
struct Session {
    documents: HashMap<String, OpenDocument>,
    project_symbols: HashMap<String, ProjectFunctionSymbol>,
    project_symbols_dirty: bool,
    workspace_target: Option<String>,
    workspace_split: bool,
    shutdown_requested: bool,
    exit_requested: bool,
}

struct OpenDocument {
    docs: HashMap<usize, String>,
    text: String,
    version: Option<i64>,
    source_path: Option<String>,
    symbols: Vec<IndexedSymbol>,
    models: Vec<ast::Model>,
    signatures: Vec<CallSignature>,
    imports: HashSet<String>,
}

impl OpenDocument {
    fn new(uri: &str, text: &str, version: Option<i64>) -> Self {
        let (tokens, _) = lexer::lex(text);
        let (program, _) = parser::parse(&tokens);
        let symbols = symbol_index(&tokens, &program);
        let docs = program.functions.iter().filter_map(|function| {
            function_docs(text, &tokens, function.span.start.offset)
                .map(|doc| (function.name_span.start.offset, doc))
        }).collect();
        Self {
            docs,
            text: text.to_owned(),
            version,
            source_path: source_path_from_studio_uri(uri),
            symbols,
            models: program.models,
            signatures: program.functions.into_iter().map(CallSignature::from).collect(),
            imports: program.imports.into_iter().map(|import| import.path).collect(),
        }
    }
}

#[derive(Clone)]
struct ProjectOccurrence {
    uri: String,
    span: Span,
}

#[derive(Clone)]
struct ProjectFunctionSymbol {
    name: String,
    description: String,
    source_path: String,
    exported: bool,
    declaration: ProjectOccurrence,
    occurrences: Vec<ProjectOccurrence>,
}

impl Session {
    fn handle(&mut self, message: Value) -> Vec<Value> {
        let Some(method) = message.get("method").and_then(Value::as_str) else {
            return Vec::new();
        };
        let request_id = message.get("id").cloned();
        let params = message.get("params").unwrap_or(&Value::Null);
        match method {
            "initialize" => request_id
                .map(|id| {
                    vec![json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "capabilities": {
                                "textDocumentSync": { "openClose": true, "change": 2 },
                                "completionProvider": {},
                                "signatureHelpProvider": { "triggerCharacters": ["(", ","], "retriggerCharacters": [")"] },
                                "inlayHintProvider": true,
                                "semanticTokensProvider": {
                                    "legend": {"tokenTypes": uc_core::semantic_tokens::TYPES,
                                        "tokenModifiers": uc_core::semantic_tokens::MODIFIERS},
                                    "full": true
                                },
                                "documentFormattingProvider": true,
                                "codeActionProvider": { "codeActionKinds": ["quickfix"] },
                                "definitionProvider": true,
                                "documentSymbolProvider": true,
                                "hoverProvider": true,
                                "referencesProvider": true,
                                "renameProvider": { "prepareProvider": true }
                            },
                            "serverInfo": {
                                "name": "uc-language-server",
                                "version": env!("CARGO_PKG_VERSION")
                            }
                        }
                    })]
                })
                .unwrap_or_default(),
            "initialized" => Vec::new(),
            "workspace/didChangeConfiguration" => {
                self.workspace_target = params
                    .get("settings")
                    .and_then(|settings| settings.get("uc"))
                    .and_then(|settings| settings.get("target"))
                    .and_then(Value::as_str)
                    .filter(|target| matches!(*target, "python" | "javascript" | "rust"))
                    .map(str::to_owned);
                self.workspace_split = params
                    .get("settings")
                    .and_then(|settings| settings.get("uc"))
                    .and_then(|settings| settings.get("split"))
                    .and_then(Value::as_str)
                    == Some("function");
                self.project_symbols_dirty = true;
                Vec::new()
            }
            "shutdown" => {
                self.shutdown_requested = true;
                request_id
                    .map(|id| vec![json!({"jsonrpc": "2.0", "id": id, "result": null})])
                    .unwrap_or_default()
            }
            "exit" => {
                self.exit_requested = true;
                Vec::new()
            }
            "textDocument/didOpen" => self.did_open(params),
            "textDocument/didChange" => self.did_change(params),
            "textDocument/didClose" => self.did_close(params),
            "textDocument/completion" => request_id
                .map(|id| vec![json!({"jsonrpc": "2.0", "id": id, "result": self.completions(params)})])
                .unwrap_or_default(),
            "textDocument/formatting" => request_id
                .map(|id| vec![json!({"jsonrpc":"2.0", "id":id, "result":self.format_document(params)})])
                .unwrap_or_default(),
            "textDocument/codeAction" => request_id
                .map(|id| vec![json!({"jsonrpc": "2.0", "id": id, "result": self.quick_fixes(params)})])
                .unwrap_or_default(),
            "textDocument/semanticTokens/full" => request_id
                .map(|id| vec![json!({"jsonrpc":"2.0", "id":id, "result": self.semantic_tokens(params)})])
                .unwrap_or_default(),
            "textDocument/inlayHint" => request_id
                .map(|id| vec![json!({"jsonrpc": "2.0", "id": id, "result": self.inlay_hints(params)})])
                .unwrap_or_default(),
            "textDocument/signatureHelp" => request_id
                .map(|id| vec![json!({"jsonrpc": "2.0", "id": id, "result": self.signature_help(params)})])
                .unwrap_or_default(),
            "textDocument/documentSymbol" => request_id
                .map(|id| vec![json!({"jsonrpc": "2.0", "id": id, "result": self.document_symbols(params)})])
                .unwrap_or_default(),
            "textDocument/definition" => request_id
                .map(|id| vec![json!({"jsonrpc": "2.0", "id": id, "result": self.definition(params)})])
                .unwrap_or_default(),
            "textDocument/hover" => request_id
                .map(|id| vec![json!({"jsonrpc": "2.0", "id": id, "result": self.hover(params)})])
                .unwrap_or_default(),
            "textDocument/references" => request_id
                .map(|id| vec![json!({"jsonrpc": "2.0", "id": id, "result": self.references(params)})])
                .unwrap_or_default(),
            "textDocument/prepareRename" => request_id
                .map(|id| vec![json!({"jsonrpc": "2.0", "id": id, "result": self.prepare_rename(params)})])
                .unwrap_or_default(),
            "textDocument/rename" => request_id
                .map(|id| vec![json!({"jsonrpc": "2.0", "id": id, "result": self.rename(params)})])
                .unwrap_or_default(),
            _ => request_id
                .map(|id| {
                    vec![json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": {"code": -32601, "message": "Method not found"}
                    })]
                })
                .unwrap_or_default(),
        }
    }

    fn did_open(&mut self, params: &Value) -> Vec<Value> {
        let Some(document) = params.get("textDocument") else { return Vec::new() };
        let (Some(uri), Some(text)) = (
            document.get("uri").and_then(Value::as_str),
            document.get("text").and_then(Value::as_str),
        ) else {
            return Vec::new();
        };
        let version = document.get("version").and_then(Value::as_i64);
        self.documents.insert(uri.to_owned(), OpenDocument::new(uri, text, version));
        self.project_symbols_dirty = true;
        vec![publish_diagnostics(uri, version, text)]
    }

    fn did_change(&mut self, params: &Value) -> Vec<Value> {
        let Some(document) = params.get("textDocument") else { return Vec::new() };
        let Some(uri) = document.get("uri").and_then(Value::as_str) else { return Vec::new() };
        let Some(changes) = params.get("contentChanges").and_then(Value::as_array) else {
            return Vec::new();
        };
        if changes.is_empty() {
            return Vec::new();
        }
        let version = document.get("version").and_then(Value::as_i64);
        let Some(current) = self.documents.get(uri) else { return Vec::new() };
        if current.version.zip(version).is_some_and(|(current, incoming)| incoming <= current) {
            return Vec::new();
        }
        let Some(text) = apply_content_changes(&current.text, changes) else { return Vec::new() };
        self.documents.insert(uri.to_owned(), OpenDocument::new(uri, &text, version));
        self.project_symbols_dirty = true;
        vec![publish_diagnostics(uri, version, &text)]
    }

    fn did_close(&mut self, params: &Value) -> Vec<Value> {
        let Some(uri) = params
            .get("textDocument")
            .and_then(|document| document.get("uri"))
            .and_then(Value::as_str)
        else {
            return Vec::new();
        };
        self.documents.remove(uri);
        self.project_symbols_dirty = true;
        vec![json!({
            "jsonrpc": "2.0",
            "method": "textDocument/publishDiagnostics",
            "params": {"uri": uri, "diagnostics": []}
        })]
    }

    fn visible_models<'a>(&'a self, uri: &'a str) -> impl Iterator<Item = &'a ast::Model> + 'a {
        let workspace = uri.strip_prefix("uc-studio://").and_then(|s| s.split_once('/')).map(|p| p.0);
        self.documents.iter().filter(move |(candidate, _)| {
            candidate.as_str() == uri || workspace.is_some_and(|id| {
                candidate.strip_prefix("uc-studio://").and_then(|s| s.split_once('/'))
                    .is_some_and(|(other, _)| other == id)
            })
        }).flat_map(|(_, doc)| doc.models.iter())
    }

    fn completions(&mut self, params: &Value) -> Vec<Value> {
        self.rebuild_project_symbols();
        let Some(uri) = params
            .get("textDocument")
            .and_then(|document| document.get("uri"))
            .and_then(Value::as_str)
        else {
            return Vec::new();
        };
        let Some(document) = self.documents.get(uri) else { return Vec::new() };
        let hidden: HashSet<_> = document.signatures.iter()
            .filter(|s| s.target.as_ref().is_some_and(|t| Some(t) != self.workspace_target.as_ref()))
            .map(|s| s.offset).collect();
        let mut items: Vec<Value> = document.symbols
            .iter()
            .filter(|symbol| symbol.scope_open.is_none() && !hidden.contains(&symbol.declaration.start.offset))
            .map(|symbol| function_completion(&symbol.name, &symbol.description, document.docs.get(&symbol.declaration.start.offset)))
            .collect();
        if let Some(source_path) = &document.source_path {
            let imported_paths = &document.imports;
            let mut labels: HashSet<String> = items.iter()
                .filter_map(|item| item.get("label").and_then(Value::as_str).map(str::to_owned))
                .collect();
            for symbol in self.project_symbols.values() {
                if (symbol.source_path == *source_path || (symbol.exported && imported_paths.contains(&symbol.source_path)))
                    && labels.insert(symbol.name.clone())
                {
                    let docs = self.documents.get(&symbol.declaration.uri)
                        .and_then(|doc| doc.docs.get(&symbol.declaration.span.start.offset));
                    items.push(function_completion(&symbol.name, &symbol.description, docs));
                }
            }
        }
        let mut models = self.visible_models(uri).collect::<Vec<_>>();
        models.sort_by_key(|model| &model.name);
        for model in models {
            items.push(json!({"label": model.name, "kind": 22,
                "detail": format!("model {}({})", model.name, model_params(model).join(", "))}));
        }
        let Some(position) = params.get("position") else { return items };
        let (Some(line), Some(character)) = (
            position.get("line").and_then(Value::as_u64),
            position.get("character").and_then(Value::as_u64),
        ) else {
            return items;
        };
        let Some(offset) = offset_at_position(&document.text, line as usize, character as usize) else {
            return items;
        };
        let (tokens, _) = lexer::lex(&document.text);
        let active_scopes = block_stack_at(&tokens, offset);
        let mut locals: Vec<_> = document.symbols
            .iter()
            .cloned()
            .filter(|symbol| {
                symbol.scope_open.is_some_and(|scope| {
                    symbol.declaration.start.offset < offset && active_scopes.contains(&scope)
                })
            })
            .collect();
        locals.sort_by_key(|symbol| std::cmp::Reverse(symbol.declaration.start.offset));
        let mut visible_names = HashSet::new();
        for symbol in locals {
            if visible_names.insert(symbol.name.clone()) {
                items.push(json!({
                    "label": symbol.name,
                    "kind": 6,
                    "detail": symbol.description
                }));
            }
        }
        for label in ["print", "length", "arrayAppend", "assert", "dbGet", "dbPage", "dbKeys", "dbInsert", "dbUpdate", "dbDelete", "model", "fn", "let", "var", "return", "break", "continue", "if", "else", "while", "for", "in", "true", "false"] {
            items.push(json!({"label": label, "kind": 14}));
        }
        items
    }

    fn format_document(&self, params: &Value) -> Option<Vec<Value>> {
        let source = &self.documents.get(params["textDocument"]["uri"].as_str()?)?.text;
        let options = &params["options"];
        let indent = if options["insertSpaces"] == false { "\t".to_owned() } else {
            " ".repeat(options["tabSize"].as_u64().unwrap_or(4).clamp(1, 16) as usize)
        };
        let edits = uc_core::format::edits(source, &indent).ok()?;
        if edits.is_empty() { return Some(Vec::new()); }
        Some(vec![json!({
            "range":{"start":{"line":0,"character":0},"end":lsp_position(source, source.len())},
            "newText":uc_core::format::apply(source, &edits)
        })])
    }

    fn quick_fixes(&self, params: &Value) -> Vec<Value> {
        if params["context"]["only"].as_array().is_some_and(|kinds| !kinds.iter().any(|k| k == "quickfix")) {
            return Vec::new();
        }
        let Some(uri) = params["textDocument"]["uri"].as_str() else { return Vec::new() };
        let Some(document) = self.documents.get(uri) else { return Vec::new() };
        let (Some(first), Some(last)) = (params["range"]["start"]["line"].as_u64(), params["range"]["end"]["line"].as_u64())
            else { return Vec::new() };
        let source = &document.text;
        let (tokens, lexical) = lexer::lex(source);
        if !lexical.is_empty() { return Vec::new(); }
        let (_, diagnostics) = parser::parse(&tokens);
        let mut actions = Vec::new();
        // Bound speculative parsing even when a client requests the entire document.
        for diagnostic in diagnostics.iter().filter(|d| d.expected_punctuation.is_some()).filter(|d| {
            d.span.start.line as u64 > first
        }).take(8) {
            let index = tokens.partition_point(|token| token.span.start.offset < diagnostic.span.start.offset);
            let Some(previous) = index.checked_sub(1).and_then(|i| tokens.get(i)) else { continue };
            if previous.span.end.line as u64 > last.saturating_add(1) { break; }
            if previous.span.end.line as u64 <= first && diagnostic.span.start.line as u64 > last.saturating_add(1) { continue; }
            let Some(mark) = diagnostic.expected_punctuation else { continue };
            let offset = previous.span.end.offset;
            let mut candidate = source.clone();
            candidate.insert_str(offset, mark);
            let (new_tokens, errors) = lexer::lex(&candidate);
            if !errors.is_empty() { continue; }
            let (_, remaining) = parser::parse(&new_tokens);
            if remaining.len() >= diagnostics.len() || remaining.iter().any(|d|
                d.span.start.offset >= offset && d.span.start.offset <= diagnostic.span.start.offset + mark.len()
            ) { continue; }
            let position = lsp_position(source, offset);
            let edit = json!({"range":{"start":position,"end":position}, "newText":mark});
            actions.push(json!({
                "title":format!("Insert '{mark}'"), "kind":"quickfix",
                "diagnostics":[diagnostic_json(diagnostic, source)],
                "edit":{"changes":{uri:[edit]}}
            }));
        }
        actions
    }

    fn document_analysis<'a>(&'a self, params: &Value) -> Option<(&'a str, Vec<SourceUnit>, semantic::TypedProgram)> {
        let uri = params["textDocument"]["uri"].as_str()?;
        let document = self.documents.get(uri)?;
        let path = document.source_path.as_deref().unwrap_or("main.uc");
        let mut sources = if document.source_path.is_some() {
            let (workspace, _) = uri.strip_prefix("uc-studio://")?.split_once('/')?;
            let prefix = format!("uc-studio://{workspace}/");
            self.documents.iter().filter(|(key, _)| key.starts_with(&prefix))
                .filter_map(|(_, doc)| Some(SourceUnit {path: doc.source_path.clone()?, source: doc.text.clone()}))
                .collect::<Vec<_>>()
        } else {
            vec![SourceUnit {path: path.to_owned(), source: document.text.clone()}]
        };
        sources.sort_by(|a, b| a.path.cmp(&b.path));
        let target = self.workspace_target.as_deref().and_then(Target::parse).unwrap_or(Target::Python);
        let program = uc_core::analyze_sources(&sources, self.workspace_split, target).0?;
        Some((path, sources, program))
    }

    fn semantic_tokens(&self, params: &Value) -> Value {
        let data = self.document_analysis(params).map(|(path, sources, program)| {
            uc_core::semantic_tokens::encode(&program, &sources, path)
        }).unwrap_or_default();
        json!({"data":data})
    }

    fn inlay_hints(&self, params: &Value) -> Option<Vec<Value>> {
        let position = |value: &Value| Some((value["line"].as_u64()? as usize, value["character"].as_u64()? as usize));
        let start = position(&params["range"]["start"])?;
        let end = position(&params["range"]["end"])?;
        let Some((path, sources, program)) = self.document_analysis(params) else {
            return Some(Vec::new());
        };
        Some(uc_core::inlay::type_hints(&program, &sources, path).into_iter()
            .filter(|hint| (start..end).contains(&(hint.line, hint.character)))
            .map(|hint| json!({"position":{"line":hint.line,"character":hint.character},
                "label":format!(": {}", hint.ty), "kind":1})).collect())
    }

    fn signature_help(&self, params: &Value) -> Option<Value> {
        let (uri, document, offset) = self.cursor(params)?;
        let (name, active) = enclosing_call(&document.text[..offset])?;
        match name.as_str() {
            "assert" => return Some(signature_result("assert", &["condition: Bool".into(), "message?: String".into()], "Unit", active)),
            "print" => return Some(signature_result("print", &["value: Int | Float | Bool | String".into()], "Unit", active)),
            "dbInsert" => return Some(signature_result("dbInsert", &["model: String literal".into(), "value: Model".into()], "Int", active)),
            "dbUpdate" => return Some(signature_result("dbUpdate", &["model: String literal".into(), "key: Int".into(), "expected: Model".into(), "replacement: Model".into()], "Unit", active)),
            "dbDelete" => return Some(signature_result("dbDelete", &["model: String literal".into(), "key: Int".into(), "expected: Model".into()], "Unit", active)),
            "dbGet" => return Some(signature_result("dbGet", &["model: String literal".into(), "key: Int".into()], "Model", active)),
            "dbPage" => return Some(signature_result("dbPage", &["model: String literal".into(), "limit: Int".into(), "after: Int (optional)".into()], "Array<Model>", active)),
            "dbKeys" => return Some(signature_result("dbKeys", &["model: String literal".into(), "limit: Int".into(), "after: Int (optional)".into()], "Array<Int>", active)),
            "arrayAppend" => return Some(signature_result("arrayAppend", &["values: Array<T>".into(), "item: T".into()], "Array<T>", active)),
            "length" => return Some(signature_result("length", &["value: String | Array<T>".into()], "Int", active)),
            _ => {}
        }
        let mut models = self.visible_models(uri).filter(|m| m.name == name);
        if let Some(model) = models.next() {
            if models.next().is_some() { return None; }
            let fields = model_params(model);
            let mut help = signature_result(&name, &fields, &name, active);
            help["signatures"][0]["label"] = json!(format!("model {name}({})", fields.join(", ")));
            return Some(help);
        }
        let mut found = None;
        for (candidate_uri, candidate) in &self.documents {
            let local = candidate_uri == uri;
            if !local {
                let (Some((workspace, _)), Some((other, _))) = (
                    uri.strip_prefix("uc-studio://").and_then(|s| s.split_once('/')),
                    candidate_uri.strip_prefix("uc-studio://").and_then(|s| s.split_once('/')),
                ) else { continue };
                if workspace != other || !candidate.source_path.as_ref().is_some_and(|p| document.imports.contains(p)) {
                    continue;
                }
            }
            for signature in &candidate.signatures {
                if signature.name != name || (!local && !signature.exported)
                    || signature.target.as_ref().is_some_and(|target| Some(target) != self.workspace_target.as_ref()) {
                    continue;
                }
                if found.is_some() { return None; }
                found = Some((signature, candidate.docs.get(&signature.offset)));
            }
        }
        let (signature, docs) = found?;
        let mut result = signature_result(&name, &signature.parameters, &signature.result, active);
        if let Some(text) = docs {
            result["signatures"][0]["documentation"] = json!({"kind":"plaintext","value":text});
        }
        Some(result)
    }

    fn document_symbols(&self, params: &Value) -> Vec<Value> {
        let Some(uri) = params
            .get("textDocument")
            .and_then(|document| document.get("uri"))
            .and_then(Value::as_str)
        else {
            return Vec::new();
        };
        let Some(document) = self.documents.get(uri) else { return Vec::new() };
        function_symbols(&document.text)
            .into_iter()
            .map(|symbol| {
                json!({
                    "name": symbol.name,
                    "kind": 12,
                    "range": lsp_range(&document.text, symbol.full_span),
                    "selectionRange": lsp_range(&document.text, symbol.name_span)
                })
            })
            .collect()
    }

    fn definition(&mut self, params: &Value) -> Value {
        self.rebuild_project_symbols();
        let Some((uri, document, offset)) = self.cursor(params) else { return Value::Null };
        if let Some((symbol, _)) = self.project_function_at(uri, offset) {
            let Some(declaration) = self.documents.get(&symbol.declaration.uri) else { return Value::Null };
            return json!({
                "uri": symbol.declaration.uri,
                "range": lsp_range(&declaration.text, symbol.declaration.span),
            });
        }
        let Some(symbol) = symbol_at(&document.symbols, offset) else { return Value::Null };
        json!({"uri": uri, "range": lsp_range(&document.text, symbol.declaration)})
    }

    fn hover(&mut self, params: &Value) -> Value {
        self.rebuild_project_symbols();
        let Some((_, document, offset)) = self.cursor(params) else { return Value::Null };
        if let Some((symbol, occurrence)) = self.project_function_at(
            params.get("textDocument").and_then(|document| document.get("uri")).and_then(Value::as_str).unwrap_or_default(),
            offset,
        ) {
            let docs = self.documents.get(&symbol.declaration.uri)
                .and_then(|doc| doc.docs.get(&symbol.declaration.span.start.offset));
            return json!({
                "contents": {"kind": "plaintext", "value": documented(&symbol.description, docs)},
                "range": lsp_range(&document.text, occurrence),
            });
        }
        let Some(symbol) = symbol_at(&document.symbols, offset) else { return Value::Null };
        let Some(range) = symbol_at_occurrence(&symbol, offset) else { return Value::Null };
        json!({
            "contents": {"kind": "plaintext", "value": documented(&symbol.description, document.docs.get(&symbol.declaration.start.offset))},
            "range": lsp_range(&document.text, range)
        })
    }

    fn references(&mut self, params: &Value) -> Value {
        self.rebuild_project_symbols();
        let Some((uri, document, offset)) = self.cursor(params) else { return json!([]) };
        if let Some((symbol, _)) = self.project_function_at(uri, offset) {
            let include_declaration = params
                .get("context")
                .and_then(|context| context.get("includeDeclaration"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            return json!(symbol.occurrences
                .iter()
                .filter(|occurrence| include_declaration || occurrence.uri != symbol.declaration.uri || occurrence.span != symbol.declaration.span)
                .filter_map(|occurrence| {
                    let document = self.documents.get(&occurrence.uri)?;
                    Some(json!({
                        "uri": occurrence.uri,
                        "range": lsp_range(&document.text, occurrence.span),
                    }))
                })
                .collect::<Vec<_>>());
        }
        let Some(symbol) = symbol_at(&document.symbols, offset) else { return json!([]) };
        let include_declaration = params
            .get("context")
            .and_then(|context| context.get("includeDeclaration"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        json!(symbol.occurrences
            .iter()
            .filter(|span| include_declaration || **span != symbol.declaration)
            .map(|span| json!({"uri": uri, "range": lsp_range(&document.text, *span)}))
            .collect::<Vec<_>>())
    }

    fn prepare_rename(&mut self, params: &Value) -> Value {
        self.rebuild_project_symbols();
        let Some((_, document, offset)) = self.cursor(params) else { return Value::Null };
        let uri = params.get("textDocument").and_then(|document| document.get("uri")).and_then(Value::as_str).unwrap_or_default();
        if let Some((symbol, occurrence)) = self.project_function_at(uri, offset) {
            return json!({"range": lsp_range(&document.text, occurrence), "placeholder": symbol.name});
        }
        let Some(symbol) = symbol_at(&document.symbols, offset) else { return Value::Null };
        let Some(range) = symbol_at_occurrence(&symbol, offset) else { return Value::Null };
        json!({"range": lsp_range(&document.text, range), "placeholder": symbol.name})
    }

    fn rename(&mut self, params: &Value) -> Value {
        self.rebuild_project_symbols();
        let Some((uri, document, offset)) = self.cursor(params) else { return Value::Null };
        let Some(new_name) = params.get("newName").and_then(Value::as_str) else { return Value::Null };
        if !is_identifier(new_name) || semantic::is_builtin(new_name) {
            return Value::Null;
        }
        if let Some((symbol, _)) = self.project_function_at(uri, offset) {
            if symbol.name == new_name {
                return json!({"changes": {}});
            }
            let mut edits_by_uri: HashMap<String, Vec<Span>> = HashMap::new();
            for occurrence in &symbol.occurrences {
                edits_by_uri.entry(occurrence.uri.clone()).or_default().push(occurrence.span);
            }
            let mut updated_sources = HashMap::new();
            for (edit_uri, spans) in &mut edits_by_uri {
                let Some(source) = self.documents.get(edit_uri) else { return Value::Null };
                let mut updated = source.text.clone();
                spans.sort_by_key(|span| std::cmp::Reverse(span.start.offset));
                for span in spans.iter() {
                    updated.replace_range(span.start.offset..span.end.offset, new_name);
                }
                updated_sources.insert(edit_uri.clone(), updated);
            }
            let mut sources: Vec<_> = self.documents
                .iter()
                .filter_map(|(source_uri, source)| {
                    let path = source.source_path.clone()?;
                    Some(SourceUnit {
                        path,
                        source: updated_sources.get(source_uri).cloned().unwrap_or_else(|| source.text.clone()),
                    })
                })
                .collect();
            sources.sort_by(|left, right| left.path.cmp(&right.path));
            let target = self.workspace_target.as_deref().and_then(Target::parse).unwrap_or(Target::Python);
            let diagnostics = if self.workspace_split {
                compile_function_split_sources(&sources, target).diagnostics
            } else {
                compile_sources(&sources, target).diagnostics
            };
            if diagnostics.iter().any(|item| item.diagnostic.severity == Severity::Error) {
                return Value::Null;
            }
            let changes = edits_by_uri
                .iter()
                .filter_map(|(edit_uri, spans)| {
                    let source = self.documents.get(edit_uri)?;
                    let edits = spans.iter().map(|span| json!({
                        "range": lsp_range(&source.text, *span),
                        "newText": new_name,
                    })).collect::<Vec<_>>();
                    Some((edit_uri.clone(), json!(edits)))
                })
                .collect::<serde_json::Map<_, _>>();
            return json!({"changes": changes});
        }
        let Some(symbol) = symbol_at(&document.symbols, offset) else { return Value::Null };
        if symbol.name == new_name {
            return json!({"changes": {}});
        }

        let mut updated = document.text.clone();
        let mut occurrences = symbol.occurrences.clone();
        occurrences.sort_by_key(|span| std::cmp::Reverse(span.start.offset));
        for span in occurrences {
            updated.replace_range(span.start.offset..span.end.offset, new_name);
        }
        if compile(&updated).diagnostics.iter().any(|diagnostic| diagnostic.severity == Severity::Error) {
            return Value::Null;
        }

        let edits = symbol.occurrences
            .iter()
            .map(|span| json!({"range": lsp_range(&document.text, *span), "newText": new_name}))
            .collect::<Vec<_>>();
        json!({"changes": {uri: edits}})
    }

    fn rebuild_project_symbols(&mut self) {
        if !self.project_symbols_dirty {
            return;
        }
        self.project_symbols.clear();
        self.project_symbols_dirty = false;

        let mut program = ast::Program { functions: Vec::new(), imports: Vec::new(), models: Vec::new() };
        let mut source_to_uri = HashMap::new();
        let mut tokens_by_uri = HashMap::new();
        for (uri, document) in &self.documents {
            let Some(source_path) = &document.source_path else { continue };
            let (tokens, _) = lexer::lex(&document.text);
            let (mut parsed, _) = parser::parse(&tokens);
            for function in &mut parsed.functions {
                function.source_path = Some(source_path.clone());
            }
            for import in &mut parsed.imports {
                import.source_path = Some(source_path.clone());
            }
            program.functions.extend(parsed.functions);
            program.models.extend(parsed.models);
            program.imports.extend(parsed.imports);
            source_to_uri.insert(source_path.clone(), uri.clone());
            tokens_by_uri.insert(uri.clone(), tokens);
        }
        if self.workspace_target.as_deref().is_some() {
            let target = self.workspace_target.as_deref().unwrap_or_default();
            program.functions.retain(|function| function.target.as_deref().is_none_or(|selected| selected == target));
        } else {
            program.functions.retain(|function| function.target.is_none());
        }

        let (typed, _) = semantic::check(&program);
        let mut function_counts = HashMap::<String, usize>::new();
        for function in &typed.functions {
            *function_counts.entry(function.name.clone()).or_default() += 1;
        }

        for function in &typed.functions {
            if function_counts.get(&function.name) != Some(&1) {
                continue;
            }
            let Some(source_path) = function.source_path.as_deref() else { continue };
            let Some(uri) = source_to_uri.get(source_path) else { continue };
            let Some(tokens) = tokens_by_uri.get(uri) else { continue };
            let Some(declaration) = function_name_span(tokens, function) else { continue };
            let description = format!(
                "fn {}({}) -> {}",
                function.name,
                function.parameters.iter()
                    .map(|parameter| format!("{}: {}", parameter.name, parameter.ty.name()))
                    .collect::<Vec<_>>().join(", "),
                function.return_type.name()
            );
            self.project_symbols.insert(function.name.clone(), ProjectFunctionSymbol {
                name: function.name.clone(),
                description,
                source_path: source_path.to_owned(),
                exported: function.exported,
                declaration: ProjectOccurrence { uri: uri.clone(), span: declaration },
                occurrences: vec![ProjectOccurrence { uri: uri.clone(), span: declaration }],
            });
        }

        for function in &typed.functions {
            if function_counts.get(&function.name) != Some(&1) {
                continue;
            }
            let Some(source_path) = function.source_path.as_deref() else { continue };
            let Some(uri) = source_to_uri.get(source_path) else { continue };
            let Some(tokens) = tokens_by_uri.get(uri) else { continue };
            collect_project_calls(&function.body, uri, tokens, &mut self.project_symbols);
        }
    }

    fn project_function_at(&self, uri: &str, offset: usize) -> Option<(&ProjectFunctionSymbol, Span)> {
        self.project_symbols.values().find_map(|symbol| {
            symbol.occurrences.iter().find_map(|occurrence| {
                (occurrence.uri == uri
                    && occurrence.span.start.offset <= offset
                    && offset < occurrence.span.end.offset)
                    .then_some((symbol, occurrence.span))
            })
        })
    }

    fn cursor<'a>(&'a self, params: &'a Value) -> Option<(&'a str, &'a OpenDocument, usize)> {
        let uri = params
            .get("textDocument")?
            .get("uri")?
            .as_str()?;
        let document = self.documents.get(uri)?;
        let position = params.get("position")?;
        let line = position.get("line")?.as_u64()? as usize;
        let character = position.get("character")?.as_u64()? as usize;
        let offset = offset_at_position(&document.text, line, character)?;
        Some((uri, document, offset))
    }
}

#[derive(Clone)]
struct IndexedSymbol {
    name: String,
    description: String,
    declaration: Span,
    occurrences: Vec<Span>,
    scope_open: Option<usize>,
}

fn source_path_from_studio_uri(uri: &str) -> Option<String> {
    let tail = uri.strip_prefix("uc-studio://")?;
    let (_, encoded_path) = tail.split_once('/')?;
    let path = decode_uri_path(encoded_path)?;
    if !path.ends_with(".uc")
        || path.starts_with('/')
        || path.contains('\\')
        || path.split('/').any(|component| component.is_empty() || matches!(component, "." | ".."))
    {
        return None;
    }
    Some(path)
}

fn documented(signature: &str, docs: Option<&String>) -> String {
    match docs {
        Some(text) => format!("{signature}\n\n{text}"),
        None => signature.to_owned(),
    }
}

fn function_completion(name: &str, signature: &str, docs: Option<&String>) -> Value {
    let mut item = json!({"label":name, "kind":3, "detail":signature});
    if let Some(text) = docs {
        item["documentation"] = json!({"kind":"plaintext","value":text});
    }
    item
}

// Inspect only gaps between lexer tokens. Skip export and function-specific
// directives, but never borrow comments from a preceding declaration.
pub(crate) fn function_docs(text: &str, tokens: &[lexer::Token], start: usize) -> Option<String> {
    let mut index = tokens.binary_search_by_key(&start, |t| t.span.start.offset).ok()?;
    loop {
        let from = if index == 0 { 0 } else { tokens[index - 1].span.end.offset };
        let gap = &text[from..tokens[index].span.start.offset];
        if !gap.trim().is_empty() {
            let mut lines = Vec::new();
            let mut rest = gap;
            while !rest.trim_start().is_empty() {
                let comment = rest.trim_start();
                let whitespace = &rest[..rest.len() - comment.len()];
                if whitespace.matches('\n').count() > 1 { lines.clear(); }
                if let Some(body) = comment.strip_prefix("/*") {
                    lines.clear();
                    rest = &body[body.find("*/")? + 2..];
                } else if comment.starts_with("//") {
                    let end = comment.find('\n')?;
                    let line = comment[..end].trim_end();
                    if line.starts_with("///") && (whitespace.contains('\n') || (from == 0 && rest.len() == gap.len())) {
                        lines.push(line[3..].strip_prefix(' ').unwrap_or(&line[3..]));
                    } else {
                        lines.clear();
                    }
                    rest = &comment[end..];
                } else {
                    return None;
                }
            }
            if rest.matches('\n').count() != 1 { return None; }
            let docs = lines.join("\n");
            let docs = docs.trim();
            return (!docs.is_empty()).then(|| docs.chars().take(4096).collect());
        }
        if index > 0 && tokens[index - 1].kind == TokenKind::Export {
            index -= 1;
        } else if index >= 2 && tokens[index - 2].kind == TokenKind::At
            && matches!(&tokens[index - 1].kind, TokenKind::Identifier(name) if name == "test") {
            index -= 2;
        } else if index >= 5 && tokens[index - 5].kind == TokenKind::At
            && matches!(&tokens[index - 4].kind, TokenKind::Identifier(name) if matches!(name.as_str(), "file" | "target" | "api" | "post"))
            && tokens[index - 1].kind == TokenKind::RParen {
            index -= 5;
        } else { return None; }
    }
}

struct CallSignature {
    offset: usize,
    name: String,
    exported: bool,
    target: Option<String>,
    parameters: Vec<String>,
    result: String,
}

impl From<ast::Function> for CallSignature {
    fn from(function: ast::Function) -> Self {
        Self {
            offset: function.name_span.start.offset,
            name: function.name,
            exported: function.exported,
            target: function.target,
            parameters: function.parameters.into_iter()
                .map(|p| format!("{}: {}", p.name, p.ty.name())).collect(),
            result: function.return_type.unwrap_or(ast::Type::Unit).name(),
        }
    }
}

fn model_params(model: &ast::Model) -> Vec<String> {
    model.fields.iter().map(|field| format!("{}: {}", field.name, field.ty.name())).collect()
}

fn signature_result(name: &str, parameters: &[String], result: &str, active: usize) -> Value {
    let mut help = json!({
        "signatures": [{
            "label": format!("fn {name}({}) -> {result}", parameters.join(", ")),
            "parameters": parameters.iter().map(|label| json!({"label": label})).collect::<Vec<_>>(),
        }],
        "activeSignature": 0,
    });
    if active < parameters.len() { help["activeParameter"] = json!(active); }
    help
}

// The call being typed often has no closing parenthesis or valid AST yet.
// The lexer removes comments and keeps quoted punctuation inside one token.
fn enclosing_call(prefix: &str) -> Option<(String, usize)> {
    let (tokens, _) = lexer::lex(prefix);
    let mut closers = Vec::new();
    let mut argument = 0;
    for (index, token) in tokens.iter().enumerate().rev() {
        match token.kind {
            TokenKind::RParen => closers.push(TokenKind::LParen),
            TokenKind::RBracket => closers.push(TokenKind::LBracket),
            TokenKind::LParen | TokenKind::LBracket if !closers.is_empty() => {
                if closers.pop()? != token.kind { return None; }
            }
            TokenKind::LParen | TokenKind::LBracket => {
                if token.kind == TokenKind::LParen && index > 0 {
                    if let TokenKind::Identifier(name) = &tokens[index - 1].kind {
                        if index >= 2 && matches!(tokens[index - 2].kind, TokenKind::Fn | TokenKind::At) {
                            return None;
                        }
                        return Some((name.clone(), argument));
                    }
                }
                argument = 0;
            }
            TokenKind::Comma if closers.is_empty() => argument += 1,
            TokenKind::LBrace | TokenKind::RBrace | TokenKind::Semicolon => return None,
            _ => {}
        }
    }
    None
}

fn decode_uri_path(path: &str) -> Option<String> {
    let bytes = path.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let high = *bytes.get(index + 1)?;
            let low = *bytes.get(index + 2)?;
            decoded.push((hex_value(high)? << 4) | hex_value(low)?);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(decoded).ok()
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn collect_project_calls(
    statements: &[TypedStatement],
    uri: &str,
    tokens: &[lexer::Token],
    symbols: &mut HashMap<String, ProjectFunctionSymbol>,
) {
    for statement in statements {
        match &statement.kind {
            TypedStatementKind::Let { initializer, .. } => collect_project_calls_in_expression(initializer, uri, tokens, symbols),
            TypedStatementKind::Assignment { value, .. } => collect_project_calls_in_expression(value, uri, tokens, symbols),
            TypedStatementKind::Return(value) => {
                if let Some(value) = value {
                    collect_project_calls_in_expression(value, uri, tokens, symbols);
                }
            }
            TypedStatementKind::Break | TypedStatementKind::Continue => {}
            TypedStatementKind::If { condition, then_branch, else_branch } => {
                collect_project_calls_in_expression(condition, uri, tokens, symbols);
                collect_project_calls(then_branch, uri, tokens, symbols);
                if let Some(else_branch) = else_branch {
                    collect_project_calls(else_branch, uri, tokens, symbols);
                }
            }
            TypedStatementKind::While { condition, body } => {
                collect_project_calls_in_expression(condition, uri, tokens, symbols);
                collect_project_calls(body, uri, tokens, symbols);
            }
            TypedStatementKind::For { iterable, body, .. } => {
                collect_project_calls_in_expression(iterable, uri, tokens, symbols);
                collect_project_calls(body, uri, tokens, symbols);
            }
            TypedStatementKind::Call(expression) => collect_project_calls_in_expression(expression, uri, tokens, symbols),
        }
    }
}

fn collect_project_calls_in_expression(
    expression: &TypedExpression,
    uri: &str,
    tokens: &[lexer::Token],
    symbols: &mut HashMap<String, ProjectFunctionSymbol>,
) {
    match &expression.kind {
        TypedExpressionKind::Call { name, arguments } => {
            if expression.ty != uc_core::ast::Type::Error {
                if let (Some(symbol), Some(span)) = (symbols.get_mut(name), identifier_span(tokens, name, expression.span)) {
                    symbol.occurrences.push(ProjectOccurrence { uri: uri.to_owned(), span });
                }
            }
            for argument in arguments {
                collect_project_calls_in_expression(argument, uri, tokens, symbols);
            }
        }
        TypedExpressionKind::Construct(elements) | TypedExpressionKind::Array(elements) => {
            for element in elements {
                collect_project_calls_in_expression(element, uri, tokens, symbols);
            }
        }
        TypedExpressionKind::Index { array, index } => {
            collect_project_calls_in_expression(array, uri, tokens, symbols);
            collect_project_calls_in_expression(index, uri, tokens, symbols);
        }
        TypedExpressionKind::Field { object: inner, .. } | TypedExpressionKind::Group(inner) | TypedExpressionKind::Unary { operand: inner, .. } => {
            collect_project_calls_in_expression(inner, uri, tokens, symbols);
        }
        TypedExpressionKind::Binary { left, right, .. } => {
            collect_project_calls_in_expression(left, uri, tokens, symbols);
            collect_project_calls_in_expression(right, uri, tokens, symbols);
        }
        TypedExpressionKind::Integer(_) | TypedExpressionKind::Float(_) | TypedExpressionKind::String(_) | TypedExpressionKind::Bool(_) | TypedExpressionKind::Name { .. } => {}
    }
}

fn symbol_at(symbols: &[IndexedSymbol], offset: usize) -> Option<IndexedSymbol> {
    symbols
        .iter()
        .find(|symbol| symbol.occurrences.iter().any(|span| span.start.offset <= offset && offset < span.end.offset))
        .cloned()
}

fn symbol_at_occurrence(symbol: &IndexedSymbol, offset: usize) -> Option<Span> {
    symbol
        .occurrences
        .iter()
        .copied()
        .find(|span| span.start.offset <= offset && offset < span.end.offset)
}

fn is_identifier(source: &str) -> bool {
    let (tokens, diagnostics) = lexer::lex(source);
    diagnostics.is_empty()
        && tokens.len() == 2
        && matches!(&tokens[0].kind, TokenKind::Identifier(name) if name == source)
}

fn symbol_index(tokens: &[lexer::Token], program: &ast::Program) -> Vec<IndexedSymbol> {
    let (typed, _) = semantic::check(program);
    let mut symbols = Vec::new();
    let mut functions_by_name = HashMap::new();

    for function in &typed.functions {
        let Some(declaration) = function_name_span(tokens, function) else { continue };
        let signature = format!(
            "fn {}({}) -> {}",
            function.name,
            function.parameters.iter()
                .map(|parameter| format!("{}: {}", parameter.name, parameter.ty.name()))
                .collect::<Vec<_>>().join(", "),
            function.return_type.name()
        );
        let index = symbols.len();
        functions_by_name.entry(function.name.clone()).or_insert(index);
        symbols.push(IndexedSymbol {
            name: function.name.clone(),
            description: signature,
            declaration,
            occurrences: vec![declaration],
            scope_open: None,
        });
    }

    for function in &typed.functions {
        let mut locals = HashMap::new();
        let function_scope = function_body_scope(tokens, function.span);
        for parameter in &function.parameters {
            let index = symbols.len();
            symbols.push(IndexedSymbol {
                name: parameter.name.clone(),
                description: format!("parameter {}: {}", parameter.name, parameter.ty.name()),
                declaration: parameter.span,
                occurrences: vec![parameter.span],
                scope_open: function_scope,
            });
            locals.insert(parameter.id, index);
        }
        index_statements(
            &function.body,
            tokens,
            &mut locals,
            &functions_by_name,
            &mut symbols,
        );
    }
    symbols
}

fn function_body_scope(tokens: &[lexer::Token], function_span: Span) -> Option<usize> {
    tokens.iter().find_map(|token| {
        (function_span.start.offset < token.span.start.offset
            && token.span.end.offset <= function_span.end.offset
            && token.kind == TokenKind::LBrace)
        .then_some(token.span.start.offset)
    })
}

fn block_stack_at(tokens: &[lexer::Token], offset: usize) -> Vec<usize> {
    let mut stack = Vec::new();
    for token in tokens.iter().take_while(|token| token.span.start.offset < offset) {
        match token.kind {
            TokenKind::LBrace => stack.push(token.span.start.offset),
            TokenKind::RBrace => {
                stack.pop();
            }
            _ => {}
        }
    }
    stack
}

fn function_name_span(tokens: &[lexer::Token], function: &TypedFunction) -> Option<Span> {
    tokens.windows(2).find_map(|pair| {
        if pair[0].kind == TokenKind::Fn
            && pair[0].span.start.offset == function.span.start.offset
            && matches!(&pair[1].kind, TokenKind::Identifier(name) if name == &function.name)
        {
            Some(pair[1].span)
        } else {
            None
        }
    })
}

fn identifier_span(tokens: &[lexer::Token], name: &str, within: Span) -> Option<Span> {
    tokens.iter().find_map(|token| {
        (within.start.offset <= token.span.start.offset
            && token.span.end.offset <= within.end.offset
            && matches!(&token.kind, TokenKind::Identifier(token_name) if token_name == name))
        .then_some(token.span)
    })
}

fn index_statements(
    statements: &[TypedStatement],
    tokens: &[lexer::Token],
    locals: &mut HashMap<SymbolId, usize>,
    functions: &HashMap<String, usize>,
    symbols: &mut Vec<IndexedSymbol>,
) {
    for statement in statements {
        match &statement.kind {
            TypedStatementKind::Let { id, name, name_span, ty, mutable, initializer, .. } => {
                let declaration = *name_span;
                let index = symbols.len();
                symbols.push(IndexedSymbol {
                    name: name.clone(),
                    description: format!("{} {}: {}", if *mutable { "var" } else { "let" }, name, ty.name()),
                    declaration,
                    occurrences: vec![declaration],
                    scope_open: block_stack_at(tokens, declaration.start.offset).last().copied(),
                });
                locals.insert(*id, index);
                index_expression(initializer, tokens, locals, functions, symbols);
            }
            TypedStatementKind::Assignment { id, name, value } => {
                if let (Some(index), Some(span)) = (locals.get(id), identifier_span(tokens, name, statement.span)) {
                    symbols[*index].occurrences.push(span);
                }
                index_expression(value, tokens, locals, functions, symbols);
            }
            TypedStatementKind::Return(value) => {
                if let Some(value) = value {
                    index_expression(value, tokens, locals, functions, symbols);
                }
            }
            TypedStatementKind::Break | TypedStatementKind::Continue => {}
            TypedStatementKind::If { condition, then_branch, else_branch } => {
                index_expression(condition, tokens, locals, functions, symbols);
                index_statements(then_branch, tokens, locals, functions, symbols);
                if let Some(else_branch) = else_branch {
                    index_statements(else_branch, tokens, locals, functions, symbols);
                }
            }
            TypedStatementKind::While { condition, body } => {
                index_expression(condition, tokens, locals, functions, symbols);
                index_statements(body, tokens, locals, functions, symbols);
            }
            TypedStatementKind::For { id, name, ty, name_span, iterable, body } => {
                index_expression(iterable, tokens, locals, functions, symbols);
                let loop_scope = tokens.iter().find(|token| {
                    token.span.start.offset >= name_span.end.offset
                        && token.span.start.offset < statement.span.end.offset
                        && matches!(&token.kind, TokenKind::LBrace)
                }).map(|token| token.span.start.offset);
                let index = symbols.len();
                symbols.push(IndexedSymbol {
                    name: name.clone(),
                    description: format!("for {}: {}", name, ty.name()),
                    declaration: *name_span,
                    occurrences: vec![*name_span],
                    scope_open: loop_scope,
                });
                locals.insert(*id, index);
                index_statements(body, tokens, locals, functions, symbols);
            }
            TypedStatementKind::Call(expression) => {
                index_expression(expression, tokens, locals, functions, symbols);
            }
        }
    }
}

fn index_expression(
    expression: &TypedExpression,
    tokens: &[lexer::Token],
    locals: &HashMap<SymbolId, usize>,
    functions: &HashMap<String, usize>,
    symbols: &mut Vec<IndexedSymbol>,
) {
    match &expression.kind {
        TypedExpressionKind::Name { symbol, .. } => {
            if let Some(index) = locals.get(symbol) {
                symbols[*index].occurrences.push(expression.span);
            }
        }
        TypedExpressionKind::Call { name, arguments } => {
            if let (Some(index), Some(span)) = (functions.get(name), identifier_span(tokens, name, expression.span)) {
                symbols[*index].occurrences.push(span);
            }
            for argument in arguments {
                index_expression(argument, tokens, locals, functions, symbols);
            }
        }
        TypedExpressionKind::Construct(elements) | TypedExpressionKind::Array(elements) => {
            for element in elements {
                index_expression(element, tokens, locals, functions, symbols);
            }
        }
        TypedExpressionKind::Index { array, index } => {
            index_expression(array, tokens, locals, functions, symbols);
            index_expression(index, tokens, locals, functions, symbols);
        }
        TypedExpressionKind::Field { object: inner, .. } | TypedExpressionKind::Group(inner) | TypedExpressionKind::Unary { operand: inner, .. } => {
            index_expression(inner, tokens, locals, functions, symbols);
        }
        TypedExpressionKind::Binary { left, right, .. } => {
            index_expression(left, tokens, locals, functions, symbols);
            index_expression(right, tokens, locals, functions, symbols);
        }
        TypedExpressionKind::Integer(_) | TypedExpressionKind::Float(_) | TypedExpressionKind::String(_) | TypedExpressionKind::Bool(_) => {}
    }
}

struct FunctionSymbol {
    name: String,
    full_span: Span,
    name_span: Span,
}

fn function_symbols(source: &str) -> Vec<FunctionSymbol> {
    let (tokens, _) = lexer::lex(source);
    let (program, _) = parser::parse(&tokens);
    program
        .functions
        .into_iter()
        .filter_map(|function| {
            let name_span = tokens.windows(2).find_map(|pair| {
                if pair[0].span.start.offset == function.span.start.offset
                    && pair[0].kind == TokenKind::Fn
                    && matches!(&pair[1].kind, TokenKind::Identifier(name) if name == &function.name)
                {
                    Some(pair[1].span)
                } else {
                    None
                }
            })?;
            Some(FunctionSymbol { name: function.name, full_span: function.span, name_span })
        })
        .collect()
}

fn lsp_range(source: &str, span: Span) -> Value {
    json!({
        "start": lsp_position(source, span.start.offset),
        "end": lsp_position(source, span.end.offset)
    })
}

fn publish_diagnostics(uri: &str, version: Option<i64>, source: &str) -> Value {
    let result = compile(source);
    let diagnostics: Vec<Value> = result
        .diagnostics
        .iter()
        .map(|diagnostic| diagnostic_json(diagnostic, source))
        .collect();
    let mut params = json!({"uri": uri, "diagnostics": diagnostics});
    if let Some(version) = version {
        params["version"] = json!(version);
    }
    json!({"jsonrpc": "2.0", "method": "textDocument/publishDiagnostics", "params": params})
}

fn diagnostic_json(diagnostic: &Diagnostic, source: &str) -> Value {
    let severity = match diagnostic.severity {
        Severity::Error => 1,
        Severity::Warning => 2,
    };
    json!({
        "range": {
            "start": lsp_position(source, diagnostic.span.start.offset),
            "end": lsp_position(source, diagnostic.span.end.offset)
        },
        "severity": severity,
        "code": diagnostic.code,
        "source": "uc",
        "message": diagnostic.message
    })
}

fn lsp_position(source: &str, offset: usize) -> Value {
    let mut bounded = offset.min(source.len());
    while !source.is_char_boundary(bounded) {
        bounded -= 1;
    }
    let prefix = &source[..bounded];
    let line = prefix.bytes().filter(|byte| *byte == b'\n').count();
    let line_start = prefix.rfind('\n').map_or(0, |index| index + 1);
    let character = prefix[line_start..].encode_utf16().count();
    json!({"line": line, "character": character})
}

fn offset_at_position(source: &str, line: usize, character: usize) -> Option<usize> {
    let mut line_start = 0;
    for _ in 0..line {
        let newline = source[line_start..].find('\n')?;
        line_start += newline + 1;
    }
    if line_start > source.len() {
        return None;
    }
    let line_end = source[line_start..]
        .find('\n')
        .map_or(source.len(), |offset| line_start + offset);
    let mut contents = &source[line_start..line_end];
    if let Some(without_cr) = contents.strip_suffix('\r') {
        contents = without_cr;
    }
    let mut units = 0;
    for (byte_offset, character_value) in contents.char_indices() {
        if character < units + character_value.len_utf16() {
            return Some(line_start + byte_offset);
        }
        units += character_value.len_utf16();
    }
    Some(line_start + contents.len())
}

fn apply_content_changes(source: &str, changes: &[Value]) -> Option<String> {
    let mut updated = source.to_owned();
    for change in changes {
        let replacement = change.get("text")?.as_str()?;
        let Some(range) = change.get("range").filter(|range| !range.is_null()) else {
            updated = replacement.to_owned();
            continue;
        };
        let start = range.get("start")?;
        let end = range.get("end")?;
        let start_line = usize::try_from(start.get("line")?.as_u64()?).ok()?;
        let start_character = usize::try_from(start.get("character")?.as_u64()?).ok()?;
        let end_line = usize::try_from(end.get("line")?.as_u64()?).ok()?;
        let end_character = usize::try_from(end.get("character")?.as_u64()?).ok()?;
        let start_offset = offset_at_position(&updated, start_line, start_character)?;
        let end_offset = offset_at_position(&updated, end_line, end_character)?;
        if start_offset > end_offset {
            return None;
        }
        updated.replace_range(start_offset..end_offset, replacement);
    }
    Some(updated)
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    #[test]
    fn content_length_framing_reads_utf8_json() {
        let message = json!({"jsonrpc": "2.0", "method": "test", "params": {"text": "🐾"}});
        let body = serde_json::to_vec(&message).unwrap();
        let mut framed = format!("Content-Length: {}\r\n\r\n", body.len()).into_bytes();
        framed.extend_from_slice(&body);
        let decoded = read_message(&mut Cursor::new(framed)).unwrap().unwrap();
        assert_eq!(decoded, message);
    }

    #[test]
    fn oversized_message_is_rejected_before_body_allocation() {
        let header = format!("Content-Length: {}\r\n\r\n", MAX_MESSAGE_BYTES + 1);
        let error = read_message(&mut Cursor::new(header.into_bytes())).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(error.to_string().contains("16 MiB"));
    }

    #[test]
    fn initialize_and_open_publish_compiler_diagnostics() {
        let mut session = Session::default();
        let initialized = session.handle(json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}}));
        assert_eq!(initialized[0]["result"]["capabilities"]["textDocumentSync"]["change"], 2);
        assert_eq!(initialized[0]["result"]["capabilities"]["definitionProvider"], true);
        assert_eq!(initialized[0]["result"]["capabilities"]["documentSymbolProvider"], true);
        assert_eq!(initialized[0]["result"]["capabilities"]["hoverProvider"], true);
        assert_eq!(initialized[0]["result"]["capabilities"]["referencesProvider"], true);
        assert_eq!(initialized[0]["result"]["capabilities"]["renameProvider"]["prepareProvider"], true);

        let opened = session.handle(json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": {"textDocument": {"uri": "file:///sample.uc", "version": 2, "text": "fn main() { print(unknown); }"}}
        }));
        assert_eq!(opened.len(), 1);
        assert_eq!(opened[0]["params"]["version"], 2);
        assert_eq!(opened[0]["params"]["diagnostics"][0]["code"], "UC2031");
        assert!(session.documents.contains_key("file:///sample.uc"));
    }

    #[test]
    fn full_sync_change_clears_diagnostics_and_close_clears_the_document() {
        let mut session = Session::default();
        let uri = "file:///sample.uc";
        session.handle(json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": {"textDocument": {"uri": uri, "version": 1, "text": "fn main() { print(unknown); }"}}
        }));
        let changed = session.handle(json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didChange",
            "params": {"textDocument": {"uri": uri, "version": 2}, "contentChanges": [{"text": "fn main() {}"}]}
        }));
        assert_eq!(changed[0]["params"]["diagnostics"].as_array().unwrap().len(), 0);
        assert_eq!(session.documents[uri].version, Some(2));
        assert_eq!(session.documents[uri].text, "fn main() {}");

        let stale_change = session.handle(json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didChange",
            "params": {"textDocument": {"uri": uri, "version": 1}, "contentChanges": [{"text": "fn main() { print(unknown); }"}]}
        }));
        assert!(stale_change.is_empty());
        assert_eq!(session.documents[uri].version, Some(2));
        assert_eq!(session.documents[uri].text, "fn main() {}");

        let closed = session.handle(json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didClose",
            "params": {"textDocument": {"uri": uri}}
        }));
        assert_eq!(closed[0]["params"]["diagnostics"].as_array().unwrap().len(), 0);
        assert!(!session.documents.contains_key(uri));
    }

    #[test]
    fn incremental_changes_apply_in_order_with_utf16_positions() {
        let mut session = Session::default();
        let uri = "file:///incremental.uc";
        let source = "fn main() { print(\"🐾\"); print(missing); }\n";
        session.handle(json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": {"textDocument": {"uri": uri, "version": 1, "text": source}}
        }));

        let first_start = source.find("missing").unwrap();
        let first_middle = source.replacen("missing", "temp", 1);
        let second_start = first_middle.find("temp").unwrap();
        let updated = first_middle.replacen("temp", "2", 1);
        let changed = session.handle(json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didChange",
            "params": {
                "textDocument": {"uri": uri, "version": 2},
                "contentChanges": [
                    {
                        "range": {
                            "start": lsp_position(source, first_start),
                            "end": lsp_position(source, first_start + "missing".len())
                        },
                        "rangeLength": 7,
                        "text": "temp"
                    },
                    {
                        "range": {
                            "start": lsp_position(&first_middle, second_start),
                            "end": lsp_position(&first_middle, second_start + "temp".len())
                        },
                        "rangeLength": 4,
                        "text": "2"
                    }
                ]
            }
        }));

        assert_eq!(changed.len(), 1);
        assert!(changed[0]["params"]["diagnostics"].as_array().unwrap().is_empty());
        assert_eq!(session.documents[uri].version, Some(2));
        assert_eq!(session.documents[uri].text, updated);

        let invalid = session.handle(json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didChange",
            "params": {
                "textDocument": {"uri": uri, "version": 3},
                "contentChanges": [
                    {
                        "range": {"start": lsp_position(&updated, updated.find("print(2)").unwrap() + 6),
                                  "end": lsp_position(&updated, updated.find("print(2)").unwrap() + 7)},
                        "text": "9"
                    },
                    {"range": {"start": {"line": 9, "character": 0}, "end": {"line": 9, "character": 0}}, "text": "x"}
                ]
            }
        }));
        assert!(invalid.is_empty());
        assert_eq!(session.documents[uri].version, Some(2));
        assert_eq!(session.documents[uri].text, updated);
    }

    #[test]
    fn diagnostic_positions_count_utf16_code_units() {
        let source = "🐾\nname";
        assert_eq!(lsp_position(source, "🐾\nna".len()), json!({"line": 1, "character": 2}));
    }

    #[test]
    fn function_symbols_completion_and_definition_use_uc_source() {
        let mut session = Session::default();
        let uri = "file:///sample.uc";
        let source = "fn helper() {} fn main() { print(\"🐾\"); helper(); }";
        session.handle(json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": {"textDocument": {"uri": uri, "version": 1, "text": source}}
        }));

        let completion = session.handle(json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "textDocument/completion",
            "params": {"textDocument": {"uri": uri}, "position": {"line": 0, "character": 52}}
        }));
        let items = completion[0]["result"].as_array().unwrap();
        assert!(items.iter().any(|item| item["label"] == "helper"));
        assert!(items.iter().any(|item| item["label"] == "print"));
        assert!(items.iter().any(|item| item["label"] == "length"));
        assert!(items.iter().any(|item| item["label"] == "arrayAppend"));
        assert!(items.iter().any(|item| item["label"] == "assert"));

        let symbols = session.handle(json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "textDocument/documentSymbol",
            "params": {"textDocument": {"uri": uri}}
        }));
        let symbols = symbols[0]["result"].as_array().unwrap();
        assert_eq!(symbols.len(), 2);
        assert_eq!(symbols[0]["name"], "helper");
        assert_eq!(symbols[1]["name"], "main");

        let call_offset = source.rfind("helper").unwrap();
        let position = lsp_position(source, call_offset);
        let definition = session.handle(json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "textDocument/definition",
            "params": {"textDocument": {"uri": uri}, "position": position}
        }));
        let expected = lsp_position(source, source.find("helper").unwrap());
        assert_eq!(definition[0]["result"]["uri"], uri);
        assert_eq!(definition[0]["result"]["range"]["start"], expected);
    }

    #[test]
    fn local_symbols_support_definition_hover_references_and_safe_rename() {
        let mut session = Session::default();
        let uri = "file:///locals.uc";
        let source = "fn identity(value: Int) -> Int { let values: Array<Int> = [value]; let index: Int = 0; let result: Int = values[index]; return result; } fn main() { let answer: Int = identity(7); print(answer); }";
        session.handle(json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": {"textDocument": {"uri": uri, "version": 1, "text": source}}
        }));

        let use_offset = source.rfind("result").unwrap();
        let position = lsp_position(source, use_offset);
        let params = json!({"textDocument": {"uri": uri}, "position": position});
        let definition = session.handle(json!({
            "jsonrpc": "2.0", "id": 10, "method": "textDocument/definition", "params": params
        }));
        assert_eq!(
            definition[0]["result"]["range"]["start"],
            lsp_position(source, source.find("result").unwrap())
        );

        let hover = session.handle(json!({
            "jsonrpc": "2.0", "id": 11, "method": "textDocument/hover", "params": params
        }));
        assert_eq!(hover[0]["result"]["contents"]["value"], "let result: Int");

        let references = session.handle(json!({
            "jsonrpc": "2.0",
            "id": 12,
            "method": "textDocument/references",
            "params": {"textDocument": {"uri": uri}, "position": position, "context": {"includeDeclaration": true}}
        }));
        assert_eq!(references[0]["result"].as_array().unwrap().len(), 2);

        let index_use = source.rfind("index").unwrap();
        let index_params = json!({
            "textDocument": {"uri": uri},
            "position": lsp_position(source, index_use),
            "context": {"includeDeclaration": true}
        });
        let index_references = session.handle(json!({
            "jsonrpc": "2.0", "id": 17, "method": "textDocument/references", "params": index_params
        }));
        assert_eq!(index_references[0]["result"].as_array().unwrap().len(), 2);

        let prepare = session.handle(json!({
            "jsonrpc": "2.0", "id": 13, "method": "textDocument/prepareRename", "params": params
        }));
        assert_eq!(prepare[0]["result"]["placeholder"], "result");

        let renamed = session.handle(json!({
            "jsonrpc": "2.0",
            "id": 14,
            "method": "textDocument/rename",
            "params": {"textDocument": {"uri": uri}, "position": position, "newName": "computed"}
        }));
        let edits = renamed[0]["result"]["changes"][uri].as_array().unwrap();
        assert_eq!(edits.len(), 2);
        assert!(edits.iter().all(|edit| edit["newText"] == "computed"));

        let rejected = session.handle(json!({
            "jsonrpc": "2.0",
            "id": 15,
            "method": "textDocument/rename",
            "params": {"textDocument": {"uri": uri}, "position": position, "newName": "print"}
        }));
        assert!(rejected[0]["result"].is_null());

        let collision = session.handle(json!({
            "jsonrpc": "2.0",
            "id": 16,
            "method": "textDocument/rename",
            "params": {"textDocument": {"uri": uri}, "position": position, "newName": "value"}
        }));
        assert!(collision[0]["result"].is_null());
    }

    #[test]
    fn for_loop_binding_supports_definition_hover_references_and_rename() {
        let mut session = Session::default();
        let uri = "file:///for-binding.uc";
        let source = "fn main() { let values: Array<Int> = [3, 5]; for value in values { print(value); } }";
        session.handle(json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": {"textDocument": {"uri": uri, "version": 1, "text": source}}
        }));

        let use_offset = source.rfind("value").unwrap();
        let position = lsp_position(source, use_offset);
        let params = json!({"textDocument": {"uri": uri}, "position": position});
        let definition = session.handle(json!({
            "jsonrpc": "2.0", "id": 40, "method": "textDocument/definition", "params": params
        }));
        let binding_offset = source.find("for value").unwrap() + "for ".len();
        assert_eq!(definition[0]["result"]["range"]["start"], lsp_position(source, binding_offset));

        let hover = session.handle(json!({
            "jsonrpc": "2.0", "id": 41, "method": "textDocument/hover", "params": params
        }));
        assert_eq!(hover[0]["result"]["contents"]["value"], "for value: Int");

        let references = session.handle(json!({
            "jsonrpc": "2.0",
            "id": 42,
            "method": "textDocument/references",
            "params": {"textDocument": {"uri": uri}, "position": position, "context": {"includeDeclaration": true}}
        }));
        assert_eq!(references[0]["result"].as_array().unwrap().len(), 2);

        let renamed = session.handle(json!({
            "jsonrpc": "2.0",
            "id": 43,
            "method": "textDocument/rename",
            "params": {"textDocument": {"uri": uri}, "position": position, "newName": "score"}
        }));
        let edits = renamed[0]["result"]["changes"][uri].as_array().unwrap();
        assert_eq!(edits.len(), 2);
        assert!(edits.iter().all(|edit| edit["newText"] == "score"));
    }

    #[test]
    fn project_functions_support_import_aware_navigation_references_and_rename() {
        let mut session = Session::default();
        let library_uri = "uc-studio://0000000000000001/src/lib.uc";
        let main_uri = "uc-studio://0000000000000001/src/main.uc";
        let library = "export fn add(value: Int) -> Int { return value; }\n";
        let main = "import \"src/lib.uc\";\nfn main() { let result: Int = add(7); }\n";
        session.handle(json!({
            "jsonrpc": "2.0",
            "method": "workspace/didChangeConfiguration",
            "params": {"settings": {"uc": {"target": "python", "split": "single"}}}
        }));
        session.handle(json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": {"textDocument": {"uri": library_uri, "version": 1, "text": library}}
        }));
        session.handle(json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": {"textDocument": {"uri": main_uri, "version": 1, "text": main}}
        }));

        let call_offset = main.find("add(7)").unwrap();
        let position = lsp_position(main, call_offset);
        let params = json!({"textDocument": {"uri": main_uri}, "position": position});
        let definition = session.handle(json!({
            "jsonrpc": "2.0", "id": 20, "method": "textDocument/definition", "params": params
        }));
        assert_eq!(definition[0]["result"]["uri"], library_uri);
        assert_eq!(definition[0]["result"]["range"]["start"], lsp_position(library, library.find("add").unwrap()));

        let hover = session.handle(json!({
            "jsonrpc": "2.0", "id": 21, "method": "textDocument/hover", "params": params
        }));
        assert_eq!(hover[0]["result"]["contents"]["value"], "fn add(value: Int) -> Int");

        let references = session.handle(json!({
            "jsonrpc": "2.0",
            "id": 22,
            "method": "textDocument/references",
            "params": {"textDocument": {"uri": main_uri}, "position": position, "context": {"includeDeclaration": true}}
        }));
        let references = references[0]["result"].as_array().unwrap();
        assert_eq!(references.len(), 2);
        assert!(references.iter().any(|reference| reference["uri"] == library_uri));
        assert!(references.iter().any(|reference| reference["uri"] == main_uri));

        let rejected = session.handle(json!({
            "jsonrpc": "2.0",
            "id": 23,
            "method": "textDocument/rename",
            "params": {"textDocument": {"uri": main_uri}, "position": position, "newName": "main"}
        }));
        assert!(rejected[0]["result"].is_null());

        let renamed = session.handle(json!({
            "jsonrpc": "2.0",
            "id": 24,
            "method": "textDocument/rename",
            "params": {"textDocument": {"uri": main_uri}, "position": position, "newName": "sum"}
        }));
        assert_eq!(renamed[0]["result"]["changes"][library_uri].as_array().unwrap().len(), 1);
        assert_eq!(renamed[0]["result"]["changes"][main_uri].as_array().unwrap().len(), 1);

        let changed_library = library.replace("add", "sum");
        let changed_main = main.replace("add(7)", "sum(7)");
        session.handle(json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didChange",
            "params": {"textDocument": {"uri": library_uri, "version": 2}, "contentChanges": [{"text": changed_library}]}
        }));
        session.handle(json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didChange",
            "params": {"textDocument": {"uri": main_uri, "version": 2}, "contentChanges": [{"text": changed_main}]}
        }));
        let changed_offset = changed_main.find("sum(7)").unwrap();
        let changed_position = lsp_position(&changed_main, changed_offset);
        let changed_definition = session.handle(json!({
            "jsonrpc": "2.0",
            "id": 25,
            "method": "textDocument/definition",
            "params": {"textDocument": {"uri": main_uri}, "position": changed_position}
        }));
        assert_eq!(changed_definition[0]["result"]["uri"], library_uri);
        assert_eq!(session.documents[main_uri].text, changed_main);
        assert_eq!(session.documents[library_uri].text, changed_library);
    }

    #[test]
    fn formatting_uses_client_indentation_and_utf16_range() {
        let mut session = Session::default();
        let uri = "file:///test.uc";
        let source = "fn main(){print(\"🌱\");}";
        session.did_open(&json!({"textDocument":{"uri":uri,"text":source}}));
        let result = session.handle(json!({"method":"textDocument/formatting","id":9,"params":{
            "textDocument":{"uri":uri},"options":{"insertSpaces":false,"tabSize":4}
        }}));
        assert_eq!(result[0]["result"][0]["newText"], "fn main() {\n\tprint(\"🌱\");\n}\n");
        assert_eq!(result[0]["result"][0]["range"]["end"]["character"], source.encode_utf16().count());
    }

    #[test]
    fn quick_fixes_insert_missing_punctuation_before_trivia_at_utf16_positions() {
        let uri = "file:///test.uc";
        for (marked, mark) in [
            ("fn main() { print(\"🌱\")| // keep\r\n}", ";"),
            ("fn main() { print(1|; }", ")"),
            ("fn main() { let a = [1,2|; }", "]"),
            ("fn main() { print(1);|\n", "}"),
            ("fn plus(a| Int) -> Int { return a; }", ":"),
            ("fn main() { let a: Array<Int| = [1]; }", ">"),
        ] {
            let mut session = Session::default();
            let position = lsp_position(marked, marked.find('|').unwrap());
            let source = marked.replace('|', "");
            session.did_open(&json!({"textDocument":{"uri":uri,"text":source}}));
            let response = session.handle(json!({"method":"textDocument/codeAction","id":9,"params":{
                "textDocument":{"uri":uri},"range":{"start":position,"end":position}
            }}));
            assert_eq!(response[0]["result"][0]["edit"]["changes"][uri][0],
                json!({"range":{"start":position,"end":position},"newText":mark}), "{marked}");
            assert_eq!(session.documents[uri].text, source);
        }
    }

    #[test]
    fn quick_fixes_ignore_other_lines_invalid_tokens_and_unrelated_actions() {
        let uri = "file:///test.uc";
        let mut session = Session::default();
        for (text, line, kind) in [
            ("fn main() {\n print(1)\n}", 0, "quickfix"),
            ("fn main() { print(1) }", 0, "refactor"),
            ("fn main() { print(\"open) }", 0, "quickfix"),
            ("fn main() { print(1); }", 0, "quickfix"),
        ] {
            session.did_open(&json!({"textDocument":{"uri":uri,"text":text}}));
            assert!(session.quick_fixes(&json!({"textDocument":{"uri":uri},"context":{"only":[kind]},
                "range":{"start":{"line":line},"end":{"line":line}}})).is_empty());
        }
    }

    #[test]
    fn semantic_tokens_follow_utf16_and_clear_invalid_documents() {
        let mut session = Session::default();
        let uri = "file:///test.uc";
        let request = json!({"method":"textDocument/semanticTokens/full", "id":1,
            "params":{"textDocument":{"uri":uri}}});
        let source = "fn main() {\r\n/* 🌱 */ let x = 1; print(x);\r\n}";
        session.did_open(&json!({"textDocument":{"uri":uri,"text":source}}));
        assert_eq!(session.handle(request.clone())[0]["result"]["data"],
            json!([0,3,4,0,1, 1,13,1,2,3, 0,7,5,0,8, 0,6,1,2,2]));
        session.did_open(&json!({"textDocument":{"uri":uri,"text":"fn main("}}));
        assert_eq!(session.handle(request)[0]["result"]["data"], json!([]));
    }

    #[test]
    fn inlay_hints_filter_ranges_and_compute_utf16_for_inferred_bindings() {
        let mut session = Session::default();
        let uri = "file:///test.uc";
        let source = "fn main() {\r\n/* 🌱 */ let a = [1, 2]; let b: Int = 0;\r\nfor item in a { var flag = true; }\r\n}";
        session.did_open(&json!({"textDocument":{"uri":uri,"text":source}}));
        let result = session.handle(json!({"method":"textDocument/inlayHint", "id":1, "params":{
            "textDocument":{"uri":uri}, "range":{"start":{"line":1,"character":0},"end":{"line":2,"character":24}}
        }}));
        assert_eq!(result[0]["result"], json!([
            {"position":{"line":1,"character":14},"label":": Array<Int>","kind":1},
            {"position":{"line":2,"character":8},"label":": Int","kind":1}
        ]));
    }

    #[test]
    fn documentation_follows_local_calls_and_unsaved_edits() {
        let mut session = Session::default();
        let uri = "file:///test.uc";
        let text = "/// First 🌱\r\n/// <tag> & code\r\nfn run() {}\r\nfn main() { run(); }";
        session.did_open(&json!({"textDocument":{"uri":uri,"text":text}}));
        let params = json!({"textDocument":{"uri":uri},"position":lsp_position(text,text.rfind("run").unwrap())});
        assert_eq!(session.hover(&params)["contents"]["value"], "fn run() -> Unit\n\nFirst 🌱\n<tag> & code");
        let items = session.completions(&params);
        assert_eq!(items.iter().find(|i| i["label"] == "run").unwrap()["documentation"],
            json!({"kind":"plaintext","value":"First 🌱\n<tag> & code"}));
        session.did_change(&json!({"textDocument":{"uri":uri},"contentChanges":[{"text":text.replace("First 🌱","New")}]}));
        assert_eq!(session.hover(&params)["contents"]["value"], "fn run() -> Unit\n\nNew\n<tag> & code");
    }

    #[test]
    fn api_documentation_survives_formatting() {
        let source = "/// Greeting endpoint.\n@target(python) @api(\"/api/greeting\") export fn greet(name: String) -> String { return name; }\nfn main() {}";
        let formatted = uc_core::format::apply(source, &uc_core::format::edits(source, "    ").unwrap());
        for text in [source, formatted.as_str()] {
            let doc = super::OpenDocument::new("file:///main.uc", text, None);
            assert!(doc.docs.values().any(|docs| docs == "Greeting endpoint."), "{text}");
        }
    }

    #[test]
    fn test_documentation_survives_formatting_and_directive_order() {
        let source = "/// Checks the result.\n@target(python) @test export fn verify() { assert(true); }\nfn main() {}";
        let formatted = uc_core::format::apply(source, &uc_core::format::edits(source, "    ").unwrap());
        for text in [source, formatted.as_str()] {
            let doc = super::OpenDocument::new("file:///main.uc", text, None);
            assert!(doc.docs.values().any(|docs| docs == "Checks the result."), "{text}");
        }
    }

    #[test]
    fn documentation_respects_trivia_and_formatter_boundaries() {
        for prefix in ["/// Detached\n\n", "/// Old\n// plain\n", "/*\n/// Fake */\n",
            "fn other() {} /// trailing\n", "/// Old\n/* ordinary */\n"] {
            let source = format!("{prefix}fn main() {{}}");
            let formatted = uc_core::format::apply(&source, &uc_core::format::edits(&source, "    ").unwrap());
            for text in [source, formatted] {
                let doc = super::OpenDocument::new("file:///main.uc", &text, None);
                assert!(doc.docs.is_empty(), "{text}");
            }
        }
    }

    #[test]
    fn documentation_resolves_exported_target_specific_signatures() {
        let mut session = Session::default();
        let uri = "uc-studio://docs/main.uc";
        let main = "import \"lib.uc\";\nfn main() { run(1); }";
        let library = "/// Python docs\n@target(python)\n@file(\"run.py\")\nexport fn run(n: Int) {}\n/// Rust docs\n@target(rust) export fn run(n: Int) {}";
        session.did_open(&json!({"textDocument":{"uri":uri,"text":main}}));
        session.did_open(&json!({"textDocument":{"uri":"uc-studio://docs/lib.uc","text":library}}));
        for (target, docs) in [("python", "Python docs"), ("rust", "Rust docs")] {
            session.handle(json!({"method":"workspace/didChangeConfiguration","params":{"settings":{"uc":{"target":target}}}}));
            let pos = main.find("run").unwrap();
            let mut params = json!({"textDocument":{"uri":uri},"position":lsp_position(main,pos)});
            assert_eq!(session.hover(&params)["contents"]["value"], format!("fn run(n: Int) -> Unit\n\n{docs}"));
            let items = session.completions(&params);
            assert_eq!(items.iter().find(|i| i["label"] == "run").unwrap()["documentation"]["value"], docs);
            params["position"] = lsp_position(main,pos + 4);
            assert_eq!(session.signature_help(&params).unwrap()["signatures"][0]["documentation"]["value"], docs);
        }
    }

    #[test]
    fn assert_signature_identifies_optional_message() {
        let mut session = Session::default();
        let uri = "file:///test.uc";
        let text = "fn main() { assert(length([1, 2]) == 2, ";
        session.did_open(&json!({"textDocument":{"uri":uri,"text":text}}));
        let result = session.handle(json!({"id":8,"method":"textDocument/signatureHelp","params":{
            "textDocument":{"uri":uri}, "position":lsp_position(text,text.len())
        }}));
        assert_eq!(result[0]["result"]["activeParameter"], 1);
        assert_eq!(result[0]["result"]["signatures"][0]["label"], "fn assert(condition: Bool, message?: String) -> Unit");
    }

    #[test]
    fn model_signatures_are_scoped_to_the_studio_workspace() {
        let mut session = Session::default();
        let uri = "uc-studio://demo/main.uc";
        let text = "fn main() { Product(3, ";
        for (path, code) in [(uri, text),
            ("uc-studio://demo/schema.uc", "model Product { id: Int; name: String; variants: Array<Variant> } model Variant { id: Int }"),
            ("uc-studio://other/schema.uc", "model Product { price: Float }")] {
            session.did_open(&json!({"textDocument":{"uri":path,"text":code}}));
        }
        let params = json!({"textDocument":{"uri":uri},"position":lsp_position(text,text.len())});
        let help = session.signature_help(&params).unwrap();
        assert_eq!(help["activeParameter"], 1);
        assert_eq!(help["signatures"][0]["label"], "model Product(id: Int, name: String, variants: Array<Variant>)");
        assert!(session.completions(&params).iter().any(|item| item["detail"] == help["signatures"][0]["label"]));
        session.did_open(&json!({"textDocument":{"uri":"uc-studio://demo/extra.uc","text":"model Product { id: Int }"}}));
        assert!(session.signature_help(&params).is_none());
    }

    #[test]
    fn signature_help_tracks_incomplete_nested_calls_and_utf16() {
        let mut session = Session::default();
        let uri = "file:///test.uc";
        let text = "fn mix(a: Int, b: Int, c: String) {}\nfn main() { print(\"🌿\"); mix(length([1, 2]), (3), /*,*/ \"x,y\"";
        session.did_open(&json!({"textDocument":{"uri":uri,"text":text}}));
        let mut help = |offset| {
            session.handle(json!({"id":7,"method":"textDocument/signatureHelp","params":{
                "textDocument":{"uri":uri}, "position":lsp_position(text,offset)
            }}))[0]["result"].clone()
        };
        assert!(help(text.find("a: Int").unwrap()).is_null());
        let inner = help(text.find("2]").unwrap());
        assert_eq!(inner["signatures"][0]["label"], "fn length(value: String | Array<T>) -> Int");
        assert_eq!(inner["activeParameter"], 0);
        assert_eq!(help(text.find("3)").unwrap())["activeParameter"], 1);
        let result = help(text.len());
        assert_eq!(result["activeParameter"], 2);
        assert_eq!(result["signatures"][0]["label"], "fn mix(a: Int, b: Int, c: String) -> Unit");
        assert_eq!(result["signatures"][0]["parameters"][2]["label"], "c: String");
        assert!(enclosing_call("fn main() { print(1);").is_none());
        assert!(enclosing_call("fn main() { // print(").is_none());
    }

    #[test]
    fn signature_help_respects_target_imports_and_ambiguity() {
        let mut session = Session::default();
        let uri = "uc-studio://demo/src/main.uc";
        let text = "import \"src/lib.uc\"; fn main() { render(";
        let params = json!({"textDocument":{"uri":uri},"position":lsp_position(text,text.len())});
        for (path, code) in [
            (uri, text),
            ("uc-studio://demo/src/lib.uc", "@target(python) export fn render(x: Float) {} @target(rust) export fn render(y: Bool) {}"),
            ("uc-studio://demo/src/other.uc", "export fn render() {}"),
            ("uc-studio://second/src/lib.uc", "export fn render() {}"),
        ] {
            session.did_open(&json!({"textDocument":{"uri":path,"text":code}}));
        }
        for (target, label) in [("python", "x: Float"), ("rust", "y: Bool")] {
            session.handle(json!({"method":"workspace/didChangeConfiguration","params":{"settings":{"uc":{"target":target}}}}));
            assert_eq!(session.signature_help(&params).unwrap()["signatures"][0]["parameters"][0]["label"], label);
        }
        for code in ["fn render() {}", "export fn render() {} export fn render(x: Int) {}"] {
            session.did_change(&json!({"textDocument":{"uri":"uc-studio://demo/src/lib.uc"},"contentChanges":[{"text":code}]}));
            assert!(session.signature_help(&params).is_none());
        }
    }

    #[test]
    fn project_function_completion_respects_import_export_and_selected_target() {
        let mut session = Session::default();
        let python_uri = "uc-studio://0000000000000002/src/python.uc";
        let javascript_uri = "uc-studio://0000000000000002/src/javascript.uc";
        let main_uri = "uc-studio://0000000000000002/src/main.uc";
        let python = "@target(python)\nexport fn render(value: Int) -> Int { return value; }\n";
        let javascript = "@target(javascript)\nexport fn render(value: Int) -> Int { return value; }\n";
        let main = "import \"src/python.uc\";\nimport \"src/javascript.uc\";\nfn main() { let result: Int = render(1); }\n";
        session.handle(json!({
            "jsonrpc": "2.0",
            "method": "workspace/didChangeConfiguration",
            "params": {"settings": {"uc": {"target": "python", "split": "single"}}}
        }));
        for (uri, text) in [(python_uri, python), (javascript_uri, javascript), (main_uri, main)] {
            session.handle(json!({
                "jsonrpc": "2.0",
                "method": "textDocument/didOpen",
                "params": {"textDocument": {"uri": uri, "version": 1, "text": text}}
            }));
        }

        let call_offset = main.find("render(1)").unwrap();
        let position = lsp_position(main, call_offset);
        let definition = session.handle(json!({
            "jsonrpc": "2.0", "id": 30, "method": "textDocument/definition",
            "params": {"textDocument": {"uri": main_uri}, "position": position}
        }));
        assert_eq!(definition[0]["result"]["uri"], python_uri);

        let completion = session.handle(json!({
            "jsonrpc": "2.0", "id": 31, "method": "textDocument/completion",
            "params": {"textDocument": {"uri": main_uri}, "position": position}
        }));
        assert_eq!(completion[0]["result"].as_array().unwrap().iter().filter(|item| item["label"] == "render").count(), 1);

        session.handle(json!({
            "jsonrpc": "2.0",
            "method": "workspace/didChangeConfiguration",
            "params": {"settings": {"uc": {"target": "javascript", "split": "single"}}}
        }));
        let switched_definition = session.handle(json!({
            "jsonrpc": "2.0", "id": 32, "method": "textDocument/definition",
            "params": {"textDocument": {"uri": main_uri}, "position": position}
        }));
        assert_eq!(switched_definition[0]["result"]["uri"], javascript_uri);

        let private_uri = "uc-studio://0000000000000002/src/private.uc";
        let private = "fn hidden(value: Int) -> Int { return value; }\n";
        session.handle(json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": {"textDocument": {"uri": private_uri, "version": 1, "text": private}}
        }));
        let hidden_call_source = "import \"src/private.uc\";\nfn main() { let result: Int = hidden(1); }\n";
        let hidden_main_uri = "uc-studio://0000000000000002/src/hidden-main.uc";
        session.handle(json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": {"textDocument": {"uri": hidden_main_uri, "version": 1, "text": hidden_call_source}}
        }));
        let hidden_offset = hidden_call_source.find("hidden(1)").unwrap();
        let hidden_position = lsp_position(hidden_call_source, hidden_offset);
        let hidden_definition = session.handle(json!({
            "jsonrpc": "2.0", "id": 33, "method": "textDocument/definition",
            "params": {"textDocument": {"uri": hidden_main_uri}, "position": hidden_position}
        }));
        assert!(hidden_definition[0]["result"].is_null());
        let hidden_completion = session.handle(json!({
            "jsonrpc": "2.0", "id": 34, "method": "textDocument/completion",
            "params": {"textDocument": {"uri": hidden_main_uri}, "position": hidden_position}
        }));
        assert!(!hidden_completion[0]["result"].as_array().unwrap().iter().any(|item| item["label"] == "hidden"));
    }

    #[test]
    fn completion_lists_only_locals_visible_in_the_current_block() {
        let mut session = Session::default();
        let uri = "file:///scopes.uc";
        let source = "fn main() { var shared: Int = 0; if (true) { let branch: Int = shared; print(branch); } else { print(shared); } print(shared); }";
        session.handle(json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": {"textDocument": {"uri": uri, "version": 1, "text": source}}
        }));

        let completion_labels = |session: &mut Session, offset: usize| {
            let result = session.handle(json!({
                "jsonrpc": "2.0",
                "id": offset as u64,
                "method": "textDocument/completion",
                "params": {"textDocument": {"uri": uri}, "position": lsp_position(source, offset)}
            }));
            result[0]["result"].as_array().unwrap().iter()
                .filter_map(|item| item["label"].as_str().map(str::to_owned))
                .collect::<HashSet<_>>()
        };

        let branch_scope = completion_labels(&mut session, source.find("branch);").unwrap());
        assert!(branch_scope.contains("branch"));
        assert!(branch_scope.contains("shared"));
        assert!(branch_scope.contains("for"));
        assert!(branch_scope.contains("in"));
        assert!(branch_scope.contains("break"));
        assert!(branch_scope.contains("continue"));

        let else_start = source.find("else").unwrap();
        let else_offset = else_start + source[else_start..].find("print(shared);").unwrap();
        let else_scope = completion_labels(&mut session, else_offset);
        assert!(!else_scope.contains("branch"));
        assert!(else_scope.contains("shared"));

        let outer_offset = source.rfind("shared").unwrap();
        let outer_scope = completion_labels(&mut session, outer_offset);
        assert!(!outer_scope.contains("branch"));
        assert!(outer_scope.contains("shared"));
    }
}
