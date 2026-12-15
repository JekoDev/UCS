# Unified Code (UC) Language Specification — v0.1 Baseline through v0.19 Array Append

Status: working language specification, 15 December 2026
This specification retains the v0.1 baseline and defines the implemented v0.2 Float, v0.3 immutable-array, v0.4 Unicode string-length, v0.5 Unicode string-indexing, v0.6 array-iteration, v0.7 loop control, v0.8 string iteration, v0.9 assertions, v0.10 array equality, v0.11 API routes, v0.12 models, v0.13 model arrays, v0.14 model equality, v0.15 model responses, v0.16 JSON requests, v0.17 database reads, v0.18 database writes and v0.19 array append. It is not a complete specification of every feature in the product request. A feature absent from this document is unsupported until a later version defines its syntax and semantics.

## Direct execution

[uc run](docs/direct-run.md) evaluates the same target-filtered typed program as the test and debug tools. Arguments evaluate once from left to right. Logical operators short-circuit. Every function call has a separate local frame. Arrays and model records are immutable and compare structurally. String indexing and iteration use Unicode scalars. Numeric checks and output follow this specification. Interpreter resource limits and unavailable database adapters are explicit execution failures.

## 1. Design goals

The initial UC subset must be easy to read, statically checkable, deterministic, and small enough to implement with precise diagnostics. The compiler rejects unsupported syntax and semantics; it must not guess a translation. Generated Python, JavaScript, and Rust source remain ordinary editable target-language files and do not require a separate UC runtime installation.

The language is not intended to resemble any single existing language. Syntax below is a starting point for the v0.1 grammar and may change before the first tagged release.

## 2. Source files and lexical rules

- Source text is UTF-8. Invalid UTF-8 is a load error.
- v0.1 identifiers use ASCII letters or underscore first, followed by ASCII letters, digits, or underscore. Identifiers are case-sensitive.
- Whitespace separates tokens and is otherwise insignificant.
- LF, CRLF, and lone CR line endings each count as one logical line break in diagnostic positions.
- Line comments begin with // and continue through the line.
- Block comments use /* and */ and do not nest. Unterminated block comments are errors.
- Documentation comments use the same comments and have no semantic effect in v0.1.
- Decimal integer literals contain one or more digits. A sign is a unary operator, not part of the literal token. Hexadecimal, binary, and digit separators are not included.
- Float literals use digits followed by a decimal point and digits, optionally followed by an exponent, or digits followed by an exponent. An exponent is `e` or `E`, an optional `+` or `-`, and one or more digits; examples are `1.25`, `2e-3`, and `1.25E+2`. A leading or trailing decimal point is not allowed. Float literals are parsed as finite IEEE 754 binary64 values; overflow is a compile-time error (UC2032). Values that underflow during binary64 conversion round to signed zero.
- String literals use double quotes and may not contain an unescaped line feed or carriage return. Supported escapes are \", \\, \n, \r, \t, and \0. Other escapes are errors. Unescaped Unicode scalar values are preserved as written; UC does not normalize strings.
- Decimal integer magnitude may be at most 9223372036854775808. Magnitudes through 9223372036854775807 are ordinary Int literals. The magnitude 9223372036854775808 is valid only as the direct operand of unary minus, optionally wrapped in parentheses by themselves, and denotes the minimum Int value -9223372036854775808. It is an error in any other context. Larger magnitudes are errors.
- Keywords: fn, let, var, return, break, continue, if, else, while, for, in, import, export, true, false, Int, Float, Bool, String, Array, Unit.
- The `@` symbol introduces the limited project directives defined in section 6. Other directives are rejected.

### Function documentation

Consecutive standalone lines beginning with `///` document the following function. Indentation is allowed. A blank line, ordinary comment or another declaration between the documentation and the declaration header breaks the association. Place documentation immediately before `fn`, `export fn` or the function's `@target`, `@api`, `@test` or `@file` directive. Use an empty `///` line to separate paragraphs. The language server presents plain text and truncates it after 4096 Unicode scalar values. Documentation has no effect on type checking or generated code.

