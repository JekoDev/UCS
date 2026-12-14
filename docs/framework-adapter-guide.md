# Create a Flask or FastAPI JSON API

For a SQLite starter, run `uc project init shop --framework flask --template catalog` or substitute `fastapi`. Open shop/CATALOG.md for the database setup and startup steps. The regular app.py entry point alone does not configure the database.

For an end-to-end example with a browser interface, authorized GET and POST requests and persistent data, run [the local SQLite catalog](../examples/catalog/README.md).

## FastAPI

Choose **New project → Project template → FastAPI** or use these commands on Windows with Python 3.12. On macOS or Linux substitute `.venv/bin/python` after environment creation.

```powershell
uc project init hello-api --framework fastapi
cd hello-api
uc project build
python -m venv .venv
.\.venv\Scripts\python.exe -m pip install -r requirements.txt
.\.venv\Scripts\python.exe -m unittest test_app
.\.venv\Scripts\python.exe -m uvicorn app:app --host 127.0.0.1 --port 8000
```

Open [the greeting](http://127.0.0.1:8000/?name=Maple) or [the OpenAPI schema](http://127.0.0.1:8000/openapi.json). Stop the development server with Ctrl+C. Tests use HTTPX's ASGI transport inside Python.

## Flask

In UC Studio choose **New project → Project template → Flask 3.1 · Python JSON API**. Pick a new folder name, create the project and click **Generate**. Alternatively use the CLI from a parent directory.

```text
uc project init hello-api --framework flask
cd hello-api
uc project build
```

With Python 3.12 on Windows, run the following in the project folder. On macOS or Linux use `.venv/bin/python` after creating the environment.

```powershell
python -m venv .venv
.\.venv\Scripts\python.exe -m pip install -r requirements.txt
.\.venv\Scripts\python.exe -m unittest test_app
.\.venv\Scripts\python.exe -m flask --app app run --host 127.0.0.1
```

The dependency install needs a package source. The [Flask test client](https://flask.palletsprojects.com/en/stable/testing/) exercises the application without a listening socket. Use the last command only for local development. Visit [the sample route](http://127.0.0.1:5000/?name=Maple) to see `{"message":"Hello, Maple"}`. Stop with Ctrl+C.

Change the greeting in `src/main.uc`, generate again and restart the server. Adjust the test's expected message. Add native routes in `app.py`. Keep the UC signature `greet(name: String) -> String` for the supplied route. Regeneration preserves these native files. The template supports a recursive UC folder via `--source-root`. Multiple targets and function splitting are incompatible.

## Try the forms

Start the local server using the steps above. Open [Flask on port 5000](http://127.0.0.1:5000/ui) or [FastAPI on port 8000](http://127.0.0.1:8000/ui). Follow the link to `/api/people/full-name`, enter Maple and Leaf, then press **Run request**. The result should read **Maple Leaf**. Try `/api/status` to see a form with no inputs. With JavaScript disabled, submitting displays the JSON response directly.

Use Tab to move through route links, inputs and buttons. Enter submits a text field. Space activates the focused button. If a request fails, correct the inputs or check the server and use **Run request** again.

Each card comes from one active `@api` or `@post` function. Add the example below, generate again, restart the server and reload `/ui` to see the new field. Avoid confidential values. GET parameters may appear in server logs or history.

## Add a GET route

Try [the starter functions](../examples/api.uc) first. With FastAPI running, open [the full name example](http://127.0.0.1:8000/api/people/full-name?first=Maple&last=Leaf). Flask uses port 5000. Expect `{"message":"Maple Leaf"}`.

Add this function to `src/main.uc` alongside `greet` and `main`.

```uc
@api("/api/welcome")
fn welcome(person: String) -> String {
    return "Welcome, " + person;
}
```

Generate, restart the server and request `/api/welcome?person=Sam`. Expect `{"message":"Welcome, Sam"}`. Omitting `person` or providing it twice returns 400. Each parameter requires one string. A zero-argument example is `/api/status`. Anyone with access to the server can invoke an annotated function, even without `export`. Keep the development server on localhost.

## Return products as JSON

For an existing starter, review **Update route adapter…** before adding a structured response. Keep the existing greeting and tests. Add a dedicated response type and route to the UC source.

```uc
model Product { id: Int; name: String }

@api("/api/products")
fn products(name: String) -> Array<Product> {
    return [Product(9223372036854775807, name)];
}
```

Generate again and restart the local server. Request `/api/products?name=Maple`. The response is `{"message":[{"id":"9223372036854775807","name":"Maple"}]}`. Use `BigInt(product.id)` for arithmetic in JavaScript. Regenerate the TypeScript client and OpenAPI document after schema changes. The client returns the array directly and validates every element. Every field is public, including fields of nested models.

See [the full example](../examples/api_models.uc) for nested arrays, prices and a Boolean field.

## Submit a typed JSON request

Update older adapters through **Generation plan → Update route adapter…** before using POST. Add this function alongside the Product declaration above.

```uc
@post("/api/echo-product")
fn echo_product(body: Product) -> Product {
    return body;
}
```

Generate and restart. In `/ui`, find POST /api/echo-product and submit `{"id":"7","name":"Maple"}`. Expect the same object inside `message`. Try removing the quotes around 7 to see HTTP 400. The request size limit is 1 MiB. The server requires application/json and validates every field before invoking the function. This example has no authentication and stores no data.

After exporting a fresh TypeScript client, call `await client["/api/echo-product"]({id:"7", name:"Maple"})`. The client returns the product directly. See [the catalog example](../examples/api_models.uc) for nested objects and an array request.

## Export OpenAPI documentation

Save the UC project and open **Generation plan → OpenAPI documentation…**. Studio previews `openapi.json` without starting a server. Select **Create file** to save it. If the file exists and differs, select **Compare files**, then preview a new name such as `next.openapi.json` to keep both versions.

Place a public description immediately above the handler's first directive.

```uc
/// Returns the display name for a customer.
@api("/api/display-name")
fn display_name(first: String, last: String) -> String {
    return first + " " + last;
}
```

The OpenAPI 3.1 document includes active UC GET and POST routes, typed request bodies, required query keys and JSON response shapes. Review the comments before distributing the file. The native greeting at `/`, the forms page, authentication settings and custom Python routes are outside this export. The running FastAPI server maintains its own schema.

For CLI preview, creation and later comparison use the following commands in the project directory.

```text
uc project openapi
uc project openapi -o openapi.json
uc project openapi --check openapi.json
```

The comparison exits with code 1 when the bytes differ. A description-only edit also changes the exported document.

## Generate a TypeScript client

In a Flask or FastAPI starter, save your UC files. Open **Generation plan → TypeScript API client…**. Studio previews `client.ts` from the saved routes. Scroll to inspect the module, then select **Create file**. Closing the preview without creating a file leaves your project unchanged.

If the file already exists, Studio reports whether it matches. Choose **Compare files** to see a read-only comparison when the contents differ. To keep both versions, enter a new name such as `client.next.ts`, click **Preview** and review the new destination before creating it. The dialog supports root-level .ts filenames up to 120 ASCII characters and UTF-8 previews up to 1 MiB. Use the CLI for nested folders.

For the command line, run these commands from the project directory.

```text
uc project api-client
uc project api-client -o client.ts
uc project api-client --check client.ts
```

The first command prints a preview. The second creates a new file in an existing folder. The third compares the saved client with the current API. For a project elsewhere, supply the path to `uc.project` after `api-client`. Output paths are relative to the project folder. Use forward slashes.

Build the Python project and run the local server as above. Import the client in a TypeScript frontend with Fetch, URL and AbortController support. Use `createClient()` for a browser on the same origin. Here is a Node 24 example for FastAPI. Use port 5000 for Flask.

```ts
import { createClient, UcApiError } from "./client";

const api = createClient("http://127.0.0.1:8000");
async function showPerson() {
  const signal = AbortSignal.timeout(5000);
  try {
    console.log(await api["/api/status"](signal));
    console.log(await api["/api/people/full-name"](
      { first: "Maple", last: "Leaf" }, signal
    ));
  } catch (error) {
    if (error instanceof UcApiError) console.error(error.status);
    else throw error;
  }
}
void showPerson();
```

Expect `ready` and `Maple Leaf`. For a separate browser frontend, the server must allow the requesting origin or you can use a same-origin development proxy. The starters do not configure cross-origin access. Avoid sensitive query values.

When routes or parameter names change, run `--check` again. A mismatch exits with code 1. Generate to a fresh name such as `client.next.ts`, review the diff and update your frontend. Existing files are never replaced by this command. Generate the Python output and restart the server separately. The client reflects saved UC declarations and cannot tell whether an older or edited `app.py` registers them.

## Update a greeting-only starter

The same steps also upgrade the earlier JSON-only adapter and form adapters predating POST. In a UC-PROJECT 6 Flask or FastAPI project, save your work and stop the development server. Open **Generation plan → Update route adapter…**. Compare the old and new `app.py`. Review every active `@api` handler before accepting, since these endpoints will be accessible without authentication. Select the file and choose **Update app.py**. Generate, run your original HTTP tests, add tests for new routes and restart the server. Your UC sources, tests, dependencies and manifest stay intact.

For the equivalent CLI operation in PowerShell 7, select the framework already in your project.

```powershell
$framework = "flask"  # or "fastapi"
$review = uc project framework-plan $framework --json --review
$plan = $review | ConvertFrom-Json
$plan.notes
$plan.blockers
$plan.review.changes | Format-List path,before,after
```

Only after accepting the single change to `app.py`, use the same review.

```powershell
$review | uc project framework-switch $framework --reviewed-stdin --accept app.py
```

A current adapter needs no update. If your file differs from all known versions, create a fresh starter for the same framework in a separate folder. Compare imports, registration code and tests. Merge those parts into your files, regenerate and run the HTTP tests before restarting. Generate preserves your existing `app.py`. Switching frameworks requires byte-identical current template files.

## Before switching

From a Flask project run `uc project framework-plan fastapi`. From FastAPI run `uc project framework-plan flask`. Add `--json` for tools. Review any files that differ from the template. The comparison leaves all files untouched. A safe way to try the other backend is to create a separate starter, copy the UC sources into it, port custom routes manually and rerun the HTTP tests. Editing the framework field alone cannot convert the native application.

The templates return the same greeting for a single name. On the original `/` route with `?name=A&name=B`, Flask selects A and FastAPI selects B. Test repeated keys and review FastAPI's additional documentation routes before deployment.

## Review and apply

Save your UC edits and stop the local server. In Studio open **Generation plan → Switch to FastAPI…** or **Switch to Flask…**. Compare each file, select its checkbox and choose **Switch framework**. Close the review to cancel. A changed native file blocks the operation. Keep your custom file and port its changes in a separate project.

From PowerShell 7 in a Flask starter, capture a review and inspect it first.

```powershell
$review = uc project framework-plan fastapi --json --review
$plan = $review | ConvertFrom-Json
$plan.notes
$plan.blockers
$plan.review.changes | Format-List path,before,after
```

Only after accepting all five changes, run the following command using the same review.

```powershell
$review | uc project framework-switch fastapi --reviewed-stdin --accept app.py --accept test_app.py --accept requirements.txt --accept README.md --accept uc.project
```

Use `flask` in both commands to switch back after a fresh review. Keep the existing environment for rollback. Create a fresh virtual environment for the new dependencies, follow the updated README, regenerate and run the HTTP tests. Adapt test expectations if your UC greeting differs from the starter.

## Existing Flask starter projects

New projects show Flask in the Studio status bar. For an older starter, review your native route and confirm that it still imports the generated `greet` binding. To opt in, update the header to `UC-PROJECT 6`, add `framework=flask` and ensure there is exactly one `split=single` line. Keep the existing source configuration, `target=python` and `output=uc_routes.py`. Check with `uc project plan` before generating. Older compilers cannot read version 6. Keep your original manifest for rollback.

UC4001 means that the Python target is missing `greet`. UC4002 means its signature is incompatible. Restore a function taking one String and returning String. Use the generated HTTP tests to verify native behavior.

## Adding an adapter

Extend the adapter enum and compatibility checks, supply a template, document its version and license and expose it in the Studio wizard and native argument validation. Include real runtime tests, source edits, conflict handling and rejection before writes. Follow the [adapter contract](../FRAMEWORK_ADAPTER_SPEC.md).
