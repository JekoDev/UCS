from functools import wraps as _uc_wraps

_uc_route_scopes = None


def uc_bind_database_routes(scopes):
    """Install per-handler context factories once during application startup."""
    global _uc_route_scopes
    if _uc_route_scopes is not None:
        raise RuntimeError("Database routes already configured")
    known = {("GET", path) for path, _, _ in _uc_api_routes}
    known.update(("POST", path) for path, _, _ in globals().get("_uc_post_routes", ()))
    configured = dict(scopes)
    if not configured or not configured.keys() <= known:
        raise ValueError("Expected declared UC method and path pairs")
    if not all(callable(factory) for factory in configured.values()):
        raise TypeError("Expected a context factory for every database route")
    _uc_route_scopes = configured


def _uc_db_route(method, path, handler):
    @_uc_wraps(handler)
    def wrapped(*args):
        factory = (_uc_route_scopes or {}).get((method, path))
        if factory is None:
            return handler(*args)
        with factory():
            return handler(*args)
    return wrapped


_uc_api_routes = tuple((path, names, _uc_db_route("GET", path, handler))
                       for path, names, handler in _uc_api_routes)
if "_uc_post_routes" in globals():
    _uc_post_routes = tuple((path, kind, _uc_db_route("POST", path, handler))
                            for path, kind, handler in _uc_post_routes)
