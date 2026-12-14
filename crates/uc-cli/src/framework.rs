use std::path::{Path, PathBuf};

use uc_core::{python_function_binding, Target};
use uc_project::SplitMode;

pub trait Adapter: Sized {
    fn check(self, targets: &[Target], split: SplitMode, root: &Path, exclusions: &[PathBuf]) -> Result<(), String>;
    fn scaffold(self) -> Scaffold;
}

pub struct Scaffold {
    pub output: &'static str,
    pub source: &'static str,
    pub files: Vec<(&'static str, String)>,
}

impl Adapter for uc_project::Framework {
    fn check(self, targets: &[Target], split: SplitMode, root: &Path, exclusions: &[PathBuf]) -> Result<(), String> {
        match self {
            Self::Flask | Self::FastApi => {
                if targets != [Target::Python] || split != SplitMode::Single {
                    return Err(format!("{} requires only --target python with --split single", self.name()));
                }
                let first = root.iter().next().and_then(|part| part.to_str()).unwrap_or_default();
                if ["app.py", "test_app.py", "requirements.txt", "uc_routes.py", "uc_routes.py.ucmanifest",
                    "uc.project", "README.md", ".venv", ".gitignore", "__pycache__"].iter()
                    .any(|path| first.eq_ignore_ascii_case(path)) {
                    return Err("source root conflicts with the web project layout".into());
                }
                if exclusions.contains(&root.join("main.uc")) {
                    return Err("cannot exclude the web entry source".into());
                }
                Ok(())
            }
        }
    }

