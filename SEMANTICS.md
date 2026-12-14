# UC runtime semantics — v0.1 baseline through assertions and test declarations

`@test` selects an alternate entry point only when a test program is requested. It has no effect on ordinary function calls. A test returns Unit or fails through the same traps as an application, including failed assertions. Each generated standalone program launches one selected test.

Status: implemented for the subset in [LANGUAGE_SPEC.md](LANGUAGE_SPEC.md).

- Expressions and call arguments evaluate left to right. `&&` and `||` short-circuit.
- Function calls are call-by-value. Recursion is permitted.
- `assert` evaluates its condition and optional message eagerly. A false condition terminates with a nonzero result even when optimization is enabled.
- `Int` is checked signed 64-bit: `[-2^63, 2^63-1]`. Overflow, division by zero, and `Int.MIN / -1` trap and terminate with a nonzero process result. Arithmetic never wraps or saturates.
- Integer division truncates toward zero. Remainder has the dividend's sign and satisfies `a = trunc(a / b) * b + (a % b)`.
- `Float` is finite IEEE 754 binary64. Decimal conversion and each arithmetic operation round to nearest, ties to even. Overflow to infinity, NaN results, and division or remainder by either signed zero trap. Float remainder uses a quotient truncated toward zero, so its sign follows the dividend. Signed zeros compare equal; printing uses the shortest round-tripping decimal, with `-0` retained for negative zero.
- Strings are Unicode scalar sequences. UC does not normalize them. `+` concatenates; equality compares scalar sequences. `length(string)` counts Unicode scalar values, not grapheme clusters. `string[index]` returns one scalar as a `String`; indexes are zero-based `Int` values and invalid indexes trap.
- `Bool` equality compares logical values. UC `print` renders booleans as lowercase `true`/`false`; it emits one logical line break (the target may use LF or CRLF).
- Variables are value bindings with statically checked mutability. There is no reference identity or heap object model in v0.1.
- `for name in values { ... }` evaluates `values` once, then visits array elements or Unicode scalar values in order. Each iteration binds an immutable local in the body scope; the name is not available after the loop. A loop may execute zero times, so it cannot establish a definite return. Other iterable types are rejected.
- `break;` exits the innermost active loop. `continue;` skips the rest of the current iteration of that loop. Both work inside nested blocks, are rejected outside loops, and do not count as function returns.
- The target runtime may impose recursion, memory, or process limits; these are not portable UC guarantees.

There are no catchable exceptions, nullable values, concurrency, async execution, resource lifetime rules, or custom error values in the current subset.
