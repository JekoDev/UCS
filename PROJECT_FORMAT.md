# UC project format

`uc project sqlite-python` emits an optional standalone adapter from the same model layouts. Regenerate the adapter to add update and delete operations without changing the schema. `uc project sqlite-schema` uses the saved source set without a new manifest field. See [SQLite schema export](docs/sqlite-schema.md) for table names, constraints and file review.

Status: `UC-PROJECT 1` supports one source/output for Python, JavaScript, or Rust. `UC-PROJECT 2` adds function-per-file output for one source. `UC-PROJECT 3` adds a recursive source root, `UC-PROJECT 4` adds exact source-file exclusions, and `UC-PROJECT 5` adds one-invocation generation for multiple targets. `@target` selects backend-specific functions; `@folder` selects a default output directory for subsequent split functions, and `@file` assigns an explicit function path. `UC-PROJECT 6` records an explicit framework binding. Broader framework migration and module namespaces remain open.

## Source fingerprints

Each generation plan computes the project source fingerprint once and shares it across targets and split files. Editing one function updates the project fingerprint in every managed `.ucmanifest`. Generated code files with identical bytes retain their timestamps. The fingerprint encoding stays compatible with existing manifests.

## Build reports

`uc project build [uc.project] --report` prints one JSON object after a successful build. Its `changes` array contains a project-relative `path` and a `change` for each output, including split inventories. Values are `created`, `updated`, `removed`, `manifestOnly` (only the adjacent sidecar was written) and `unchanged`. A removal appears only after both managed files have been removed. Diagnostics go to stderr. A failure produces no success report and does not imply rollback of earlier writes. Choose either `--report` or `--json` per invocation.

## Flask template and FastAPI alternative

`uc project init hello-api --framework flask` creates a new Python-only project with `output=uc_routes.py` and user-owned Flask files. A recursive source root and exact exclusions are supported. The template writes version 6. Initialization rejects function splitting, additional targets and existing project directories. See the [walkthrough](docs/framework-adapter-guide.md).

Use `--framework fastapi` for a FastAPI starter. The single-source Flask manifest below uses the same layout as FastAPI, which sets `framework=fastapi`.

```text
UC-PROJECT 6
framework=flask
target=python
source=src/main.uc
output=uc_routes.py
split=single
```

Choose exactly one of `source` or `sourceRoot`. Only the latter permits exact `exclude` entries. Both web adapters require Python, single-file generation and `uc_routes.py`. Missing or duplicate fields, other frameworks and a `targets` list are rejected. The compiler checks the UC function bound to GET / before plan and build. See [binding diagnostics](FRAMEWORK_ADAPTER_SPEC.md).

