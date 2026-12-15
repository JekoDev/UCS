"""Isolated static analysis for uc migrate. Never import the inspected modules."""
import ast
from collections import Counter
import hashlib
import json
import math
import re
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


def value_type(node):
    kind = annotation(node, set())
    require(kind, "expected a scalar or list annotation")
    return kind


def identifier(name):
    require(name.isascii() and name not in {
        "fn", "let", "var", "return", "break", "continue", "if", "else", "while", "for",
        "arrayAppend", "in", "import", "export", "true", "false", "Int", "Float", "Bool", "String", "Array", "Unit"
    }, "unsupported UC identifier")
    return name


FLOAT_MAX = sys.float_info.max
INT_MIN, INT_MAX = -(2**63), 2**63 - 1
OPS = {ast.Eq: "==", ast.NotEq: "!=", ast.Lt: "<", ast.Gt: ">", ast.LtE: "<=", ast.GtE: ">="}
INVERSE = {"==": "!=", "!=": "==", "<": ">=", ">": "<=", "<=": ">", ">=": "<"}
SWAP = {"==": "==", "!=": "!=", "<": ">", ">": "<", "<=": ">=", ">=": "<="}


def literal_number(node):
    if isinstance(node, ast.Constant) and type(node.value) in (int, float):
        return node.value
    if isinstance(node, ast.UnaryOp) and isinstance(node.op, ast.USub):
        if isinstance(node.operand, ast.Constant) and type(node.operand.value) in (int, float):
            return -node.operand.value
    return None


def comparisons(node):
    # Repeating the middle operand is safe only for a simple immutable binding.
    require(len(node.ops) <= 16 and all(isinstance(n, ast.Name) for n in node.comparators[:-1]),
            "complex comparison chain")
    return [ast.Compare(left=a, ops=[op], comparators=[b]) for a, op, b in
            zip([node.left] + node.comparators, node.ops, node.comparators)]


def refine(scope, test, truth):
    # Only propagate facts that hold on every path reaching this branch.
    if isinstance(test, ast.UnaryOp) and isinstance(test.op, ast.Not):
        refine(scope, test.operand, not truth)
    elif isinstance(test, ast.BoolOp):
        if isinstance(test.op, ast.And) == truth:
            for term in test.values:
                refine(scope, term, truth)
    elif isinstance(test, ast.Compare):
        if len(test.ops) > 1:
            if truth:
                for part in comparisons(test):
                    refine(scope, part, True)
            return
        left, right = test.left, test.comparators[0]
        op = OPS[type(test.ops[0])]
        if not isinstance(left, ast.Name):
            left, right, op = right, left, SWAP[op]
        value = literal_number(right)
        if value is None or not isinstance(left, ast.Name):
            return
        kind, bounds = scope[left.id]
        if kind not in ("Int", "Float"):
            return
        lo, hi = bounds
        if not truth:
            op = INVERSE[op]
        if kind == "Float":
            value = float(value)
            below = math.nextafter(value, -math.inf)
            above = math.nextafter(value, math.inf)
        else:
            below, above = value - 1, value + 1
        if op in ("<", "<=", "=="):
            hi = min(hi, below if op == "<" else value)
        if op in (">", ">=", "=="):
            lo = max(lo, above if op == ">" else value)
        if op == "!=":
            lo, hi = above if value == lo else lo, below if value == hi else hi
        if lo <= hi:
            scope[left.id] = (kind, (lo, hi))


def bounded(text, lo, hi):
    require(INT_MIN <= lo <= hi <= INT_MAX, "possible signed 64-bit overflow")
    return text, "Int", (lo, hi)


def finite(text, lo, hi):
    require(math.isfinite(lo) and math.isfinite(hi), "possible non-finite Float result")
    return text, "Float", (lo, hi)


def float_literal(value):
    # Preserve the sign of negative zero. Only promote an exact integer literal.
    number = float(value)
    require(number == value, "integer literal loses precision as Float")
    text = repr(number)
    return finite(f"({text})" if text.startswith("-") else text, number, number)


def pair(left, right, child):
    lhs, a, x = child(left)
    rhs, b, y = child(right)
    if a == "Int" and b == "Float" and literal_number(left) is not None:
        lhs, a, x = float_literal(literal_number(left))
    if b == "Int" and a == "Float" and literal_number(right) is not None:
        rhs, b, y = float_literal(literal_number(right))
    return lhs, a, x, rhs, b, y


def float_arithmetic(op, lhs, left, rhs, right):
    # Binary64 extrema occur at endpoints, provided a divisor cannot cross zero.
    a, b = left
    c, d = right
    if isinstance(op, ast.Add):
        return finite(f"({lhs} + {rhs})", a + c, b + d)
    if isinstance(op, ast.Sub):
        return finite(f"({lhs} - {rhs})", a - d, b - c)
    if isinstance(op, ast.Mult):
        products = (a*c, a*d, b*c, b*d)
        return finite(f"({lhs} * {rhs})", min(products), max(products))
    if isinstance(op, ast.Div):
        require(d < 0.0 or c > 0.0, "possible Float division by zero")
        quotients = (a/c, a/d, b/c, b/d)
        return finite(f"({lhs} / {rhs})", min(quotients), max(quotients))
    raise NativeOnly("unsupported Float operator")


