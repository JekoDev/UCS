# Tutorial: first UC program

Create `hello.uc`:

```uc
fn greet(name: String) {
    print("Hello, " + name);
}

fn main() {
    greet("LeafyPaw");
}
```

Build and run it from the UC project folder:

```powershell
cargo run -p uc -- check hello.uc
cargo run -p uc -- build hello.uc -o hello.py
python hello.py
```

The compiler checks UC types and emits Python source. Generation does not run the result. If `hello.py` already exists, inspect it and pass `--force` only when replacing that exact file is intended. See [LANGUAGE_SPEC.md](../../LANGUAGE_SPEC.md) for the subset and unsupported features.
