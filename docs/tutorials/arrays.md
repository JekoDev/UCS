# Immutable arrays

UC v0.3 supports one-dimensional immutable arrays of `Int`, `Float`, `Bool`, or `String` values. A non-empty literal infers its element type:

```uc
let scores = [8, 13, 21];
let names: Array<String> = ["Maple", "Fern"];
```

All elements in one array must have the same type. An empty array has no element type to infer, so give it an `Array<T>` context:

```uc
let no_scores: Array<Int> = [];
```

Starting with UC v0.10, compare arrays with `==` or `!=`. The element types must match, and order matters. An empty literal can use the type of the other operand.

```uc
assert(scores == [8, 13, 21]);
assert(scores != [21, 13, 8]);
assert([] == no_scores);
```

Use a zero-based `Int` index to read an element and `length` to get the number of elements:

```uc
print(scores[0]);
print(length(scores));
```

Negative and out-of-range indexes trap at runtime. Array elements cannot be assigned individually; a `var` binding can be assigned a different whole array. Arrays cannot be nested. For direct Python and JavaScript builds, reverse import recognizes generated tuples and frozen arrays. A Python singleton needs its comma, as in `(5,)`. Edits at different positions can merge when the length stays fixed. See [LANGUAGE_SPEC.md](../../LANGUAGE_SPEC.md) for the full type, runtime, diagnostic, and target rules.

Use `for-in` to visit each element in order. The iterable expression runs once, and the loop variable is an immutable local available only inside the body:

```uc
fn main() {
    let scores = [8, 13, 21];
    for score in scores {
        print(score);
    }
}
```

The loop accepts `Array<T>` values, including an empty array with an explicit `Array<T>` context. Since v0.8 you can also loop over strings. Each iteration yields a one-scalar string. See [string iteration](../../examples/string_iteration.uc).

Inside either a `for` or `while` loop, `continue;` skips to that loop's next iteration and `break;` exits that loop. Both target the nearest enclosing loop, even when placed inside an `if` block. Using either outside a loop reports a compiler error.
