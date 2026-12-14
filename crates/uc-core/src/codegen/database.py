from contextlib import contextmanager as _uc_contextmanager
from contextvars import ContextVar as _uc_ContextVar
from contextlib import nullcontext as _uc_nullcontext

_uc_database = _uc_ContextVar("uc_database", default=None)


@_uc_contextmanager
def uc_database(connection, adapter, *, models, write_models=()):
    """Bind an authorized adapter. Writes require explicit grants and a transaction."""
    if isinstance(models, str) or isinstance(write_models, str):
        raise TypeError("Pass a collection of model names")
    allowed = frozenset(models)
    if not allowed or not allowed.issubset(_uc_wire_models):
        raise ValueError("Expected a non-empty set of declared models")
    writable = frozenset(write_models)
    if not writable.issubset(allowed):
        raise ValueError("Write permissions must be a subset of readable models")
    for model in writable:
        for _, kind in _uc_wire_models[model]:
            nested = kind[6:-1] if kind.startswith("Array<") else kind
            if nested in _uc_wire_models and nested not in writable:
                raise ValueError("Grant write access to nested models explicitly")
    layouts = {name: [list(field) for field in fields]
               for name, fields in _uc_wire_models.items()}
    if adapter._models != layouts:
        raise ValueError("SQLite adapter does not match UC models")
    # Context copies in child tasks must also expire on leaving this scope.
    scope = adapter._write_scope(connection) if writable else _uc_nullcontext()
    with scope:
        binding = [connection, adapter, allowed, writable]
        token = _uc_database.set(binding)
        try:
            yield
        finally:
            binding.clear()
            _uc_database.reset(token)


def _uc_db_access(model, *, write=False):
    binding = _uc_database.get()
    if not binding or model not in binding[2]:
        raise PermissionError("UC model read requires an authorized database context")
    if write and model not in binding[3]:
        raise PermissionError("UC model write requires an explicit grant")
    return binding[0], binding[1]


def _uc_db_get(model, key):
    connection, adapter = _uc_db_access(model)
    return adapter.get(connection, model, key)


def _uc_db_keys(model, limit, after=None):
    connection, adapter = _uc_db_access(model)
    return adapter.keys(connection, model, limit=limit, after=after)


def _uc_db_page(model, limit, after=None):
    connection, adapter = _uc_db_access(model)
    rows = adapter.page(connection, model, limit=limit, after=after)
    return tuple(value for _, value in rows)


def _uc_db_insert(model, value):
    connection, adapter = _uc_db_access(model, write=True)
    return adapter.insert(connection, model, value)


def _uc_db_update(model, key, expected, replacement):
    connection, adapter = _uc_db_access(model, write=True)
    adapter.update(connection, model, key, replacement, expected=expected)


def _uc_db_delete(model, key, expected):
    connection, adapter = _uc_db_access(model, write=True)
    adapter.delete(connection, model, key, expected=expected)
