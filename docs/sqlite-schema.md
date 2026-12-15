# SQLite schema export

In Studio, [Architecture → SQLite schema](../apps/uc-studio/README.md#inspect-sqlite-storage) displays the planned schema for the selected target, including validated edits. It shares the CLI exporter’s table and constraint definitions. Changes made independently to a database or SQL file are outside this diagram.

Save your project and open **Generation plan → SQLite schema…** in Studio. Review the SQL before creating a file. If the file exists, compare it with the current schema. Choose a new name to preserve the old version.

From the project directory, preview, create and check the same schema with these commands.

```sh
uc project sqlite-schema
uc project sqlite-schema uc.project -o schema.sql
uc project sqlite-schema uc.project --check schema.sql
```

The check compares file contents and leaves the file untouched. Studio passes the reviewed bytes on standard input with `--reviewed-stdin`. Creation fails if regeneration differs. Generation validates every configured target and requires at least one model. Model names and fields within a model must be distinct under ASCII case folding.

## Reading the tables

For a model named `Visitor` with a String field named `name` and an Array<String> field named `tags`, the following example adds two tags in order after the schema has been applied.

```sql
PRAGMA foreign_keys = ON;
BEGIN;
INSERT INTO "uc_model_Visitor" ("uc$key", "name") VALUES (1, 'Ada');
INSERT INTO "uc_array_7_Visitor_tags" ("uc$owner", "uc$position", "uc$value")
VALUES (1, 0, 'reader'), (1, 1, 'writer');
COMMIT;
SELECT "uc$value" FROM "uc_array_7_Visitor_tags"
WHERE "uc$owner" = 1 ORDER BY "uc$position";
```

Each STRICT model table has an integer primary key named `uc$key`. A UC field named `id` remains ordinary data. All stored values are required.

| UC field | SQLite representation |
| --- | --- |
| Int | Signed 64-bit INTEGER |
| Float | Finite REAL |
| Bool | INTEGER constrained to 0 or 1 |
| String | TEXT |
| Model | INTEGER referencing the model key |
| Array | Separate table with one row per element |

The array table name includes the UTF-8 byte length of the model name before the model and field names. The owner and nonnegative position form a composite primary key. Repeated values are allowed. Applications must maintain contiguous positions starting at zero. No rows means an empty array. Deleting an owner removes its array rows and leaves referenced models intact.

## Applying the script

Use a new empty SQLite 3.37+ database. The script starts its own transaction. Enable foreign keys on every connection before starting any transaction. Stop on the first error and roll back an open transaction. UC only writes SQL text. Database connections, application persistence and migrations remain outside this export.

## Python data access

In **Generation plan**, review **SQLite Python adapter…** alongside **SQLite schema…**. To create and check the same adapter from the CLI, use the commands below. The filename must start with `uc_db`, contain only ASCII letters, digits and underscores before the `.py` suffix, and stay in the project root.

```sh
uc project sqlite-python -o uc_db.py
uc project sqlite-python --check uc_db.py
```

With Python 3.12 and SQLite 3.37+, run this example beside the two reviewed files for the Visitor model described above. Only execute trusted scripts. Use the default sqlite3 row and text factories.

```python
import sqlite3
from pathlib import Path
import uc_db

db = sqlite3.connect(":memory:")
try:
    db.executescript(Path("schema.sql").read_text(encoding="utf-8"))
    db.execute("BEGIN")
    key = uc_db.insert(db, "Visitor", ("Ada", ("reader", "writer")))
    db.commit()
    assert uc_db.get(db, "Visitor", key) == ("Ada", ("reader", "writer"))
    first = uc_db.page(db, "Visitor", limit=10)
    assert first == ((key, ("Ada", ("reader", "writer"))),)
    assert uc_db.page(db, "Visitor", after=key) == ()

    original = first[0][1]
    revised = ("Ada", ("editor",))
    db.execute("BEGIN IMMEDIATE")
    uc_db.update(db, "Visitor", key, revised, expected=original)
    db.commit()
    assert uc_db.get(db, "Visitor", key) == revised

    db.execute("BEGIN IMMEDIATE")
    uc_db.delete(db, "Visitor", key, expected=revised)
    db.commit()
    assert uc_db.page(db, "Visitor") == ()
finally:
    db.close()
```

- Supply UC values as Python tuples in field order, including tuples for arrays. Use Python int, float, str and bool for scalar values. Convert incoming JSON through the generated request decoder before storing it.
- Enable foreign keys before opening a transaction on each connection. All writes require an active transaction with immediate foreign key checks. Each write uses a savepoint. A validation failure restores the state before that operation. The caller owns commit and rollback. Every nested model occurrence creates a separate row.
- Read by SQLite key with `get` (missing keys raise KeyError). Read in ascending key order with `page`. Pass the last key as `after` to continue. Pages default to 100 and allow 1 through 1000 root rows. Each call reads at most 100000 model and array rows. Use a surrounding transaction for a consistent snapshot across pages.
- Treat the model choice as application policy. Check authorization before reading or writing. The adapter exposes all saved models locally and adds no HTTP routes.
- Review both exports after model edits. The adapter assumes a matching, trusted schema. File checks do not inspect an existing database. Automatic migrations remain unsupported.

### Editing and deleting safely

Pass the original tuple from `get` or `page` as the required `expected` argument. Start a short `BEGIN IMMEDIATE` transaction after the user reviews the change. The adapter checks all fields, including nested values and array order. A changed value raises `uc_db.ConflictError` and a missing key raises `KeyError`. Roll back and reload before requesting another decision. This compares values only. It cannot detect edits reverted to the same value or replacement with an identical row at a reused key.

An update retains the root key. Unchanged fields keep their references. Replacing a nested field or an array writes fresh nested rows for that field. Earlier referenced rows remain available and can accumulate. Updating a referenced model by its own key changes what every referring row reads.

Delete removes owned array entries. A model referenced by another row cannot be deleted until its references are removed. SQLite raises `sqlite3.IntegrityError` in this case. Deleting the owner preserves the referenced rows. There is no recursive cleanup.

For an existing export, use **SQLite Python adapter…** to compare it and create `uc_db_v2.py`, then review the change before switching your import. This adapter change requires no schema migration.

## Reading from UC

The current development compiler supports `dbKeys("Product", 10)`, `dbPage("Product", 10)` and `dbGet("Product", key)` in single-module Python output. The Windows Alpha 1 binaries predate these calls. The compiler, editor and generated module never open a database by themselves.

1. Run `uc project init catalog --target python --source-root src`.
2. Replace catalog/src/main.uc with [the example](../examples/database.uc).
3. From catalog run `uc project build`, `uc project sqlite-schema -o schema.sql` and `uc project sqlite-python -o uc_db.py`. Review the generated files.
4. Save this as run_catalog.py beside uc.project and run `python run_catalog.py`. It prints Maple.

```python
from contextlib import closing
from pathlib import Path
import sqlite3

import uc_db
from build import main

with closing(sqlite3.connect(":memory:")) as db:
    db.executescript(Path("schema.sql").read_text(encoding="utf-8"))
    db.execute("BEGIN")
    uc_db.insert(db, "Product", ("Maple", ("green",)))
    db.commit()
    db.execute("PRAGMA query_only = ON")
    with main.uc_database(db, uc_db, models={"Product"}):
        main.uc_main()
```

The Python application provides a trusted adapter, an open connection and a nonempty set of model names. The adapter layout must match every declared model. The set limits direct queries. A permitted model also exposes its nested values. For sensitive data, enforce authorization and row filtering in the application or a dedicated database before binding. Never accept a database path or adapter from an HTTP request.

Use `dbKeys("Product", 21, lastKey)` to look ahead by one key when displaying 20 products. Start without the third argument. If there are 21 keys, pass element 19 as the next exclusive cursor. Keep both reads in the same SQLite transaction to align keys and values. The next request sees a fresh snapshot. Deleting the cursor row does not invalidate the query. Changes to earlier rows can affect backward navigation.

The Python adapter exposes `keys(db, model, *, after=None, limit=100)`. It reads only key columns and returns a tuple. Regenerate uc_db.py from the same compiler before using dbKeys. The same read grants and limits apply as for dbPage.

`dbGet` uses the SQLite primary key and raises KeyError for a missing row. `dbPage` returns model values in ascending key order. Its optional third argument is an exclusive SQLite key, not an offset or a UC field. For pagination that needs the next key, use Python's `page` to obtain key/value pairs. Limits outside 1 through 1000 raise ValueError.

Calls outside a scope, after it expires or for unlisted models raise PermissionError. A missing scope includes running build/main.py directly when main reads the database. For web projects, bind a connection in the same execution context as the authorized handler. The generated web starters do not configure connections or grant access. Keep transactions, connection lifetimes and error handling in the host.

## Writing from UC

See the [local catalog](../examples/catalog/README.md) for a working Flask or FastAPI application with request-scoped connections and a browser interface.

For a standalone demonstration, repeat the catalog setup above in a new directory using [database_writes.uc](../examples/database_writes.uc) as src/main.uc. Use the current development compiler and regenerate both exports. Run this Python host beside uc.project. It inserts a product, reads the saved value, updates it and deletes it. A successful run ends with an empty product table.

```python
from contextlib import closing
from pathlib import Path
import sqlite3

import uc_db
from build import main

with closing(sqlite3.connect(":memory:")) as db:
    db.executescript(Path("schema.sql").read_text(encoding="utf-8"))
    db.execute("BEGIN IMMEDIATE")
    try:
        with main.uc_database(db, uc_db, models={"Product"}, write_models={"Product"}):
            main.uc_main()
        db.commit()
    except BaseException:
        db.rollback()
        raise
    assert uc_db.page(db, "Product") == ()
```

- `dbInsert("Product", product)` returns the new SQLite key.
- `dbUpdate("Product", key, original, revised)` keeps the key and checks the original tuple before replacing it.
- `dbDelete("Product", key, original)` performs the same check before deleting. Existing references still prevent deletion.

The default scope only allows reads. A writable scope needs an existing transaction, immediate foreign keys and an explicit write grant for each model, including nested model types. Every writable type must also be readable. An exception leaving the scope rolls its writes back to the scope's savepoint. Only the host can commit. If a framework catches an exception inside the scope, roll back on an unsuccessful response. Keep bindings inside the authenticated operation and propagate failures out of them.

A grant covers all rows of that type. Authorize the requested action and specific records before binding. Never grant a whole server write access by default. The compiler rejects paths from GET handlers to writes, including the framework root route. POST handlers require the same explicit host permissions as any other function. The examples use synthetic data.
