# Framework adapter system

The Studio API diagram covers explicit @api and @post bindings only. Query parameters and JSON bodies come from the selected target’s checked signatures. The message type describes the UC return value. Database labels follow the static call graph. A possible write takes precedence over reads. The labels do not imply host authorization or an executed query.

The catalog starter returns one decimal string key per product in page order. Its update and delete handlers use explicit transaction scopes and compare the prior product value. The host maps stale or missing products and duplicate names to HTTP 409. This is a local example policy.

The optional init argument `--template catalog` requires exactly one supported web framework. Preserve the regular adapter scaffold and project format. Replace the initial UC source, add catalog_host.py, catalog.html, catalog.js, style.css and CATALOG.md, and extend Git exclusions. Reject layout conflicts before directory creation. Framework switches preserve these project-owned assets. Do not initialize a database, run Python or install dependencies during init.

## Flask and FastAPI pilot

Generated Python modules with database calls and explicit routes expose `uc_bind_database_routes(scopes)`. Call once at startup with a nonempty mapping of declared uppercase method and path pairs to callable factories. Unknown pairs and non-callables are rejected before registration. Each factory creates a context manager on the handler thread after request decoding. Its scope includes the handler and UC wire conversion. HTTP serialization and delivery happen afterwards. Unregistered handlers retain their existing context behavior. The [catalog host](examples/catalog/catalog_host.py) demonstrates local authentication and transaction management.

