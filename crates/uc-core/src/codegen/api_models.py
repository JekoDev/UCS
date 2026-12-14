# Model layouts use UC type names. Only the HTTP wrapper converts values.
def _uc_wire_value(kind, value):
    if kind.startswith("Array<"):
        return [_uc_wire_value(kind[6:-1], item) for item in value]
    if kind == "Int":
        return str(value)
    if kind in _uc_wire_models:
        return {key: _uc_wire_value(field, item)
                for (key, field), item in zip(_uc_wire_models[kind], value, strict=True)}
    return value


def _uc_wire_schema(kind):
    if kind.startswith("Array<"):
        return {"type": "array", "items": _uc_wire_schema(kind[6:-1])}
    if kind == "Int":
        return {"type": "string", "format": "uc-int64", "pattern": "^(0|-?[1-9][0-9]{0,18})$"}
    if kind in _uc_wire_models:
        fields = {key: _uc_wire_schema(field) for key, field in _uc_wire_models[kind]}
        return {"type": "object", "properties": fields, "required": list(fields), "additionalProperties": False}
    return {"type": {"String": "string", "Bool": "boolean", "Float": "number"}[kind]}


def _uc_wire_handler(handler, kind):
    def wrapped(*args):
        return _uc_wire_value(kind, handler(*args))
    wrapped.__name__ = handler.__name__
    wrapped._uc_message_schema = _uc_wire_schema(kind)
    return wrapped

