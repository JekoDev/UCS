"""Isolated static analysis for uc migrate. Never import the inspected modules."""
import ast
import hashlib
import json
from pathlib import Path
import stat
import sys

LANGUAGES = {".py": "Python", ".js": "JavaScript", ".jsx": "JavaScript",
             ".ts": "TypeScript", ".tsx": "TypeScript", ".rs": "Rust",
             ".uc": "UC", ".cs": "C#", ".java": "Java", ".php": "PHP",
             ".go": "Go", ".html": "HTML", ".css": "CSS", ".sql": "SQL"}
TYPES = {"str": "String", "bool": "Bool", "float": "Float", "int": "Int"}
SKIP = {"node_modules", "__pycache__", "target", "venv", "build", "dist"}
FUNCTION = (ast.FunctionDef, ast.AsyncFunctionDef)


def annotation(node, names):
    if isinstance(node, ast.Name):
        return TYPES.get(node.id, node.id if node.id in names else None)
    if (isinstance(node, ast.Subscript) and isinstance(node.value, ast.Name)
            and node.value.id == "list" and isinstance(node.slice, ast.Name)):
        item = annotation(node.slice, names)
        if item:
            return f"Array<{item}>"


def schema(cls, names):
    if (cls.bases or cls.keywords or getattr(cls, "type_params", [])
            or len(cls.decorator_list) != 1):
        return None
    d = cls.decorator_list[0]
    if not (isinstance(d, ast.Call) and isinstance(d.func, ast.Name)
            and d.func.id == "dataclass" and not d.args and len(d.keywords) == 1
            and d.keywords[0].arg == "frozen" and isinstance(d.keywords[0].value, ast.Constant)
            and d.keywords[0].value.value is True):
        return None
    fields = []
    for field in cls.body:
        if not (isinstance(field, ast.AnnAssign) and field.simple and field.value is None
                and field.target.id.isascii() and not field.target.id.startswith("__")):
            return None
        kind = annotation(field.annotation, names)
        if not kind:
            return None
        fields.append(f"    {field.target.id}: {kind}")
    return "model " + cls.name + " {\n" + "\n".join(fields) + "\n}"


def declarations(body):
    # Only accept a direct binding and a module of plain declarations.
    body = list(body)
    if body and isinstance(body[0], ast.Expr) and isinstance(body[0].value, ast.Constant) and isinstance(body[0].value.value, str):
        body.pop(0)
    if body and isinstance(body[0], ast.ImportFrom) and body[0].module == "__future__":
        body.pop(0)
    if not body or ast.dump(body.pop(0)) != ast.dump(ast.parse("from dataclasses import dataclass").body[0]):
        return []
    if not all(isinstance(c, ast.ClassDef) for c in body):
        return []
    names = {c.name for c in body}
    if (len(names) != len(body) or names.intersection(set(TYPES) | {"list", "dataclass", *TYPES.values()})
            or any(not name.isascii() for name in names)):
        return []
    models = [schema(c, names) for c in body]
    return models if all(models) else []


class NativeOnly(Exception):
    pass


def require(condition, reason):
    if not condition:
        raise NativeOnly(reason)


def scalar(node):
    require(isinstance(node, ast.Name) and node.id in TYPES, "expected a scalar annotation")
    return TYPES[node.id]


def identifier(name):
    require(name.isascii() and name not in {
        "fn", "let", "var", "return", "break", "continue", "if", "else", "while", "for",
        "in", "import", "export", "true", "false", "Int", "Float", "Bool", "String", "Array", "Unit"
    }, "unsupported UC identifier")
    return name


