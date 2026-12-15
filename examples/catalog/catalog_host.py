"""Local catalog example. Run beside app.py with an explicitly initialized database."""
from contextlib import closing, contextmanager
from pathlib import Path
import secrets
import sqlite3

import uc_db
import uc_routes
from app import app


def configure(database, token):
    """Configure one generated Flask or FastAPI app before accepting requests."""
    if not isinstance(token, str) or not token.isascii() or not token.isprintable() or len(token.strip()) < 32:
        raise ValueError("Use a fresh token from secrets.token_urlsafe(32)")
    uri = Path(database).resolve(strict=True).as_uri()

    @contextmanager
    def scope(write=False):
        mode = "rw" if write else "ro"
        with closing(sqlite3.connect(uri + "?mode=" + mode, uri=True, timeout=3)) as db:
            db.execute("PRAGMA foreign_keys = ON")
            db.execute("BEGIN IMMEDIATE" if write else "BEGIN")
            try:
                with uc_routes.uc_database(db, uc_db, models={"Product"},
                                           write_models={"Product"} if write else ()):
                    yield
                db.commit()
            except KeyError as error:
                db.rollback()
                if write and error.args and isinstance(error.args[0], tuple) and error.args[0][:1] == ("Product",):
                    raise uc_db.ConflictError("Product no longer exists") from error
                raise
            except BaseException:
                db.rollback()
                raise

    assets = {
        "/catalog": ("catalog.html", "text/html"),
        "/catalog/catalog.js": ("catalog.js", "text/javascript"),
        "/catalog/style.css": ("style.css", "text/css"),
    }
    static = {path: (Path(__file__).with_name(name).read_bytes(), mime)
              for path, (name, mime) in assets.items()}
    headers = {
        "Content-Security-Policy": "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; frame-ancestors 'none'; form-action 'none'; base-uri 'none'",
        "Cache-Control": "no-store",
        "X-Content-Type-Options": "nosniff",
        "Referrer-Policy": "no-referrer",
    }

    def local(request):
        return request.headers.get("host", "").split(":")[0].lower() in {"127.0.0.1", "localhost"}

    def authorized(request):
        value = request.headers.get("Authorization", "")
        return value.isascii() and secrets.compare_digest(value, "Bearer " + token)

    # Only the fixed, data-free catalog page and assets are anonymous.
    if hasattr(app, "before_request"):
        from flask import Response, request

        @app.errorhandler(sqlite3.IntegrityError)
        @app.errorhandler(uc_db.ConflictError)
        def conflict(error):
            return {"error": "Catalog conflict"}, 409

        @app.before_request
        def require_access():
            if not local(request):
                return {"error": "Unexpected host"}, 400
            if request.method == "GET" and request.path in static:
                body, mime = static[request.path]
                return Response(body, mimetype=mime, headers=headers)
            if not authorized(request):
                return {"error": "Unauthorized"}, 401, {"WWW-Authenticate": "Bearer"}
    else:
        from fastapi.responses import JSONResponse, Response

        @app.exception_handler(sqlite3.IntegrityError)
        @app.exception_handler(uc_db.ConflictError)
        async def conflict(request, error):
            return JSONResponse({"error": "Catalog conflict"}, status_code=409)

        @app.middleware("http")
        async def require_access(request, call_next):
            if not local(request):
                return JSONResponse({"error": "Unexpected host"}, status_code=400)
            if request.method == "GET" and request.url.path in static:
                body, mime = static[request.url.path]
                return Response(body, media_type=mime, headers=headers)
            if not authorized(request):
                return JSONResponse({"error": "Unauthorized"}, status_code=401,
                                    headers={"WWW-Authenticate": "Bearer"})
            return await call_next(request)

    uc_routes.uc_bind_database_routes({
        ("GET", "/api/products"): scope,
        ("POST", "/api/products/page"): scope,
        ("POST", "/api/products/add"): lambda: scope(write=True),
        ("POST", "/api/products/update"): lambda: scope(write=True),
        ("POST", "/api/products/delete"): lambda: scope(write=True),
    })
    return app


def initialize(database):
    """Apply the reviewed schema only to a newly created file."""
    sql = Path("schema.sql").read_text(encoding="utf-8")
    path = Path(database)
    path.touch(exist_ok=False)
    with closing(sqlite3.connect(path.resolve().as_uri() + "?mode=rw", uri=True)) as db:
        db.executescript(sql)
        db.execute('CREATE UNIQUE INDEX catalog_unique_name ON "uc_model_Product" ("name")')


if __name__ == "__main__":
    import argparse
    import os
    parser = argparse.ArgumentParser()
    parser.add_argument("action", choices=("init", "serve"))
    parser.add_argument("database", type=Path)
    args = parser.parse_args()
    if args.action == "init":
        initialize(args.database)
    else:
        configured = configure(args.database, os.environ.get("UC_CATALOG_TOKEN"))
        if hasattr(configured, "before_request"):
            configured.run(host="127.0.0.1", port=8000, debug=False, use_reloader=False)
        else:
            import uvicorn
            uvicorn.run(configured, host="127.0.0.1", port=8000, access_log=False)
