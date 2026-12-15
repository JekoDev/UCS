<p align="center"><img width="78" src="apps/landing/site/ucs.svg" alt="UC Studio"></p>

# UC Studio · LeafyPaw Unified Code

**One source. Three languages.** Write UC locally and preview Python, JavaScript and Rust as you type.

[Product page](https://www.leafy-paw.com/ucs/) · [Deutsch](https://www.leafy-paw.com/ucs/de.html) · [Test recordings](https://www.leafy-paw.com/ucs/#demo) · [Release readiness](RELEASE_READINESS.md)

[![UC Studio with live Python preview](apps/landing/site/overview.png)](https://www.leafy-paw.com/ucs/)

[**Download source (ZIP)**](https://github.com/JekoDev/UCS/archive/refs/heads/main.zip) · [MIT License](LICENSE) · Windows alpha in testing

The product page address is reserved for deployment. Until then, open [the local site](apps/landing/README.md) or view the recordings here.

[Live edits](apps/landing/site/live.mp4) · [Switch targets](apps/landing/site/targets.mp4) · [SQLite export](apps/landing/site/database.mp4)

[**☕ Buy me a coffee**](https://buymeacoffee.com/leafypaw) · Support UC Studio development with a voluntary contribution.

## Lass deinen Agenten UC einrichten

Kopiere diesen Auftrag in deinen Coding-Agenten. Für die reine Kommandozeile ersetze „UC und UC Studio“ durch „nur die UC-CLI“ und überspringe den App-Build.

```text
Richte UC und UC Studio lokal für mein Betriebssystem ein. Verwende
https://github.com/JekoDev/UCS und lies README.md und docs/setup.md.
Erkenne Betriebssystem, Architektur, Shell und vorhandene Werkzeuge.
Nutze eine frische Arbeitskopie. Bewahre vorhandene Projekte und Einstellungen.
Installiere fehlende Voraussetzungen passend zum System. Frage vor Adminrechten
oder globalen Änderungen. Verwende scripts/setup-uc.py wie dokumentiert.
Prüfe uc --version, uc check und uc run mit examples/hello.uc. Kontrolliere
die Ausgabe und bei Studio auch den App-Build. Nenne mir die tatsächlichen
Pfade, passende Startbefehle für meine Shell und offene Probleme. Richte keinen
KI-Dienst ein und lade keine meiner Projektdateien hoch.
```

[Anleitung für Windows, macOS und Linux](docs/setup.md) · [UC direkt ausführen](docs/direct-run.md)

<details>
<summary>Let your agent set up UC</summary>

```text
Set up UC and UC Studio locally from https://github.com/JekoDev/UCS.
Read README.md and docs/setup.md. Detect my OS, architecture, shell and tools.
Use a fresh checkout. Preserve existing projects and settings. Install missing
prerequisites for my system. Ask before privileged or global changes.
Use scripts/setup-uc.py as documented. Verify uc --version, uc check and
uc run with examples/hello.uc. Check the output and the Studio build.
Report actual paths, launch commands for my shell and any remaining issues.
Do not configure AI services or upload my project files.
```

</details>

## Run UC directly

In Studio choose **Run UC…** to run the open project or a single test. With the built compiler on your PATH, run `uc run examples/hello.uc`. UC executes the checked program in memory with no target runtime or generated files. [Run projects and tests](docs/direct-run.md).

## Local chat

Studio can [connect to a local model](docs/local-chat.md) after you review and approve a request. This is optional and disabled by default.

## Try UC

Run the [local product catalog](examples/catalog/README.md) with the development compiler, Flask or FastAPI, and SQLite. Add a product in the browser and reload it through a UC route.

Use [SQLite schema export](docs/sqlite-schema.md) to review SQL tables for your models and check a saved schema for changes. The [Python adapter](docs/sqlite-schema.md#python-data-access) stores and retrieves UC model values and checks for conflicting changes before updating or deleting them.

Send a model or an array of models with [typed JSON POST](docs/framework-adapter-guide.md#submit-a-typed-json-request). Use **Update route adapter…** in older Flask and FastAPI starters before serving POST routes.

[Structured API responses](examples/api_models.uc) work with the current Flask and FastAPI templates. Follow the [catalog walkthrough](docs/framework-adapter-guide.md#return-products-as-json) for a typed client and full-precision Int fields.

Try [immutable models](examples/models.uc) with `uc check examples/models.uc`. The example stores products in an `Array<Product>`, computes their total in a loop and reads `order.items[0].name`. It also compares independently constructed orders with `==` and `!=`.

### Project tools

Try the [Flask and FastAPI tutorial](docs/framework-adapter-guide.md) with `uc project init hello-api --framework flask` or `uc project init hello-api --framework fastapi`. Both are available in Studio's New project dialog. Use **Generation plan → Switch to…** to review a change between unmodified web templates.

Run `uc fmt file.uc` to print formatted UC or `uc fmt file.uc --check` to check layout without writing. UC Studio offers **Format document** with Shift+Alt+F.

UC is an early, local-first language and compiler project. The current executable slice is intentionally narrow: a statically checked UC v0.1 baseline plus working v0.2 binary64 Float, v0.3 immutable arrays, v0.4 Unicode string length, v0.5 scalar string indexing, v0.6 array iteration, v0.7 `break`/`continue` loop control, v0.8 string iteration, v0.9 assertions and v0.10 array equality. These features generate standalone Python 3, JavaScript, or Rust source without a UC runtime package.

Open `/ui` on the running [local web starter](docs/framework-adapter-guide.md#try-the-forms) to try a form for each UC endpoint.

Add a GET endpoint with `@api("/api/status")` above a String-returning UC function. See [the starter](examples/api.uc) and [how to add a route](docs/framework-adapter-guide.md#add-a-get-route). For an earlier starter use [Update route adapter…](docs/framework-adapter-guide.md#update-a-greeting-only-starter). This requires single-module Python and a compatible web adapter.

Use **Generation plan → TypeScript API client…** or `uc project api-client -o client.ts` in a web starter to create a [typed client for your own frontend](docs/framework-adapter-guide.md#generate-a-typescript-client). Run `uc project api-client --check client.ts` to detect API drift.

Use **Generation plan → OpenAPI documentation…** or `uc project openapi -o openapi.json` for [API documentation from saved UC routes](docs/framework-adapter-guide.md#export-openapi-documentation). Check it later with `uc project openapi --check openapi.json`.

## Current status

Choose [Run UC… → Debug UC](DEBUGGING.md#direct-uc-debugger) for direct debugging with any profile. Use the [local Python debugger](DEBUGGING.md#local-python-adapter) from Studio’s Tests panel or an external DAP client. Studio supports breakpoints, stepping, stack inspection and local values for main and selected tests.

See [Release readiness](RELEASE_READINESS.md) for verified scope, remaining tests and publication decisions.

Implemented: lexer, parser, static checks, deterministic Python, JavaScript, and Rust generation, checked signed 64-bit integer operations, finite IEEE 754 binary64 Float arithmetic and formatting on all three targets, a CLI, digest-based output sidecars, experimental single-, multi-source, and multi-target project build flows, and a local MCP agent interface with read-only proposal tools plus an explicitly accepted proposal-apply command.

Planned: broader UC directives beyond `@file`, `@folder`, `@target` and `@test`, module namespaces and import aliases, additional split modes and targets, broader reverse import, remaining LSP features, broader semantic agent edits and fine-grained permissions, agent provider integration, and further UC Studio work. The MCP interface supports project inspection, included UC source reading, all-target compiler validation, typed symbol listing, symbol inspection by ID, validated rename and function addition/update/removal proposals, and filtered symbol search. MCP proposals remain read-only; `uc agent preview` validates and displays a saved proposal, `uc agent apply` writes it only after exact per-file `--accept` arguments, `uc agent undo` restores the latest accepted proposal if its changed paths remain unchanged, and `uc agent audit` reviews the JSONL history. Experimental recursive multi-source projects, direct file-level `import`/`export` visibility, backend-specific functions, UC-PROJECT 4 exact source exclusions, UC-PROJECT 5 multi-target generation, `@folder`/`@file` paths, Python, JavaScript, and Rust one-function-per-file slices, and a bounded Python/JavaScript/Rust reverse pilot for mapped print arguments, standalone function calls, assertions, return values, `if` and `while` conditions, `for` iterables, assignment values and local initializer expressions are implemented. See [PROGRESS.md](PROGRESS.md), [IMPLEMENTATION_PLAN.md](IMPLEMENTATION_PLAN.md), and [TARGET_CAPABILITIES.md](TARGET_CAPABILITIES.md). UC Studio and general bidirectional synchronization are not complete.

## Check team conventions

[Create a linter](docs/plugin-development.md) with `uc plugin init team-lint`. Test the package and check saved projects from the CLI or Studio’s **Linter extensions…** dialog.

## Discover tests

```uc
fn main() {}

@test
fn sum() {
    assert(2 + 3 == 5, "unexpected sum");
}
```

For this example in `sample.uc`, use `uc test sample.uc --list --json` and `uc test sample.uc --emit sum --target python`. The second command prints a standalone Python program to standard output. It does not launch a runtime or write build files. In a project, `uc test --list` enumerates configured targets. Use `--target` to select one for emission. Ordinary builds continue to start at `main`.

In Studio, open **Tests**, choose **Preview**, select a trusted tool and confirm **Run test…** to execute the selected test locally with your account permissions. Choose **Run visible** for all tests matching the current filter. Use **History** to review previous outcomes for this project. See [Studio test controls](apps/uc-studio/README.md#find-tests).

## Build

Requirements: Rust 1.85 or newer. The CLI uses `serde_json` for LSP JSON-RPC; the compiler core has no third-party dependencies. See [RESEARCH.md](RESEARCH.md) for the current dependency/license snapshot.

```powershell
cargo build --workspace --release
```

The executable is `target/release/uc.exe` on Windows and `target/release/uc` on Unix-like systems.

## Use

Share [TypeScript model declarations](docs/typescript-models.md) with a frontend using `uc project typescript-models -o models.d.ts`. No web framework is required.

```powershell
cargo run -p uc -- check examples/hello.uc
cargo run -p uc -- check examples/arrays.uc
cargo run -p uc -- check examples/unicode_length.uc
cargo run -p uc -- check examples/unicode_index.uc
cargo run -p uc -- check examples/array_iteration.uc
cargo run -p uc -- check examples/loop_control.uc
cargo run -p uc -- build examples/hello.uc -o hello.py
python hello.py
cargo run -p uc -- build examples/hello.uc --target javascript -o hello.js
node hello.js
cargo run -p uc -- build examples/hello.uc --target rust -o hello.rs
rustc --edition=2021 hello.rs -o hello
cargo run -p uc -- project init demo --target python
cargo run -p uc -- project init multi-source --source-root src --target python
cargo run -p uc -- project init multi-target --targets python,javascript,rust --source-root src
cargo run -p uc -- project plan multi-target/uc.project --json
cargo run -p uc -- project build multi-target/uc.project
cargo run -p uc -- mcp demo/uc.project
cargo run -p uc -- project plan multi-source/uc.project --json
cargo run -p uc -- project build multi-source/uc.project
cargo run -p uc -- project init split-demo --target python --split function
cargo run -p uc -- project plan split-demo/uc.project --json
cargo run -p uc -- project build split-demo/uc.project
python split-demo/build/main.py
cargo run -p uc -- project init js-split --target javascript --split function
cargo run -p uc -- project build js-split/uc.project
node js-split/build/main.cjs
cargo run -p uc -- project init rust-split --target rust --split function
cargo run -p uc -- project build rust-split/uc.project
rustc --edition=2021 rust-split/build/main.rs -o rust-split/build/app
cargo run -p uc -- project plan demo/uc.project --json
cargo run -p uc -- project build demo/uc.project
cargo run -p uc -- lsp
```

`build` writes a `.py`, `.js`, or `.rs` file but does not execute it. Each generated file has a `.ucmanifest` sidecar with source and output digests. Direct single-file Python, JavaScript and Rust builds additionally store exact source and output snapshots in schema 2. Treat the sidecar as source code when sharing generated files. Older Rust outputs need a fresh direct build before reverse import. Run `uc reverse preview app.uc build/app.py` or the matching `.js` or `.rs` path to see which side changed since generation. Canonical generated `_uc_print(...)` arguments, standalone function calls, assertions, `return` expressions, `if` and `while` conditions, `for` iterables, assignment values and direct local initializers can map literals, local references, grouping, unary/binary operators, and calls to uniquely resolved UC functions with recursively mapped arguments. Other native changes are reported with structured diagnostics. UC regenerates the stored baseline and matches each changed line to its original statement and symbol. This distinguishes repeated calls and assignments even on the same UC line. Mapped expressions support binary Float arithmetic through the five generated checked helpers. Apply a supported proposal with `uc reverse apply app.uc build/app.py --accept` or the matching `.js` or `.rs` path; this writes the UC source and creates an `.ucundo` checkpoint. Restore it with `uc reverse undo app.uc build/app.py` while the source, generated file, and manifest still match the apply-time state. The output directory must already exist for direct builds. `check` and `build` accept `--json` for machine-readable diagnostics. This reverse slice remains a partial prototype.

`uc project init` creates a versioned `uc.project` manifest and a `src/main.uc` scaffold. The default single-file project works with all three targets. Passing `--source-root` opts into a recursive source collection; `--targets python,javascript,rust` creates UC-PROJECT 5 and builds each selected target under a separate output subdirectory. A multi-target plan checks all backends and output ownership before build writes begin. Add one or more `--exclude src/path/file.uc` options with `--source-root` to omit exact source files from compilation. A cross-file call requires the caller to write `import "src/lib/greeting.uc";` and the defining file to declare `export fn greeting(...)`; imports are direct and do not create symbol namespaces or aliases. `@target(python)`, `@target(javascript)`, and `@target(rust)` select functions for the matching project backend; functions without the directive are shared. The `--split function` mode emits one module per top-level function for Python, JavaScript, or Rust. Use `@folder("services")` to place following function modules under that directory, and use `@file("services/name.py")`, `@file("services/name.cjs")`, or `@file("services/name.rs")` immediately before a function to set its exact split output path for the matching target. JavaScript uses CommonJS `.cjs` modules and rejects cross-function import cycles; Python also rejects import cycles, while Rust handles module cycles. `uc project plan` previews ordered included and excluded inputs, outputs, and obsolete managed files without writing. `uc project build` writes planned files and removes obsolete files only when their generated sidecars confirm they are unchanged. See [PROJECT_FORMAT.md](PROJECT_FORMAT.md) for schema and limits.

`uc project sources demo/uc.project --json` reports the resolved input set, exclusions, default target, configured targets, and split mode without compiling source or writing files. `uc lsp` serves LSP over stdio with full and incremental UTF-16 document sync, compiler diagnostics for unsaved buffers, top-level function symbols, function and local-symbol definition navigation, type/signature hover, references, safe rename, and scope-aware local-variable completion alongside basic function/keyword completion. UC Studio synchronizes the resolved included project sources, selected target, and open buffers with its LSP session, enabling cross-file function definition, hover, references, and compiler-checked rename; local-variable operations stay within one file. For multi-target projects it validates live edits across all configured targets, labels target-specific diagnostics and previews, and checks proposed symbol renames against every target. The partial UC Studio desktop prototype under `apps/uc-studio` also supports project-wide inline diagnostics, write-free output previews, and conflict-aware generation; see its [README](apps/uc-studio/README.md).

`uc project plan [uc.project] --json --include-generated` provides generated file contents, status, and conflict details to an IDE preview without writing any files.

`uc mcp [uc.project]` starts a local MCP stdio server with ten read-only tools: `compiler.validate`, `file.inspect`, `function.create`, `function.delete`, `function.update`, `project.inspect`, `project.symbols`, `symbol.inspect`, `symbol.rename`, and `symbol.search`. Rename and function-addition/update/removal tools return compiler-validated source edits without applying them. Save a proposal's `structuredContent` JSON, run `uc agent preview proposal.json` to see the current-source diff and all-target validation, then run `uc agent apply proposal.json --accept src/main.uc` (repeat `--accept` for every changed source file; use `--project path/to/uc.project` when needed). Apply checks exact old text and byte offsets, validates the candidate project for all configured targets, and records the change in `.uc-agent-audit.jsonl` plus a bounded `.uc-agent-undo.json` history of up to 20 applies in a rollback-backed transaction. Undo with `uc agent undo --accept src/main.uc`; it refuses if changed source has since changed or restored sources no longer validate, then removes only the newest entry so older applies remain undoable. Legacy one-step checkpoints are read as one-entry histories, and new applies are rejected while the history is full. `uc agent audit --json` reports `undoAvailable`, `undoDepth`, and `nextUndoFiles`. These commands do not write generated files or execute generated code. Broader semantic edits, fine-grained permission controls, agent provider integration, and build/test tools remain planned. See [AGENT_INTERFACE_SPEC.md](AGENT_INTERFACE_SPEC.md) and [AGENT_INTEGRATION_GUIDE.md](AGENT_INTEGRATION_GUIDE.md).

## Inspect an existing native project

Use [uc migrate](docs/migration-guide.md) to review a Python or TypeScript project without running its modules. The report lists native files, imports, possible routes and matching function definitions. Simple frozen dataclasses, TypeScript record modules and typed functions in [Python](docs/migration-guide.md#import-typed-functions) and [TypeScript](docs/migration-guide.md#typescript-functions) can produce a checked UC draft.

## Reverse edits in a source-root project

In [UC Studio](apps/uc-studio/README.md#import-edits-from-generated-code), open **Generation plan → Review edits** to compare and approve each proposed file. After applying, choose **Review finish…** to keep the import and clear the output conflict or **Review undo…** to restore UC. Decide before editing again. Studio [checks external output changes](apps/uc-studio/README.md#external-output-changes) without applying them automatically. For changes to open UC tabs, use [Review disk change](apps/uc-studio/README.md#external-uc-edits) to reload or merge.

Use the CLI from a built project with a single generated file per target. The output path is relative to the project root. Preview first and accept exactly the UC paths shown. For example, after editing two functions in a generated Python file, run the commands below. The last two commands are optional. Inspect the proposed restoration before undoing the import.

```sh
uc reverse preview uc.project build/main.py --json
uc reverse apply uc.project build/main.py --accept src/main.uc --accept src/lib.uc
uc reverse preview-undo uc.project --json
uc reverse undo uc.project build/main.py --accept src/main.uc --accept src/lib.uc
```

This experimental workflow also accepts configured JavaScript and Rust outputs. By default all included UC files must still match the build fingerprint. To merge independent UC and native edits, run `uc project build --reverse-baseline` before editing. Keep the same included paths and retain the private `.uc-reverse-*.ucbaseline` file through undo. Each distinct source version stores another plaintext copy of the included UC files. Archive or remove obsolete copies manually. UC validates every configured target before writing. Apply and undo leave generated files untouched. Keep the local `.uc-reverse.ucundo` checkpoint private because it contains source and output text. See [reverse import limits](REVERSE_COMPILATION_SPEC.md#source-root-projects).

To bind approval to the preview you inspected, keep its JSON in memory. In PowerShell 7, inspect the changes and run the final line only if both files are approved. Adjust the paths to match the preview. The JSON contains private source text.

```powershell
$review = uc reverse preview uc.project build/main.py --json
($review | ConvertFrom-Json).changes | Format-List path,before,after
$review | uc reverse apply uc.project build/main.py --reviewed-stdin --accept src/main.uc --accept src/lib.uc
```

To keep an applied import, inspect the output comparison below in PowerShell 7. Run the final line only after approving the reported path and contents. Finishing refreshes the manifest, replaces the selected generated file only if needed and consumes the undo checkpoint.

```powershell
$finish = uc reverse preview-finish uc.project --json
($finish | ConvertFrom-Json).changes | Format-List path,before,after
$finish | uc reverse finish uc.project --reviewed-stdin --accept build/main.py
```

Finishing always requires a matching review. For apply and undo, the CLI rejects a stale review when you supply `--reviewed-stdin`. Without it, approval applies to the latest proposal for the accepted paths. For reviewed undo, capture `uc reverse preview-undo uc.project --json`, inspect the restoration and pipe that JSON into `uc reverse undo` with `--reviewed-stdin`, the reported output and all accepted paths.

## Language and architecture

- [LANGUAGE_SPEC.md](LANGUAGE_SPEC.md) defines the v0.1 baseline plus the v0.2 Float, v0.3 immutable-array, v0.4 Unicode string-length, v0.5 scalar-indexing, v0.6 array-iteration, v0.7 loop control, v0.8 string iteration, v0.9 assertions and v0.10 array equality; Float reverse mapping currently covers supported print arguments, standalone function calls, assertions, return expressions, conditions and local initializers.
- The array slice supports homogeneous one-dimensional `Array<Int|Float|Bool|String>` literals, zero-based bounds-checked indexing, and `length(array)`. `String[index]` returns one Unicode scalar as a `String`. `length(string)` counts Unicode scalar values consistently on all three targets. Empty literals need an `Array<T>` context. Direct Python, JavaScript and Rust builds support reverse edits to array literals, indexing and length expressions. Nested arrays and element mutation remain unsupported.
- [ARCHITECTURE.md](ARCHITECTURE.md) describes the compiler layers, output-safety rules, and later IDE/round-trip design.
- [RESEARCH.md](RESEARCH.md) records upstream technologies, sources, license notes, and open risks.
- [FeatureIdeas.md](FeatureIdeas.md) is an idea parking lot; entries do not change the roadmap.
- [CONTRIBUTING.md](CONTRIBUTING.md) explains the current local contribution workflow; GitHub issue forms and the pull request checklist are under `.github`.
- [SECURITY.md](SECURITY.md) documents current protections and the security gates still required before public release.
- [docs/API.md](docs/API.md) documents the current Rust library and CLI boundary.
- [docs/tutorials/first-program.md](docs/tutorials/first-program.md) walks through the sample program.
- [docs/tutorials/arrays.md](docs/tutorials/arrays.md) introduces immutable arrays, [value comparisons](examples/array_equality.uc), indexing, contextual empty literals, `length`, and `for ... in` iteration.
- [examples/array_iteration.uc](examples/array_iteration.uc) shows ordered array iteration.
- [examples/string_iteration.uc](examples/string_iteration.uc) compares the number of loop iterations with the Unicode scalar count.
- [examples/assertions.uc](examples/assertions.uc) checks string length and indexing with `assert`.
- [examples/loop_control.uc](examples/loop_control.uc) shows `break` and `continue` in nested loops.
- [docs/tutorials/unicode-strings.md](docs/tutorials/unicode-strings.md) explains Unicode scalar string length and indexing, including how they differ from grapheme counting.
- [docs/tutorials/multi-source.md](docs/tutorials/multi-source.md) shows file imports and exported functions in a UC-PROJECT 3 project.
- [AGENT_INTERFACE_SPEC.md](AGENT_INTERFACE_SPEC.md) and [AGENT_INTEGRATION_GUIDE.md](AGENT_INTEGRATION_GUIDE.md) document the read-only MCP tools and local proposal preview/apply/undo commands.

The direct `check` and `build` commands accept one source file; project source roots merge their `.uc` files into one program. Each executable program requires exactly one `main()` entry point. Unsupported syntax fails with a diagnostic. Generated targets use name mangling to avoid collisions with target-language keywords and runtime helpers. JavaScript represents UC `Int` as checked `BigInt`, not `Number`; Rust uses checked `i64` operations. The minimum target versions are CPython 3.12, Node.js 24, and `rustc` 1.85.0. Building UC also requires Rust 1.85.0 because the workspace uses the Rust 2024 edition.

## Verification

Run the compiler and target runtime tests with:

```powershell
cargo test --workspace
```

Runtime tests use Python 3, Node.js, and `rustc`. If a runtime is unavailable, its test is skipped and that target's runtime conformance has not been verified on that machine.

## License

LeafyPaw’s UC and UC Studio code is available under the [MIT License](LICENSE). Copyright (c) 2026 LeafyPaw. Third-party components retain their own licenses. See the [third-party notice inventory](THIRD_PARTY_NOTICES.txt).