def arithmetic(op, lhs, left, rhs, right):
    a, b = left
    c, d = right
    if isinstance(op, ast.Add):
        return bounded(f"({lhs} + {rhs})", a + c, b + d)
    if isinstance(op, ast.Sub):
        return bounded(f"({lhs} - {rhs})", a - d, b - c)
    if isinstance(op, ast.Mult):
        products = (a*c, a*d, b*c, b*d)
        return bounded(f"({lhs} * {rhs})", min(products), max(products))
    if isinstance(op, (ast.FloorDiv, ast.Mod)):
        require(a >= 0 and c > 0, "need a nonnegative dividend and a positive divisor")
        if isinstance(op, ast.FloorDiv):
            return bounded(f"({lhs} / {rhs})", a // d, b // c)
        return bounded(f"({lhs} % {rhs})", 0, min(b, d - 1))
    raise NativeOnly("unsupported integer operator")


class CallTargets(dict):
    def __init__(self, names):
        super().__init__()
        self.names = names
        self.aliases = {}
        self.helpers = {}

    def index(self, kind, element, receiver, offset):
        suffix = "text" if kind == "String" else element.lower() + "_list"
        name = self.names["index_" + suffix]
        values, pos = self.names["sequence"], self.names["offset"]
        self.helpers[kind] = "\n".join([
            f"fn {name}({values}: {kind}, {pos}: Int) -> {element} {{",
            f"    if ({pos} < 0) {{",
            f"        return {values}[length({values}) + {pos}];",
            "    }",
            f"    return {values}[{pos}];",
            "}",
        ])
        return f"{name}({receiver}, {offset})"


def expression(node, scope, targets, depth=0, expected=None):
    require(depth < 32, "expression nesting limit")

    def child(expr):
        return expression(expr, scope, targets, depth + 1)

    if isinstance(node, ast.Name):
        require(node.id in scope, "external or unresolved binding")
        return targets.aliases.get(node.id, node.id), *scope[node.id]
    if isinstance(node, ast.Subscript):
        receiver, kind, _ = child(node.value)
        require(kind == "String" or kind.startswith("Array<"), "expected a list or string")
        offset, index_kind, bounds = child(node.slice)
        require(index_kind == "Int", "index must be an integer")
        element = "String" if kind == "String" else kind[6:-1]
        if bounds[0] >= 0:
            text = f"{receiver}[{offset}]"
        else:
            text = targets.index(kind, element, receiver, offset)
        return text, element, NUMERIC_BOUNDS.get(element)
    if isinstance(node, ast.List):
        if not node.elts:
            require(expected and expected.startswith("Array<"), "empty list needs type context")
            return "[]", expected, None
        values = [child(item) for item in node.elts]
        item_kind = values[0][1]
        require(item_kind in TYPES.values() and all(kind == item_kind for _, kind, _ in values),
                "expected a homogeneous scalar list")
        return "[" + ", ".join(item[0] for item in values) + "]", f"Array<{item_kind}>", None
    if isinstance(node, ast.Call):
        require(targets[node] != "range", "range is supported only in a for loop")
        require(targets[node] not in ("any", "all"), "nested Boolean reduction requires manual review")
        if targets[node] == "len":
            require(len(node.args) == 1, "len expects one argument")
            text, kind, _ = child(node.args[0])
            require(kind == "String" or kind.startswith("Array<"), "len needs a string or list")
            return f"length({text})", "Int", (0, INT_MAX)
        name, params, result, bounds = targets[node]
        require(len(params) == len(node.args), "argument count mismatch: " + name)
        args = []
        for arg, expected in zip(node.args, params):
            text, kind, _ = expression(arg, scope, targets, depth + 1, expected)
            require(kind == expected, "argument type mismatch: " + name)
            args.append(text)
        return name + "(" + ", ".join(args) + ")", result, bounds
    number = literal_number(node)
    if type(number) is float:
        return float_literal(number)
    if number is not None:
        return bounded(str(number) if number >= 0 else f"({number})", number, number)
    if isinstance(node, ast.Constant):
        value = node.value
        if type(value) is bool:
            return ("true" if value else "false"), "Bool", None
        if type(value) is str:
            require(all((ord(c) >= 32 or c in "\n\r\t") and not 0xd800 <= ord(c) <= 0xdfff
                        for c in value), "unsupported string escape")
            return json.dumps(value, ensure_ascii=False), "String", None
    if isinstance(node, ast.UnaryOp):
        text, kind, bounds = child(node.operand)
        if isinstance(node.op, ast.Not) and kind == "Bool":
            return f"(!{text})", "Bool", None
        if isinstance(node.op, ast.USub) and kind == "Float":
            return finite(f"(-{text})", -bounds[1], -bounds[0])
        if isinstance(node.op, ast.USub) and kind == "Int":
            return bounded(f"(-{text})", -bounds[1], -bounds[0])
    if isinstance(node, ast.Compare) and len(node.ops) > 1:
        node = ast.BoolOp(op=ast.And(), values=comparisons(node))
    if isinstance(node, ast.BoolOp):
        require(len(node.values) <= 32, "boolean chain limit")
        conjunction = isinstance(node.op, ast.And)
        current = scope.copy()
        parts = []
        for term in node.values:
            text, kind, _ = expression(term, current, targets, depth + 1)
            require(kind == "Bool", "Python truthiness")
            parts.append(text)
            refine(current, term, conjunction)
        op = " && " if conjunction else " || "
        return "(" + op.join(parts) + ")", "Bool", None
    if isinstance(node, ast.BinOp):
        lhs, left, a, rhs, right, b = pair(node.left, node.right, child)
        if left == right == "Float":
            return float_arithmetic(node.op, lhs, a, rhs, b)
        if left == right == "Int":
            return arithmetic(node.op, lhs, a, rhs, b)
        require(isinstance(node.op, ast.Add) and left == right == "String",
                "numeric or unsupported operator requires manual review")
        return f"({lhs} + {rhs})", "String", None
    if isinstance(node, ast.Compare):
        lhs, left, _, rhs, right, _ = pair(node.left, node.comparators[0], child)
        op = OPS.get(type(node.ops[0]))
        require(op and left == right and (op in ("==", "!=") or left in ("Int", "Float")),
                "unsupported comparison")
        return f"({lhs} {op} {rhs})", "Bool", None
    raise NativeOnly("unsupported expression: " + type(node).__name__)


NUMERIC_BOUNDS = {"Int": (INT_MIN, INT_MAX), "Float": (-FLOAT_MAX, FLOAT_MAX)}
SCALAR_DEFAULTS = {"Int": "0", "Float": "0.0", "Bool": "false", "String": '""'}


def join_scopes(left, right):
    # A name may be read only if every path reaching this point initialized it.
    joined = {}
    for name, (kind, a) in left.items():
        if name not in right:
            continue
        other, b = right[name]
        require(kind == other, "type changes between branches: " + name)
        bounds = None if a is None else (min(a[0], b[0]), max(a[1], b[1]))
        joined[name] = (kind, bounds)
    return joined


class FunctionDraft:
    def __init__(self, node, calls, result, function_names):
        self.function_names = function_names
        self.loop_depth = 0
        self.calls = calls
        self.result = result
        self.ranges = []
        self.hoisted = {}
        self.comp_targets = {part.target for part in ast.walk(node) if isinstance(part, ast.comprehension)}
        self.writes = Counter(n.id for n in ast.walk(node)
                              if isinstance(n, ast.Name) and isinstance(n.ctx, ast.Store) and n not in self.comp_targets)
        self.writes.update(call.func.value.id for call, target in calls.items() if target == "append")

    def range_loop(self, call, scope, iterator, pad):
        require(1 <= len(call.args) <= 3, "range expects one to three arguments")
        args = [expression(arg, scope, self.calls) for arg in call.args]
        require(all(kind == "Int" for _, kind, _ in args), "range arguments must be integers")
        if len(args) == 1:
            args.insert(0, ("0", "Int", (0, 0)))
        if len(args) == 2:
            args.append(("1", "Int", (1, 1)))
        (start, _, a), (stop, _, b), (step, _, stride) = args
        require(stride[0] > 0 or stride[1] < 0, "range step may be zero")
        forward = stride[0] > 0
        low, high = (a[0], b[1] - 1) if forward else (b[0] + 1, a[1])
        distance = high - low + 1
        smallest = stride[0] if forward else -stride[1]
        trips = max(0, (distance + smallest - 1) // smallest)
        limits = (low, high) if trips else NUMERIC_BOUNDS["Int"]
        cursor, end, delta = (self.fresh("range_" + key) for key in ("cursor", "stop", "step"))
        setup = [pad + f"var {cursor} = {start};", pad + f"let {end} = {stop};",
                 pad + f"let {delta} = {step};"]
        compare = "<" if forward else ">"
        header = f"while ({cursor} {compare} {end})"
        # Advance before the body, even if it continues. Saturate at the
        # exclusive stop if the mathematical next cursor would exceed i64.
        indent = pad + "    "
        advance = [indent + f"let {iterator} = {cursor};"]
        update = f"{cursor} = {cursor} + {delta};"
        if stride in ((1, 1), (-1, -1)):
            advance.append(indent + update)
        else:
            extreme = INT_MAX if forward else INT_MIN
            exceeds = ">" if forward else "<"
            advance.extend([indent + f"if ({cursor} {exceeds} {extreme} - {delta}) {{",
                            indent + f"    {cursor} = {end};",
                            indent + "} else {", indent + "    " + update, indent + "}"])
        return setup, header, advance, limits, trips

    def iteration(self, source, scope, iterator, pad):
        setup, prefix = [], []
        if isinstance(source, ast.Call) and self.calls[source] == "range":
            setup, header, prefix, limits, trips = self.range_loop(source, scope, iterator, pad)
            element = "Int"
        else:
            text, kind, _ = expression(source, scope, self.calls)
            require(kind == "String" or kind.startswith("Array<"), "expected a list or string")
            element = "String" if kind == "String" else kind[6:-1]
            limits, trips = NUMERIC_BOUNDS.get(element), INT_MAX
            header = f"for {iterator} in {text}"
        return setup, header, prefix, element, limits, trips

    def loop(self, stmt, scope, depth):
        require(not stmt.orelse, "loop else requires manual review")
        pad = "    " * depth
        body = scope.copy()
        # The next iteration may see any prior write, including one just
        # before continue. Do not reuse stale bounds in or after a loop.
        writes = Counter(n.id for part in stmt.body for n in ast.walk(part)
                         if isinstance(n, ast.Name) and isinstance(n.ctx, ast.Store) and n not in self.comp_targets)
        for name in writes.keys() & scope.keys():
            kind, _ = scope[name]
            body[name] = (kind, NUMERIC_BOUNDS.get(kind))
        after = body.copy()
        setup, prefix = [], []
        if isinstance(stmt, ast.For):
            require(isinstance(stmt.target, ast.Name), "unsupported loop target")
            name = identifier(stmt.target.id)
            copy_target = name in scope or name in writes
            iterator = self.fresh("item_" + name) if copy_target else name
            setup, header, prefix, element, limits, trips = self.iteration(stmt.iter, scope, iterator, pad)
            if name in scope:
                require(scope[name][0] == element, "loop changes target type: " + name)
                after[name] = (element, NUMERIC_BOUNDS.get(element))
            if copy_target:
                if name not in scope:
                    require(self.hoisted.setdefault(name, element) == element, "loop target type mismatch")
                prefix.append(pad + f"    {name} = {iterator};")
            body[name] = (element, limits)
            # A zero-based counter incremented at most once per item is
            # bounded by length. Check the update cannot be inside another loop.
            for counter in self.counters(stmt.body):
                if (trips <= INT_MAX and counter != name and writes[counter] == 1 and
                        scope.get(counter) == ("Int", (0, 0))):
                    body[counter] = ("Int", (0, INT_MAX - 1))
                    after[counter] = ("Int", (0, trips))
        else:
            prefix, text, kind, _ = self.value(stmt.test, body, depth + 1, "Bool")
            require(kind == "Bool", "Python truthiness")
            refine(body, stmt.test, True)
            if prefix:
                # A continue must re-evaluate the condition from scratch.
                prefix.append(pad + f"    if (!({text})) {{ break; }}")
                header = "while (true)"
            else:
                header = f"while ({text})"
        self.loop_depth += 1
        lines, _ = self.block(stmt.body, body, depth + 1)
        self.loop_depth -= 1
        return [*setup, pad + header + " {", *prefix, *lines, pad + "}"], after

    @staticmethod
    def counters(body):
        pending = list(body)
        while pending:
            stmt = pending.pop()
            if isinstance(stmt, ast.If):
                pending.extend(stmt.body)
                pending.extend(stmt.orelse)
            elif (isinstance(stmt, ast.AugAssign) and isinstance(stmt.target, ast.Name)
                  and isinstance(stmt.op, ast.Add) and isinstance(stmt.value, ast.Constant)
                  and type(stmt.value.value) is int and stmt.value.value == 1):
                yield stmt.target.id

    def fresh(self, name):
        while name in self.occupied or name in self.function_names:
            name += "_"
        self.occupied.add(name)
        return name

    def value(self, node, scope, depth, expected):
        negate = isinstance(node, ast.UnaryOp) and isinstance(node.op, ast.Not)
        call = node.operand if negate else node
        reduction = self.calls.get(call)
        if reduction in ("any", "all"):
            require(len(call.args) == 1, reduction + " expects one iterable")
            source = call.args[0]
            if isinstance(source, ast.GeneratorExp):
                lines, result, _, _ = self.comprehension(source, scope, depth, reduction)
            else:
                # Python fully evaluates a list before passing it to any/all.
                if isinstance(source, ast.ListComp):
                    lines, values, kind, _ = self.comprehension(source, scope, depth)
                else:
                    lines = []
                    values, kind, _ = expression(source, scope, self.calls, expected="Array<Bool>")
                require(kind == "Array<Bool>", reduction + " needs a Boolean list")
                iterator = self.fresh("flag")
                pad = "    " * depth
                if values == "[]":
                    values = self.fresh("empty_flags")
                    lines.append(f"{pad}let {values}: Array<Bool> = [];")
                loop = [pad + f"for {iterator} in {values} {{"]
                result = self.reduce_flags(loop, iterator, reduction, pad, 1)
                lines.extend(loop)
            return lines, f"(!{result})" if negate else result, "Bool", None
        if isinstance(node, ast.ListComp):
            return self.comprehension(node, scope, depth)
        return [], *expression(node, scope, self.calls, expected=expected)

    def reduce_flags(self, lines, item, reduction, pad, levels):
        result = self.fresh("matched")
        initial, decisive = ("false", "true") if reduction == "any" else ("true", "false")
        test = item if reduction == "any" else f"!({item})"
        lines.insert(0, f"{pad}var {result} = {initial};")
        inner = pad + "    " * levels
        lines.append(f"{inner}if ({test}) {{ {result} = {decisive}; break; }}")
        # A break only leaves its nearest loop. Propagate the decision before
        # evaluating another outer iterable, filter or element.
        for remaining in reversed(range(levels)):
            inner = inner[:-4]
            lines.append(inner + "}")
            if remaining:
                lines.append(f"{inner}if ({result} == {decisive}) {{ break; }}")
        return result

    def comprehension(self, node, scope, depth, reduction=None):
        # A comprehension owns its bindings. Each iterable sees the previous
        # binding, even when the new iterator shadows that same name.
        require(depth + len(node.generators) <= 16, "comprehension nesting limit")
        local = scope.copy()
        pad = "    " * depth
        lines = []
        for generator in node.generators:
            require(not generator.is_async and isinstance(generator.target, ast.Name),
                    "comprehension needs a synchronous name target")
            name = identifier(generator.target.id)
            iterator = self.fresh("element_" + name)
            setup, header, prefix, element, limits, _ = self.iteration(generator.iter, local, iterator, pad)
            lines.extend([*setup, pad + header + " {", *prefix])
            pad += "    "
            local[name] = element, limits
            self.calls.aliases[name] = iterator
            for condition in generator.ifs:
                test, kind, _ = expression(condition, local, self.calls)
                require(kind == "Bool", "Python truthiness")
                lines.append(f"{pad}if (!({test})) {{ continue; }}")
                refine(local, condition, True)
        item, kind, _ = expression(node.elt, local, self.calls)
        require(kind in TYPES.values(), "comprehension needs scalar elements")
        self.calls.aliases.clear()
        if reduction:
            require(kind == "Bool", reduction + " needs Boolean generator elements")
            result = self.reduce_flags(lines, item, reduction, "    " * depth, len(node.generators))
            return lines, result, "Bool", None
        result = self.fresh("collected")
        lines.append(f"{pad}{result} = arrayAppend({result}, {item});")
        for _ in node.generators:
            pad = pad[:-4]
            lines.append(pad + "}")
        array = f"Array<{kind}>"
        lines.insert(0, f"{pad}var {result}: {array} = [];")
        return lines, result, array, None

    def assignment(self, stmt, scope, depth):
        targets = stmt.targets if isinstance(stmt, ast.Assign) else [stmt.target]
        require(len(targets) == 1 and isinstance(targets[0], ast.Name), "unsupported assignment")
        name = identifier(targets[0].id)
        value = stmt.value
        if isinstance(stmt, ast.AugAssign):
            require(name in scope, "update before initialization: " + name)
            value = ast.BinOp(left=stmt.target, op=stmt.op, right=value)
        expected = value_type(stmt.annotation) if isinstance(stmt, ast.AnnAssign) else scope.get(name, (None,))[0]
        setup, text, kind, bounds = self.value(value, scope, depth, expected)
        if isinstance(stmt, ast.AnnAssign):
            require(expected == kind, "local type mismatch")
        prefix = ""
        if name in scope:
            require(scope[name][0] == kind, "assignment changes type: " + name)
        elif depth > 1 or name in self.hoisted:
            # UC blocks have lexical scope. Python branches share function locals.
            require(self.hoisted.setdefault(name, kind) == kind, "type changes between branches: " + name)
        else:
            prefix = "var " if self.writes[name] > 1 else "let "
        scope[name] = (kind, bounds)
        hint = ": " + kind if prefix and text == "[]" else ""
        return [*setup, "    " * depth + f"{prefix}{name}{hint} = {text};"]

    def block(self, body, scope, depth=1):
        require(depth <= 16, "branch nesting limit")
        pad = "    " * depth
        lines = []
        for stmt in body:
            require(scope is not None, "unreachable statements")
            if isinstance(stmt, ast.Return) and isinstance(stmt.value, ast.IfExp):
                expr = stmt.value
                stmt = ast.If(test=expr.test, body=[ast.Return(value=expr.body)],
                              orelse=[ast.Return(value=expr.orelse)])
            if isinstance(stmt, ast.Return):
                setup, text, kind, bounds = self.value(stmt.value, scope, depth, self.result)
                lines.extend(setup)
                require(kind == self.result, "return type mismatch")
                if bounds is not None:
                    self.ranges.append(bounds)
                lines.append(f"{pad}return {text};")
                scope = None
            elif isinstance(stmt, ast.Expr) and self.calls.get(stmt.value) == "append":
                call = stmt.value
                name = call.func.value.id
                require(name in scope and scope[name][0].startswith("Array<"), "append before list initialization")
                text, kind, _ = expression(call.args[0], scope, self.calls)
                require(scope[name][0] == "Array<" + kind + ">", "append item type mismatch")
                lines.append(f"{pad}{name} = arrayAppend({name}, {text});")
            elif isinstance(stmt, ast.If):
                setup, test, kind, _ = self.value(stmt.test, scope, depth, "Bool")
                lines.extend(setup)
                require(kind == "Bool", "Python truthiness")
                branch = scope.copy()
                refine(branch, stmt.test, True)
                then, yes = self.block(stmt.body, branch, depth + 1)
                lines.extend([f"{pad}if ({test}) {{", *then])
                refine(scope, stmt.test, False)
                no = scope
                if stmt.orelse:
                    other, no = self.block(stmt.orelse, scope, depth + 1)
                    lines.extend([pad + "} else {", *other])
                lines.append(pad + "}")
                if yes is None or no is None:
                    scope = no if yes is None else yes
                else:
                    scope = join_scopes(yes, no)
            elif isinstance(stmt, (ast.For, ast.While)):
                loop, scope = self.loop(stmt, scope, depth)
                lines.extend(loop)
            elif isinstance(stmt, (ast.Break, ast.Continue)):
                require(self.loop_depth > 0, "loop control outside loop")
                lines.append(pad + ("break;" if isinstance(stmt, ast.Break) else "continue;"))
                scope = None
            elif isinstance(stmt, (ast.Assign, ast.AnnAssign, ast.AugAssign)):
                lines.extend(self.assignment(stmt, scope, depth))
            elif not isinstance(stmt, ast.Pass):
                raise NativeOnly("unsupported statement: " + type(stmt).__name__)
        return lines, scope


def function_source(node, calls, function_names):
    args = node.args
    require(isinstance(node, ast.FunctionDef) and not node.decorator_list
            and not getattr(node, "type_params", []), "async, generic or decorated function")
    require(not (args.kwonlyargs or args.defaults or args.vararg or args.kwarg),
            "defaults, keywords or variadic parameters")
    name = identifier(node.name)
    require(name != "main", "reserved entry point")
    result = value_type(node.returns)
    draft = FunctionDraft(node, calls, result, function_names)
    scope, params, prelude = {}, [], []
    arguments = args.posonlyargs + args.args
    draft.occupied = set(draft.writes) | {arg.arg for arg in arguments}
    for arg in arguments:
        key = identifier(arg.arg)
        require(key not in scope, "duplicate parameter")
        kind = value_type(arg.annotation)
        scope[key] = (kind, NUMERIC_BOUNDS.get(kind))
        param = key
        if key in draft.writes:
            param = draft.fresh("input_" + key)
            prelude.append(f"    var {key} = {param};")
        params.append(param + ": " + kind)
    body = node.body
    if isinstance(body[0], ast.Expr) and isinstance(body[0].value, ast.Constant) and isinstance(body[0].value.value, str):
        body = body[1:]
    parameter_types = [kind for kind, _ in scope.values()]
    lines, remaining = draft.block(body, scope)
    require(remaining is None, "missing return")
    for key, kind in draft.hoisted.items():
        prelude.append(f"    var {key}: {kind} = [];" if kind.startswith("Array<") else
                       f"    var {key} = {SCALAR_DEFAULTS[kind]};")
    header = f"export fn {name}(" + ", ".join(params) + f") -> {result} {{"
    ranges = draft.ranges
    bounds = (min(a for a, _ in ranges), max(b for _, b in ranges)) if ranges else None
    return "\n".join([header, *prelude, *lines, "}"]), parameter_types, result, bounds


def module_bindings(body):
    # A binding table is usable only for a declarative module. Executable
    # module statements can replace any imported or locally defined name.
    names = {}

    def bind(name, value):
        names[name] = value if name not in names else None

    for node in body:
        if isinstance(node, FUNCTION):
            bind(node.name, node)
        elif isinstance(node, ast.ImportFrom):
            for alias in node.names:
                if alias.name == "*":
                    return {}
                bind(alias.asname or alias.name, (node.level, node.module, alias.name))
        elif isinstance(node, ast.Import):
            for alias in node.names:
                bind(alias.asname or alias.name.split(".")[0], (0, alias.name, None))
        elif not (isinstance(node, ast.Expr) and isinstance(node.value, ast.Constant)
                  and isinstance(node.value.value, str)):
            return {}
    names.setdefault("len", "builtin")
    names.setdefault("range", "builtin")
    names.setdefault("any", "builtin")
    names.setdefault("all", "builtin")
    return names


def call_target(node, path, modules, entries, locals_):
    callee = node.func
    require(not node.keywords, "keyword arguments require manual review")
    member = None
    if isinstance(callee, ast.Attribute):
        member = callee.attr
        callee = callee.value
    require(isinstance(callee, ast.Name), "dynamic call")
    name = callee.id
    require(name not in locals_, "local binding shadows call target: " + name)
    binding = modules[path].get(name)
    if binding == "builtin" and member is None:
        return path, name
    if isinstance(binding, FUNCTION) and member is None:
        return path, binding
    require(isinstance(binding, tuple), "unresolved or ambiguous call: " + name)
    level, module, imported = binding
    require(module and "." not in module and (member is None) != (imported is None),
            "unsupported module binding: " + name)
    parent = path.rpartition("/")[0]
    if level == 1 and parent:
        prefix = parent + "/"
    else:
        require(level == 0 and not parent and module not in getattr(sys, "stdlib_module_names", ())
                and module not in sys.builtin_module_names, "unresolved module: " + module)
        prefix = ""
    base = prefix + module
    target = base + ".py"
    require(target in modules and base not in entries and target != path,
            "missing or ambiguous project module: " + module)
    definition = modules[target].get(member or imported)
    require(isinstance(definition, FUNCTION), "unresolved imported function: " + (member or imported))
    require(definition.name not in locals_, "local binding conflicts with imported function")
    return target, definition


def local_appends(node, builtin_len):
    # Rebinding is equivalent to mutation only for fresh, unaliased scalar lists.
    fresh = set()
    for stmt in node.body:
        if isinstance(stmt, ast.AnnAssign):
            target = stmt.target
        elif isinstance(stmt, ast.Assign) and len(stmt.targets) == 1:
            target = stmt.targets[0]
        else:
            continue
        if isinstance(target, ast.Name) and isinstance(stmt.value, ast.List):
            fresh.add(target)
    if not fresh:
        return set()
    allowed = set(fresh)
    appends = set()
    for part in ast.walk(node):
        if isinstance(part, ast.Return):
            allowed.add(part.value)
        elif isinstance(part, ast.Subscript) and isinstance(part.ctx, ast.Load):
            allowed.add(part.value)
        elif (builtin_len and isinstance(part, ast.Call) and isinstance(part.func, ast.Name)
              and part.func.id == "len" and len(part.args) == 1):
            allowed.add(part.args[0])
        elif isinstance(part, ast.Expr) and isinstance(part.value, ast.Call):
            call = part.value
            if (isinstance(call.func, ast.Attribute) and call.func.attr == "append"
                    and isinstance(call.func.value, ast.Name) and len(call.args) == 1 and not call.keywords):
                allowed.add(call.func.value)
                appends.add(call)
    counts = Counter(target.id for target in fresh)
    unsafe = {n.id for n in ast.walk(node) if isinstance(n, ast.Name) and n not in allowed}
    unsafe.update(a.arg for a in node.args.posonlyargs + node.args.args)
    return {call for call in appends
            if counts[call.func.value.id] == 1 and call.func.value.id not in unsafe}


def convert_functions(records, modules, files):
    function_names = {node.name for _, _, node in records}
    entries = {item["path"] for item in files}
    occupied = {s["name"] for item in files for s in item.get("symbols", [])}
    helper_names, helpers = {}, {}
    pending = {}
    converted = {}
    for item, symbol, node in records:
        try:
            local_names = {n.id for n in ast.walk(node) if isinstance(n, ast.Name) and isinstance(n.ctx, ast.Store)}
            local_names.update(a.arg for a in node.args.posonlyargs + node.args.args)
            occupied.update(local_names)
            calls = {}
            appends = local_appends(node, modules[item["path"]].get("len") == "builtin")
            for stmt in node.body:
                for call in ast.walk(stmt):
                    if isinstance(call, ast.Call):
                        if call in appends:
                            calls[call] = item["path"], "append"
                            continue
                        calls[call] = call_target(call, item["path"], modules, entries, local_names)
            pending[node] = item, symbol, calls
        except NativeOnly as exc:
            symbol["conversion"] = str(exc)

    for key in ["sequence", "offset", "index_text", *("index_" + t.lower() + "_list" for t in TYPES.values())]:
        name = "python_" + key
        while name in occupied:
            name += "_"
        helper_names[key] = name

    # Convert leaves first. Cycles, missing definitions and rejected callees
    # must never produce a dangling call in an otherwise valid UC draft.
    for _ in range(32):
        ready = [n for n, (_, _, calls) in pending.items()
                 if all(target not in pending for _, target in calls.values())]
        if not ready:
            break
        for node in ready:
            item, symbol, calls = pending.pop(node)
            try:
                targets = CallTargets(helper_names)
                links = []
                for call, (path, target) in calls.items():
                    if isinstance(target, str):
                        targets[call] = target
                        continue
                    require(target in converted, "callee stays native: " + target.name)
                    targets[call] = (target.name, *converted[target][1:])
                    links.append(dict(line=call.lineno, path=path, name=target.name, targetLine=target.lineno))
                converted[node] = function_source(node, targets, function_names)
                helpers.update(targets.helpers)
                symbol.update(conversion="function-candidate", calls=links)
                item["status"] = "function-candidate"
            except NativeOnly as exc:
                symbol["conversion"] = str(exc)
    for _, symbol, _ in pending.values():
        symbol["conversion"] = "recursive or deep call chain"
    return [result[0] for result in converted.values()], sorted(helpers.values())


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
            functions.append((item, symbols[-1], node))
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
                status="schema-candidate" if models else "native")
    return models, functions, module_bindings(tree.body)


# Record only a bounded subset of declaration metadata. Never pass through
# source lines, option arguments, marker text, paths or private index URLs.
PACKAGE = r"[A-Za-z0-9](?:[A-Za-z0-9_.-]{0,126}[A-Za-z0-9])?"
REQUIREMENT = re.compile(r"(" + PACKAGE + r")(?:\s*\[([A-Za-z0-9_., -]+)\])?\s*(.*)")
VERSION = re.compile(r"(?:~=|==|!=|<=|>=|<|>)\s*[0-9][A-Za-z0-9.*!+_-]{0,63}")


def dependency_record(text, group, line):
    if not isinstance(text, str) or len(text) > 4096 or not text.isprintable():
        return None
    declaration, marker, _ = text.strip().partition(";")
    match = REQUIREMENT.fullmatch(declaration.strip())
    if not match:
        return None
    name, extras, rest = match.groups()
    record = dict(name=name, group=group, conditional=bool(marker))
    if line:
        record["line"] = line
    if extras:
        entries = [part.strip() for part in extras.split(",")]
        if len(entries) > 16 or not all(re.fullmatch(PACKAGE, part) for part in entries):
            return None
        record["extras"] = entries
    if rest.startswith("@") and " @ " in declaration:
        record["directReference"] = True
    elif rest:
        parts = [part.strip() for part in rest.split(",")]
        if len(parts) > 8 or not all(VERSION.fullmatch(part) for part in parts):
            return None
        record["constraint"] = ",".join(parts)
    return record


def inspect_dependencies(source, item, budget):
    records, notes = [], set()
    item.update(status="native", dependencies=records)
    skipped = 0

    def add(text, group, line=None):
        nonlocal skipped
        if len(records) >= 1000 or budget[0] == 0:
            notes.add("dependency limit reached")
            return
        record = dependency_record(text, group, line)
        if record:
            records.append(record)
            budget[0] -= 1
        else:
            skipped += 1

    if item["language"] == "TOML":
        try:
            import tomllib
        except ImportError:
            notes.add("TOML review requires Python 3.11+")
        else:
            try:
                config = tomllib.loads(source)
            except (ValueError, RecursionError):
                notes.add("invalid TOML")
                config = {}
            project = config.get("project", {})
            if not isinstance(project, dict):
                notes.add("invalid project table")
                project = {}
            if project.get("dynamic"):
                notes.add("review dynamic project metadata")
            tool = config.get("tool")
            if isinstance(tool, dict) and "poetry" in tool:
                notes.add("review Poetry settings separately")
            groups = [("runtime", project.get("dependencies", []))]
            for prefix, section in [("extra", project.get("optional-dependencies", {})),
                                    ("group", config.get("dependency-groups", {}))]:
                if not isinstance(section, dict):
                    notes.add("invalid dependency table")
                    continue
                for name, entries in section.items():
                    if re.fullmatch(PACKAGE, name):
                        groups.append((prefix + "/" + name, entries))
                    else:
                        notes.add("unsupported group name")
            for group, entries in groups:
                if isinstance(entries, list):
                    for entry in entries:
                        add(entry, group)
                else:
                    notes.add("expected a dependency list")
    else:
        continuation = False
        for line, raw in enumerate(source.splitlines(), 1):
            text = raw.strip()
            previous, continuation = continuation, text.endswith("\\")
            if previous or continuation:
                notes.add("review multiline requirements")
            elif len(text) > 4096:
                notes.add("review long requirements")
            elif text and not text.startswith("#"):
                add(re.split(r"\s+#", text, maxsplit=1)[0], "requirements", line)
    item.update(dependencyNotes=sorted(notes), unparsedDependencies=skipped)


NODE_NAME = re.compile(r"(?:@[a-zA-Z0-9][a-zA-Z0-9._-]*/)?[a-zA-Z0-9][a-zA-Z0-9._-]*")
NODE_RANGE = re.compile(r"[0-9xX.*~^<>=| -]{1,128}")
NODE_FRAMEWORKS = {
    "react": "React", "vue": "Vue", "@angular/core": "Angular", "svelte": "Svelte",
    "next": "Next.js", "nuxt": "Nuxt", "express": "Express", "fastify": "Fastify",
    "@nestjs/core": "NestJS", "electron": "Electron", "@tauri-apps/api": "Tauri",
    "react-native": "React Native", "@sveltejs/kit": "SvelteKit",
}


def unique_json_object(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError("duplicate key")
        result[key] = value
    return result


def invalid_json_number(_):
    raise ValueError("invalid JSON number")


def inspect_node_manifest(source, item, budget):
    # Extract declarations only. Never copy scripts, paths or arbitrary version
    # strings, which may contain registry credentials or private hostnames.
    records, notes = [], set()
    item.update(status="native", dependencies=records, dependencyNotes=[], unparsedDependencies=0)
    try:
        config = json.loads(source, object_pairs_hook=unique_json_object,
                            parse_constant=invalid_json_number)
    except (ValueError, RecursionError):
        item["dependencyNotes"].append("invalid JSON or duplicate keys")
        return
    if not isinstance(config, dict):
        item["dependencyNotes"].append("expected a package object")
        return
    package = config.get("name")
    if isinstance(package, str) and len(package) <= 214 and NODE_NAME.fullmatch(package):
        item["packageName"] = package
    for field, group in [("dependencies", "runtime"), ("devDependencies", "development"),
                         ("peerDependencies", "peer"), ("optionalDependencies", "optional")]:
        entries = config.get(field, {})
        if not isinstance(entries, dict):
            notes.add("invalid " + field)
            continue
        for name, spec in entries.items():
            if len(records) >= 1000 or budget[0] == 0:
                notes.add("dependency limit reached")
                break
            if (len(name) > 214 or not NODE_NAME.fullmatch(name)
                    or not isinstance(spec, str) or not spec.strip()):
                item["unparsedDependencies"] += 1
                continue
            spec = spec.strip()
            dep = dict(name=name, group=group)
            if NODE_RANGE.fullmatch(spec):
                dep["constraint"] = spec
            elif spec.startswith("workspace:"):
                dep["workspace"] = True
                suffix = spec[len("workspace:"):]
                if NODE_RANGE.fullmatch(suffix):
                    dep["constraint"] = suffix
                else:
                    notes.add("review workspace references")
            elif spec.startswith(("file:", "link:", "git+", "https:", "http:", "git:", "github:")):
                dep["directReference"] = True
            else:
                dep["specOmitted"] = True
                notes.add("review other dependency specifications")
            records.append(dep)
            budget[0] -= 1
    item["dependencyNotes"] = sorted(notes)
    item["declaredFrameworks"] = sorted({NODE_FRAMEWORKS[d["name"]] for d in records
                                        if d["name"] in NODE_FRAMEWORKS})


def match_workspaces(files):
    # Name matches are hints. Do not follow globs or infer installed versions.
    names = {}
    for item in files:
        if "packageName" in item:
            names.setdefault(item["packageName"], []).append(item["path"])
    for item in files:
        for dep in item.get("dependencies", []):
            if not dep.get("workspace") or "constraint" not in dep:
                continue
            matches = names.get(dep["name"], [])
            if len(matches) == 1 and matches[0] != item["path"]:
                dep["matchingManifest"] = matches[0]
            else:
                note = "review missing or ambiguous workspace packages"
                if note not in item["dependencyNotes"]:
                    item["dependencyNotes"].append(note)


TS_TYPES = {"string": "String", "boolean": "Bool", "number": "Float"}
TS_IDENTIFIER = re.compile(r"[A-Za-z_][A-Za-z_0-9]*")
TS_PRECEDENCE = {"||": 1, "&&": 2, "===": 3, "!==": 3, "<": 4, ">": 4, "<=": 4, ">=": 4, "+": 5}
TS_TOKEN = re.compile(r"""[ \t\n]+|//[^\n]*|/\*.*?\*/|[A-Za-z_][A-Za-z_0-9]*|"[^"\\\n]*"|'[^'\\\n]*'|(?:0|[1-9][0-9]*)(?:\.[0-9]+)?|=>|===|!==|&&|\|\||<=|>=|[{}:;,=<>\[\]?().!+-]""", re.S)
TS_RESERVED = set(("any unknown never object symbol bigint null undefined void Array ReadonlyArray "
                   "export import class extends interface type function default enum this new typeof "
                   "declare namespace module string boolean number true false return const var let if else this throw await yield").split())


def wire_models(source, item):
    """Read only complete UC declaration exports. Never infer Int from a TS string."""
    source = source.replace("\r\n", "\n")
    header, _, body = source.partition("\n")
    match = re.fullmatch(r"// UC wire models v1 fnv1a64=([0-9a-f]{16})", header)
    require(match, "Unknown UC wire model format. Export again with typescript-models.")
    # Detect accidental edits only. Validate every token regardless of the checksum.
    digest = 0xcbf29ce484222325
    for byte in body.encode("utf-8"):
        digest = ((digest ^ byte) * 0x100000001b3) & 0xffffffffffffffff
    require(digest == int(match[1], 16), "UC declarations changed. Review the file or export again.")
    lines = body.split("\n")
    require(lines.pop() == "", "Incomplete UC declarations")
    index = 0
    records, references = {}, set()
    while index < len(lines):
        require(len(records) < 128 and lines[index] == "" and index + 1 < len(lines), "Invalid UC model block or limit")
        index += 1
        declaration = re.fullmatch(r"export interface UcModel_([A-Za-z_][A-Za-z_0-9]*) \{", lines[index])
        require(declaration, f"L{index+2} expected UC interface")
        name, line = declaration[1], index + 2
        exported = "UcModel_" + name
        require(exported not in records, f"L{line} duplicate UC interface")
        index += 1
        fields = {}
        while index < len(lines) and lines[index] != "}":
            field = re.fullmatch(r'  readonly "([A-Za-z_][A-Za-z_0-9]*)": ([A-Za-z_0-9<>]+);( // UC:Int)?', lines[index])
            require(field and field[1] not in fields, f"L{index+2} invalid or repeated UC field")
            key, element, integer = field.groups()
            array = element.startswith("ReadonlyArray<") and element.endswith(">")
            if array:
                element = element[14:-1]
            if integer:
                require(element == "string", f"L{index+2} incompatible Int field")
                element = "@wire-int"
            elif element.startswith("UcModel_"):
                require(TS_IDENTIFIER.fullmatch(element[8:]), f"L{index+2} invalid model reference")
                references.add(element)
            else:
                require(element in TS_TYPES, f"L{index+2} unsupported UC wire type")
            fields[key] = element, array
            index += 1
        require(fields and index < len(lines), f"L{line} incomplete UC interface")
        index += 1
        records[exported] = (line, "interface", fields)
    require(records and references <= records.keys(), "Empty or unresolved UC wire models")
    item["wireVersion"] = 1
    return records


class TypeScriptSchema:
    """Parse complete typed modules. Never search executable code for snippets."""

    def __init__(self, source):
        self.tokens = []
        self.index = 0
        source = source.replace("\r\n", "\n").replace("\r", "\n").replace("\u2028", "\n").replace("\u2029", "\n")
        pos, line = 0, 1
        while pos < len(source):
            match = TS_TOKEN.match(source, pos)
            require(match, f"L{line} unsupported TypeScript syntax")
            token = match.group()
            if not token.isspace() and not token.startswith("/"):
                require(len(self.tokens) < 32768 and len(token) <= 256, "TypeScript token limit")
                self.tokens.append((token, line))
            line += token.count("\n")
            pos = match.end()
        self.tokens.append(("", line))

    def peek(self):
        return self.tokens[self.index][0]

    def check(self, condition, reason):
        require(condition, f"L{self.tokens[self.index][1]} {reason}")

    def take(self, token):
        if self.peek() != token:
            return False
        self.index += 1
        return True

    def name(self, field=False):
        token = self.peek()
        if field and token.startswith(("'", '"')):
            token = token[1:-1]
        self.check(TS_IDENTIFIER.fullmatch(token), "expected a simple TypeScript name")
        self.index += 1
        return token

    def field_type(self):
        if self.peek() in ("Array", "ReadonlyArray"):
            self.index += 1
            self.check(self.take("<"), "expected array element type")
            element = self.name()
            self.check(self.take(">"), "expected a single array element type")
            return element, True
        readonly = self.take("readonly")
        element = self.name()
        array = self.take("[")
        if array:
            self.check(self.take("]"), "expected array brackets")
        self.check(not readonly or array, "readonly type requires an array")
        return element, array

    def named_import(self, line, imports, records):
        type_only = self.take("type")
        self.check(self.take("{"), "expected named imports")
        bindings = []
        while True:
            is_type = type_only or self.take("type")
            exported = self.name()
            local = self.name() if self.take("as") else exported
            self.check(local not in TS_RESERVED and local not in imports and local not in records,
                       "reserved or repeated type binding")
            imports[local] = None
            bindings.append((local, exported, is_type))
            if not self.take(",") or self.peek() == "}":
                break
        self.check(self.take("}") and self.take("from"), "expected type import source")
        token = self.peek()
        self.check(token.startswith(("'", '"')) and re.fullmatch(r"[A-Za-z_0-9./-]+", token[1:-1]), "expected quoted module path")
        self.index += 1
        self.check(self.take(";") or not self.peek() or self.tokens[self.index][1] > self.tokens[self.index - 1][1],
                   "missing import separator")
        for local, exported, is_type in bindings:
            imports[local] = (line, token[1:-1], exported, is_type)

    def expression(self, minimum=0, depth=0):
        self.nodes += 1
        self.check(depth < 32 and self.nodes <= 64, "function expression limit")
        if self.take("("):
            left = self.expression(depth=depth + 1)
            self.check(self.take(")"), "expected closing parenthesis")
        elif self.take("!"):
            left = ("!", self.expression(6, depth + 1))
        elif self.peek().startswith(("'", '"')):
            value = self.peek()[1:-1]
            self.check(not value or value.isprintable(), "unsupported string literal")
            left = ("literal", json.dumps(value, ensure_ascii=False), "String")
            self.index += 1
        elif self.peek() in ("true", "false"):
            left = ("literal", self.peek(), "Bool")
            self.index += 1
        elif self.peek() == "-" or self.peek()[:1].isdigit():
            sign = "-" if self.take("-") else ""
            self.check(self.peek()[:1].isdigit(), "expected numeric literal")
            text, _, _ = float_literal(float(sign + self.peek()))
            left = ("literal", text, "Float")
            self.index += 1
        else:
            line = self.tokens[self.index][1]
            name = self.name()
            if name == "Number" and self.peek() == "." and self.tokens[self.index + 1][0] in ("isInteger", "isSafeInteger") and self.tokens[self.index + 2][0] == "(":
                method = self.tokens[self.index + 1][0]
                self.index += 3
                left = ("integer", self.name(), method)
                self.check(self.take(")"), "expected one numeric binding")
            elif self.take("("):
                args = []
                while not self.take(")"):
                    args.append(self.expression(depth=depth + 1))
                    self.check(self.take(",") or self.peek() == ")", "expected argument separator")
                left = ("call", line, name, args)
            else:
                chain = [name]
                while self.peek() in (".", "["):
                    self.check(len(chain) < 16, "field access limit")
                    if self.take("."):
                        chain.append(self.name())
                    else:
                        self.index += 1
                        if self.peek().isdigit():
                            self.check(int(self.peek()) < 4294967295, "index exceeds array limit")
                            chain.append(int(self.peek()))
                            self.index += 1
                        else:
                            index = self.expression(depth=depth + 1)
                            self.check(index[0] == "read", "expected index variable or length offset")
                            if self.take("-"):
                                self.check(self.peek().isdigit(), "expected literal distance from end")
                                distance = int(self.peek())
                                self.index += 1
                                chain.append(("end" if index[1] == chain + ["length"] else "other", distance))
                            else:
                                self.check(len(index[1]) == 1, "expected simple index variable")
                                chain.append(("at", index[1][0]))
                        self.check(self.take("]"), "expected closing index bracket")
                left = ("read", chain)
        while TS_PRECEDENCE.get(self.peek(), -1) >= minimum:
            op = self.peek()
            self.index += 1
            right = self.expression(TS_PRECEDENCE[op] + 1, depth + 1)
            left = (op, left, right)
        if minimum == 0 and self.take("?"):
            yes = self.expression(depth=depth + 1)
            self.check(self.take(":"), "expected conditional alternative")
            left = ("?", left, yes, self.expression(depth=depth + 1))
        return left

    def statement(self, depth):
        self.check(depth < 16, "statement nesting limit")
        if self.take("if"):
            self.check(self.take("("), "expected parenthesized condition")
            condition = self.expression()
            self.check(self.take(")"), "expected closing condition parenthesis")
            yes = self.branch(depth + 1)
            no = self.branch(depth + 1) if self.take("else") else []
            return ("if", condition, yes, no)
        if self.take("const"):
            key = identifier(self.name())
            self.check(key not in TS_RESERVED, "reserved local name")
            annotation = self.field_type() if self.take(":") else None
            self.check(self.take("="), "expected constant initializer")
            statement = ("const", key, annotation, self.expression())
        else:
            self.check(self.take("return"), "expected const, if or return")
            self.check(self.tokens[self.index][1] == self.tokens[self.index - 1][1], "newline after return")
            statement = ("return", self.expression())
        self.check(self.take(";") or self.peek() == "}" or
                   self.tokens[self.index][1] > self.tokens[self.index - 1][1], "missing statement separator")
        return statement

    def branch(self, depth):
        if not self.take("{"):
            self.check(self.peek() in ("if", "return"), "expected return, if or block")
            return [self.statement(depth)]
        statements = []
        while not self.take("}"):
            statements.append(self.statement(depth))
        return statements

    def function(self, line, arrow):
        name = identifier(self.name())
        if arrow:
            self.check(self.take("="), "expected arrow initializer")
        self.check(name not in TS_RESERVED and self.take("("), "expected named function")
        params = {}
        while not self.take(")"):
            key = identifier(self.name())
            self.check(key not in TS_RESERVED and key not in params and self.take(":"),
                       "expected distinct typed parameters")
            params[key] = self.field_type()
            self.check(self.take(",") or self.peek() == ")", "expected parameter separator")
        self.check(self.take(":"), "expected explicit return type")
        result = self.name()
        self.check(result in TS_TYPES, "expected scalar return type")
        if arrow:
            self.check(self.tokens[self.index][1] == self.tokens[self.index - 1][1] and self.take("=>"),
                       "expected arrow after result type on the same line")
        self.nodes = 0
        if self.peek() == "{":
            value = self.branch(0)
        else:
            self.check(arrow, "expected function body")
            value = [("return", self.expression())]
        self.check(self.take(";") or not arrow or not self.peek() or
                   self.tokens[self.index][1] > self.tokens[self.index - 1][1], "missing arrow separator")
        return name, (line, params, TS_TYPES[result], value)

    def parse(self):
        records, imports, functions = {}, {}, {}
        while self.peek():
            line = self.tokens[self.index][1]
            if self.take("import"):
                self.named_import(line, imports, records)
                continue
            exported = self.take("export")
            arrow = self.take("const")
            if arrow or self.take("function"):
                name, signature = self.function(line, arrow)
                self.check(name not in functions, "repeated function name")
                functions[name] = (*signature, exported)
                continue
            self.check(exported, "expected an exported record or typed function")
            alias = self.take("type")
            self.check(alias or self.take("interface"), "expected interface or object type alias")
            name = self.name()
            self.check(name not in TS_RESERVED and name not in records and name not in imports, "reserved or repeated record name")
            if alias:
                self.check(self.take("="), "expected object type alias")
            self.check(self.take("{"), "expected a plain record body")
            fields = {}
            while not self.take("}"):
                if self.peek() == "readonly" and self.tokens[self.index + 1][0] != ":":
                    self.index += 1
                key = self.name(field=True)
                self.check(key not in fields, "duplicate property")
                self.check(self.peek() != "?", "optional properties require manual review")
                self.check(self.take(":"), "expected a required data property")
                fields[key] = self.field_type()
                self.check(self.take(";") or self.take(",") or self.peek() == "}" or
                           self.tokens[self.index][1] > self.tokens[self.index - 1][1],
                           "unsupported property type or missing separator")
            self.check(fields, "empty record")
            self.check(self.take(";") or not alias or not self.peek() or
                       self.tokens[self.index][1] > self.tokens[self.index - 1][1], "missing type separator")
            records[name] = (line, "type" if alias else "interface", fields)
        for name, (line, _, fields) in records.items():
            for key, (element, _) in fields.items():
                require(element in TS_TYPES or element in records or (element in imports and imports[element][3]),
                        f"L{line} unresolved field type in {name}.{key}")
        require(not functions or records or imports or any(fn[4] for fn in functions.values()),
                "global script bindings require manual review")
        require(not functions.keys() & (records.keys() | imports.keys()), "conflicting function and type names")
        return records, imports, functions


def typescript_target(path, specifier, inventory):
    # Resolve exclusively against the scan. No filesystem probes or fallback
    # to packages outside the chosen root, even for an unused import.
    if not specifier.startswith(("./", "../")):
        return None
    parts = path.split("/")[:-1]
    segments = specifier.split("/")
    while segments and segments[0] in (".", ".."):
        if segments.pop(0) == "..":
            if not parts:
                return None
            parts.pop()
    if not segments or any(not part or part.startswith(".") for part in segments):
        return None
    base = "/".join(parts + segments)
    if base.endswith(".ts"):
        return base
    if base.endswith(".js"):
        if base in inventory:
            return None
        candidates = [base[:-3] + suffix for suffix in (".ts", ".tsx", ".d.ts")]
        matches = [p for p in candidates if p in inventory]
        return matches[0] if len(matches) == 1 else None
    competitors = (".tsx", ".js", ".jsx", "/package.json", "/index.tsx", "/index.js")
    if any(base + suffix in inventory for suffix in competitors):
        return None
    matches = [p for p in (base + ".ts", base + ".d.ts", base + "/index.ts", base + "/index.d.ts") if p in inventory]
    return matches[0] if len(matches) == 1 else None


def wire_decimal_helper(name):
    # Take the absolute value of each remainder, never of the minimum Int.
    return f"""fn {name}(wireValue: Int) -> String {{
    let wireDigits = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];
    var wireRest = wireValue;
    var wireText = "";
    if (wireRest == 0) {{ return "0"; }}
    while (wireRest != 0) {{
        var wireDigit = wireRest % 10;
        if (wireDigit < 0) {{ wireDigit = -wireDigit; }}
        wireText = wireDigits[wireDigit] + wireText;
        wireRest = wireRest / 10;
    }}
    if (wireValue < 0) {{ return "-" + wireText; }}
    return wireText;
}}"""


def ts_model_name(modules, owner, exported):
    return exported[8:] if modules[owner][0].get("wireVersion") else exported


def array_count_helper(name):
    # All JS array lengths are exactly representable in binary64.
    return f"""fn {name}(arraySize: Int) -> Float {{
    var countRest = arraySize;
    var countPlace = 1.0;
    var countValue = 0.0;
    while (countRest > 0) {{
        if (countRest % 2 == 1) {{ countValue = countValue + countPlace; }}
        countRest = countRest / 2;
        countPlace = countPlace * 2.0;
    }}
    return countValue;
}}"""


def array_index_helper(name):
    # Call only after proving an integer in [0, array.length). All intermediate
    # values are exact because a JavaScript array has at most 2^32 - 1 entries.
    return f"""fn {name}(indexValue: Float) -> Int {{
    var indexRest = indexValue;
    var indexPlace = 1;
    var indexResult = 0;
    while (indexRest > 0.0) {{
        let indexBit = indexRest % 2.0;
        if (indexBit == 1.0) {{ indexResult = indexResult + indexPlace; }}
        indexRest = (indexRest - indexBit) / 2.0;
        indexPlace = indexPlace * 2;
    }}
    return indexResult;
}}"""


def visible_bound(key, locals_in_block):
    # An inner declaration can hide an array, its index or the index of a parent row.
    if key[0] in ("@integer", "@nonnegative"):
        return key[1] not in locals_in_block
    if key[0] == "@below":
        if key[1] in locals_in_block:
            return False
        key = key[2:]
    return key[0] not in locals_in_block and all(
        not isinstance(part, tuple) or part[0] != "at" or part[1] not in locals_in_block for part in key)


def array_bounds(bounds, test, truth):
    """Minimum known lengths on a single control-flow edge of an immutable draft."""
    op = test[0]
    if op == "!":
        return array_bounds(bounds, test[1], not truth)
    if (truth and op == "&&") or (not truth and op == "||"):
        return array_bounds(array_bounds(bounds, test[1], truth), test[2], truth)
    if op == "integer" and truth:
        return {**bounds, ("@integer", test[1]): True}
    if op not in ("===", "!==", "<", ">", "<=", ">="):
        return bounds
    left, right = test[1:]
    if not truth:
        op = {"===": "!==", "!==": "===", "<": ">=", ">": "<=", "<=": ">", ">=": "<"}[op]
    if left[0] == "literal" or (op == ">" and right[0] == "read" and len(right[1]) == 1):
        left, right = right, left
        op = {"<": ">", ">": "<", "<=": ">=", ">=": "<="}.get(op, op)
    if left[0] != "read":
        return bounds
    if len(left[1]) == 1:
        variable = left[1][0]
        if op == "<" and right[0] == "read" and len(right[1]) > 1 and right[1][-1] == "length":
            return {**bounds, ("@below", variable, *right[1][:-1]): True}
        if right[0] == "literal" and right[2] == "Float":
            value = float(right[1].strip("()"))
            if op in (">=", ">", "===") and value >= 0:
                return {**bounds, ("@nonnegative", variable): True}
        return bounds
    if left[1][-1] != "length" or right[0] != "literal" or right[2] != "Float":
        return bounds
    value = float(right[1].strip("()"))
    if not value.is_integer() or not 0 <= value <= 4294967295:
        return bounds
    minimum = int(value) + 1 if op == ">" else int(value) if op in (">=", "===") else int(op == "!==" and value == 0)
    key = tuple(left[1][:-1])
    return {**bounds, key: max(minimum, bounds.get(key, 0))}


def typescript_function(path, name, signature, modules, bindings, imported, output_names, function_names, decimal, count_name, index_name):
    needed = set()
    _, params, result, value, exported = signature
    calls = []

    def resolve(owner, key):
        if isinstance(key, tuple):
            element = resolve(owner, key[0])
            return [element] if key[1] else element
        if key in TS_TYPES:
            return TS_TYPES[key]
        if key in modules[owner][1]:
            return owner, key
        require(key in bindings[owner], "unresolved type " + key)
        return bindings[owner][key]

    scope = {key: resolve(path, kind) for key, kind in params.items()}

    def render(expr, scope, bounds):
        op = expr[0]
        if op == "literal":
            return expr[1], expr[2]
        if op == "integer":
            _, variable, method = expr
            require("Number" not in scope and all("Number" not in table for table in modules[path][1:]),
                    "Number is shadowed")
            require(scope.get(variable) == "Float", "integer check requires a numeric binding")
            check = f"({variable} % 1.0 == 0.0)"
            if method == "isSafeInteger":
                check = f"({check} && {variable} >= -9007199254740991.0 && {variable} <= 9007199254740991.0)"
            return check, "Bool"
        if op == "call":
            _, line, local, args = expr
            require(local not in scope, ("parameter" if local in params else "local") + " shadows call target " + local)
            owner, target = imported.get(local, (path, local))
            callee = modules[owner][3].get(target)
            require(callee, "unresolved function " + local)
            require(len(args) == len(callee[1]), "argument count mismatch for " + local)
            calls.append(dict(line=line, local=local, name=target, path=owner, targetLine=callee[0]))
            arguments = []
            for arg, expected in zip(args, callee[1].values()):
                text, kind = render(arg, scope, bounds)
                require(kind == resolve(owner, expected), "argument type mismatch for " + local)
                arguments.append(text)
            return output_names[owner, target] + "(" + ", ".join(arguments) + ")", callee[2]
        if op == "read":
            chain = expr[1]
            text = chain[0]
            require(text in scope, "unresolved local " + text)
            kind = scope[text]
            require(kind is not None, "read before initialization of " + text)
            for index, key in enumerate(chain[1:], 1):
                if isinstance(kind, list):
                    if key == "length":
                        require(count_name not in scope, "local shadows the UC array length helper")
                        needed.add("count")
                        text, kind = f"{count_name}(length({text}))", "Float"
                    elif isinstance(key, tuple):
                        mode, offset = key
                        prefix = tuple(chain[:index])
                        if mode == "at":
                            require(scope.get(offset) == "Float", "array index must be a number binding")
                            require(bounds.get(("@integer", offset)), "array index needs an integer check")
                            require(bounds.get(("@nonnegative", offset)), "array index needs a nonnegative check")
                            require(bounds.get(("@below", offset, *prefix)), "array index must be below this array's length")
                            require(index_name not in scope, "local shadows the UC index helper")
                            needed.add("index")
                            text = f"{text}[{index_name}({offset})]"
                        else:
                            require(mode == "end", "index must use the same array's length")
                            require(0 < offset <= bounds.get(prefix, 0), "end offset needs a sufficient length guard")
                            require(len(text) <= 2048, "indexed expression limit")
                            text = f"{text}[length({text}) - {offset}]"
                        kind = kind[0]
                    else:
                        require(isinstance(key, int), "unsupported array property")
                        require(bounds.get(tuple(chain[:index]), 0) > key, "array index needs a length guard")
                        text, kind = f"{text}[{key}]", kind[0]
                else:
                    require(isinstance(kind, tuple) and isinstance(key, str), "expected a model field")
                    owner, model = kind
                    fields = modules[owner][1][model][2]
                    require(key in fields, "unknown field " + key)
                    element, array = fields[key]
                    kind = "@wire-int" if element == "@wire-int" else resolve(owner, element)
                    if array:
                        kind = [kind]
                    text += "." + key
                if kind == "@wire-int":
                    require(index == len(chain) - 1, "expected a model field")
                    require(decimal not in scope, "local shadows the UC wire decimal helper")
                    needed.add("decimal")
                    return f"{decimal}({text})", "String"
            return text, kind
        require(op != "?", "conditional requires a return position")
        left, kind = render(expr[1], scope, bounds)
        if op == "!":
            require(kind == "Bool", "implicit truthiness")
            return f"(!{left})", "Bool"
        right_bounds = array_bounds(bounds, expr[1], op == "&&") if op in ("&&", "||") else bounds
        right, other = render(expr[2], scope, right_bounds)
        require(kind == other and isinstance(kind, str), "coercion or reference comparison")
        if op == "+":
            require(kind == "String", "only text concatenation is supported")
            return f"({left} + {right})", kind
        if op in ("&&", "||"):
            require(kind == "Bool", "implicit truthiness")
        elif op in ("===", "!=="):
            op = op[:2]
        else:
            require(kind == "Float", "only numeric ordering is supported")
        return f"({left} {op} {right})", "Bool"

    def returned(expr, indent, scope, bounds):
        if expr[0] == "?":
            test, kind = render(expr[1], scope, bounds)
            require(kind == "Bool", "implicit truthiness")
            inner = indent + "    "
            yes = returned(expr[2], inner, scope, array_bounds(bounds, expr[1], True))
            no = returned(expr[3], indent, scope, array_bounds(bounds, expr[1], False))
            return f"if ({test}) {{\n{inner}{yes}\n{indent}}}\n{indent}{no}"
        text, kind = render(expr, scope, bounds)
        require(kind == result, "incompatible return type")
        return f"return {text};"

    def block(statements, indent, outer, bounds, root=False):
        scope = outer.copy()
        local_names = set()
        for statement in statements:
            if statement[0] == "const":
                key = statement[1]
                require(key not in local_names and (not root or key not in params), "duplicate local " + key)
                require(key not in function_names, "local conflicts with UC function " + key)
                local_names.add(key)
                # A later declaration hides the outer binding for the entire block.
                scope[key] = None
        bounds = {key: minimum for key, minimum in bounds.items() if visible_bound(key, local_names)}
        lines = []
        finished = False
        for statement in statements:
            require(not finished, "unreachable statement")
            if statement[0] == "const":
                _, key, annotation, expr = statement
                text, kind = render(expr, scope, bounds)
                require(not annotation or resolve(path, annotation) == kind, "local type mismatch for " + key)
                scope[key] = kind
                lines.append(f"{indent}let {key} = {text};")
            elif statement[0] == "return":
                lines.append(indent + returned(statement[1], indent, scope, bounds))
                finished = True
            else:
                _, condition, yes, no = statement
                test, kind = render(condition, scope, bounds)
                require(kind == "Bool", "implicit truthiness")
                lines.append(f"{indent}if ({test}) {{")
                true_bounds = array_bounds(bounds, condition, True)
                false_bounds = array_bounds(bounds, condition, False)
                branch, left_returns = block(yes, indent + "    ", scope, true_bounds)
                lines.extend(branch)
                if no:
                    lines.append(indent + "} else {")
                    branch, right_returns = block(no, indent + "    ", scope, false_bounds)
                    lines.extend(branch)
                    finished = left_returns and right_returns
                    if right_returns:
                        bounds = true_bounds
                if left_returns:
                    bounds = false_bounds
                lines.append(indent + "}")
        return lines, finished

    def uc_type(kind):
        if isinstance(kind, list):
            return f"Array<{uc_type(kind[0])}>"
        return ts_model_name(modules, *kind) if isinstance(kind, tuple) else kind

    args = ", ".join(key + ": " + uc_type(kind) for key, kind in scope.items())
    lines, finished = block(value, "    ", scope, {}, root=True)
    require(finished, "missing return path")
    body = "\n".join(lines)
    prefix = "export " if exported else ""
    return f"{prefix}fn {output_names[path, name]}({args}) -> {result} {{\n{body}\n}}", calls, needed


def typescript_models(modules, files):
    inventory = {item["path"] for item in files}
    dependents, rejected, bindings, imported = {}, {}, {}, {}
    for path, (item, records, imports, functions) in sorted(modules.items()):
        links = []
        bindings[path] = {}
        imported[path] = {}
        for local, (line, specifier, exported, is_type) in imports.items():
            target = typescript_target(path, specifier, inventory)
            if target == path or target not in modules:
                rejected[path] = f"L{line} missing, ambiguous or unsupported module for {local}"
                break
            if not is_type:
                function = modules[target][3].get(exported)
                if not function or not function[4]:
                    rejected[path] = f"L{line} missing exported function {exported}"
                    break
                imported[path][local] = (target, exported)
                dependents.setdefault(target, []).append((path, line, local))
                continue
            target_records = modules[target][1]
            if exported not in target_records:
                rejected[path] = f"L{line} missing exported type {exported}"
                break
            bindings[path][local] = (target, exported)
            dependents.setdefault(target, []).append((path, line, local))
            link = dict(line=line, local=local, name=exported, path=target, targetLine=target_records[exported][0])
            if modules[target][0].get("wireVersion"):
                link["ucName"] = ts_model_name(modules, target, exported)
            links.append(link)
        if links and path not in rejected:
            item["typeImports"] = links

    # Propagate failures to importers without recursion. Valid cycles between
    # modules can exist even when the actual UC model graph is acyclic.
    pending = list(rejected)
    while pending:
        for path, line, local in dependents.get(pending.pop(), []):
            if path not in rejected:
                kind = "function" if local in imported[path] else "type"
                rejected[path] = f"L{line} imported {kind} {local} stays native"
                pending.append(path)

    # UC has a single namespace in the combined draft. Keep public names
    # stable, but disambiguate module-private helpers shared by several files.
    counts = Counter(name for path in modules if path not in rejected for name in modules[path][3])
    occupied = set(counts)
    for path, (_, records, _, functions) in modules.items():
        occupied.update(ts_model_name(modules, path, key) for key in records)
        for signature in functions.values():
            occupied.update(signature[1])
    output_names = {}
    for path in sorted(modules):
        if path in rejected:
            continue
        for name, signature in modules[path][3].items():
            output = name
            if not signature[4] and counts[name] > 1:
                suffix = hashlib.sha256(path.encode()).hexdigest()[:10]
                output = f"ts_{suffix}_{name}"
                while output in occupied:
                    output += "_"
                occupied.add(output)
            output_names[path, name] = output

    function_names = set(output_names.values())
    decimal = "ucWireDecimal"
    while decimal in occupied or decimal in function_names:
        decimal += "_"
    count_name = "ucArrayCount"
    while count_name in occupied or count_name in function_names:
        count_name += "_"
    index_name = "ucArrayIndex"
    while index_name in occupied or index_name in function_names:
        index_name += "_"
    models, candidates = [], {}
    for path, (item, records, imports, functions) in sorted(modules.items()):
        if path in rejected:
            item["reason"] = rejected[path]
            item.pop("typeImports", None)
            continue
        symbols = []
        for exported, (line, kind, fields) in records.items():
            name = ts_model_name(modules, path, exported)
            body = []
            for key, (element, array) in fields.items():
                if element in imports:
                    mapped = ts_model_name(modules, *bindings[path][element])
                elif element == "@wire-int":
                    mapped = "Int"
                elif element in TS_TYPES:
                    mapped = TS_TYPES[element]
                else:
                    mapped = ts_model_name(modules, path, element)
                body.append(f"    {key}: " + (f"Array<{mapped}>" if array else mapped))
            models.append("model " + name + " {\n" + "\n".join(body) + "\n}")
            symbols.append(dict(kind=kind, name=name, line=line, fields=list(fields)))
        if records:
            item.update(status="schema-candidate",
                        schemaNote=("UC wire models v1. Restored model names and signed integer fields. Review before importing."
                                    if item.get("wireVersion") else
                                    "Structural draft only. UC values are immutable and numbers must be finite."))
        for name, signature in functions.items():
            symbol = dict(kind="function", name=name, line=signature[0])
            symbols.append(symbol)
            try:
                code, calls, needed = typescript_function(path, name, signature, modules, bindings, imported[path], output_names, function_names, decimal, count_name, index_name)
                candidates[path, name] = (item, symbol, code, calls, needed)
            except NativeOnly as exc:
                symbol["conversion"] = str(exc)
        if symbols:
            item["symbols"] = sorted(symbols, key=lambda symbol: symbol["line"])
    # Emit a caller only after all of its dependencies have been converted.
    # A rejected callee cannot accidentally bind to a same-named UC function.
    converted = {}
    helpers = {}
    for _ in range(32):
        ready = [key for key, (_, _, _, calls, _) in candidates.items()
                 if all((c["path"], c["name"]) not in candidates for c in calls)]
        if not ready:
            break
        for key in ready:
            item, symbol, code, calls, needed = candidates.pop(key)
            missing = next((c for c in calls if (c["path"], c["name"]) not in converted), None)
            if missing:
                symbol["conversion"] = "callee stays native: " + missing["local"]
                continue
            if "decimal" in needed:
                helpers["decimal"] = wire_decimal_helper(decimal)
            if "count" in needed:
                helpers["count"] = array_count_helper(count_name)
            if "index" in needed:
                helpers["index"] = array_index_helper(index_name)
            converted[key] = code
            symbol.update(conversion="function-candidate", calls=calls, ucName=output_names[key])
            item["functionNote"] = "Use plain immutable data, finite numbers and well-formed Unicode strings. Arrays must be dense and match their declared element types."
            if item["status"] == "native":
                item["status"] = "function-candidate"
    for _, symbol, _, _, _ in candidates.values():
        symbol["conversion"] = "recursive or deep call chain"
    return models, list(converted.values()), list(helpers.values())


def scan(root):
    files, models, duplicates, frameworks = [], [], {}, set()
    records, modules = [], {}
    remaining = 16 * 1024 * 1024
    dependency_budget = [10000]
    metadata_remaining = 4 * 1024 * 1024
    ts_modules = {}
    import_budget = 4096
    wire_remaining = 4 * 1024 * 1024
    ts_remaining = 16 * 1024 * 1024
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
                else:
                    name = path.name.lower()
                    if name.endswith(".ts"):
                        item["language"] = "TypeScript"
                    elif name == "package.json":
                        item["language"] = "npm"
                    elif name == "pyproject.toml":
                        item["language"] = "TOML"
                    elif re.fullmatch(r"requirements(?:[-_.][a-z0-9_.-]+)?\.txt", name):
                        item["language"] = "Requirements"
                    elif path.suffix.lower() == ".py":
                        item["language"] = "Python"
                    else:
                        item.update(status="native", language=LANGUAGES.get(path.suffix.lower(), "Other"))
                        continue
                    if meta.st_size > 1024 * 1024:
                        item["reason"] = "size"
                        continue
                    if name.endswith(".d.ts"):
                        item["status"] = "native"
                        if meta.st_size > wire_remaining:
                            item["reason"] = "UC declaration budget"
                            continue
                        wire_remaining -= meta.st_size
                    elif item["language"] == "TypeScript":
                        if meta.st_size > ts_remaining:
                            item["reason"] = "TypeScript budget"
                            continue
                        ts_remaining -= meta.st_size
                    elif item["language"] != "Python":
                        if meta.st_size > metadata_remaining:
                            item["reason"] = "metadata budget"
                            continue
                        metadata_remaining -= meta.st_size
                    with path.open("rb") as stream:
                        data = stream.read(1024 * 1024 + 1)
                    if item["language"] == "Python":
                        remaining -= len(data)
                    if remaining < 0 or len(data) != meta.st_size:
                        raise ValueError("size limit or source changed")
                    source = data.decode("utf-8-sig")
                    if item["language"] == "TypeScript":
                        item["status"] = "native"
                        try:
                            if name.endswith(".d.ts"):
                                require(source.startswith("// UC wire models"), "Ambient declarations stay native")
                                ts_modules[item["path"]] = (item, wire_models(source, item), {}, {})
                                continue
                            declarations_ts, imports_ts, functions_ts = TypeScriptSchema(source).parse()
                            require(len(imports_ts) <= import_budget, "TypeScript import limit")
                            import_budget -= len(imports_ts)
                            ts_modules[item["path"]] = (item, declarations_ts, imports_ts, functions_ts)
                        except NativeOnly as exc:
                            item["reason"] = str(exc)
                        continue
                    if item["language"] != "Python":
                        inspect = inspect_node_manifest if item["language"] == "npm" else inspect_dependencies
                        inspect(source, item, dependency_budget)
                        continue
                    schemas, logic, bindings = inspect_module(source, item, duplicates, frameworks)
                    models.extend(schemas)
                    records.extend(logic)
                    modules[item["path"]] = bindings
            except (UnicodeError, SyntaxError, RecursionError, OSError) as exc:
                item.update(status="skipped", reason=type(exc).__name__)
    ts_models, ts_functions, ts_helpers = typescript_models(ts_modules, files)
    models.extend(ts_models)
    match_workspaces(files)
    functions, helpers = convert_functions(records, modules, files)
    functions.extend(ts_functions)
    helpers.extend(ts_helpers)
    return dict(version=1, helpers=helpers, files=sorted(files, key=lambda x: x["path"]),
                frameworkHints=sorted(frameworks), models=sorted(models), functions=sorted(functions),
                matchingFunctions=[sorted(group, key=lambda x: (x["path"], x["line"]))
                                   for _, group in sorted(duplicates.items()) if len(group) > 1])


if sys.version_info < (3, 9):
    sys.exit(2)
print(json.dumps(scan(Path(sys.argv[1])), ensure_ascii=True))
