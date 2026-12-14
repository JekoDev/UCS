from contextlib import contextmanager as _uc_contextmanager
from contextvars import ContextVar as _uc_ContextVar

_uc_database = _uc_ContextVar("uc_database", default=None)


@_uc_contextmanager
def uc_database(connection, adapter, *, models):
    """Allow explicit model reads through a trusted, matching SQLite adapter."""
    if isinstance(models, str):
        raise TypeError("Pass a collection of model names")
    allowed = frozenset(models)
    if not allowed or not allowed.issubset(_uc_wire_models):
        raise ValueError("Expected a non-empty set of declared models")
    layouts = {name: [list(field) for field in fields]
               for name, fields in _uc_wire_models.items()}
    if adapter._models != layouts:
        raise ValueError("SQLite adapter does not match UC models")
    # Context copies in child tasks must also expire on leaving this scope.
    binding = [connection, adapter, allowed]
    token = _uc_database.set(binding)
    try:
        yield
    finally:
        binding.clear()
        _uc_database.reset(token)


def _uc_db_access(model):
    binding = _uc_database.get()
    if not binding or model not in binding[2]:
        raise PermissionError("UC model read requires an authorized database context")
    return binding[0], binding[1]


def _uc_db_get(model, key):
    connection, adapter = _uc_db_access(model)
    return adapter.get(connection, model, key)


def _uc_db_page(model, limit, after=None):
    connection, adapter = _uc_db_access(model)
    rows = adapter.page(connection, model, limit=limit, after=after)
    return tuple(value for _, value in rows)
