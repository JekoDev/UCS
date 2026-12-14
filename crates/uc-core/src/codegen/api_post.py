import json as _uc_json


def _uc_unique_fields(pairs):
    result = dict(pairs)
    if len(result) != len(pairs):
        raise ValueError("Duplicate JSON field")
    return result


def _uc_read_value(kind, value):
    if kind.startswith("Array<") and isinstance(value, list):
        return tuple(_uc_read_value(kind[6:-1], item) for item in value)
    if kind == "String" and isinstance(value, str):
        value.encode("utf-8")
        return value
    if kind == "Bool" and type(value) is bool:
        return value
    if kind == "Float" and type(value) in (float, int):
        number = float(value)
        if _uc_math.isfinite(number):
            return number
    if kind == "Int" and isinstance(value, str) and len(value) <= 20:
        number = int(value)
        if str(number) == value and _UC_MIN <= number <= _UC_MAX:
            return number
    if kind in _uc_wire_models and isinstance(value, dict):
        fields = _uc_wire_models[kind]
        if len(fields) == len(value) and all(key in value for key, _ in fields):
            return tuple(_uc_read_value(field, value[key]) for key, field in fields)
    raise ValueError("Invalid UC request value")


def _uc_decode_request(kind, raw):
    try:
        data = _uc_json.loads(raw.decode("utf-8"), object_pairs_hook=_uc_unique_fields)
        return _uc_read_value(kind, data)
    except (ValueError, OverflowError, RecursionError):
        raise ValueError("Invalid JSON request") from None