## 3. Grammar

The following EBNF defines the currently accepted v0.9 source shape, including the v0.1 baseline and working v0.2 through v0.9 extensions. Whitespace and comments may appear between terminals. The expression precedence is specified separately.

    Source       = { Import } { FolderDirective | Model | Function } ;
    Model        = "model" Identifier "{" Field { (";" | LineBreak) Field } [ ";" ] "}" ;
    Field        = Identifier ":" ( ArrayElementType | "Array" "<" ArrayElementType ">" ) ;
    Import       = "import" StringLiteral ";" ;
    Function     = [ TargetDirective ] ( ApiDirective | [ "@test" ] [ FileDirective ] ) [ "export" ] "fn" Identifier "(" [ Parameters ] ")" [ "->" Type ] Block ;
    ApiDirective = ( "@api" | "@post" ) "(" StringLiteral ")" ;
    FileDirective = "@file" "(" StringLiteral ")" ;
    FolderDirective = "@folder" "(" StringLiteral ")" ;
    TargetDirective = "@target" "(" Identifier ")" ;
    Parameters   = Parameter { "," Parameter } ;
    Parameter    = Identifier ":" Type ;
    Type         = "Int" | "Float" | "Bool" | "String" | "Unit" | Identifier | "Array" "<" ArrayElementType ">" ;
    ArrayElementType = "Int" | "Float" | "Bool" | "String" | Identifier ;
    Block        = "{" { Statement } "}" ;

    Statement    = LetDecl | VarDecl | Assignment | ReturnStmt | BreakStmt | ContinueStmt
                 | IfStmt | WhileStmt | ForStmt | CallStmt ;
    LetDecl      = "let" Identifier [ ":" Type ] "=" Expression ";" ;
    VarDecl      = "var" Identifier [ ":" Type ] "=" Expression ";" ;
    Assignment   = Identifier "=" Expression ";" ;
    ReturnStmt   = "return" [ Expression ] ";" ;
    BreakStmt    = "break" ";" ;
    ContinueStmt = "continue" ";" ;
    IfStmt       = "if" "(" Expression ")" Block [ "else" Block ] ;
    WhileStmt    = "while" "(" Expression ")" Block ;
    ForStmt      = "for" Identifier "in" Expression Block ;
    CallStmt     = CallExpression ";" ;
    CallExpression = Identifier "(" [ Arguments ] ")" ;
    Arguments    = Expression { "," Expression } ;

    Expression   = Primary { IndexSuffix | "." Identifier } | UnaryExpression | BinaryExpression ;
    Primary      = Literal | Identifier | CallExpression | ArrayLiteral | "(" Expression ")" ;
    ArrayLiteral = "[" [ Arguments ] "]" ;
    IndexSuffix  = "[" Expression "]" ;
    Literal      = IntegerLiteral | FloatLiteral | StringLiteral | "true" | "false" ;
    FloatLiteral = Digits "." Digits [ Exponent ] | Digits Exponent ;
    Exponent     = ("e" | "E") ["+" | "-"] Digits ;
    Digits       = Digit { Digit } ;
    Digit        = "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" ;

CallExpression is also allowed as a subexpression. Array indexing binds more tightly than unary operators and binary operators. There are no lambdas, methods, computed properties, anonymous records, or user-defined types beyond models in this working extension.

Operator precedence, from highest to lowest:

1. Function call, array indexing, and parentheses.
2. Unary ! and -.
3. *, /, %.
4. +, -.
5. <, <=, >, >=.
6. ==, !=.
7. &&.
8. ||.

All binary operators associate left to right. Comparisons and equality are non-chainable: a < b < c is an error. Parentheses are required around if and while conditions. Assignment is a statement, not an expression.

## 4. Types and static rules

### 4.1 Types

