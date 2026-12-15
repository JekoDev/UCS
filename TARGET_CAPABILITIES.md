# Target capabilities

Studio supports [direct UC debugging](DEBUGGING.md#direct-uc-debugger) for Python, JavaScript and Rust profiles. All three support typed read-only UC watches with indexing, model fields and `length()`. Target selection filters UC declarations. Debugging the generated JavaScript or Rust runtime remains unsupported.

Studio and the CLI share the [UC interpreter](docs/direct-run.md). Studio uses the active target for filtering, accepts opted-in unsaved sources and can run a single test without a target runtime.

[Direct execution](docs/direct-run.md) supports standalone UC and resolved projects, including a named test, with no external target process. The target profile selects declarations. Database operations are rejected and no HTTP adapter is started.

Studio's [local chat](docs/local-chat.md) is independent of the Python, JavaScript and Rust targets. No compiler path calls a model. Explicit file attachments support UC sources across all targets. Optional project context uses the compiler graph for the active target to summarize calls, imports, models and API handlers. Studio can validate a replacement from an optional model against every configured target before and after diff approval.

The [setup wizard](IDE_SPEC.md#first-run) shows Python, Node.js and Rust PATH candidates without execution. Its target preference initializes new projects only. Framework templates still require Python.

The [interface language](IDE_SPEC.md#interface-language) applies to Studio controls across Python, JavaScript and Rust workspaces. It does not translate project data, target source or compiler diagnostics.

Studio applies the same local appearance profile to UC sources, comparisons and Python, JavaScript and Rust previews. Native interface zoom covers all targets and preserves the independent editor font size. Display preferences do not change emitted source or project configuration.

[Declarative lint rules](PLUGIN_SDK_SPEC.md) inspect names, field counts and distinct direct callees on the Python, JavaScript and Rust project graphs. They cannot change generated code.

Studio can retain the generation graph for the latest accepted unsaved outputs across source navigation on all three targets. Paused validation, renamed source paths and changed buffers invalidate reuse.

[TypeScript consumers of UC declarations](docs/typescript-models.md#import-a-typescript-consumer) can reference original models in parameters, model fields and arrays of models. Scalar wire integer reads use a shared UC decimal conversion on Python, JavaScript and Rust. [Checked literal indices and array lengths](docs/migration-guide.md#checked-array-access) work for dense arrays of scalars and models. [Variable indices and offsets from the end](docs/migration-guide.md#variable-indices-and-offsets-from-the-end) require bounds checks. Array mutation and general computed indices remain unsupported.

`uc migrate` recognizes [UC wire models v1](docs/typescript-models.md#bring-models-back-into-uc) in `.d.ts` files and checks recovered models on all three compiler targets. Arbitrary ambient TypeScript and older unmarked declarations remain native.

[TypeScript model declarations](docs/typescript-models.md) support all current UC model field types in single and function layouts. The declaration file describes wire values. It cannot run UC functions or validate JSON.

Studio applies the project wizard's local generation preferences across Python, JavaScript and Rust. Git setup requires a local Git executable and a project outside any existing repository.

Studio recent projects supports every project target. Source and generated tab references are filtered against the freshly loaded project before restoration.

Studio can reopen recent UC source tabs and generated previews across targets. Generated tabs reopen by path from the current plan. Only unchanged sources with retained snapshots can reconnect coordinated history.

Studio checks rename proposals across configured targets. Undo and redo coordinate the affected UC buffers. Generated files follow the existing manual and automatic generation settings.

Studio restores the saved project preview for every target when the final edited source returns to its saved content. Other unsaved tabs continue to participate in validation.

Studio search options apply to included UC sources across all targets. Regex search uses the desktop Rust engine. Generated outputs remain outside project search.

Project inspection reports four npm dependency groups, known declared frameworks and workspace name matches from package.json. It does not evaluate package scripts, install modules, resolve the workspace or convert JavaScript. Exported TypeScript interfaces and object type aliases in supported modules can generate immutable UC schema drafts for Python, JavaScript and Rust. The importer maps number to finite Float and resolves named relative type-only imports among scanned TypeScript modules. Typed function declarations and const arrows can return scalar results on all three targets. Function blocks support immutable scalar, array and record locals, early returns and Boolean branches. Supported expressions include nested conditionals, nested field reads, strict scalar equality, numeric comparisons, Boolean expressions and text concatenation. Local helpers and relative named function imports support nested calls with checked arguments. Recursion and dynamic dispatch remain native.

Python project inspection reads common requirements files and uses the selected Python 3.11+ interpreter for standard TOML dependency tables. These declarations are report metadata only. Generated programs for Python, JavaScript and Rust do not install or reference the listed packages automatically.

Python migration emits UC loops for Boolean `any` and `all` on all three targets. Generator expressions stop as soon as the result is known. List comprehensions build the complete array first. The generated code requires no target-specific iterator runtime.

Python migration lowers scalar list comprehensions to UC loops with Boolean filters and immutable array extension for Python, JavaScript and Rust. The generated loops use the existing reverse mappings. They do not reconstruct the original Python comprehension.

`arrayAppend(values, item)` returns a new array on all three targets. Python concatenates tuples, JavaScript freezes a new array built with spread syntax and Rust pushes onto an owned vector. The reverse importer accepts the generated forms for supported expressions, including nested appends. Repeated appends may copy a growing prefix on every iteration.

Rust uses unwrapped expressions at statement and argument boundaries. Nested comparisons and logical operators retain explicit operand grouping. This changes generated bytes for affected Rust sources. See [Rust expression mapping](REVERSE_COMPILATION_SPEC.md#rust-expression-mapping) before importing edits from an older build.

[Native project inspection](docs/migration-guide.md) uses an explicitly selected Python interpreter. The Studio import wizard and CLI preview simple frozen Python dataclass schemas and typed decision functions, including [bounded integer calculations](docs/migration-guide.md#checked-integer-calculations) and [finite floating-point calculations](docs/migration-guide.md#checked-floating-point-calculations). [Static calls](docs/migration-guide.md#calls-between-python-functions) can link typed Python functions within a module or across explicit sibling imports. [Scalar updates](docs/migration-guide.md#local-variables-and-branches) include type-preserving compound assignments and merges after conditionals. [Loop conversion](docs/migration-guide.md#lists-and-loops) includes scalar lists, strings, len, for, while and loop control. [Range loops and integer indexing](docs/migration-guide.md#ranges-and-indexing) preserve Python stop and negative offset semantics on all three targets. Studio can create a separate single-target UC project with the reviewed declarations. Other native sources remain references. This is separate from tracked reverse edits.

Studio can add a UC model or field from the Data models view after validation across all configured targets. It supports primitives, model references and arrays. Studio can append a typed initial value to UC constructors. Database migrations remain manual.

Studio can display the physical SQLite schema for validated UC models independently of the selected output language. The diagram does not imply support for executing UC database calls on every target.

Studio displays explicit GET and POST routes for valid single-module Python output. It does not infer HTTP routes from names, host code or generated files.

Studio reads validated model declarations from the compiler graph for Python, JavaScript and Rust. Array references have multiplicity 0..*. Scalar model references have multiplicity 1.

The local Flask and FastAPI catalog starters use UC dbUpdate and dbDelete with a key and an expected product snapshot. The demo retains its single shared token and has no per-user permissions.

Single-module Python supports ordered primary key pages via dbKeys. JavaScript, Rust and function-split outputs reject database calls with UC3004.

Studio and CLI project creation support the SQLite catalog (`--template catalog`) for Flask and FastAPI with the single-file Python target. The browser assets and host are starter files owned by the project. Database creation, dependency installation and execution remain explicit.

Single-module Python output with database calls and explicit HTTP handlers exposes `uc_bind_database_routes` for per-request context factories. The [catalog example](examples/catalog/README.md) demonstrates both Flask and FastAPI. The implicit greeting is outside this registration mechanism.

[SQLite schema export](docs/sqlite-schema.md) works across Python, JavaScript and Rust project targets in single and function split modes. It generates SQL independently of runtime code. The optional `sqlite-python` export adds Python 3.12 insert, get, page, update and delete operations for UC tuples. Single-module Python supports `dbGet`, `dbPage`, `dbInsert`, `dbUpdate` and `dbDelete` with explicit host binding. JavaScript, Rust and function split output reject these operations with UC3004.

Python single-module GET routes can return a model or an array of models. The Flask and FastAPI starters, /ui, OpenAPI export and TypeScript client support these responses. Int fields travel as decimal strings. POST routes accept a model or model array and validate the JSON body before the handler runs. Standalone codecs, split routes and non-Python HTTP targets remain unsupported.

Model arrays work in single and split outputs. Python uses tuples of model tuples, JavaScript uses frozen arrays of frozen model values and Rust uses vectors of generated struct values. Indexing and iteration preserve the element type. Model reverse mapping remains unsupported.

Single-file and split builds support immutable models. Python uses tuples, JavaScript uses frozen arrays and Rust uses cloneable tuple structs. Field indices follow declaration order. Nested projections and constructor calls use the same layouts recursively. All targets enforce the same limits of 32 levels and 512 expanded leaf fields to bound inline value sizes in Rust. These internal layouts have no stable serialization contract. Native reverse import of model expressions is unsupported.

For model and model-array equality Python compares tuples, Rust derives PartialEq on model structs and JavaScript emits a recursive comparison for frozen arrays. All targets require the same nominal type before lowering. Comparisons traverse nested fields and ordered array elements.

Primitive array equality compares primitive elements in order on all three targets, including in function-split code. Python uses tuple equality and Rust uses vector equality. JavaScript uses a length check and strict element comparisons. Each generated comparison evaluates both operands once.

Windows packaging verifies MSI destinations, shortcut targets and upgrade rows locally. The separate hosted install and repair test is defined but has no verified run yet.

Windows x64 packages include a draft dependency inventory. This inventory covers the selected Cargo graphs and non-development npm dependencies. It does not cover user toolchains or generated application dependencies.

The Studio debug client module has a Python end-to-end protocol test using Node as its transport host. Studio also hosts the Python adapter for checked editor drafts. At each mapped Python stop the session view marks the token at the UC statement start. Breakpoints in Studio remain line-based.

All three targets export standalone debug snapshots. The [external Python adapter](DEBUGGING.md) supports UC stepping and breakpoints for main and selected tests. Live JavaScript and Rust debugging remain open.

Studio can locate failed assertions in single and batch tests for Python, Node.js and Rust. This depends on recognized local runtime diagnostics and the exact generated program. Historical results, timeouts and other traps have no assertion location.

Python, JavaScript and Rust support `@test` discovery and single-test generation. CLI discovery reads saved files. Studio includes editor drafts. Test previews always use a standalone program, including in function-split projects. Output layout validation stays with the ordinary project plan. Studio can run one explicitly confirmed test locally using CPython, Node.js or rustc and display its exit result and output. Run visible executes the filtered list sequentially with progress, per-test output and a final summary. Local per-project history preserves up to 30 recent runs across restarts, including cancelled batches and unsaved draft runs.

Local Windows x64 verification passed with CPython 3.12.13, Node.js 24.13.1 and Rust 1.85.0. The [test plan](TEST_PLAN.md#windows-toolchain-verification) records coverage and differences from the minimum patch versions.

Studio live validation and multi-target CLI plans and builds reuse file-local syntax across Python, JavaScript and Rust. Reuse requires an exact match of the relative path and source text. Imports, target filtering, semantic analysis, output layout and generation still run for every target. This is partial incremental compilation.

Alt+F12 locates the generated statement from UC for Python, JavaScript and Rust in both output layouts. Target filtering, cursor position, output identity and dirty buffers are checked during navigation.

Python, JavaScript and Rust generated previews can jump to a UC statement in both output layouts. This includes the Live split pane and unsaved buffers. Statement navigation uses the current line map and does not execute target tools.

Studio supports cancelling a native check independently for each target during preparation or while the checker runs. Preparation stops at stage boundaries.

Studio supports explicit native validation of single and function-split outputs. CPython compiles source in memory and Node.js checks syntax per file. Rust checks the entry point and referenced modules with metadata emission. These checks do not prove successful linking, import resolution at runtime or program behavior.

Studio can locate CPython, Node.js and rustc on PATH and check stable versions on request. The result compares version numbers only. It does not certify the availability of linkers, dependencies or build profiles.

UC function documentation follows the active target for language server requests in Studio. Documentation comments do not generate native docstrings.

Assertions use explicit checks in every target, including optimized Python and Rust programs. They are supported in both single-file and function-split outputs. Direct Python, JavaScript and Rust builds support reverse edits to canonical `_uc_assert` or Rust `_uc_assert_message` statements with a mapped Bool condition and optional String message. An independent condition edit can merge with adding, editing or removing the message. Removing a concurrently edited message raises a conflict.

Python, JavaScript and Rust support target-filtered semantic highlighting in UC source. Generated code retains native syntax highlighting.

UC source saves check for external edits before generation for every target. The three-way review applies to UC files only. Native output conflicts continue to use ownership checks.

Python, JavaScript and Rust support read-only comparison of saved and live generation plans in Studio. Selective change restoration applies only to UC source buffers.

UC Studio compares live Python, JavaScript and Rust outputs with the saved plan by path and content. Split manifests and removal decisions remain part of the disk-based plan.

UC source formatting runs before target selection. The CLI, LSP and Studio use the same token-preserving formatter. Generated previews remain read-only.

UC source supports quick fixes for missing semicolons, parameter colons, closing parentheses, brackets and braces, and closing angle brackets in array types. Suggestions are syntax checks shared by all targets. Semantic repairs remain unsupported.

Type hints use the selected Python, JavaScript or Rust target during UC analysis. They cover unannotated local variables and loop bindings in single-file and function-split projects. Native previews do not show UC type hints.

Generated function names, parameters, local bindings and loop variables support navigation to UC declarations for Python, JavaScript and Rust in single-file and function-split previews. Native validation for all three targets can also jump from an exactly mapped generated line to the corresponding UC statement. The map is temporary.

Python, JavaScript and Rust function-split plans expose the owning UC source path. Live split uses it to follow functions, including ones with custom output paths. Single-file generation continues to show one file per target.

Manual preview uses the same unsaved multi-file inputs as live validation across supported targets. The command leaves source and generated files untouched. An enabled Auto Generate timer remains independent.

Live split supports read-only Python, JavaScript and Rust code beside UC, including function-split code. The highlighted change is a text comparison and does not provide a source map.

Live previews reuse in-memory compilation for Python, JavaScript and Rust in single-file and function-split projects. Split inventory metadata becomes available with the saved plan. Live results never authorize writes.

The local minimap works in UC source and read-only generated previews independently of the compiler target. Navigation changes only the cursor and scroll position.

UC Studio derives function and control-flow breadcrumbs and nine snippet templates from UC syntax for all targets. The templates insert editable source and do not guarantee semantic validity in the surrounding project.

UC signature help resolves local functions, unambiguous directly imported exports for the selected target, and the built-ins `print`, `length`, `dbGet`, `dbPage`, `dbInsert`, `dbUpdate` and `dbDelete`. It operates on UC source only.

UC Studio provides read-only syntax highlighting and folding for Python, JavaScript and Rust output previews. Native compiler validation and native language servers remain separate capabilities.

Status definitions: **Implemented** means code exists and the listed evidence has passed; **Partial prototype** means a narrow, tested slice exists without a general support claim; **Planned** means it is in the roadmap; **Unsupported** means UC diagnoses or does not provide the capability.

| Target | UC parsing | Semantic check | Forward generation | Function split | Native syntax/build validation | Reverse import | Round-trip editing | Debugging | Framework integration | Conformance evidence |
|---|---|---|---|---|---|---|---|---|---|---|
| Python 3.12+ | Implemented for v0.1 + v0.2 Float, v0.3 immutable arrays, v0.4 Unicode string length, v0.5 Unicode scalar indexing, v0.6 array iteration, v0.7 loop control, v0.8 string iteration, v0.9 assertions and v0.10 array equality | Implemented for v0.1 + v0.2 Float, v0.3 immutable arrays, v0.4 Unicode string length, v0.5 Unicode scalar indexing, v0.6 array iteration, v0.7 loop control, v0.8 string iteration, v0.9 assertions and v0.10 array equality | Implemented for v0.1 + v0.2 Float, v0.3 immutable arrays, v0.4 Unicode string length, v0.5 Unicode scalar indexing, v0.6 array iteration, v0.7 loop control, v0.8 string iteration, v0.9 assertions and v0.10 array equality | One module per function; import cycles rejected; `@folder`/`@file` paths supported | No CLI validator; Windows syntax/runtime fixtures passed locally, hosted matrix pending | Partial support for print, calls, assertions, returns, conditions, loop iterables, assignments and direct local initializers including array literals, equality, indexes and length | Unsupported | Studio Python pilot | Flask 3.1.3 and FastAPI 0.168.0 templates with typed bindings | Partial fixture coverage, including Float, array iteration/loop control/runtime/bounds, and Unicode scalar string-length/indexing cases; not a full conformance suite |
| JavaScript (Node.js 24+, BigInt) | Implemented for v0.1 + v0.2 Float, v0.3 immutable arrays, v0.4 Unicode string length, v0.5 Unicode scalar indexing, v0.6 array iteration, v0.7 loop control, v0.8 string iteration, v0.9 assertions and v0.10 array equality | Implemented for v0.1 + v0.2 Float, v0.3 immutable arrays, v0.4 Unicode string length, v0.5 Unicode scalar indexing, v0.6 array iteration, v0.7 loop control, v0.8 string iteration, v0.9 assertions and v0.10 array equality | Implemented for v0.1 + v0.2 Float, v0.3 immutable arrays, v0.4 Unicode string length, v0.5 Unicode scalar indexing, v0.6 array iteration, v0.7 loop control, v0.8 string iteration, v0.9 assertions and v0.10 array equality | CommonJS .cjs modules; import cycles rejected; `@folder`/`@file` paths supported | No CLI validator; Windows syntax/runtime fixtures passed locally, hosted matrix pending | Partial support for print, calls, assertions, returns, conditions, loop iterables, assignments and direct local initializers including array literals, equality, indexes and length | Unsupported | Unsupported | Unsupported | Partial fixture coverage, including Float, array iteration/loop control/runtime/bounds, and Unicode scalar string-length/indexing cases; not a full conformance suite |
| Rust (`rustc` 1.85+) | Implemented for v0.1 + v0.2 Float, v0.3 immutable arrays, v0.4 Unicode string length, v0.5 Unicode scalar indexing, v0.6 array iteration, v0.7 loop control, v0.8 string iteration, v0.9 assertions and v0.10 array equality | Implemented for v0.1 + v0.2 Float, v0.3 immutable arrays, v0.4 Unicode string length, v0.5 Unicode scalar indexing, v0.6 array iteration, v0.7 loop control, v0.8 string iteration, v0.9 assertions and v0.10 array equality | Implemented for v0.1 + v0.2 Float, v0.3 immutable arrays, v0.4 Unicode string length, v0.5 Unicode scalar indexing, v0.6 array iteration, v0.7 loop control, v0.8 string iteration, v0.9 assertions and v0.10 array equality | One module per function; cyclic calls supported; `@folder`/`@file` paths supported | Windows generated fixture checks passed locally, hosted matrix pending | Partial direct-file support for canonical Rust statements, calls, arrays, array equality, loops and locals | Unsupported | Unsupported | Unsupported | Partial fixture coverage, including Float, array iteration/loop control/runtime/bounds, and Unicode scalar string-length/indexing cases; not a full conformance suite |
| TypeScript | Via Python web project | Web binding and @api | GET client module only | Unsupported | External tsc test | Unsupported | Unsupported | Unsupported | Flask and FastAPI clients | Strict TypeScript 5.9.3 and live Node 24 requests |
| HTML / CSS / SQL | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Unsupported | Separate declarative models are planned; no claims yet |

All capability statements apply only to constructs specified in [LANGUAGE_SPEC.md](LANGUAGE_SPEC.md). Every other requested language, markup, database, shell, infrastructure, shader, and game target remains unsupported and unevaluated. Passing the current runtime fixtures is not full target support. The minimum versions are CPython 3.12, Node.js 24, and `rustc` 1.85.0. Comprehensive syntax validation remains open; cross-platform CI is configured for these floors but has not yet run after the baseline change.

The separate editor-protocol capability is a **partial LSP prototype**. `uc lsp` advertises incremental document synchronization, applies ordered full-text or ranged changes using UTF-16 positions, and rejects stale versions or invalid edit sequences without partially mutating an open document. Diagnostics are recomputed after accepted changes. UC Studio uses a generated Lezer grammar with CodeMirror's incremental parser and syntax highlighting; frontend tests cover the compiler v0.1 fixture, all current examples, selected rejected syntax, malformed-input recovery, and editor updates. The overall editor milestone remains partial because broader IDE/runtime validation and full grammar-conformance coverage are open. This protocol support does not change native target or language conformance claims in the table.

At the project layer, all three current targets can consume UC-PROJECT 3/4 recursive source roots in single-output and function-split modes; version 4 can exclude exact `.uc` source paths. UC-PROJECT 5 can build any list of at least two supported targets in one invocation, with target-specific output directories, an aggregate write-free plan, and a preflight that checks all target diagnostics and output ownership before generation begins. `@target` selects backend-specific functions before checking, generation, and split-output path validation; inactive-target explicit paths do not invalidate that target's plan. Limited source-level `import`/`export` visibility is supported: imports name project-relative source paths, and cross-file calls require a direct import and an exported target function. This does not add namespaces, aliases, re-exports, or change the limited language and conformance claims in the table. The latest 209-test workspace run covers arrays, Unicode scalar string length and indexing, array iteration, innermost-loop control, incremental LSP range synchronization, cross-target binary64 Float output, Float reverse proposals/applies on Python and JavaScript, formatting checks over 256 deterministic bit patterns (non-finite patterns are skipped), trap cases, and all ten read-only MCP tools. CI is configured to check the minimum versions on all three supported operating systems; that exact-floor matrix remains pending.


The separate CLI agent API is a **partial prototype**: `uc mcp [uc.project]` offers ten read-only tools for project inspection, included `.uc` source reading, single-function addition/update/removal proposals, compiler diagnostics, typed function/parameter/local symbol listing, stable-ID symbol inspection, validated semantic rename proposals, and filtered symbol search for configured targets over MCP stdio. Rename and function addition/update/removal proposals return source-local changes only after checking every configured target and do not write files. Function addition is limited to one appended function in an existing included source; function update preserves a function's name and export visibility; function removal is limited to typed declarations and withholds edits when references or project requirements make validation fail. Project scope is fixed at server startup, and the tools do not execute generated code or access the network. `uc agent preview` displays and revalidates saved proposals without writing. `uc agent apply` applies saved rename/function proposals with exact per-file `--accept` paths, byte-range freshness checks, all-target validation, a rollback-backed source/audit/checkpoint transaction, and no generated-code execution. `uc agent undo` restores only the latest accepted agent apply when changed source bytes still match and the restored project remains valid; a later apply replaces the one-step checkpoint. `uc agent audit` validates and displays the local JSONL history. Fine-grained permissions, audit retention controls, other semantic edits, REST or IPC, provider integration, and a Studio panel remain unimplemented. The latest `cargo test --locked --offline --workspace` run passes 186 tests, including array runtime, ordered iteration and loop diagnostics, nested-loop control, editor/agent loop-symbol operations, incremental LSP range changes, loop-aware function-split dependency checks, index-bounds cases, and the preview/apply/undo/audit lifecycle coverage.

Direct single-file Python, JavaScript and Rust builds record schema 2 baseline snapshots. `uc reverse preview` can propose edits to `_uc_print(...)` arguments, standalone function calls, assertions, return expressions, `if` and `while` conditions, `for` iterables, assignment values and direct local initializers that use literals, local references, grouping, unary/binary operators, or calls to uniquely resolved UC functions with recursively mapped arguments. Mapped expressions support binary Float arithmetic through the five generated checked helpers. Native function calls map by stable function symbol ID and name. Preview metadata includes function and symbol kind/name/ID, UC source location, and old/new source expressions; legacy literal-named JSON fields remain available as aliases. Recursive three-way value merging combines disjoint edits in supported expression trees when their symbol, operator, and call structure remains mappable; overlapping leaf edits return structured conflict details. The JSON diagnostics array classifies unsupported syntax, native layout changes, ambiguous mapping, and mapped conflicts; line preflight aggregates independent line-level issues with baseline/current text. Independent print and local-initializer edits in the same function can be preserved when symbol identity and other function text remain mappable. Replacing an expression with an embedded comment is rejected. Each native edit must match the original UC statement offset, kind, value and symbol in a byte-verified regeneration of the baseline. Bare returns and changing statement kinds are unsupported. Repeated expressions and identical Python declaration and assignment lines are distinguished by their origins. `apply --accept` writes a conflict-free proposal with a recovery checkpoint, and `undo` restores it only if the UC source, generated output, and manifest have not since changed. Unsupported edits and ambiguous overlaps are reported. General native-language parsing, broader reverse edits, general semantic merging, and round-trip editing remain unsupported. Source-root projects with one output per target can reconstruct the build from unchanged UC files or an opt-in `--reverse-baseline` snapshot and import one edited output into multiple sources. Project apply and undo can require matching JSON previews via `--reviewed-stdin`. Preview a restoration after reopening with `uc reverse preview-undo uc.project --json`. Studio requires this check and per-file approval after comparison. Open project UC tabs offer explicit reload or merge after detecting disk changes. Unavailable tabs require confirmation before closing. Missing sources previously read while included can be recovered after plan refresh. Both open tabs and retained drafts offer Save copy. Studio detects external output changes through metadata polling and a read-only plan check. The Windows watcher also checks filesystem change time to catch same-length replacements with restored modification times on supporting volumes. Reviewed finish reconciles the selected output and manifest with current UC and consumes the project checkpoint. Function-split outputs remain unsupported. Regression tests cover nested function calls on Python/JavaScript, independent argument and call-site edits, mismatch rejection, overlapping merge conflicts, clean-preview byte identity, and diagnostic output.

JavaScript output uses `BigInt` literals and therefore requires a runtime with `BigInt` support. Minimum versions are CPython 3.12, Node.js 24, and `rustc` 1.85.0; the CI run at these exact floors remains pending.

## v0.11 API routes

Single-module Python emits `@api` metadata for the [web templates](FRAMEWORK_ADAPTER_SPEC.md#uc-get-routes). JavaScript, Rust and function-split layouts report UC3003 for an active handler. In a multi-target project use `@target(python)` before `@api` and keep calls to that function in Python-only code.

The [TypeScript client](docs/framework-adapter-guide.md#generate-a-typescript-client) can be exported from Studio or the CLI. A general TypeScript backend for UC programs remains unsupported.

Flask and FastAPI projects can export [OpenAPI 3.1 documentation](docs/framework-adapter-guide.md#export-openapi-documentation) for checked UC GET declarations without running Python. Native-only routes are omitted.

## Other requested targets

Every entry below is currently **unsupported and not evaluated** for parsing, semantic validation, generation, native build, reverse import, round-trip editing, debugging, framework integration, and full testing.

- **General languages:** C, C++, C#, Java, Kotlin, Swift, Objective-C, Go, PHP, Ruby, Dart, Lua, Luau, Perl, R, Julia, Scala, Groovy, F#, OCaml, Haskell, Elixir, Erlang, Clojure, Common Lisp, Scheme, Racket, Zig, Nim, D, Crystal, V, Odin, Pascal, Object Pascal, Delphi, Free Pascal, BASIC, Visual Basic .NET, PureBasic, FreeBASIC, Fortran, COBOL, Ada, architecture-specific Assembly, GDScript.
- **Web/UI:** HTML, CSS, SCSS, Sass, Less, JSX, TSX, XML, SVG, XAML, QML, Razor, Vue SFC, Svelte.
- **Data/query:** PostgreSQL SQL, MySQL SQL, MariaDB SQL, SQLite SQL, T-SQL, PL/SQL, GraphQL, NoSQL schemas and queries.
- **Shell/automation:** Bash, POSIX Shell, PowerShell, Windows Batch, Fish.
- **Infrastructure/configuration:** JSON, YAML, TOML, INI, Dockerfile, Docker Compose, Terraform HCL, Kubernetes, GitHub Actions, Makefiles, CMake.
- **Shaders/accelerators:** GLSL, HLSL, WGSL, CUDA, OpenCL, Metal Shading Language.
- **Game targets:** Unity C#, Unreal C++, Godot GDScript/C#, GameMaker Language, Lua-based engines, WebGL, WebGPU.

## Framework inventory

The [Flask and FastAPI adapters](FRAMEWORK_ADAPTER_SPEC.md) support Python single-module output and check the UC signature of the GET handler. Reviewed switching covers byte-matching starter templates in both directions. Both starters render HTML forms at `/ui` from the same parameter names. A same-framework update covers exact greeting-only and GET-only app.py templates. Custom native code still requires manual migration. The following candidates remain unevaluated and unsupported. Vanilla JavaScript, React, Vue, Angular, Svelte, Solid, Next.js, Nuxt, Astro; PHP without a framework, Laravel, Symfony, Node.js, Express, Fastify, NestJS, Django, ASP.NET Core, Spring Boot, Ruby on Rails, Go HTTP frameworks, Rust web frameworks; Tauri, Electron, Qt, GTK, Avalonia, WPF, WinUI; React Native, Flutter, Capacitor, native Android, native iOS, and .NET MAUI.