    fn scaffold(self) -> Scaffold {
        let (requirements, test, guide) = match self {
            Self::Flask => ("Flask==3.1.3\n", TEST, GUIDE.to_owned()),
            Self::FastApi => (
                "fastapi==0.168.0\nuvicorn==0.56.0\nhttpx==0.29.0\n", FAST_TEST,
                GUIDE.replace("Flask", "FastAPI")
                    .replace("flask --app app run", "uvicorn app:app --port 8000")
                    .replace(":5000/", ":8000/")
                    + "\nInspect the API schema at http://127.0.0.1:8000/openapi.json.\n",
            ),
        };
        Scaffold {
                output: "uc_routes.py",
                source: include_str!("../../../examples/api.uc"),
                files: vec![
                    ("requirements.txt", requirements.into()),
                    ("app.py", forms_app(self)),
                    ("test_app.py", test.into()),
                    (".gitignore", ".venv/\n__pycache__/\n*.pyc\nuc_routes.py\nuc_routes.py.ucmanifest\n".into()),
                    ("README.md", guide),
                ],
        }
    }
}

const CATALOG_FILES: &[(&str, &str)] = &[
    ("catalog_host.py", include_str!("../../../examples/catalog/catalog_host.py")),
    ("catalog.html", include_str!("../../../examples/catalog/catalog.html")),
    ("catalog.js", include_str!("../../../examples/catalog/catalog.js")),
    ("style.css", include_str!("../../../examples/catalog/style.css")),
];

pub fn catalog_scaffold(adapter: uc_project::Framework, root: &Path) -> Result<Scaffold, String> {
    let first = root.iter().next().and_then(|part| part.to_str()).unwrap_or_default();
    if CATALOG_FILES.iter().map(|(name, _)| *name)
        .chain(["CATALOG.md", "uc_db.py", "schema.sql", "uc_db.py.ucmanifest", "schema.sql.ucmanifest", "demo.db",
            "demo.db-journal", "demo.db-wal", "demo.db-shm"])
        .any(|name| first.eq_ignore_ascii_case(name))
    {
        return Err("source root conflicts with the catalog layout".into());
    }
    let mut scaffold = adapter.scaffold();
    scaffold.source = include_str!("../../../examples/catalog/main.uc");
    for (name, body) in &mut scaffold.files {
        if *name == ".gitignore" {
            body.push_str("*.db\n*.db-*\nuc_db.py\nuc_db.py.ucmanifest\nschema.sql\nschema.sql.ucmanifest\n");
        }
    }
    scaffold.files.extend(CATALOG_FILES.iter().map(|&(name, body)| (name, body.to_owned())));
    let (_, guide) = include_str!("../../../examples/catalog/README.md")
        .split_once("## Run from the project directory")
        .ok_or("missing catalog instructions")?;
    scaffold.files.push(("CATALOG.md", format!("# Local UC product catalog\n\nFor local use only. Use synthetic data with one shared token.\n{guide}")));
    Ok(scaffold)
}

pub fn legacy_forms_app(framework: uc_project::Framework) -> String {
    render_app(framework, routes_app(framework), include_str!("web_ui_v2.py"), include_str!("web_ui_v1.js"))
}

fn model_routes(framework: uc_project::Framework) -> String {
    match framework {
        uc_project::Framework::Flask => routes_app(framework),
        uc_project::Framework::FastApi => FAST_MODEL_APP.replace("UC_GREETING", &python_function_binding("greet")),
    }
}

pub fn model_forms_app(framework: uc_project::Framework) -> String {
    render_app(framework, model_routes(framework), include_str!("web_ui_v2.py"), include_str!("web_ui_v2.js"))
}

fn forms_app(framework: uc_project::Framework) -> String {
    let post = match framework {
        uc_project::Framework::Flask => FLASK_POST,
        uc_project::Framework::FastApi => FAST_POST,
    };
    render_app(framework, model_routes(framework) + post, include_str!("web_ui.py"), include_str!("web_ui.js"))
}

fn render_app(framework: uc_project::Framework, routes: String, html: &str, script: &str) -> String {
    let response = match framework {
        uc_project::Framework::Flask => r#"

@app.get("/ui")
def route_explorer():
    return render_forms()
"#,
        uc_project::Framework::FastApi => r#"

@app.get("/ui", include_in_schema=False)
def route_explorer():
    from fastapi.responses import HTMLResponse
    content, headers = render_forms()
    return HTMLResponse(content, headers=headers)
"#,
    };
    routes + &html.replace("UC_FORM_SCRIPT",
        &script.replace('$', "$$")) + response
}

pub fn routes_app(framework: uc_project::Framework) -> String {
    match framework {
        uc_project::Framework::Flask => APP,
        uc_project::Framework::FastApi => FAST_APP,
    }.replace("UC_GREETING", &python_function_binding("greet"))
}

// Frozen greeting-only starters. Never infer ownership from a partial match.
pub fn greeting_app(framework: uc_project::Framework) -> String {
    match framework {
        uc_project::Framework::FastApi => r#"from fastapi import FastAPI
from uc_routes import UC_GREETING as greet

app = FastAPI(title="UC greeting API")


@app.get("/")
def index(name: str = "UC") -> dict[str, str]:
    return {"message": greet(name)}
"#,
        uc_project::Framework::Flask => r#"from flask import Flask, jsonify, request
from uc_routes import UC_GREETING as greet

app = Flask(__name__, static_folder=None)


@app.get("/")
def index():
    return jsonify(message=greet(request.args.get("name", "UC")))
"#,
    }.replace("UC_GREETING", &python_function_binding("greet"))
}

const FLASK_POST: &str = r#"

# UC JSON request handlers
def register_post(path, kind, handler):
    def endpoint():
        if request.mimetype != "application/json":
            return jsonify(error="Expected application/json"), 415
        if request.content_length is not None and request.content_length > 1048576:
            return jsonify(error="Request too large"), 413
        raw = request.stream.read(1048577)
        if len(raw) > 1048576:
            return jsonify(error="Request too large"), 413
        try:
            value = uc_routes._uc_decode_request(kind, raw)
        except ValueError:
            return jsonify(error="Invalid JSON request"), 400
        return jsonify(message=handler(value))