The v0.1 baseline defines `Int`, `Bool`, `String`, and `Unit`. The v0.2 working extension adds `Float`; v0.3 adds one-dimensional `Array<T>` values, v0.4 extends the built-in `length` function to strings, v0.5 adds Unicode-scalar string indexing, v0.6 adds array iteration, v0.7 adds loop control and v0.8 adds string iteration.

- Int: signed 64-bit integer.
- Float: finite IEEE 754 binary64 value.
- Bool: true or false.
- String: a sequence of Unicode scalar values.
- Array<T>: a fixed-length, immutable sequence whose element type T is Int, Float, Bool, String or one named model. Arrays cannot be nested.
- Unit: absence of a return value; it cannot be declared as a variable or passed as an argument.

Array<T> is the only supported parameterized container; this does not add user-defined generics. There are no implicit conversions, including between Int and Float. Decimal, nullable, dynamic, list, map, set, tuple, anonymous record, reference, class, interface, and user-defined generic types are unsupported.

### 4.2 Declarations and scopes

Functions are top-level and have unique names among functions selected for one compilation target; file paths do not create namespaces and overloading is not supported. Mutually exclusive functions annotated for different targets may use the same name. A function may refer to any selected function in its own source file. To call a function from another source file, the caller's file must import that source and the called function must be marked `export`. Imported files expose only their exported functions to that importing file. Imports are direct and do not re-export visibility transitively. Function names and parameter names share the identifier rules above. If -> Type is omitted, the function's return type is Unit.

Parameters are immutable local bindings. let declares an immutable local; var declares a mutable local. Both require an initializer. If a type annotation is omitted, the compiler infers the type from the initializer. If present, the initializer must have exactly the declared type.

Scopes are lexical. A local may not redeclare a name already declared in the same scope. An inner scope may shadow an outer local, but shadowing a function name is an error. Assignment is allowed only to a mutable local in scope, and the assigned expression must have the same type.

`for name in expression { ... }` accepts `Array<T>` or `String`. The immutable loop variable has type `T` for arrays and `String` for strings. The iterable expression is evaluated once before the first iteration, then elements are visited in index order. The binding is unavailable after the loop. It may shadow an outer local, but cannot shadow a function name. Each string iteration yields one Unicode scalar value, including combining marks. A `for` loop may run zero times and therefore does not prove that a non-`Unit` function returns on every path.

`break;` exits the innermost enclosing `while` or `for` loop. `continue;` skips the remainder of the current iteration of that innermost loop and begins the next iteration when one exists. Both statements are valid inside nested blocks within a loop; outside a loop they produce UC2075 and UC2076, respectively. Neither statement returns from the containing function or establishes definite return.

Every reachable non-Unit function path must return a value of the declared type. Falling off the end of a Unit function is equivalent to return;. A return without a value is valid only in a Unit function. The compiler rejects unreachable statements after an unconditional return.

### 4.3 Operators

- Unary - accepts Int or Float and returns the same type.
- Unary ! accepts Bool and returns Bool.
- + accepts matching Int operands, matching Float operands, or String + String.
- -, *, /, and % accept two operands of the same numeric type (Int or Float) and return that type.
- <, <=, >, and >= accept two operands of the same numeric type and return Bool.
- `==` and `!=` compare two values of the same type among `Int`, `Float`, `Bool`, `String`, named models and `Array<T>`. Positive and negative floating-point zero compare equal. Array comparisons require identical element types, including the model name. UC2050 rejects mismatched types and array ordering.
- && and || accept Bool values and short-circuit left to right.

No operator is overloaded outside these rules.

### 4.4 Built-in functions

`assert(condition)` and `assert(condition, message)` require a Bool condition and an optional String message. Both forms return Unit on success without printing. Arguments evaluate once in left-to-right order, including the message on success. A false condition traps even in optimized builds. The diagnostic includes `UC assertion failed` followed by a colon, a space and the message if supplied. Target-specific traceback formatting is permitted. UC2047 reports wrong arity, UC2048 a non-Bool condition and UC2049 a non-String message.

