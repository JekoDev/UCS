"""Exercise the generated UC routes through real loopback sockets on ephemeral ports."""
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing, contextmanager
from http.client import HTTPConnection
from pathlib import Path
import json
import secrets
import socket
import sqlite3
import sys
import threading
import time

sys.path.insert(0, str(Path.cwd()))
import catalog_host
import uc_routes


@contextmanager
def serve(app, framework):
    if framework == "flask":
        from werkzeug.serving import make_server
        server = make_server("127.0.0.1", 0, app, threaded=True)
        worker = threading.Thread(target=server.serve_forever, daemon=True)
        worker.start()
        try:
            yield server.server_port
        finally:
            server.shutdown()
            server.server_close()
            worker.join(timeout=10)
    else:
        import uvicorn
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            server = uvicorn.Server(uvicorn.Config(app, log_level="error", access_log=False))
            worker = threading.Thread(target=server.run, kwargs={"sockets": [sock]}, daemon=True)
            worker.start()
            try:
                deadline = time.monotonic() + 12
                while not server.started:
                    assert worker.is_alive() and time.monotonic() < deadline, "Server startup failed"
                    time.sleep(.025)
                yield sock.getsockname()[1]
            finally:
                server.should_exit = True
                worker.join(timeout=10)
    assert not worker.is_alive(), "Server did not stop"


def expect(exc, call):
    try:
        call()
    except exc:
        return
    raise AssertionError("Expected " + exc.__name__)