GET routes reject direct and transitive database writes. The implicit root handler `greet` is checked during framework validation. Neither starter binds a database automatically. POST operations require an explicitly authorized [host scope](docs/sqlite-schema.md#writing-from-uc).

The [CLI adapter](crates/uc-cli/src/framework.rs) validates the requested target and layout before creating a new project directory. Studio exposes the same choice under **New project → Project template**. Python 3.12 was tested with Flask 3.1.3 and separately with FastAPI 0.168.0, Uvicorn 0.56.0 and HTTPX 0.29.0. See the [walkthrough](docs/framework-adapter-guide.md).

The template creates a regular Python project using one generated module, `uc_routes.py`. The compiler derives the native binding for `greet` using the same function ID and name renderer as the Python generator. Importing the module leaves the UC application entry point inactive. The native GET handler passes a string to UC and returns JSON. The handler, dependencies, tests, README and ignore rules become user-owned files at creation. Only the UC-generated module and adjacent metadata participate in subsequent generation. Edits to those outputs use ordinary project conflict checks.

The template records `framework=flask` or `framework=fastapi` in [UC-PROJECT 6](PROJECT_FORMAT.md#flask-template-and-fastapi-alternative). No installation, network access, server startup or Flask discovery runs during initialization or compilation. The typed program must contain a non-test `greet` taking one String and returning String. The parameter name is free. A missing Python binding reports UC4001 at the name of main. An incompatible binding reports UC4002 at the declaration of greet. Both diagnostics block generation before writes. Validation uses the same checked snapshot as code generation and maps positions back to the defining source.

Studio displays the selected framework and checks drafts. Project plans, builds and agent validation use the binding. Project reverse import checks the proposed program. Standalone file commands and isolated language tooling have no project binding. Versions 1–5 retain their behavior. No framework is inferred from filenames. The compiler does not validate native web routes. Custom route migration, deployment, route reverse import and additional HTTP methods remain open. A failed filesystem write may leave a partial new folder.

## UC POST routes

`@post` accepts a single model or model array in a raw JSON body. There is no parameter-name wrapper. The generated module exposes `_uc_post_routes` separately from GET. An older adapter that ignores this table needs a reviewed update. Paths must be unique across both methods. POST uses the same message envelope and field representations as GET. POST operations use the prefix `post_` in the CLI OpenAPI export. The client method takes the typed body followed by an optional AbortSignal and validates before sending. The form submits the original JSON text so duplicate fields reach the server for rejection. JavaScript is required for POST forms.

Both adapters require application/json, decode UTF-8 and enforce a 1 MiB body limit. Wrong media type yields 415, oversized bodies yield 413 and malformed or incompatible values yield 400. Validation rejects duplicate, missing or extra keys, wrong primitive types, non-finite floats, invalid Unicode and noncanonical or out-of-range Int values. Handler exceptions are separate from request validation. There is no built-in authentication or authorization. Review exposure before starting a server.

## UC GET routes

A model response publishes every field recursively under its UC name. Use a dedicated response model when the internal value contains private data. An Int becomes a canonical signed decimal string in the i64 range. The OpenAPI format `uc-int64` and pattern describe the representation. The TypeScript client uses BigInt to validate the range and returns a string. Float, Bool and String map to number, boolean and string. Arrays preserve order. Generated TypeScript interfaces use the prefix `UcModel_` and readonly fields. Only model types reachable from request or result types appear in the client and OpenAPI components. GET parameters remain strings. General serialization remains unsupported.

Use the current adapter before serving model responses. Earlier FastAPI adapters validate every response as a string and older form scripts display only text messages. Regenerate the module and restart after reviewing the adapter update.

When the program declares routes, the generated Python module defines `_uc_api_routes`, a tuple of triples containing the path, an ordered tuple of parameter names and the callable. Current templates register each triple at import and treat absent metadata as an empty collection. The original `GET /` binding to `greet` remains mandatory and separate.

Each declared parameter needs exactly one query value under its case-sensitive UC name. Order is immaterial. Empty strings are valid and unrelated keys are ignored. Missing or repeated required keys produce HTTP 400 with `{"error":"Expected one value for name"}` for parameter `name`. Success returns HTTP 200 with a JSON `message` containing the returned string, model object or array of model objects. FastAPI lists these parameters in OpenAPI. The adapter supplies no authentication. Check for collisions with native routes yourself.

## OpenAPI documentation

`uc project openapi [uc.project] [-o openapi.json [--reviewed-stdin] | --check openapi.json]` emits OpenAPI 3.1.0 JSON from active, checked UC routes. Both adapters share the same contract. Operations use `get_` or `post_` plus the UC function name. Renaming a handler therefore changes the operation ID even when the path stays the same. Each operation describes a JSON message at status 200. Parameterized operations also describe the error object at 400. Each query parameter is required and may be empty. Descriptions use Studio's function documentation rules, including the 4096-character limit. The export escapes Markdown link and HTML delimiters. Review descriptions for sensitive content before sharing.

The project has no application version field, so the document uses `unversioned`. Server URLs, native-only handlers, custom authentication and inferred runtime behavior are omitted. The same saved-source, review, comparison and exclusive creation rules as the TypeScript client apply. The CLI accepts .json paths. Studio restricts the filename to openapi.json or a name ending in .openapi.json at the project root.

## TypeScript client

`uc project api-client [uc.project] [-o client.ts [--reviewed-stdin] | --check client.ts]` validates the saved version 6 project, including the framework binding, and emits one TypeScript module. The client uses active annotated functions sorted by route path and keys methods by that path. Renaming a UC function alone preserves the contract. Renaming a parameter changes the query type. The native root greeting and the /ui page are outside this contract. No active routes, project errors or invalid arguments prevent emission.

A generated GET method takes a required object of String values when the route has parameters, followed by an optional AbortSignal. A zero-parameter route takes only the optional signal. A successful response resolves to its checked message value. Non-success HTTP responses and JSON values with missing or incompatible messages throw UcApiError with a status. Transport, abort and JSON parsing errors propagate. Invalid query keys and invalid Unicode strings are rejected before fetch.

With neither output option, the command prints the module to standard output. The output flag creates one new .ts file without a sidecar. The check flag compares bytes without writing. Input paths use ordinary project resolution. Output paths must be normalized, relative to the project and use an existing directory. Neither operation runs the server or changes Python output. See the [usage example](docs/framework-adapter-guide.md#generate-a-typescript-client).

Studio uses the saved project in the active workspace. It compares a root-level TypeScript file with the compiler preview, and offers creation only for a new filename. Changing that name invalidates the preview. With `-o`, the optional `--reviewed-stdin` flag requires the exact UTF-8 module on standard input, up to 1 MiB. The CLI regenerates from the current source snapshot and rejects differing bytes before staging. Body edits that preserve the API can still produce identical client text. A review does not lock the project against external edits.

## Browser forms

The current starters serve `GET /ui` from the user-owned `app.py`. Both render the same responsive HTML from the registered UC route metadata without invoking handlers on page load. Each GET form binds one text input per parameter in declaration order, including empty values. The native GET action leads to JSON. POST forms enable their submit button when JavaScript is active. The embedded JavaScript instead requests the same path and displays the returned message as text, tracks pending state per form and stops waiting after 15 seconds. The server may continue processing. FastAPI excludes the page from the API schema. This development tool has no authentication or persistence. It requires no additional dependency.

## Updating the selected adapter

Selecting the current framework requests a route adapter update. On UC-PROJECT 6 the CLI compares `app.py` with the frozen greeting-only, GET-only, string-form and model-response starters of that framework. A byte match yields `greeting-template`, `routes-template`, `forms-template` or `model-forms-template` and a review of that file alone. A current, missing, non-regular or modified file offers no write. The same review and transaction checks apply as for switching. The only valid acceptance is `--accept app.py`. The manifest still participates in stale-review checks and stays untouched. Studio exposes this as **Update route adapter…**. See the [walkthrough](docs/framework-adapter-guide.md#update-a-greeting-only-starter).

## Comparing a framework change

Run `uc project framework-plan <flask|fastapi> [uc.project] [--json]` on a version 6 web project. The command checks the UC program for the destination and compares the five user-owned starter files with the current source adapter's template bytes. Each file has a status of `template`, `modified`, `missing`, `unreadable` or `not-regular`. The separate `templateChanges` flag compares the two built-in templates. The default report omits file contents. The optional JSON review includes pairs of built-in templates only for exact matches, plus the old and new manifest line. Files outside this list are not assessed.

Exit zero indicates UC binding compatibility only. Check diagnostics and native code separately. The command cannot install dependencies, execute code, validate custom endpoints or apply a migration.

## Reviewed switch

`framework-plan --json --review` attaches a workspace identifier, manifest and UC fingerprints and file comparisons. Check `canSwitch` and `blockers` separately from UC binding compatibility. Changing frameworks requires distinct source and destination adapters on a version 6 project. The CLI switch receives the reviewed JSON on standard input and requires the exact set of five accepted relative paths. It regenerates and compares the review, validates the UC signature and passes expected and replacement bytes to the rollback-backed file transaction. The review fingerprints detect ordinary changes. They are not authentication tokens or locks.

The switch preserves all manifest text outside the framework value. It replaces app.py, test_app.py, requirements.txt and README.md only when each matches the current built-in template exactly. Earlier starter versions and different line endings can block migration. The shared .gitignore is never replaced. There is no guarantee of crash-atomicity or isolation against concurrent writers. Close external writers and follow the [review guide](docs/framework-adapter-guide.md#review-and-apply).

## Extension contract

Keep framework conventions separate from UC expression lowering. Each adapter declares supported targets, versions, tools, project features, required dependencies, emitted files, native extension points, build checks and migration limits. Reject incompatible configurations before writing. An adapter switch needs a compatibility report and preservation of unmanaged files. See [target capabilities](TARGET_CAPABILITIES.md).
