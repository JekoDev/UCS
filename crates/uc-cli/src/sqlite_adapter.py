import math
from contextlib import contextmanager


def _quote(name):
    return '"' + name.replace('"', '""') + '"'


def _table(model):
    if type(model) is not str or model not in _models:
        raise ValueError("Unknown UC model")
    return _quote("uc_model_" + model)


def _array(model, name):
    return _quote(f"uc_array_{len(model.encode('utf-8'))}_{model}_{name}")


@contextmanager
def _scope(db):
    if db.execute("PRAGMA foreign_keys").fetchone()[0] != 1:
        raise ValueError("Enable SQLite foreign keys before the transaction")
    db.execute("SAVEPOINT uc_adapter")
    try:
        yield
        db.execute("RELEASE uc_adapter")
    except BaseException:
        if db.in_transaction:
            db.execute("ROLLBACK TO uc_adapter")
            db.execute("RELEASE uc_adapter")
        raise


def _scalar(kind, value, reading):
    if kind == "Bool":
        if reading and type(value) is int and value in (0, 1):
            return bool(value)
        if not reading and type(value) is bool:
            return int(value)
    if kind == "Int" and type(value) is int and -(2**63) <= value < 2**63:
        return value
    if kind == "String" and type(value) is str:
        value.encode("utf-8")
        return value
    if kind == "Float" and type(value) is float and math.isfinite(value):
        return value
    raise ValueError("Invalid UC " + kind)


@contextmanager
def _write_scope(db):
    if not db.in_transaction:
        raise ValueError("Start a transaction before writing")
    if db.execute("PRAGMA defer_foreign_keys").fetchone()[0]:
        raise ValueError("Immediate foreign key checks required")
    with _scope(db):
        yield


def insert(db, model, value):
    """Insert a UC tuple in the caller's transaction and return its SQLite key."""
    with _write_scope(db):
        return _insert(db, model, value)


def _store(db, kind, value):
    if kind in _models:
        return _insert(db, kind, value)
    return _scalar(kind, value, False)


def _fields(db, model, value, current=None):
    if type(value) is not tuple or len(value) != len(_models[model]):
        raise ValueError("Expected a UC model tuple in declaration order")
    columns, params, arrays = [], [], []
    for i, (name, kind) in enumerate(_models[model]):
        item = value[i]
        if current is not None and _same(current[i], item):
            continue
        if kind.startswith("Array<"):
            if type(item) is not tuple:
                raise ValueError("Expected a UC array tuple")
            arrays.append((_array(model, name), kind[6:-1], item))
        else:
            columns.append(_quote(name))
            params.append(_store(db, kind, item))
    return columns, params, arrays


def _insert(db, model, value):
    table = _table(model)
    columns, params, arrays = _fields(db, model, value)
    values = "DEFAULT VALUES"
    if columns:
        values = f"({', '.join(columns)}) VALUES ({', '.join('?' for _ in columns)})"
    key = db.execute(f'INSERT INTO {table} {values} RETURNING "uc$key"', params).fetchone()[0]
    _write_arrays(db, key, arrays)
    return key


def _write_arrays(db, key, arrays):
    for child, kind, items in arrays:
        for index, item in enumerate(items):
            db.execute(f'INSERT INTO {child} ("uc$owner","uc$position","uc$value") VALUES (?,?,?)',
                       (key, index, _store(db, kind, item)))


class ConflictError(Exception):
    """The stored UC value differs from the caller's snapshot."""


def _same(left, right):
    # Python otherwise treats True, 1 and 1.0 as interchangeable.
    if type(left) is not type(right):
        return False
    if type(left) is tuple:
        return len(left) == len(right) and all(_same(a, b) for a, b in zip(left, right))
    return left == right


def _check_snapshot(db, model, key, expected):
    _scalar("Int", key, False)
    current = _load(db, model, key, [100000])
    if not _same(current, expected):
        raise ConflictError("Stored UC value changed. Reload before writing.")
    return current


def update(db, model, key, value, *, expected):
    """Replace a matching UC value in place, retaining its SQLite key."""
    with _write_scope(db):
        current = _check_snapshot(db, model, key, expected)
        columns, params, arrays = _fields(db, model, value, current)
        if columns:
            assignments = ", ".join(column + " = ?" for column in columns)
            db.execute(f'UPDATE {_table(model)} SET {assignments} WHERE "uc$key" = ?',
                       (*params, key))
        for child, _, _ in arrays:
            db.execute(f'DELETE FROM {child} WHERE "uc$owner" = ?', (key,))
        _write_arrays(db, key, arrays)


def delete(db, model, key, *, expected):
    """Delete one matching model and its owned array rows."""
    with _write_scope(db):
        _check_snapshot(db, model, key, expected)
        db.execute(f'DELETE FROM {_table(model)} WHERE "uc$key" = ?', (key,))


def _read(db, kind, value, budget):
    if kind in _models:
        return _load(db, kind, value, budget)
    return _scalar(kind, value, True)


def _consume(budget):
    budget[0] -= 1
    if budget[0] < 0:
        raise ValueError("UC read exceeds 100000 model and array rows")


def _load(db, model, key, budget):
    _consume(budget)
    table = _table(model)
    fields = _models[model]
    columns = ["m." + _quote(name) for name, kind in fields if not kind.startswith("Array<")]
    select = ", ".join(['m."uc$key"', *columns])
    row = db.execute(f'SELECT {select} FROM {table} AS m WHERE m."uc$key" = ?', (key,)).fetchone()
    if row is None:
        raise KeyError((model, key))
    scalars = iter(tuple(row)[1:])
    result = []
    for name, kind in fields:
        if kind.startswith("Array<"):
            child = _array(model, name)
            rows = db.execute(f'SELECT a."uc$position",a."uc$value" FROM {child} AS a '
                              'WHERE a."uc$owner" = ? ORDER BY a."uc$position"', (key,))
            items = []
            for index, value in rows:
                _consume(budget)
                if index != len(items):
                    raise ValueError("Non-contiguous UC array")
                items.append(_read(db, kind[6:-1], value, budget))
            result.append(tuple(items))
        else:
            result.append(_read(db, kind, next(scalars), budget))
    return tuple(result)


def get(db, model, key):
    """Read one UC tuple by SQLite key or raise KeyError."""
    with _scope(db):
        return _load(db, model, _scalar("Int", key, False), [100000])


def _page_keys(db, model, after, limit):
    table = _table(model)
    if type(limit) is not int or not 1 <= limit <= 1000:
        raise ValueError("Expected limit from 1 through 1000")
    if after is not None:
        _scalar("Int", after, False)
    where = "" if after is None else 'WHERE "uc$key" > ?'
    params = (limit,) if after is None else (after, limit)
    rows = db.execute(f'SELECT m."uc$key" FROM {table} AS m {where} ORDER BY "uc$key" LIMIT ?', params)
    return tuple(key for key, in rows)


def keys(db, model, *, after=None, limit=100):
    """Return up to 1000 ordered keys without loading model fields."""
    with _scope(db):
        return _page_keys(db, model, after, limit)


def page(db, model, *, after=None, limit=100):
    """Return up to 1000 (SQLite key, UC tuple) pairs in key order."""
    with _scope(db):
        budget = [100000]
        return tuple((key, _load(db, model, key, budget)) for key in _page_keys(db, model, after, limit))