def expression(node, scope, depth=0):
    require(depth < 32, "expression nesting limit")

    def child(expr):
        return expression(expr, scope, depth + 1)

    if isinstance(node, ast.Name):
        require(node.id in scope, "external or unresolved binding")
        return node.id, scope[node.id]
    if isinstance(node, ast.Constant):
        value = node.value
        if type(value) is bool:
            return ("true" if value else "false"), "Bool"
        if type(value) is int:
            require(0 <= value < 2**63, "outside UC Int range")
            return str(value), "Int"
        if type(value) is str:
            require(all((ord(c) >= 32 or c in "\n\r\t") and not 0xd800 <= ord(c) <= 0xdfff
                        for c in value), "unsupported string escape")
            return json.dumps(value, ensure_ascii=False), "String"
    if isinstance(node, ast.UnaryOp):
        text, kind = child(node.operand)
        if isinstance(node.op, ast.Not) and kind == "Bool":
            return f"(!{text})", "Bool"
        if isinstance(node.op, ast.USub) and isinstance(node.operand, ast.Constant) and kind == "Int":
            return f"(-{text})", "Int"
    if isinstance(node, ast.BoolOp):
        require(len(node.values) <= 32, "boolean chain limit")
        parts = [child(n) for n in node.values]
        require(all(kind == "Bool" for _, kind in parts), "Python truthiness")
        op = " && " if isinstance(node.op, ast.And) else " || "
        return "(" + op.join(text for text, _ in parts) + ")", "Bool"
    if isinstance(node, ast.BinOp):
        lhs, left = child(node.left)
        rhs, right = child(node.right)
        require(isinstance(node.op, ast.Add) and left == right == "String",
                "numeric or unsupported operator requires manual review")
        return f"({lhs} + {rhs})", "String"
    if isinstance(node, ast.Compare) and len(node.ops) == 1:
        lhs, left = child(node.left)
        rhs, right = child(node.comparators[0])
        op = {ast.Eq: "==", ast.NotEq: "!=", ast.Lt: "<", ast.Gt: ">",
              ast.LtE: "<=", ast.GtE: ">="}.get(type(node.ops[0]))
        require(op and left == right and (op in ("==", "!=") or left in ("Int", "Float")),
                "unsupported comparison")
        return f"({lhs} {op} {rhs})", "Bool"
    raise NativeOnly("unsupported expression: " + type(node).__name__)


def block(body, scope, result, depth=1):
    require(depth <= 16, "branch nesting limit")
    pad = "    " * depth
    lines = []
    returned = False
    for stmt in body:
        require(not returned, "unreachable statements")
        if isinstance(stmt, ast.Return):
            text, kind = expression(stmt.value, scope)
            require(kind == result, "return type mismatch")
            lines.append(f"{pad}return {text};")
            returned = True
        elif isinstance(stmt, ast.If):
            test, kind = expression(stmt.test, scope)
            require(kind == "Bool", "Python truthiness")
            then, done = block(stmt.body, scope.copy(), result, depth + 1)
            require(done, "branch needs an explicit return")
            lines.extend([f"{pad}if ({test}) {{", *then])
            if stmt.orelse:
                other, returned = block(stmt.orelse, scope.copy(), result, depth + 1)
                require(returned, "branch needs an explicit return")
                lines.extend([pad + "} else {", *other])
            lines.append(pad + "}")
        elif isinstance(stmt, (ast.Assign, ast.AnnAssign)):
            targets = stmt.targets if isinstance(stmt, ast.Assign) else [stmt.target]
            require(len(targets) == 1 and isinstance(targets[0], ast.Name), "unsupported assignment")
            name = identifier(targets[0].id)
            require(name not in scope, "reassignment")
            text, kind = expression(stmt.value, scope)
            if isinstance(stmt, ast.AnnAssign):
                require(scalar(stmt.annotation) == kind, "local type mismatch")
            scope[name] = kind
            lines.append(f"{pad}let {name} = {text};")
        else:
            raise NativeOnly("unsupported statement: " + type(stmt).__name__)
    return lines, returned


def function_source(node):
    args = node.args
    require(isinstance(node, ast.FunctionDef) and not node.decorator_list
            and not getattr(node, "type_params", []), "async, generic or decorated function")
    require(not (args.kwonlyargs or args.defaults or args.vararg or args.kwarg),
            "defaults, keywords or variadic parameters")
    name = identifier(node.name)
    require(name != "main", "reserved entry point")
    scope = {}
    params = []
    for arg in args.posonlyargs + args.args:
        key = identifier(arg.arg)
        require(key not in scope, "duplicate parameter")
        scope[key] = scalar(arg.annotation)
        params.append(key + ": " + scope[key])
    result = scalar(node.returns)
    body = node.body
    if isinstance(body[0], ast.Expr) and isinstance(body[0].value, ast.Constant) and isinstance(body[0].value.value, str):
        body = body[1:]
    lines, returned = block(body, scope, result)
    require(returned, "missing return")
    header = f"export fn {name}(" + ", ".join(params) + f") -> {result} {{"
    return "\n".join([header, *lines, "}"])


