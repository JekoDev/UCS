# UC type system — v0.1 baseline through v0.18 database writes

`dbInsert` returns Int. `dbUpdate` and `dbDelete` return Unit. Every row argument must have the exact model type named in the call, even when two models have identical fields. See [the write rules](LANGUAGE_SPEC.md#v018-database-writes).

Database reads use the declared model named by a literal string. `dbGet` returns that nominal type and `dbPage` returns an immutable array of that type. `dbKeys` returns Array<Int> for every declared model. All remaining arguments are Int. See [the language rules](LANGUAGE_SPEC.md#v017-database-reads).

Status: implemented for the subset below. The normative rules are in [LANGUAGE_SPEC.md](LANGUAGE_SPEC.md).

## Types

| Type | Meaning | Variable / parameter / return use |
|---|---|---|
| Named model | Immutable nominal value with ordered primitive, array or acyclic model fields | All except GET parameters, subject to the route rules below |
| `Int` | Checked signed 64-bit integer | All |
| `Float` | Finite IEEE 754 binary64 value | All |
| `Bool` | `true` or `false` | All |
| `String` | Unicode scalar sequence, without normalization | All |
| `Array<T>` | Fixed-length immutable sequence; T is `Int`, `Float`, `Bool`, `String` or a named model | All except GET parameters, subject to the route rules below |
| `Unit` | No value | Return only; not a variable or parameter |

Arrays cannot be nested. Empty literals require an `Array<T>` context. Array elements must have one primitive or nominal model type. Array indexing returns an element; string indexing returns the selected Unicode scalar as a one-scalar `String`. Both forms use zero-based `Int` indexes and trap on negative or out-of-range indexes. Arrays cannot be mutated by index, although a `var` binding can be assigned another whole array value. `length(array)` and `length(string)` return `Int`; string length counts Unicode scalar values, not grapheme clusters.

## Declarations

An `@post` handler accepts exactly one model or array of models and returns String, a model or a model array. UC2083 rejects other signatures. The body uses the model's declared field names, independent of the parameter name.

An `@api` handler accepts zero or more String parameters and returns String, a model or an array of models. Primitive arrays are permitted as fields only in this HTTP contract. UC2082 rejects any other signature. Parameter names are part of the HTTP query contract. Renaming a parameter changes the key callers must send.

Parameters and `let` bindings are immutable. `var` bindings are mutable. A local may shadow an outer local in a nested scope but may not redeclare within one scope or shadow a function name. A `for name in values` loop binds an immutable local of type `T` for `Array<T>` or `String` for a string, visible only inside the loop body. Local initializers are required. An optional annotation must exactly match the initializer type; without an annotation, the type is inferred from that initializer. There are no implicit conversions.

Functions are top-level, have unique names, and support forward references and recursion. An omitted return type means `Unit`. Every reachable path in a non-`Unit` function must return the declared type. `main` takes no parameters and returns `Unit`.

`break` and `continue` are valid only inside a loop, including nested blocks in that loop. They target the innermost active loop and do not satisfy a non-`Unit` function's return requirement.

## Operator typing

- `Int` and `Float`: unary `-`; same-type arithmetic `+ - * / %`; same-type comparisons `< <= > >=`.
- `Float` equality compares numeric values; `0.0` and `-0.0` compare equal.
- `String`: concatenation `+` and equality `== !=`.
- `Bool`: unary `!`, short-circuit `&& ||`, and equality `== !=`.
- `Int`, nominal models and arrays support `==` and `!=` with the same operand type. Models compare by field value and require the same declared model name. Arrays compare by length and element values in order. Either side can supply the element type for an empty literal on the other side. Arrays do not support ordering or automatic element conversion.
- `assert` accepts a `Bool` and an optional `String`, returning `Unit`.
- `print` accepts exactly one `Int`, `Float`, `Bool`, or `String`, returning `Unit`.
- `length` accepts exactly one `Array<T>` or `String` and returns `Int`. For strings it counts Unicode scalar values.

There are no implicit conversions, including between `Int` and `Float`. No overload resolution, user-defined generics, lists, maps, sets, nullability, dynamic values, or user-defined types beyond models are implemented.