`print(value)` accepts exactly one Int, Float, Bool, or String and returns Unit. It writes the value followed by one logical line break to standard output. A target may use its conventional physical line-ending sequence; conformance checks normalize LF and CRLF. Bool formatting is lowercase true or false. Float formatting uses a canonical shortest decimal representation that round-trips to the same binary64 value: fixed notation is used for decimal exponents from -6 through 20, and scientific notation otherwise. Positive zero prints as `0` and negative zero as `-0`. There is no implicit string conversion.

`length(value)` accepts exactly one `Array<T>` or `String` and returns `Int`. For arrays it returns the number of elements; for strings it returns the number of Unicode scalar values, not the number of UTF-8 bytes, UTF-16 code units, or grapheme clusters. Built-in names are reserved and cannot be shadowed by local bindings or user functions.

### v0.17 database reads

`dbGet("M", key)` returns a value of model M. `dbPage("M", limit)` and `dbPage("M", limit, after)` return Array<M>. `dbKeys("M", limit)` and `dbKeys("M", limit, after)` return Array<Int> containing only primary keys. The first argument must be a string literal naming a declared model (UC2099). The remaining arguments must have type Int and the arity must match (UC2098). The names dbGet, dbPage and dbKeys are reserved on every target. A surviving call requires single-module Python output (UC3004). Target filtering happens before this check.

