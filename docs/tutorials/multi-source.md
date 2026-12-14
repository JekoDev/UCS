# Tutorial: split a UC program across files

UC-PROJECT 3 recursively loads `.uc` files under a source root. Its import declarations name paths relative to the project directory, while function names remain unique among functions selected for the project target.

Create a Python project with a recursive `src` source root:

```powershell
cargo run -p uc -- project init greeting-demo --source-root src --target python
New-Item -ItemType Directory greeting-demo/src/lib
```

Edit `greeting-demo/src/main.uc`:

```uc
import "src/lib/greeting.uc";

fn main() {
    print(greet("Milo"));
}
```

Create `greeting-demo/src/lib/greeting.uc`:

```uc
export fn greet(name: String) -> String {
    return "Hello, " + name;
}
```

The import makes the exported `greet` function visible to `main.uc`. If the function were not exported, or if `main.uc` omitted the import, the compiler would report a visibility error. Imports are direct: each source that calls a function from another file must import that function's defining file.

Preview and build the project, then run its generated Python program:

```powershell
cargo run -p uc -- project plan greeting-demo/uc.project
cargo run -p uc -- project build greeting-demo/uc.project
python greeting-demo/build/main.py
```

The same source rules apply to Python, JavaScript, and Rust targets, including function-split projects. To keep separate implementations in one source root, annotate each version with `@target(python)`, `@target(javascript)`, or `@target(rust)`; unannotated functions are shared. UC-PROJECT 4 can exclude exact `.uc` files using repeated `exclude=` fields in the manifest. UC-PROJECT 5 can build multiple targets in one command; each target gets a separate output directory, and the plan reports every target's diagnostics and outputs together. Direct one-file `check` and `build` commands cannot resolve imports; use a source collection API or a UC-PROJECT 3/4/5 source root. See [PROJECT_FORMAT.md](../../PROJECT_FORMAT.md) and [LANGUAGE_SPEC.md](../../LANGUAGE_SPEC.md) for path and visibility rules.