    app.add_url_rule(path, endpoint=handler.__name__, view_func=endpoint, methods=["POST"])


for route in getattr(uc_routes, "_uc_post_routes", ()):
    register_post(*route)
"#;

const FAST_POST: &str = r#"

# UC JSON request handlers
import asyncio


def register_post(path, kind, handler):
    async def endpoint(request: Request):
        if request.headers.get("content-type", "").split(";", 1)[0].strip().lower() != "application/json":
            return JSONResponse({"error": "Expected application/json"}, status_code=415)
        raw = bytearray()
        async for chunk in request.stream():
            if len(raw) + len(chunk) > 1048576:
                return JSONResponse({"error": "Request too large"}, status_code=413)
            raw.extend(chunk)
        try:
            value = await asyncio.to_thread(uc_routes._uc_decode_request, kind, raw)
        except ValueError:
            return JSONResponse({"error": "Invalid JSON request"}, status_code=400)
        return {"message": await asyncio.to_thread(handler, value)}

    body = {"required": True, "content": {"application/json": {"schema": uc_routes._uc_wire_schema(kind)}}}
    envelope = {"type": "object", "required": ["message"], "properties": {"message": handler._uc_message_schema}}
    app.add_api_route(path, endpoint, methods=["POST"], name=handler.__name__,
                      response_model=None, openapi_extra={"requestBody": body},
                      responses={200: {"content": {"application/json": {"schema": envelope}}},
                                 400: {"description": "Invalid JSON request"},
                                 413: {"description": "Request too large"},
                                 415: {"description": "Expected application/json"}})


for route in getattr(uc_routes, "_uc_post_routes", ()):
    register_post(*route)
"#;

const FAST_MODEL_APP: &str = r#"from fastapi import FastAPI, Request
from fastapi.responses import JSONResponse
import uc_routes
from uc_routes import UC_GREETING as greet

app = FastAPI(title="UC greeting API")


@app.get("/")
def index(name: str = "UC") -> dict[str, str]:
    return {"message": greet(name)}


def register(path, names, handler):
    def endpoint(request: Request):
        values = []
        for name in names:
            items = request.query_params.getlist(name)
            if len(items) != 1:
                return JSONResponse({"error": "Expected one value for " + name}, status_code=400)
            values.append(items[0])
        return {"message": handler(*values)}

    params = [{"in": "query", "name": name, "required": True, "schema": {"type": "string"}} for name in names]
    schema = getattr(handler, "_uc_message_schema", None)
    responses = {400: {"description": "Missing or repeated query parameter"}}
    if schema is not None:
        envelope = {"type": "object", "required": ["message"], "properties": {"message": schema}}
        responses[200] = {"content": {"application/json": {"schema": envelope}}}
    app.add_api_route(path, endpoint, methods=["GET"], name=handler.__name__,
                      response_model=None if schema is not None else dict[str, str],
                      openapi_extra={"parameters": params}, responses=responses)


for route in getattr(uc_routes, "_uc_api_routes", ()):
    register(*route)
"#;

// Previous route-only and string-form adapters are matched byte for byte.
const FAST_APP: &str = r#"from fastapi import FastAPI, Request
from fastapi.responses import JSONResponse
import uc_routes
from uc_routes import UC_GREETING as greet

app = FastAPI(title="UC greeting API")


@app.get("/")
def index(name: str = "UC") -> dict[str, str]:
    return {"message": greet(name)}


def register(path, names, handler):
    def endpoint(request: Request):
        values = []
        for name in names:
            items = request.query_params.getlist(name)
            if len(items) != 1:
                return JSONResponse({"error": "Expected one value for " + name}, status_code=400)
            values.append(items[0])
        return {"message": handler(*values)}

