# Inspect an existing project

For the graphical workflow, use [New project → Import Python or TypeScript…](../apps/uc-studio/README.md#import-python-or-typescript-in-studio) in Studio.

## Command line

Run the CLI on a stable copy of your project. Choose a trusted Python 3.9+ executable outside the project. The command starts that interpreter explicitly in isolated mode with site initialization and bytecode writing disabled. It parses Python source with the standard library AST and scans TypeScript model declarations and typed functions with a small built-in parser. It never imports project modules, installs dependencies or runs a build.

```powershell
$python = (Get-Command python.exe).Source
uc migrate ./existing-app --python $python
uc migrate ./existing-app --python $python --models
```

The first command prints a JSON report. Review the file list and skipped entries before relying on its coverage. Paths are relative to the selected root. The report can contain private paths, identifiers and URL patterns. Review it before sharing.

- `files` lists directories, file languages inferred from extensions, and per-file analysis. Python entries include static import names, top-level functions, classes, annotated fields, methods and route hints. Supported TypeScript records include their names, declaration lines and ordered fields. Other files stay in the inventory as native references.
- `frameworkHints` reports imports of Flask, FastAPI, Starlette or Django. Route hints describe decorators such as `@app.get("/items")`. They cannot establish runtime registration, prefixes, permissions or resolved dependency versions.
- `matchingFunctions` groups identical Python function syntax trees, ignoring source positions and comments. Identical functions can still use different global bindings.
- `models` contains a UC declaration fragment or null. A schema candidate is a structural mapping only. Review value ranges, immutability and serialization before adopting it. If the combined schema fails validation, inspect `diagnostics` for target and candidate line information. No partial schema is emitted.

## Declared dependencies

Select a requirements file, `pyproject.toml` or `package.json` in Studio to see the declarations in that file. The overview counts declarations, so a package listed in two files counts twice. Imports and framework hints remain separate. The scanner does not resolve installed versions, follow includes, evaluate environment markers or access package indexes.

- `requirements.txt` and variants such as `requirements-dev.txt` report one-line package names, extras, common numeric version constraints and source line numbers.
- With Python 3.11 or later, the interpreter's standard TOML reader also checks `project.dependencies`, `project.optional-dependencies` and `dependency-groups`. Earlier interpreters keep the file in the inventory with a review note.
- Each recognized file has a `dependencies` list. For example, `httpx[http2]>=0.27 ; python_version >= "3.10"` records the package name, extra, constraint and a conditional flag. The marker text is omitted. A named direct reference written as `name @ URL` records only the declaration metadata and a direct-reference flag.
- Check `unparsedDependencies` and `dependencyNotes` for unsupported lines, options, includes, malformed tables and review limits. Tool-specific settings, lockfiles, build requirements and transitive dependencies need separate review. An empty list does not prove that the project has no dependencies.

The parser accepts a bounded subset of package syntax. It reads at most 1 MiB per manifest and 4 MiB of manifest data per scan, with at most 1,000 recognized declarations per file and 10,000 overall. Check skipped files as well as manifest notes before sharing the report.

### JavaScript and TypeScript packages

In a mixed project, select each `package.json` to see the package name and declared runtime, development, peer and optional dependencies. Simple numeric ranges are shown as written. Direct references are flagged without displaying the source location. Other specifications such as distribution tags and aliases are marked for review. The scanner omits scripts, ignores `node_modules` and never runs a package manager.

For example, if `web/package.json` declares `"@demo/shared": "workspace:*"` and exactly one other scanned package has that name, its path appears as a name match. Check the actual workspace configuration before relying on it. The scanner does not expand workspace globs, check version compatibility or consult lockfiles. Ambiguous names, malformed manifests and duplicate JSON keys are flagged for review.

The overview separates frameworks inferred from Python imports from those suggested by npm declarations such as React, Angular, Vue, Express and Tauri. A declared package may be unused. JavaScript stays native. Checked TypeScript records and functions can join Python declarations in the same UC draft.

## TypeScript models

Use `uc migrate ./existing-app --python $python --models` or select **Models only** in Studio. The analyzer needs a trusted Python installation even for a TypeScript-only project. No Node installation or package install is required for analysis.

For example, save this as `models.ts` in the input folder.

```ts
export interface Catalog {
  readonly items: ReadonlyArray<Product>
  current: Product
}

export type Product = {
  name: string
  available: boolean
  prices: number[]
}
```

The draft contains two UC models. Property order becomes constructor order. Required fields can refer to other records in the same file, including later declarations. Both mutable and readonly properties become immutable UC values.

| TypeScript | UC | Review |
| --- | --- | --- |
| `string` | `String` | Check for unpaired surrogates. |
| `boolean` | `Bool` | Both Boolean values are supported. |
| `number` | `Float` | Only finite values are representable. Integer identifiers need manual review. |
| `T[]`, `readonly T[]`, `Array<T>`, `ReadonlyArray<T>` | `Array<T>` | One dimension of a supported element type. |

The scanner accepts complete `.ts` modules containing exported interfaces, object type aliases, supported named imports and [typed functions](#typescript-functions). Comments and simple quoted property names are allowed. Unsupported imports, optional properties, unions, methods, inheritance, generic declarations, unresolved model names and top-level executable statements keep the entire file native. Select the file to inspect its review reason. The scanner separately recognizes [versioned UC model exports](typescript-models.md#bring-models-back-into-uc) in `.d.ts` files. Other ambient declarations and JSX files remain native.

This is a structural conversion. Validate the original with its own TypeScript toolchain. The scanner does not load tsconfig, check declaration merging across modules or preserve structural assignability. UC checks the combined draft for all three targets. Conflicting model names and cyclic fields can stop draft emission. The TypeScript scan reads at most 1 MiB per file and 16 MiB overall, with 32,768 tokens per file and 4,096 named type imports per scan.

### Relative type imports

Keep related records in separate files with named type-only imports. For example, put the previous declarations in `models.ts` and add a sibling `page.ts`.

```ts
import type { Product as Entry } from "./models"
export interface Page {
  featured: Entry
  entries: ReadonlyArray<Entry>
}
```

The UC draft uses `Product` and `Array<Product>`. The alias is local to the importing module. In Studio, select `page.ts` and look under **Type imports** for the declaration path and line. The JSON report exposes the same links in `files[].typeImports`. The form `import { type Product } from "./models"` is also supported.

The scanner matches relative paths only within the scanned inventory. Use exact casing and simple path segments. An extensionless path can match a single `.ts` file, a [versioned UC model declaration](typescript-models.md#import-a-typescript-consumer) or the corresponding `index.ts` or `index.d.ts` in a directory. Explicit `.ts` and UC `.d.ts` paths are accepted. A `.js` suffix can refer to the corresponding `.ts` or UC `.d.ts` file when the match is unique and no JavaScript file competes. A missing or ambiguous target, an unsupported declaration or a missing export keeps the importing module and its dependents native. Other checked modules remain eligible.

Package names, tsconfig path aliases, default and namespace imports, re-exports and runtime bindings other than named functions need manual review. The scanner never opens a path supplied by an import. A cycle of module references is allowed when the resulting model fields are acyclic. UC model names must still be unique across the combined draft.

## TypeScript functions

Choose **Models + functions** or **Functions** in Studio, or request `uc migrate ./existing-app --python $python --source`. The scanner reads the source without executing it. For example, alongside the earlier `models.ts` file, create `labels.ts` with these declarations.

```ts
import type { Product as Entry } from "./models"

export function display(item: Entry, prefix: string): string {
  return item.available ? prefix + ": " + item.name : "hidden"
}

export function eligible(n: number): boolean {
  return n > -1 && n <= 20 || n === 99
}
```

The importer also accepts named `const` arrow functions. Use a single expression or a [block with local constants and returns](#local-constants-and-early-returns).

```ts
const above = (x: number): boolean => x > 0
export const grade = (n: number): string =>
    (above(n) ? n > 10 ? "high" : "low" : n === 0 ? "zero" : "negative")
```

All parameters and the scalar return type must be explicit. Keep `=>` on the same line as the result type. Separate declarations with a semicolon or a line break. Mutable bindings, callbacks and inferred results stay native. Only direct calls after module initialization are covered.

Parameters may be scalars, records or arrays of either. A return can read nested fields, concatenate strings, use Boolean operators, compare numbers, use strict scalar equality or choose between results with nested conditionals. Each condition must be Boolean and each branch must return the declared scalar type. Conditional expressions inside arguments or operands stay native. The importer resolves aliases in the module that owns each field. It preserves grouping and short-circuit evaluation. Keep the expression on the same line as the return keyword or open a parenthesis there.

Use plain data with immutable fields, finite numbers and well-formed Unicode. Getters, proxies and other observable property access are outside the mapping. The importer rejects implicit conversions, object identity, string ordering, numeric addition, unguarded index reads and incompatible returns. These checks report a reason against the function. Unsupported syntax such as method calls, loops, default arguments, escaped string literals or an untyped function keeps the whole module native. The expression limit is 64 nodes per function, with a nesting limit of 32 and at most 16 names per field chain.

Use the TypeScript compiler to check the original program separately. UC validates the combined draft for Python, JavaScript and Rust. Review the result before adopting it.

### Local constants and early returns

Both function declarations and named arrows can use a block. This example returns early for a hidden item and computes its label only when needed.

```ts
export function caption(name: string, score: number): string {
  if (score <= 0) return "hidden"
  const label = "[" + name + "]"
  const featured: boolean = score > 10
  if (featured) {
    const prefix = "Top "
    return prefix + label
  }
  return label
}
```

Local `const` declarations become immutable UC `let` bindings. The importer can infer a scalar or record type from the initializer. An explicit annotation must match it. Inner blocks may reuse an outer local name. A read before initialization, even when an outer value has the same name, keeps the function native. Choose local names distinct from generated UC function names.

Each `if` condition must be Boolean. Braces are optional around a single return or nested `if`. An `else if` chain and an early return followed by a fallback are both supported. All paths must return, with no statements after a guaranteed return. The 16-level statement limit includes the final return. A return inside 15 nested if statements fits. Assignments, mutable declarations and standalone calls keep the module native.

### Checked array access

Typed functions can take arrays of scalars or records using `T[]`, `readonly T[]`, `Array<T>` or `ReadonlyArray<T>`. Treat these as dense, immutable arrays. The scanner can follow array fields, local constants and arguments to supported functions. Function returns remain scalar.

```ts
export interface Row { tags: string[] }
export interface Page { rows: ReadonlyArray<Row> }

export function firstTag(page: Page): string {
  const rows = page.rows;
  if (rows.length === 0) return "No rows";
  return rows[0].tags.length > 0 ? rows[0].tags[0] : "No tags";
}
```

Every literal index requires a prior comparison between the same array's `.length` and a whole number. Check each nested array separately. The scanner follows early returns, Boolean negation, branches, ternaries and the right side of `&&` and `||`. A new local binding needs its own check. Checking `rows.length > 0` permits `rows[0]` but leaves `rows[1]` unproven.

A missing proof keeps that function native. General index arithmetic and array methods are outside the supported syntax and can keep the whole module native. Sparse arrays, mutation, custom accessors and identity comparisons have no mapping. String length is excluded because JavaScript counts UTF-16 code units.

The generated helper converts an array length to UC `Float` to preserve TypeScript's `number` type. JavaScript array lengths fit exactly. Reading an integer element of a UC wire model uses decimal text, as in the original declaration.

#### Variable indices and offsets from the end

```ts
export function pick(items: readonly string[], i: number): string {
  if (!Number.isInteger(i) || i < 0 || i >= items.length) return "missing";
  return items[i];
}

export function last(items: string[]): string {
  return items.length > 0 ? items[items.length - 1] : "empty";
}
```

For `items[i]`, use a numeric parameter or immutable local. The path to the read must establish that `i` is an integer, is nonnegative and is strictly less than `items.length`. Use the standard `Number.isInteger(i)` or `Number.isSafeInteger(i)` with a simple name. The scanner follows the comparisons in either operand order. A check on another array or a variable hidden by a new local cannot justify the read. The draft converts the checked number to an integer only where it is used as an index. As elsewhere in the importer, all numbers must be finite.

For `items[items.length - k]`, write a positive whole number literal for `k`. Check that the same array has at least that many entries. For example, `items.length >= 2` permits `items[items.length - 2]`. Index expressions involving arbitrary arithmetic, calls or computed object properties remain unsupported.

### Calls between TypeScript functions

A direct call can target a typed function in the same module or a named function exported from another scanned module. For example, save this as `rules.ts`.

```ts
function aboveZero(value: number): boolean {
  return value > 0
}

export function allowed(value: number, floor: number): boolean {
  return aboveZero(value) && value >= floor
}
```

A sibling `display.ts` can use a local alias.

```ts
import { allowed as accept } from "./rules.ts"

export function describe(score: number): string {
  return accept(score, 2.5) ? "visible" : "hidden"
}
```

Select `display.ts` in Studio to see the call site and the declaration in `rules.ts`. The converted call uses `allowed`. The helper `aboveZero` remains private. When multiple modules define a private helper with the same name, Studio shows the generated UC name. Conflicting public names still need review.

The importer checks argument count, scalar types and the defining module of each model. Type-only bindings cannot be called. Missing exports keep the importing module native. A rejected function also excludes its callers, while independent functions can still convert. Recursive calls, chains deeper than 32 conversion rounds, dynamic targets and calls through a shadowing parameter remain native.

The scanner uses the [relative path rules](#relative-type-imports) above. The original runtime may require explicit file extensions. In the direct Node comparison, even an inline type import required the source file extension. Check the original under your project's TypeScript configuration.

## Try a schema

Put this in a separate Python module in the inspected directory.

```python
from dataclasses import dataclass

@dataclass(frozen=True)
class Product:
    name: str
    price: float
    tags: list[str]
```

The second command prints the checked declarations alone. Copy the reviewed fragment into a UC source, then check your actual project. The temporary main function used for validation is omitted.

```uc
model Product {
    name: String
    price: Float
    tags: Array<String>
}
```

A module must contain a direct dataclass import followed by plain frozen dataclasses. A module docstring and future import may precede the import. Supported annotations are str, bool, int, float, same-module class names and a single list layer. Defaults, inheritance, custom methods, additional imports and mixed application logic exclude the module from model conversion. The scanner preserves the original files. Use [reverse preview](../REVERSE_COMPILATION_SPEC.md) separately for tracked UC-generated outputs.

## Import typed functions

Use `uc migrate ./existing-app --python $python --source` to print the combined UC draft. The JSON report lists the number of function candidates in `functionCount` and stores the checked draft in `source`. Each top-level function symbol has a `conversion` field that identifies a candidate or explains why it stays native. When names collide or UC validation fails, the combined draft is withheld. A separately validated `--models` draft remains available when only functions conflict.

For example, put this function in `rules.py`.

```python
def decision(name: str, score: int, muted: bool) -> str:
    allowed: bool = score >= -1 and not muted
    if allowed or name == "admin":
        return "ok: " + name
    return "wait"
```

Choose the draft containing functions in Studio. In the new project's `src/main.uc`, call the exported function with a project-relative import.

```uc
import "src/imported.uc";
fn main() {
    print(decision("Ada", -1, false));
}
```

The function prints `ok: Ada` when you run the generated program. The importer does not run the inspected Python code.

The converter accepts plain synchronous functions with explicit scalar or scalar-list parameter and result annotations. Use positional UC arguments with the declared types, signed 64-bit integers, finite floats and Unicode scalar strings. Supported logic includes scalar locals, Boolean conditions and short-circuit operations, comparisons of matching types, string concatenation and explicit returns. Every path through the function must return a value.

Decorators, unresolved calls, external value bindings, defaults, object mutation, unchecked arithmetic, implicit truthiness, complex comparison chains and other unsupported constructs leave the whole function native. Python type annotations are treated as a contract. Check original call sites for coercions, subclasses and values outside the UC domain. The scanner extracts definitions from syntax and does not resolve runtime module rebinding, module initialization or runtime dispatch. Function candidates can come from mixed modules. Dataclass conversion retains its separate module restrictions.

### Local variables and branches

A scalar variable may be updated without changing its type. The importer accepts direct assignment and supported compound operations on a single name. It uses the same range checks as for an ordinary expression. For example, the following function limits the count before calculating the price.

```python
def invoice(n: int, sale: bool) -> int:
    if n < 0:
        n = 0
    elif n > 100:
        n = 100
    price = n * 4
    if sale:
        price -= n
    price += 2
    return price
```

UC parameters are immutable. When Python reassigns a parameter, the draft gives the incoming parameter a distinct name and copies it into a mutable local. Other top-level locals use `let` for one assignment or `var` for repeated writes.

A Python variable first assigned inside a conditional can remain visible after that conditional. The importer reserves a UC variable at function scope for it. UC requires an initializer, but the importer still checks every read against Python's assignments. A value set on only one branch cannot be used after the branch unless the other path returns first. The range after a conditional covers all paths that can reach the next statement. Assigning a new value replaces any earlier bounds.

A conditional return such as `return price if sale else 0` becomes an explicit UC branch. Missing returns, type changes, tuple unpacking, field and index writes, and changes to globals or nonlocals keep the function native.

### Lists and loops

Use `list[int]`, `list[float]`, `list[str]` or `list[bool]` for parameters and results. The draft uses immutable UC arrays. A nonempty list literal must contain one scalar type. Empty lists require type context such as a return annotation, a declared local or a typed function argument. The unshadowed Python builtin `len` maps to UC `length` for strings and lists. The mapping assumes ordinary Python values, no subclasses with custom behavior, and lengths that fit signed 64-bit integers.

```python
def positives(values: list[int]) -> int:
    count = 0
    for value in values:
        if value <= 0:
            continue
        count += 1
    return count
```

The converter handles direct iteration over lists and Unicode strings, Boolean `while` conditions, nested loops, early returns, `break` and `continue`. It evaluates the iterable once. If a Python loop target already has a value, a temporary UC iterator updates the target on each iteration. An empty input preserves the old value. A variable first assigned inside a loop cannot be read after it without another assignment, because the loop might run zero times.

Numeric locals updated by a loop generally start each iteration with the full range of their type. Guards can narrow this range. A zero-based integer counter with one possible `+= 1` per item is bounded by the input length. This exception excludes updates inside nested loops. The conversion does not prove termination.

To collect results, initialize a local list once at function scope. Annotate an empty list so the importer knows the element type.

```python
def positive(values: list[int]) -> list[int]:
    out: list[int] = []
    for value in values:
        if value > 0:
            out.append(value)
    return out
```

The draft uses `out = arrayAppend(out, value);`. The receiver must start as a fresh scalar list literal. Direct returns, indexing and built-in `len` reads are allowed. Passing the list to another function, assigning an alias or iterating over it prevents conversion. Repeated copies can make large loops slower.

Loop `else` clauses, nested lists, other list mutation and indirect calls remain native. A caller relying on Python list identity or aliasing needs manual review.

### List comprehensions

Use a list comprehension directly as the value of a local assignment or a return statement. Each loop can read a scalar list, a string or a checked `range`. The output must contain a single scalar type.

```python
def squares(values: list[int]) -> list[int]:
    return [x * x for x in values if x >= 0 if x < 100]

def pairs(text: str) -> list[str]:
    return [a + b for a in text if a != "!" for b in text if a != b]
```

The draft builds a fresh array with `arrayAppend`. Loops run from left to right. Each filter must produce a Boolean and runs before the next filter, inner loop or result expression. The two guards in `squares` keep the multiplication within signed 64-bit bounds. In `pairs`, the first filter excludes `!` only from the first position.

An iterator can reuse an outer name without changing its value after the comprehension. Its own iterable sees the previous binding. Asynchronous iteration, unpacking, nested list results, standalone generators and comprehensions passed to arbitrary functions stay native. Building a large result by repeated appends can take quadratic time.

### Checking Boolean sequences

The importer recognizes the unshadowed Python built-ins `any` and `all` in a return, assignment, `if` or `while` condition, optionally preceded by `not`. The argument must be a Boolean list, a Boolean list comprehension or a generator expression yielding Booleans.

```python
def contains_a(words: list[str]) -> bool:
    return any(word[0] == "a" for word in words if len(word) > 0)

def valid(text: str) -> bool:
    return all(c != "!" for c in text)
```

A generator stops at the first true result for `any` or the first false result for `all`, even across nested loops. Empty input yields false for `any` and true for `all`. A list comprehension inside brackets evaluates every item before the check starts. This difference matters when later items can raise an indexing error. A `while` condition evaluates the sequence again after each iteration, including after `continue`.

Implicit truth tests on numbers or strings, calls inside larger Boolean expressions and generators stored for later iteration stay native.

### Ranges and indexing

Use the unshadowed Python builtin `range` directly in a `for` loop with one, two or three signed 64-bit integer arguments. The step must be provably positive or provably negative. The stop value is exclusive. For example, this function reads Unicode characters in reverse order.

```python
def reverse_order(text: str) -> str:
    out = ""
    for i in range(len(text) - 1, -1, -1):
        out += text[i]
    return out
```

The draft evaluates the range arguments once, in order, and uses a UC `while` loop without materializing the sequence. Each iteration saves the current item before advancing the cursor. A `continue` therefore cannot repeat an item. If the next mathematical cursor would exceed the integer range, the loop uses the exclusive stop as its terminal cursor. Empty ranges retain a previously assigned target. The one-increment counter rule applies only when the maximum possible number of iterations fits UC Int.

Lists and strings accept integer reads such as `values[i]` and `text[-1]`. A proven nonnegative index uses UC indexing directly. For a possibly negative index the draft includes a private helper per required sequence type. It evaluates the receiver and index once, adds the sequence length only to negative offsets and uses the ordinary UC bounds check. Both an index beyond the end and a negative index before the beginning trap. Python exception handling is outside this mapping. The JSON report counts these generated helpers separately in `helperCount`. They are not imported Python functions.

Slices, index writes, calls through a shadowed builtin, standalone range objects and steps that might be zero still require manual review.

### Calls between Python functions

The scanner can keep direct calls between checked functions, including forward references. For example, put the following helper in `limits.py` at the root of the folder you inspect.

```python
def clamp(n: int) -> int:
    if n < 0:
        return 0
    if n > 100:
        return 100
    return n
```

In a sibling file, `billing.py`, use an explicit import.

```python
from limits import clamp as bound

def charge(n: int) -> int:
    return bound(n) * 2
```

The draft calls `clamp(n)` using the definition's name. Every return path of `clamp` produces a value between 0 and 100. The multiplication therefore fits in UC Int. In Studio, select `billing.py` in the inventory to see the original call line and the definition in `limits.py`. The JSON report includes the same information under `symbols[].calls`.

The resolver accepts direct calls in the same file, named imports and module-qualified calls such as `import limits as rules` followed by `rules.clamp(n)`. For absolute imports, both files must be at the scan root. Inside a package, use a single-level sibling import such as `from .limits import clamp`. Only top-level functions with matching positional arguments and convertible bodies are eligible. Dependencies are checked before callers, for up to 32 levels. All converted declarations share one UC namespace. Duplicate output names stop the combined export.

Use a stable source tree where the scanned sibling really is the module selected by Python. The scanner never loads project modules and cannot inspect runtime import hooks, monkey patches or the active environment's module search order. It discards the binding table for files with wildcard imports or top-level statements other than imports, function definitions and string literals. Ambiguous bindings, locally shadowed callees, dynamic calls, recursive chains, keyword arguments, re-exports and calls to unchecked dependencies keep the caller native. Independent functions can still be imported.

### Checked integer calculations

Python integers can exceed UC's signed 64-bit range. The importer tracks the lowest and highest possible value at each integer operation. It accepts addition, subtraction, multiplication and unary negation when every intermediate result fits. A later subtraction cannot cancel an earlier overflow.

```python
def total(count: int, price: int) -> int:
    if count < 0 or count > 100 or price < 0 or price > 10000:
        return -1
    subtotal = count * price
    return subtotal + subtotal // 5
```

The early return limits the product to 0 through 1,000,000. The final result is at most 1,200,000. Without these guards, the function stays native. The inventory shows the reason under the function name.

Conditions may compare variables with integer literals in either order. The analysis uses both sides of branches, early returns, negation, and the evaluation order of `and` and `or`. In chained comparisons such as `0 <= count <= 100`, each middle operand must be a simple name. Python floor division and remainder map to UC integer division and remainder only for nonnegative dividends and strictly positive divisors. True division of two integers and operations with uncertain bounds require manual review. Bounds are conservative. For example, the importer does not infer that two uses of the same unbounded parameter in `n - n` cancel.

### Checked floating-point calculations

The importer accepts finite Python float literals, negation, addition, subtraction, multiplication and true division on binary64 values. The declared type matters. A Python parameter annotated as `float` must receive a finite float at runtime for this mapping to apply. A signed 64-bit integer literal beside a float can be promoted when converting it to binary64 preserves its exact value. Integer variables are not promoted.

```python
def amount(price: float, rate: float) -> float:
    if price < 0 or price > 1000000 or rate < -1.0 or rate > 2:
        return -0.0
    tax = price * rate
    return price + tax
```

The guards bound each operand before multiplication. The preview retains the separate multiplication and addition, including the rounding after each operation. Strict inequalities use the adjacent representable float. Underflow into subnormal values and signed zero is allowed.

Each operation must have finite results throughout the inferred input ranges. A divisor's range must exclude both signs of zero. For example, a guard of `d > 0.0` alone does not make `1.0 / d` safe because very small positive values can cause overflow. Float remainder, floor division, non-finite constants and calculations whose safety cannot be established stay native.

## Limits

The scan skips dot-prefixed entries, links below the root, special files, common build and dependency directories, and directories beyond depth 32. Python files must be UTF-8 and at most 1 MiB. A scan exceeding 10,000 entries or 16 MiB of Python input fails. Combined draft review is limited to 128 declarations and 128 KiB. Syntax errors and unreadable files appear as skipped entries. These bounds do not provide a sandbox for hostile input. Use a trusted interpreter and a stable local snapshot.