Read the SQLite primary key for dbGet. Read at most limit rows in ascending primary key order for dbPage and dbKeys, starting strictly after the optional key. Limits must be in 1 through 1000. Returned values are immutable. There is no implicit connection. Missing rows, invalid limits, layout mismatches and access failures propagate as host exceptions. See the [host contract](docs/sqlite-schema.md#reading-from-uc).

### v0.18 database writes

The reserved built-ins `dbInsert("M", value)`, `dbUpdate("M", key, expected, replacement)` and `dbDelete("M", key, expected)` require a model name literal (UC2099). The key must be Int. All row arguments must have exactly the declared nominal type M. Wrong types and argument counts produce UC2098. Insert returns an Int SQLite key. Update and delete return Unit and require an exact snapshot of the current row. A stale snapshot raises the adapter's ConflictError at runtime.

Only single-module Python supports these calls (UC3004). A GET handler cannot reach a database write through any statically resolved call path, including cycles and syntactically unreachable branches (UC2100). Both web frameworks also check the implicit GET / handler greet (UC4003). The host must authorize writes and manage the transaction as described in [Writing from UC](docs/sqlite-schema.md#writing-from-uc).

Indexing a `String` with `string[index]` returns a `String` containing exactly one Unicode scalar value. The index must be an `Int`; indexes are zero-based, and negative or out-of-range values trap. A scalar never splits a UTF-8 encoding or UTF-16 surrogate pair. A grapheme cluster may contain multiple scalars.

## 5. Runtime semantics

Evaluation order is left to right for function arguments, binary operands, initializers, and assignment right-hand sides. && and || are short-circuiting. Function calls use ordinary call-by-value semantics. Recursion is permitted; resource limits are those of the target runtime.

Int arithmetic is checked signed 64-bit arithmetic. Any result outside [-2^63, 2^63-1] traps. Division truncates toward zero. Remainder has the sign of the dividend. Division or remainder by zero traps. The minimum integer divided by -1 traps because its mathematical result is outside the Int range. There is no wraparound or saturation.

Float literals and operations use IEEE 754 binary64, rounded to the nearest representable value with ties to even. Arithmetic is performed and rounded at each operation; UC does not fuse separate operations. `%` is the remainder from a quotient truncated toward zero and therefore has the dividend's sign. Division or remainder by positive or negative zero traps. Any arithmetic result that is infinite or NaN traps, so all values observable by UC remain finite. Float equality uses numeric equality; consequently `0.0 == -0.0` is true even though the two zeros retain distinct signs for formatting. Decimal literals too large for finite binary64 are rejected at compile time; literals below the representable range round according to binary64 conversion, including to signed zero.

The minimum Int literal is the sole exception to positive literal range checking: the parser retains the unsigned magnitude until semantic analysis can verify its unary-minus context, then constructs Int minimum directly. Negating an evaluated Int minimum is an overflow trap. Parentheses around only the boundary literal do not change this special case; additional operators do.

Array literals use `[value, ...]`; `[]` is valid only when an Array<T> type is available from a declaration, function parameter, return type, assignment, call argument or the other operand of `==` or `!=`. A non-empty literal infers T from its elements, which must all have the same primitive or nominal model type. Array elements are evaluated left to right. Arrays are immutable values: indexing reads an element, while `var` may rebind the whole array; element assignment is not supported. Indexes are zero-based Int values. Negative and out-of-range indexes trap. `length` returns the number of elements as Int. Runtime allocation limits are those of the selected target. Python lowers arrays to tuples, JavaScript to frozen arrays, and Rust to `Vec<T>` values; generated Rust clones array values when UC value semantics require preserving the original.

The v0.19 built-in `arrayAppend(values, item)` evaluates its two arguments once from left to right and returns a fresh `Array<T>` containing the original elements in order followed by the item. The original remains unchanged. The item must have exactly type T, including nominal model identity. Its type supplies context for an empty first argument. UC2101 reports incorrect arity and UC2102 reports incompatible operands. Existing literal diagnostics apply when a literal cannot be typed. Repeated append may take quadratic time.

Array equality evaluates both operands once from left to right. The result is `true` exactly when lengths agree and each pair of elements at the same index compares equal under its UC value equality rule. `!=` is its complement. Source grouping does not affect inference. `[] == []` has no known element type and reports UC2070. Comparisons do not mutate either operand. For an executable example see [array equality](examples/array_equality.uc).

Array and string iteration visit each element in index order until exhaustion, a break, a return or a trap. Empty strings yield no elements. Python and JavaScript iterate strings directly. Rust maps each scalar from `chars()` to an owned `String`. Iteration over an empty array executes no body statements. The iterable expression is evaluated once. Python and JavaScript use their native ordered iteration forms; Rust borrows the array and clones each element into the immutable UC loop binding so the original array remains usable.

A runtime trap terminates the program with a nonzero result. UC has no catchable exceptions, Result type, panic recovery, or custom error handling. Python must implement checked Int arithmetic explicitly because Python integers have arbitrary precision. JavaScript uses `BigInt` for Int plus the same range checks; JavaScript `Number` is used only for UC Float.

String equality and concatenation operate on Unicode scalar sequences without normalization. `length(string)` counts those scalar values; a combining sequence or a multi-scalar emoji therefore counts each scalar separately. String indexing returns the scalar at the requested zero-based position as a one-scalar `String`. The compiler preserves scalar values but does not promise identical terminal glyph rendering across operating systems. Invalid scalar escapes are compile-time errors.

## 6. Entry point, file directive, and sample

An executable UC program must define exactly one function named main with no parameters and Unit return type. A direct compiler command uses one source file; a project source root combines its discovered `.uc` files into one program. The Python backend emits a module with a standard `__main__` guard; the JavaScript backend emits a script that invokes `main`.

### File imports and exports

An `import "path/to/file.uc";` declaration makes exported functions from one source file visible to the importing file. Imports must precede all function declarations in their source file. The string is a normalized, project-root-relative `.uc` path using `/`; it is not relative to the importing file. Absolute paths, traversal, backslashes, drive/colon syntax, and paths outside the project source set are rejected. The imported file must be part of the source collection supplied to compilation or discovered under the UC-PROJECT 3/4 `sourceRoot`.

Write `export fn name(...) { ... }` to make a function callable from files that import its defining source. Unexported functions remain callable from their own file only. Function names must be unique among functions selected for the current backend; mutually exclusive `@target` implementations may reuse a name. Imports are direct compile-time visibility declarations: they do not create namespaces or aliases, do not re-export imported files, and do not affect the flat generated output. The same rules apply to single-output and function-split generation for Python, JavaScript, and Rust.

Import and source-path errors are reported before generation. Relevant diagnostics include UC2060 for an invalid import path, UC2061 for self-import, UC2062 for an imported path absent from the source collection, UC2063 for a duplicate import, UC2064 when an import is compiled without a multi-source collection, UC2065 for an invalid source-unit path, UC2066 for duplicate source-unit paths, and UC2044 when a cross-file function is not visible through a direct import of an exported function. The direct single-file `check` and `build` commands do not resolve imports; use a source collection API or a UC-PROJECT 3/4 project.

### `@folder` and `@file`

`@folder("relative/path")` sets the output directory for following top-level functions in the current source file, until another `@folder` changes it. It must appear after imports and before the functions it affects. The directory is relative to the generated output root and uses normalized `/` separators. The compiler joins it with the target-specific generated function filename. It is valid only when compiling with the function-split API or a project manifest whose `split` field is `function`; single-output compilation reports UC3002 at the directive string. Invalid paths report UC3001.

`@file("relative/path.ext")` may appear immediately before a top-level function. It overrides the folder-derived path for that function in function-split projects. When the function has no active `@folder`, the compiler uses the default generated module path. It is valid only when compiling with the function-split API or a project manifest whose `split` field is `function`; single-output compilation reports diagnostic UC3002.

The `@file` path is relative to the generated output root and must use normalized `/` separators. Absolute paths, empty components, `.`/`..`, backslashes, colons, control characters, non-ASCII names, trailing dots, and Windows device names are rejected. The extension must be `.py` for Python, `.cjs` for JavaScript, or `.rs` for Rust. Python directories and module names must be valid ASCII identifiers that are not Python keywords. Paths are checked for case-insensitive collisions, reserved launcher/inventory paths, file/directory conflicts, and Python package/module conflicts. Invalid paths or collisions report UC3001 at the directive's string literal. `@folder` paths use the same normalized-path and target-safety checks on each resulting function file.

Python package `__init__.py` files are generated for referenced directories. JavaScript uses relative CommonJS `require` paths. Rust declares generated functions with path attributes from the module root. The directives cannot escape the configured output root or override its safety checks. `@folder` and `@file` control generated file placement; source-level `import`/`export` declarations control cross-file function visibility.

### `@api` (v0.11)

Use `@api("/api/status")` immediately before `fn` or `export fn`. An optional `@target(python)` goes first. A route cannot also have `@file` or `@test`. UC1112 reports a non-string path and UC1119 reports a misplaced API directive. The decoded, case-sensitive path must start with `/api/` followed by one or more slash-separated segments matching `[A-Za-z0-9_-]+` (UC2080). A trailing slash creates an invalid empty segment. Each path must be unique across the selected target's functions (UC2081). Every parameter must be String. Results may be String, a named model or an array of a named model (UC2082). Zero parameters are allowed.

This declaration explicitly exposes the function to GET through a compatible adapter, independently of UC export visibility. Normal calls retain their UC semantics. Only single-module Python supports active routes (UC3003). The compiler emits metadata and never starts a server. See the [adapter contract](FRAMEWORK_ADAPTER_SPEC.md#uc-get-routes) for parameter binding and response rules.

### `@test`

A single `@test` marks a function for discovery. Place it after any `@target` and before any `@file` and `export`. It takes no arguments. A dangling, repeated or misplaced test marker reports UC1118. After target selection the function must have no parameters, return Unit (explicit or implicit) and have a name other than `main`. Violations report UC2077. The normal executable entry requirement still applies. Tests have ordinary visibility, type checks and call semantics. A normal build includes their definitions and starts at `main`. A standalone test program starts at the selected function. Only an explicit call from UC can then invoke the application entry. A normal return succeeds. A trap fails the run. There is no implicit timeout or assertion count requirement.

### `@target`

`@target(python)`, `@target(javascript)`, or `@target(rust)` immediately before a function limits that function to the named backend. A `@file` directive may follow `@target` and must remain immediately before the function. Functions without `@target` are shared by every backend. During compilation, functions scoped to other backends are removed before name, type, and generated-output path checking; their output paths and collisions do not affect the selected backend. A call to a function unavailable for the selected backend is an unresolved-name error. The project manifest's `target` field selects the backend for a project build; `@target` does not change that selection. Unknown backend names are rejected with UC1115. The directive is supported by direct and project compilation for single-output and function-split modes.

    fn greet(name: String) -> Unit {
        print("Hello, " + name);
    }

    fn main() {
        let count: Int = 2;
        var index = 0;
        while (index < count) {
            greet("LeafyPaw");
            index = index + 1;
        }
    }

### Immutable models (v0.12)

Declare a model after imports at file scope, without directives or export. The word `model` is contextual. All sources in a compilation share model names, including forward references. No import is needed for a model. Ordinary function visibility is unchanged. Models are nominal, so two declarations with identical fields still describe different types.

```uc
model Product { id: Int; name: String; tags: Array<String> }
fn label(item: Product) -> String { return item.name; }
fn main() { print(label(Product(7, "Maple", []))); }
```

A model has at least one field. Field names are unique within each model. Fields can hold primitives, other models or arrays of either. References can point forward across source files. A model cannot contain itself, directly or indirectly (UC2096). The maximum depth is 32 models including the root. Expanding all nested models must yield at most 512 leaf fields, counting a primitive array as one leaf and expanding a model array's element schema once and each occurrence of a repeated model separately (UC2097). Separate fields with a semicolon or a line break. The constructor requires one argument per field in declaration order. Arguments are evaluated once from left to right with field types as context. Field selection evaluates the receiver once and chains with indexing. Local inference, parameters, returns and rebinding a var are supported. Rebinding preserves older values. Field assignment, direct printing and model-valued query parameters are unsupported.

UC1120 reports a missing separator. UC2090 through UC2095 identify, respectively, duplicate or reserved names, empty models, repeated fields, invalid field types, unknown model types and unknown fields. Function name collisions use UC2002 and incorrect constructor arity uses UC2043. See [target representations](TARGET_CAPABILITIES.md) and [the executable example](examples/models.uc).

### Model arrays (v0.13)

`Array<Product>` holds immutable Product values in order. A non-empty literal infers the declared model identity from its elements. Empty literals need type context. Constructor fields, local bindings, function parameters and returns accept model arrays. Indexing and iteration yield a model, so `order.items[0].name` selects a field. Rebinding the array variable leaves earlier values intact.

Different nominal types cannot be mixed (UC2072) or substituted for the expected element type (UC2051). Unknown element names produce UC2094. Cycle and layout checks follow array element references, even if a particular value is empty. The layout budget limits the schema, not the array length. Nested array types, element writes and array query parameters remain unsupported.

### Model equality (v0.14)

`==` compares two values of the same named model, recursively comparing all fields by value. For example, `Product(7, "Maple", []) == Product(7, "Maple", [])` is true for the Product declaration above. Arrays compare by length and element order. An empty array on either side can take its type from the other operand. Floating-point fields use UC numeric equality, including equality of positive and negative zero. Strings retain their original scalar sequences.

Each operand is evaluated once, left before right. The result is a Bool. Explicit grouping permits comparisons of results such as `(a == b) == true`. Ungrouped chains such as `a == b == true` produce UC1104. The operator `!=` returns the complement of equality. UC2050 rejects ordering, comparisons of different model names even with identical fields, and comparisons between models and arrays. See [the executable example](examples/models.uc).

### Model responses (v0.15)

A single-module Python `@api` handler may return a named model or an array of models. UC calls keep their ordinary typed values. The HTTP wrapper recursively maps each model field to its declared name and each array to a JSON array, preserving order. Int fields become signed decimal strings to preserve all 64 bits. Float, Bool and String become JSON numbers, booleans and strings. The adapter places the result under `message`. All fields are exposed. See [the adapter contract](FRAMEWORK_ADAPTER_SPEC.md) and [the catalog example](examples/api_models.uc).

### Typed JSON requests (v0.16)

Place `@post("/api/echo")` immediately before a function, with the same target, visibility and path rules as `@api`. One path identifies one handler across both methods (UC2081). POST requires exactly one named model or array of models as its parameter and a String, model or model array result (UC2083). Active routes require single-module Python (UC3003). Ordinary UC calls remain typed and perform no HTTP operations.

The request is a UTF-8 JSON value matching the parameter itself. Field order is immaterial. All keys must appear exactly once, with no extras. Arrays decode to immutable sequences. Int requires a canonical signed decimal string in range. Float takes a finite JSON number, Bool takes a JSON boolean and String requires Unicode scalar text. Validation precedes the call. The HTTP response uses the v0.15 envelope. See [the adapter rules](FRAMEWORK_ADAPTER_SPEC.md#uc-post-routes).

## 7. Diagnostics and target conformance

The compiler reports syntax, name-resolution, type, entry-point, unsupported-feature, and target-capability errors before writing generated files. Every diagnostic includes a stable code and source span. A file with errors is never partially generated.

The Python, JavaScript, and Rust backends are conformant only when:

- All accepted constructs in this working specification have defined output.
- Integer limits and checked arithmetic match UC semantics.
- Float binary64 arithmetic, traps, equality, signed-zero, and formatting match UC semantics.
- Array literal order, immutable value behavior, array length, ordered single-evaluation `for-in` iteration, Unicode scalar string length and indexing, and negative/out-of-range index traps match UC semantics.
- `break` exits and `continue` advances only the innermost active loop on every target.
- Evaluation order, short-circuiting, string behavior, and print behavior match the rules above.
- Generated source parses and runs under a declared minimum runtime version for its target.
- Shared conformance programs pass against both UC reference expectations and generated execution.

The CLI currently has no dedicated native syntax-validation command. Tests execute generated Python and JavaScript programs and compile then execute generated Rust programs, which also validates the tested target syntax. Runtime tests are skipped if the corresponding runtime is unavailable; no skipped runtime test is a pass. Minimum supported target-runtime versions are listed in TARGET_CAPABILITIES.md; the exact-floor cross-platform CI matrix has not yet run.

The implemented array and loop diagnostics are UC2070 (empty-array element type cannot be inferred), UC2071 (unsupported array element type), UC2072 (heterogeneous elements), UC2073 (indexing a value other than `Array<T>` or `String`), UC2074 (`for-in` applied to a value other than `Array<T>` or `String`), UC2075 (`break` outside a loop), and UC2076 (`continue` outside a loop). UC2051 reports a non-Int index. UC2045 and UC2046 report invalid `length` arity and argument type.

## 8. Deferred language features

Future specifications may add mutable lists, maps, sets, tuples, recursive records, enums, classes, interfaces, general generics, nullable and option types, error/result handling, async, concurrency, resources, annotations, project directives, native blocks, UI/database declarations, and additional numeric types. Each addition requires explicit semantics, capability updates, diagnostics, conformance cases, and target mappings before it is advertised as supported. The [reverse import specification](REVERSE_COMPILATION_SPEC.md) describes the supported array-expression sites.

Project directives beyond `@file`, `@folder`, `@target`, `@api`, `@post` and `@test`, including `@shared` and `@native`, remain unsupported. Their syntax, scoping, conflict rules, and preservation behavior must be specified together with the project manifest and generation model.
