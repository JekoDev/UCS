# Unicode string length and indexing

UC strings are sequences of Unicode scalar values. UC preserves those values and does not normalize strings. The built-in `length` function counts scalar values, not UTF-8 bytes, UTF-16 code units, or user-perceived grapheme clusters.

```uc
fn main() {
    print(length("A🦊é"));
    print(length("é"));
    print(length("👩‍💻"));
}
```

Output:

```text
3
2
3
```

The first string contains three scalar values even though its UTF-8 representation uses more bytes. The second contains a letter followed by a combining accent, so it has two scalar values. The last contains a woman emoji, a zero-width joiner, and a laptop emoji: three scalars rendered as one grapheme on many systems.

Python counts these values with `len`, JavaScript iterates the string's Unicode code points, and Rust counts `char` values. Terminal appearance may still vary by font and operating system.

String indexing uses the same scalar positions and returns a one-scalar `String`:

```uc
fn main() {
    let text = "A🦊é";
    print(text[0] == "A");
    print(text[1] == "🦊");
    print(text[2] == "é");
    print(length("👩‍💻"[1]));
}
```

This prints `true` three times, then `1`. Indexing counts the woman emoji, zero-width joiner, and laptop emoji as separate positions even when a terminal renders the sequence as one grapheme. Negative and out-of-range indexes trap on every target.