A [reviewed framework switch](docs/framework-adapter-guide.md#review-and-apply) updates the framework value and the matching starter files. The source layout and generated module remain unchanged.

## Single-source manifest

`uc project init <directory> [--target python|javascript|rust]` writes a single-file `UC-PROJECT 1` manifest and `src/main.uc` without replacing either if it already exists. The manifest is UTF-8 line-oriented text:

```text
UC-PROJECT 1
target=python
source=src/main.uc
output=build/main.py
```

The first line selects the schema version. Required fields must appear exactly once; unknown or duplicate fields fail. Lines beginning with `#` and empty lines are ignored. `target` is `python`, `javascript`, or `rust`. `source` must end in `.uc`; `output` must use the selected target's extension.

`uc project sources [uc.project] --json` reports the resolved included `sources`, explicitly `excluded` files, default `target`, configured `targets`, `split` mode, and optional `sourceRoot` path without parsing UC source or writing files. `sourceRoot` is `null` for single-source manifests. UC-PROJECT 5 plan JSON also reports the configured target list and target-qualified outputs. Editor integrations can use this metadata to validate unsaved buffers with the same project source set as builds and to constrain source-file operations.

UC Studio can rename the included source in a UC-PROJECT 1/2 workspace within the project directory. It updates only the manifest's `source=` field, preserves unrelated manifest text and line endings, stages both the manifest and source move, and rolls them back if the refreshed project plan fails. Recursive-root source renames instead update parser-identified import paths.

Paths are normalized, project-relative paths using `/`. Absolute paths, drive names, `.`/`..` components, backslashes, empty components, `=` characters, and symlink traversal are rejected. The output parent is created under the project root as needed. `uc project plan [uc.project]` type-checks without writing and reports `new`, `new-parent`, `managed`, `stale`, or `conflict` output status; stale means the source or compiler version changed since generation. `--json` emits a machine-readable plan. `uc project build [uc.project]` does not run generated code. `--force` replaces planned outputs and their sidecars; `--json` selects machine-readable diagnostics.

For IDE previews, `uc project plan [uc.project] --json --include-generated` adds a `contents` string to each planned output. The option remains write-free and retains the output's status and conflict fields; it requires `--json`.

## Function split manifest

`uc project init <directory> --split function` with `--target python`, `--target javascript`, or `--target rust` writes `UC-PROJECT 2`:

```text
UC-PROJECT 2
target=python
source=src/main.uc
output=build
split=function
```

The output is a project-relative directory. `uc project plan` lists every generated output, its owning symbol, dependency paths, sidecar state, and any obsolete managed outputs; it always reports `writes=false`. Python builds generate `_uc_generated/__init__.py`, one module per top-level function, `main.py`, and `uc_manifest.py`. JavaScript builds generate one CommonJS `.cjs` module per function, a `main.cjs` launcher, and `uc_manifest.cjs`. Rust builds generate `_uc_generated/mod.rs`, one module per function, `main.rs`, and `uc_manifest.rs`. The inventory records source path, generated paths, symbols, and import/module dependencies. Each generated file has its own `.ucmanifest` sidecar.

With `--json --include-generated`, each output entry also carries its generated source in a `contents` field for an IDE preview.

Python and JavaScript reject cross-function import cycles because the generated package/module layout cannot safely represent them; self-recursion remains in one module. JavaScript uses CommonJS so generated `.cjs` files are independent of a surrounding package's type setting. Rust sibling modules can reference each other, so cyclic function dependencies are supported. Builds remove obsolete files only when the prior inventory lists them and their sidecars confirm their contents are unchanged. A manual edit to an obsolete file is a conflict and is preserved, including when `--force` is supplied. `--force` applies to planned outputs; it cannot override a conflict in the inventory used to establish ownership.

`@folder("relative/path")` sets the output directory for subsequent functions in the current source, until another `@folder` changes it. The compiler adds its target-specific generated function filename under that directory. `@file("relative/path.ext")` immediately before a function selects that function's exact output path and overrides the active folder. Both directives are valid only for function-split compilation. Paths must be normalized, project-relative, ASCII paths using `/`; explicit file paths must use `.py`, `.cjs`, or `.rs` for the selected target. The compiler rejects traversal, Windows device names, reserved launcher/inventory paths, case-insensitive collisions, and file/directory conflicts. Python path components must be identifiers that are not Python keywords; needed `__init__.py` files are generated. JavaScript imports use relative CommonJS paths, and Rust uses `#[path]` entries from the generated module root. The directives cannot override the configured output root. `@target` filtering runs before generated-output path validation, so an inactive function's `@file` path cannot invalidate the selected backend's plan.

## Multi-source root manifest

Passing `--source-root <path>` to `uc project init` writes `UC-PROJECT 3`. For example, `uc project init app --source-root src --target python` creates:

```text
UC-PROJECT 3
target=python
sourceRoot=src
output=build/main.py
split=single
```

With `--split function`, `output` is `build` and `split=function`. The source root is scanned recursively for `.uc` files (extension match is case-insensitive), sorted by normalized project-relative path. Non-UC files are ignored. Symlinks anywhere under the source root are rejected. The root and each source path must remain inside the project directory.

All included files are parsed and checked together for the selected target. A function may call functions from its own file directly. A cross-file call requires the caller to declare `import "src/path/file.uc";` and the target function to be declared with `export fn`; imports expose only exported functions from that directly imported file. Import paths are normalized, project-root-relative `.uc` paths and must identify a file in the included source set. Imports must precede functions. They control compile-time visibility only; generated output remains flat and does not create UC module namespaces. Aliases, namespaced symbols, and re-exports are unsupported. Unless excluded under UC-PROJECT 4, every discovered `.uc` file is parsed and checked, including files not imported by another source. Function names are unique among functions selected for the current target; `@target` lets Python, JavaScript, and Rust projects use separate implementations and mutually exclusive implementations can reuse a name. Diagnostics identify the originating file and use line and column positions local to that file. Import and source-path diagnostics include UC2060 (invalid import path), UC2061 (self-import), UC2062 (missing imported source), UC2063 (duplicate import), UC2064 (imports used without a multi-source collection), UC2065 (invalid source-unit path), UC2066 (duplicate source-unit path), and UC2044 (cross-file function not visible). `uc project plan --json` includes the ordered `sources` list and never writes files. Source fingerprints include each normalized relative path and source bytes, so renaming or changing any included input makes generated outputs stale.

`UC-PROJECT 4` permits repeated `exclude=<project-relative-path>` fields. For example, `uc project init app --source-root src --exclude src/generated.uc` writes:

```text
UC-PROJECT 4
target=python
sourceRoot=src
output=build/main.py
split=single
exclude=src/generated.uc
```

Each exclusion must be a normalized `.uc` file path beneath `sourceRoot`; directory patterns and globs are not supported. Exclusion happens after recursive discovery, so symlinks anywhere under the source root are still rejected. Excluded files do not enter parsing, diagnostics, imports, or source fingerprints. An import that names an excluded file receives UC2062 because the path is absent from the compilation source set. The plan reports both included and excluded paths. At least one source must remain after exclusions. The manifest's `target` selects one backend; `@target(python|javascript|rust)` scopes functions to that backend but does not change the manifest selection.

In function-split mode, the generated inventory records all input paths and the source file that owns each generated function or launcher. Shared support files have no individual UC owner. Python, JavaScript, and Rust use the same split and cycle rules as UC-PROJECT 2.

## Multi-target manifest

Passing `--targets python,javascript` (or any list of at least two distinct supported targets) to `uc project init` writes `UC-PROJECT 5`. `--target` optionally selects the default target shown to editor integrations; if omitted, the first entry in `--targets` is the default. An explicit default must also appear in the list. For example, `uc project init app --targets python,javascript,rust --source-root src` creates:

```text
UC-PROJECT 5
target=python
targets=python,javascript,rust
sourceRoot=src
output=build
split=single
```

UC-PROJECT 5 accepts either `source=<file.uc>` or `sourceRoot=<directory>`, and may include repeated exact `exclude=<project-relative-path>` fields when a source root is configured. `output` is a project-relative directory for both `single` and `function` split modes. A single-output project writes `output/<target>/main.<extension>`; a function-split project writes its launcher, modules, and inventory under `output/<target>/`. Thus `build/python/main.py`, `build/javascript/main.js`, and `build/rust/main.rs` have separate sidecars and ownership state. Each target is compiled and planned independently, including its `@target`-filtered functions and target-specific split paths.

`uc project plan --json` returns one aggregate object with the configured `targets`, all planned `outputs` and `obsolete` entries, and diagnostics tagged with their `target`; each output path is target-qualified. Planning remains write-free. `uc project build` compiles every target and checks all planned output ownership before writing any generated file, so a source error or detected ownership conflict in any target prevents the build from starting. `--force` applies to conflicting current outputs under the same per-file ownership rules. Builds do not execute any target program. The filesystem update is not crash-atomic across the whole project; each target's split inventory is written after its generated files so a later plan can identify incomplete work.

## Output safety and limitations

The planner checks every planned destination before writing. Each output and its sidecar use the existing per-file temporary/backup commit; a whole multi-file project is not crash-atomic. If the process stops between files, the inventory is written last so the next plan can detect and recover from stale state. Builds do not execute generated code.

Versions 1–4 configure one target and one output layout. Version 5 configures at least two targets and places each target's output in a separate subdirectory. The `target` field is the default target, while `targets` lists the complete build set; `@target(...)` filters individual functions for each backend. Source-level imports are supported only when a source collection is available, so direct one-file `check` and `build` commands cannot resolve an import. Versions 1–5 do not declare framework settings, toolchain versions, arbitrary output roots, or CLI override precedence. Project builds use the same per-output `.ucmanifest` ownership check as direct builds.

## Generated-output sidecar

Every generated file receives a neighboring `<output>.ucmanifest`. Schema 1 records the compiler version, target, an unspecified target toolchain version, hex-encoded source/output basenames, and FNV-1a 64-bit digests for source and output bytes. Direct single-file Python builds use schema 2, which adds a normalized relative source identity and exact hex-encoded source/output snapshots for read-only reverse drift previews. The identity is relative to the output directory when both paths share a volume, and otherwise uses the source basename. Schema 2 retains no absolute paths. The previews detect which side changed but do not parse native code or perform a merge. Multi-source and split project outputs continue to use schema 1. For a multi-source project, the source label is the source-root directory name and the digest covers all ordered path/content pairs. FNV-1a is a change detector for accidental edits, not a cryptographic integrity mechanism.

An unmanaged output is refused. A managed output whose current digest no longer matches its sidecar is preserved as a conflict. `--force` explicitly replaces that output and sidecar. Windows publishes with a same-directory rename after checking the destination and backing up any prior file; other platforms use a same-directory hard link that fails if the destination already exists. Prior files are restored from backups on ordinary failures. No filesystem can atomically replace both files as one operation, so a process or machine crash between the two publishes can leave a recoverable mismatch. Per-file sidecars record source/output digests; the split inventory adds input, symbol, owner, and dependency records.

Future schema versions must define broader source/file directives, output roots, framework/split rules, target/tool versions, and CLI override precedence before those features are implemented. Store relative normalized paths, never secrets or machine-specific absolute roots. Migrations must be explicit and recoverable. A manifest must not grant permission to execute project scripts, plugins, or native blocks.
