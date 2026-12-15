# Local UC product catalog

Run the same [UC program](main.uc) with Flask or FastAPI. The page shows 20 products per page in SQLite key order and adds products with ordered tags. Names are unique in this example. Use synthetic data on your own machine. This is a local demonstration with one shared access token and no per-user authorization.

## Create a fresh project

Use Python 3.12 with SQLite 3.37+ and the development compiler. The Windows Alpha 1 binaries predate the database calls. Run the following in PowerShell from the repository root. Replace `flask` with `fastapi` for the other starter. Use a separate directory for each.

```powershell
cargo build --locked --release -p uc
$uc = (Resolve-Path target/release/uc.exe).Path
& $uc project init target/catalog-demo --framework flask --template catalog
Set-Location target/catalog-demo
```

## Run from the project directory

Use the development compiler on PATH or set $uc to its absolute path. The default README describes the bare framework. Use catalog_host.py for database access.

```powershell
if (-not $uc) { $uc = 'uc' }
& $uc project build
& $uc project sqlite-schema -o schema.sql
& $uc project sqlite-python -o uc_db.py
python -m venv .venv
.\.venv\Scripts\python.exe -m pip install -r requirements.txt
```

Review the generated SQL, Python adapter and route module. The next command creates a new file, applies the schema and adds a unique index on product names. It refuses to open an existing file for initialization. Keep the database and SQLite side files outside version control.

```powershell
.\.venv\Scripts\python.exe catalog_host.py init demo.db
```

## Start the demo

Generate a fresh token each time. Copy the printed value privately into the local page. Keep it out of screenshots, logs and URLs. The same token grants read and write access to this demo.

```powershell
$env:UC_CATALOG_TOKEN = .\.venv\Scripts\python.exe -c "import secrets; print(secrets.token_urlsafe(32))"
Write-Output $env:UC_CATALOG_TOKEN
try {
    .\.venv\Scripts\python.exe catalog_host.py serve demo.db
} finally {
    Remove-Item Env:UC_CATALOG_TOKEN -ErrorAction SilentlyContinue
}
```

Open [the local catalog](http://127.0.0.1:8000/catalog), connect and add Maple with tags green, leaf. Submit the same name again to see the conflict message. Refresh, disconnect and reconnect to check persistence. Disconnect clears the page's in-memory token but does not revoke it at the server. Stop the process with Ctrl+C. Restart with the same database and a fresh token without repeating initialization.

## Edit and delete products

Choose **Edit** beside a product to rename it or change its tags. Each tag has its own field so commas, duplicates and ordering survive an edit. Choose **Delete** and confirm the product name to remove the product and its tags. Cancel or Escape dismisses the dialog before submission.

To try a conflict, open the same product in two tabs. Save a change in one tab and try saving the other. The second tab keeps its draft visible. Copy any edits you need, cancel and refresh. The check compares the stored key and values. It cannot detect a change that was reverted or an identical row recreated with the same key.

## Request flow

The catalog host serves three static files without credentials. It checks a bearer token before passing requests to the generated application. The browser sends the token in an Authorization header and displays values as text. The generic /ui explorer does not supply this header.

The startup hook `uc_routes.uc_bind_database_routes` accepts a mapping from exact (method, path) pairs to zero-argument context manager factories. Only declared UC GET and POST routes can be configured. Registration happens once before serving traffic. Handlers without factories use the ambient UC scope, which denies database access by default. The implicit root greeting has no entry in this mapping.

- POST /api/products/page reads a page with no write grant. The browser sends the first-page flag and a decimal string cursor. The host opens one read transaction for dbKeys and dbPage. Next continues after the last visible key. Previous uses the prior cursor. Refresh reads the current page again. Newly added products normally appear on the last page. Disconnect clears navigation history.
- The PageRequest, ProductPage, ProductEdit and ProductRemoval models also appear in generated SQL. This example only stores Product rows. Use a fresh project and database when trying this version.
- GET /api/products opens an existing database read-only. UC calls dbPage with a limit of 100.
- POST /api/products/add validates the body, starts a transaction and explicitly allows writes to Product. UC inserts the row and reads it back. The host commits on normal handler return or rolls back on failure. A duplicate name returns HTTP 409.
- POST /api/products/update and /api/products/delete require a decimal string key and the expected Product. An update also requires a replacement Product. The host checks both operations in a write transaction. Missing or changed rows and duplicate names return HTTP 409. A successful response contains the updated or removed product.
- Connections open and close inside the handler thread. Flask and FastAPI share this policy. HTTP delivery happens after commit, so check the catalog before retrying after a network failure.

The handwritten host owns access control, database initialization and transaction policy. The generated OpenAPI document describes UC routes only. It does not describe the host's bearer requirement or additional error responses. Do not expose this development server to the network.