framework = sys.argv[1]
database = Path("catalog #1.db")
token = secrets.token_urlsafe(32)
expect(FileNotFoundError, lambda: catalog_host.configure(database, token))
expect(ValueError, lambda: catalog_host.configure(database, ""))
expect(ValueError, lambda: uc_routes.uc_bind_database_routes({("GET", "/api/products/add"): lambda: None}))
expect(TypeError, lambda: uc_routes.uc_bind_database_routes({("GET", "/api/products"): 1}))
catalog_host.initialize(database)
app = catalog_host.configure(database, token)
expect(RuntimeError, lambda: uc_routes.uc_bind_database_routes({}))
product = {"name": "Maple \u2603", "tags": ["green", "green", "leaf"]}
with serve(app, framework) as port:
    def request(method="GET", body=None, auth=token, path=None):
        headers = {"Content-Type": "application/json"}
        if auth is not None:
            headers["Authorization"] = "Bearer " + auth
        url = path or ("/api/products" if method == "GET" else "/api/products/add")
        with closing(HTTPConnection("127.0.0.1", port, timeout=10)) as client:
            client.request(method, url, json.dumps(body) if body is not None else None, headers)
            response = client.getresponse()
            return response.status, json.loads(response.read())

    for url, mime in [("/catalog","text/html"),("/catalog/catalog.js","text/javascript"),("/catalog/style.css","text/css")]:
        with closing(HTTPConnection("127.0.0.1", port, timeout=10)) as client:
            client.request("GET", url)
            response = client.getresponse()
            assert response.status == 200 and response.getheader("Content-Type").startswith(mime)
            assert "frame-ancestors 'none'" in response.getheader("Content-Security-Policy")
            assert token.encode() not in response.read()
    with closing(HTTPConnection("127.0.0.1", port, timeout=10)) as client:
        client.request("GET", "/catalog", headers={"Host": "invalid.example"})
        assert client.getresponse().status == 400
    assert request(auth=None,path="/catalog/catalog_host.py")[0] == 401
    assert request(auth=None)[0] == 401
    assert request("POST", product, "wrong")[0] == 401
    assert request("POST", {"name": "Invalid"})[0] == 400
    def paged(after=None):
        status, response = request("POST", {"first": after is None, "after": after or "0"}, path="/api/products/page")
        assert status == 200, (status, response)
        return response["message"]

    assert request("POST", {"first": True, "after": "0"}, None, "/api/products/page")[0] == 401
    assert request("POST", {"first": False, "after": "9223372036854775808"}, path="/api/products/page")[0] == 400
    assert paged() == {"items": [], "keys": [], "more": False, "cursor": "0"}
    assert request() == (200, {"message": []})
    assert request("POST", product) == (200, {"message": product})
    assert request("POST", product) == (409, {"error": "Catalog conflict"})
    assert request() == (200, {"message": [product]})
    with ThreadPoolExecutor(max_workers=4) as pool:
        results = list(pool.map(lambda i: request("POST", {"name": str(i), "tags": []}), range(4)))
    assert all(status == 200 for status, _ in results), results
    status, page = request()
    assert status == 200 and len(page["message"]) == 5
    assert {row["name"] for row in page["message"]} == {product["name"], "0", "1", "2", "3"}
    original = paged()
    assert len(original["keys"]) == 5
    assert original["items"] == page["message"]
    assert request("POST", {"name": "Editable", "tags": ["first"]})[0] == 200
    snapshot = paged()
    key, expected = snapshot["keys"][-1], snapshot["items"][-1]
    stale = {"key": key, "expected": expected}
    update = "/api/products/update"
    delete = "/api/products/delete"
    assert request("POST", stale, path=update)[0] == 400
    assert request("POST", stale, None, delete)[0] == 401
    assert request("POST", {**stale, "replacement": product}, path=update)[0] == 409
    assert paged() == snapshot
    def race(name):
        replacement = {"name": name, "tags": ["a,b", "green", "green"]}
        return request("POST", {**stale, "replacement": replacement}, path=update)
    with ThreadPoolExecutor(max_workers=2) as pool:
        results = list(pool.map(race, ["Spring", "Autumn"]))
    assert sorted(status for status, _ in results) == [200, 409], results
    winner = next(body["message"] for status, body in results if status == 200)
    assert request("POST", stale, path=delete)[0] == 409
    assert paged()["items"][-1] == winner
    assert paged()["keys"][-1] == key
    removal = {"key": key, "expected": winner}
    assert request("POST", removal, path=delete) == (200, {"message": winner})
    assert request("POST", removal, path=delete)[0] == 409
    assert request("POST", {**removal, "replacement": expected}, path=update)[0] == 409
    assert paged() == original
    # Sparse keys beyond the JavaScript safe integer range must survive the round trip.
    base = 2**53 + 1
    with closing(sqlite3.connect(database)) as db:
        db.executemany('INSERT INTO uc_model_Product ("uc$key", name) VALUES (?, ?)',
                       [(base + i * 2, "extra-" + str(i)) for i in range(116)])
        db.commit()
        first_page = paged()
        assert first_page["items"][:5] == page["message"]
        assert first_page["more"] and first_page["cursor"] == str(base + 28)
        assert first_page["keys"][-1] == first_page["cursor"]
        assert request("POST", {"key": first_page["cursor"], "expected": first_page["items"][-1]}, path=delete)[0] == 200
        seen = list(first_page["items"])
        current = first_page
        for _ in range(6):
            current = paged(current["cursor"])
            seen.extend(current["items"])
        assert not current["more"] and len(current["items"]) == 1
        assert [item["name"] for item in seen[5:]] == ["extra-" + str(i) for i in range(116)]
        exact = paged(str(base + 190))
        assert len(exact["items"]) == 20 and not exact["more"]
        assert not paged(str(2**63 - 1))["items"]
        db.execute('DELETE FROM uc_model_Product WHERE "uc$key" >= ?', (base,))
        db.commit()
    if framework == "fastapi":
        status, spec = request(path="/openapi.json")
        assert status == 200
        schema = spec["paths"]["/api/products"]["get"]["responses"]["200"]["content"]["application/json"]["schema"]
        assert schema["properties"]["message"]["items"]["properties"]["name"]["type"] == "string"

expect(FileExistsError, lambda: catalog_host.initialize(database))
with closing(sqlite3.connect(database)) as db:
    assert db.execute("SELECT COUNT(*) FROM uc_model_Product").fetchone() == (5,)
    assert db.execute("SELECT COUNT(*) FROM uc_array_7_Product_tags").fetchone() == (3,)
    assert db.execute("PRAGMA foreign_key_check").fetchall() == []