    params = [{"in": "query", "name": name, "required": True, "schema": {"type": "string"}} for name in names]
    app.add_api_route(path, endpoint, methods=["GET"], name=handler.__name__,
                      response_model=dict[str, str], openapi_extra={"parameters": params},
                      responses={400: {"description": "Missing or repeated query parameter"}})


for route in getattr(uc_routes, "_uc_api_routes", ()):
    register(*route)
"#;

const FAST_TEST: &str = r#"import unittest

import httpx

from app import app


class GreetingTests(unittest.IsolatedAsyncioTestCase):
    async def test_greeting(self):
        transport = httpx.ASGITransport(app=app)
        async with httpx.AsyncClient(transport=transport, base_url="http://test") as client:
            for name in (None, "", "Maple", "🌿", "<b>"):
                with self.subTest(name=name):
                    response = await client.get("/", params={} if name is None else {"name": name})
                    self.assertEqual(response.status_code, 200)
                    self.assertEqual(response.json(), {"message": "Hello, " + ("UC" if name is None else name)})
            self.assertEqual((await client.post("/")).status_code, 405)
            self.assertEqual((await client.get("/other")).status_code, 404)
            schema = (await client.get("/openapi.json")).json()
            page = await client.get("/ui")
            self.assertIn('action="/api/greeting"', page.text)
            self.assertIn('name="name"', page.text)
            self.assertNotIn("/ui", schema["paths"])
            self.assertEqual(schema["paths"]["/"]["get"]["parameters"][0]["name"], "name")
            full = "/api/people/full-name"
            params = schema["paths"][full]["get"]["parameters"]
            self.assertEqual([param["name"] for param in params], ["first", "last"])
            self.assertEqual((await client.get("/api/status")).json(), {"message": "ready"})
            self.assertEqual((await client.get(full, params={"last": "🌿", "first": "Maple"})).json(),
                             {"message": "Maple 🌿"})
            self.assertEqual((await client.get("/api/greeting?name=A&name=B")).status_code, 400)
            self.assertEqual((await client.get("/api/greeting")).status_code, 400)
"#;

const APP: &str = r#"from flask import Flask, jsonify, request
import uc_routes
from uc_routes import UC_GREETING as greet

app = Flask(__name__, static_folder=None)


@app.get("/")
def index():
    return jsonify(message=greet(request.args.get("name", "UC")))


def register(path, names, handler):
    def endpoint():
        values = []
        for name in names:
            items = request.args.getlist(name)
            if len(items) != 1:
                return jsonify(error="Expected one value for " + name), 400
            values.append(items[0])
        return jsonify(message=handler(*values))

    app.add_url_rule(path, endpoint=handler.__name__, view_func=endpoint, methods=["GET"])


for route in getattr(uc_routes, "_uc_api_routes", ()):
    register(*route)
"#;

const TEST: &str = r#"import unittest

from app import app


class GreetingTests(unittest.TestCase):
    def test_greeting(self):
        client = app.test_client()
        for name in (None, "", "Maple", "🌿", "<b>"):
            with self.subTest(name=name):
                response = client.get("/", query_string={} if name is None else {"name": name})
                self.assertEqual(response.status_code, 200)
                self.assertEqual(response.get_json(), {"message": "Hello, " + ("UC" if name is None else name)})
        self.assertEqual(client.post("/").status_code, 405)
        self.assertEqual(client.get("/other").status_code, 404)
        page = client.get("/ui").get_data(as_text=True)
        self.assertIn('action="/api/greeting"', page)
        self.assertIn('name="name"', page)
        self.assertEqual(client.get("/api/status").get_json(), {"message": "ready"})
        self.assertEqual(client.get("/api/people/full-name", query_string={"last": "🌿", "first": "Maple"}).get_json(),
                         {"message": "Maple 🌿"})
        self.assertEqual(client.get("/api/greeting?name=A&name=B").status_code, 400)
        self.assertEqual(client.get("/api/greeting").status_code, 400)
"#;

const GUIDE: &str = r#"# UC Flask starter

Use Python 3.12 and UC. Create and activate a private virtual environment with
`python -m venv .venv` and your shell's activation script. Then run these commands
from the project directory.

```text
python -m pip install -r requirements.txt
uc project build
python -m unittest test_app
python -m flask --app app run --host 127.0.0.1
```

Open http://127.0.0.1:5000/?name=Maple on your development machine.
Visit http://127.0.0.1:5000/ui to try the forms generated from your UC routes.
The server is for local development. Stop it with Ctrl+C.

Try /api/status or /api/people/full-name?first=Maple&last=Leaf.
Add `@api("/api/example")` immediately before a UC function returning String.
Each String parameter requires exactly one query value of the same name.
Generate again and restart the server to register changes.

Change the UC function `greet(name: String) -> String`, generate again and restart
the server. Keep that signature. The project build checks the UC binding before writing.
The compiler owns uc_routes.py and its sidecar. You own the Flask routes,
dependencies and tests. Adjust test expectations when changing the response.
"#;