def inspect_module(source, item, duplicates, frameworks):
    tree = ast.parse(source)
    imports = set()
    functions = []
    symbols = []
    routes = []
    for node in ast.walk(tree):
        if isinstance(node, ast.Import):
            imports.update(alias.name for alias in node.names)
        elif isinstance(node, ast.ImportFrom):
            imports.add("." * node.level + (node.module or ""))
    frameworks.update(name.split(".")[0] for name in imports
                      if name.split(".")[0] in {"flask", "fastapi", "django", "starlette"})
    for node in tree.body:
        if isinstance(node, ast.ClassDef):
            symbols.append(dict(kind="class", name=node.name, line=node.lineno,
                                methods=[n.name for n in node.body if isinstance(n, FUNCTION)],
                                fields=[n.target.id for n in node.body if isinstance(n, ast.AnnAssign) and n.simple]))
        elif isinstance(node, FUNCTION):
            symbols.append(dict(kind="function", name=node.name, line=node.lineno))
            try:
                functions.append(function_source(node))
                symbols[-1]["conversion"] = "function-candidate"
            except NativeOnly as exc:
                symbols[-1]["conversion"] = str(exc)
            digest = hashlib.sha256(ast.dump(node).encode()).hexdigest()
            duplicates.setdefault(digest, []).append(dict(path=item["path"], name=node.name, line=node.lineno))
            for dec in node.decorator_list:
                if (isinstance(dec, ast.Call) and isinstance(dec.func, ast.Attribute)
                        and dec.func.attr in {"get", "put", "post", "patch", "delete", "route"}
                        and dec.args and isinstance(dec.args[0], ast.Constant)
                        and isinstance(dec.args[0].value, str) and dec.args[0].value.isprintable()
                        and dec.args[0].value.startswith("/")):
                    routes.append(dict(decorator=dec.func.attr, path=dec.args[0].value,
                                       handler=node.name, line=dec.lineno))
    models = declarations(tree.body)
    item.update(imports=sorted(imports), symbols=symbols, routeHints=routes,
                status="schema-candidate" if models else "function-candidate" if functions else "native")
    return models, functions


def scan(root):
    files, models, duplicates, frameworks = [], [], {}, set()
    functions = []
    remaining = 16 * 1024 * 1024
    pending = [(root, 0)]
    while pending:
        directory, depth = pending.pop()
        for path in directory.iterdir():
            if len(files) >= 10000:
                raise ValueError("entry limit")
            item = dict(path=path.relative_to(root).as_posix(), status="skipped")
            files.append(item)
            try:
                meta = path.lstat()
                if stat.S_ISLNK(meta.st_mode) or getattr(meta, "st_file_attributes", 0) & 0x400:
                    item["reason"] = "link"
                elif path.name.startswith("."):
                    item["reason"] = "hidden"
                elif stat.S_ISDIR(meta.st_mode):
                    if path.name in SKIP or depth >= 32:
                        item["reason"] = "excluded-directory"
                    else:
                        item["status"] = "directory"
                        pending.append((path, depth + 1))
                elif not stat.S_ISREG(meta.st_mode):
                    item["reason"] = "special-file"
                elif path.suffix.lower() != ".py":
                    item.update(status="native", language=LANGUAGES.get(path.suffix.lower(), "Other"))
                else:
                    item["language"] = "Python"
                    if meta.st_size > 1024 * 1024:
                        item["reason"] = "size"
                        continue
                    with path.open("rb") as stream:
                        data = stream.read(1024 * 1024 + 1)
                    remaining -= len(data)
                    if remaining < 0 or len(data) != meta.st_size:
                        raise ValueError("size limit or source changed")
                    schemas, logic = inspect_module(data.decode("utf-8-sig"), item, duplicates, frameworks)
                    models.extend(schemas)
                    functions.extend(logic)
            except (UnicodeError, SyntaxError, RecursionError, OSError) as exc:
                item.update(status="skipped", reason=type(exc).__name__)
    return dict(version=1, files=sorted(files, key=lambda x: x["path"]),
                frameworkHints=sorted(frameworks), models=sorted(models), functions=sorted(functions),
                matchingFunctions=[sorted(group, key=lambda x: (x["path"], x["line"]))
                                   for _, group in sorted(duplicates.items()) if len(group) > 1])


if sys.version_info < (3, 9):
    sys.exit(2)
print(json.dumps(scan(Path(sys.argv[1])), ensure_ascii=True))
