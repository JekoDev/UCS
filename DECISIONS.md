# Architecture decisions

## UC-ADR-041 - Desktop project search

Use the already locked regex 1.13.2 crate directly in Studio under MIT. Keep the existing literal matcher for overlapping matches and ASCII case handling. Compile a regular expression once per request with bounded program and DFA cache sizes. Process individual lines and report partial results at resource limits. The compiler and generated applications have no new dependencies.

## UC-ADR-040 - Scoped database writes

Keep database scopes read-only by default. Require explicit permission for nested model writes and group the scope under one savepoint inside an existing transaction. Propagate write effects through the typed call graph to protect declared GET handlers and the implicit web root. Preserve the host's responsibility for row-level authorization and commit.

## UC-ADR-039 - Explicit database read contexts

Keep database paths and credentials outside generated UC. Resolve the model at compile time. Require the host to supply an authorized connection and matching adapter in a limited context. Use an expiring context variable to support nested calls without leaving a connection available in copied contexts. Keep direct reads Python-only until other targets have a matching adapter.

## UC-ADR-038 - Explicit Python data access

Generate a standalone SQLite adapter from ordered model metadata. Bind data as SQL parameters, resolve identifiers from the generated layouts and keep connection ownership with the application. Require a transaction for every write and isolate each operation with a savepoint. Require the previous typed value for updates and deletes to prevent overwriting a different current value without changing the existing schema. Keep referenced models because they may be shared. Use keyset pagination and limit expansion of nested reads. Generation never imports the adapter or opens a database.

## UC-ADR-037 - SQLite schema export

Use separate integer keys to avoid inferring identity from model field names. Keep array order and duplicates with position keys. Reject ambiguous SQLite names and validate all targets before writing. Reuse reviewed create-only export so generating code never runs database commands.

## UC-ADR-036 — Explicit POST model requests

Declare POST separately from GET so a request body is never inferred from an edit to a parameter type. Retain one path per client method. Use a separate route table to keep older templates from publishing a POST handler as a GET endpoint. Both adapters share the generated decoder. Bound request bytes to 1 MiB and decode Int from decimal text. Keep the previous GET-only form sources frozen for exact adapter upgrades.

## UC-ADR-035 — Structured HTTP responses

Wrap only the HTTP callable to preserve ordinary typed UC calls. Keep the existing message envelope and encode Int fields as decimal strings to avoid rounding large values in JavaScript. Emit reachable response models with runtime guards and OpenAPI references. Keep the previous string form template available for exact, reviewed upgrades. The native FastAPI schema expands fields inline while the CLI uses reusable components.

## UC-ADR-034 — Nominal equality by value

Extend UC-ADR-033 to compare values of the same model type. Resolve compatibility statically before lowering. On JavaScript, compare the frozen array layouts recursively inside a named function expression so arguments are evaluated once and split output requires no new import. Keep primitive array emission unchanged to preserve its reverse mapping.

## UC-ADR-033 — Arrays of nominal model values

Retain a single array dimension and add model names to the element type. Follow model-array dependencies when validating schemas to preserve the acyclic contract. Expand the element schema once for the layout budget. Keep model array equality disabled until equality is specified for models, because host array comparisons disagree on nested values.

## UC-ADR-032 — Nested models with bounded value layouts

Extend UC-ADR-031 to permit acyclic model fields. Check dependencies using an explicit stack and reuse the depth and leaf count of completed definitions. Reject cycles at the closing field. Bound layout expansion consistently for all targets because repeatedly embedding a pair of earlier values doubles Rust storage at every level. The limits constrain each value, without guaranteeing that an entire function fits the runtime stack.

## UC-ADR-031 — Immutable nominal models

Resolve model names across the compilation before checking function bodies. Check constructors against ordered fields and lower reads to fixed indices. This preserves static field checking across split outputs without introducing per-module runtime dependencies in Python or JavaScript. Keep the public contract in UC and reject nested types until recursive layouts and ownership have defined semantics.

## UC-ADR-030 — OpenAPI export from saved UC routes

Use the typed handler set and the language server's function documentation extraction. This gives both starter frameworks the same offline specification and avoids loading project Python code. Limit Studio file reads to explicit OpenAPI filenames. Reuse the client export review and creation checks. The existing FastAPI environment supplies a second model parser for local integration tests. No additional dependency is required.

## UC-ADR-029 — Review TypeScript export in Studio

Compare existing clients as read-only text. Create an additional file only after reviewing the destination and generated module. The compiler recomputes the module before writing and only accepts a byte-identical result. The preview is never written directly. The Studio dialog bounds reads to 1 MiB and restricts filenames to the workspace root. Use the CLI for other project-relative locations.

## UC-ADR-028 — TypeScript client from checked web routes

Derive the client from the same typed program used for the framework binding. Path keys preserve endpoint identity across UC function renames. Native Fetch and URLSearchParams handle transport and encoding. Use a separate create-only export and byte comparison so ordinary generation leaves frontend sources untouched. The optional consumer test uses an external TypeScript 5.9.3 compiler (Apache-2.0 per its distribution header). No added runtime package or compiler distribution is required.

## UC-ADR-027 — Optional web browser integration checks

Use a separately installed Puppeteer 24.37.5 (Apache-2.0 according to its package manifest) for local keyboard, layout and request checks against newly generated starters. Supply the browser executable explicitly and use a temporary profile. The test sits outside the application dependency graph. Neither Puppeteer nor a browser is bundled with generated projects or required by ordinary workspace tests. Both tested browsers share Chromium, so independent engine coverage is still open.

## UC-ADR-026 — Derive development forms from route metadata

Both web adapters already know every path and ordered query key. Render a form per endpoint from that table to keep field names in sync across source edits. Use native HTML GET forms, with optional JavaScript for inline responses. Embed the page in app.py so upgrading a known adapter still requires approval of only one file. This adds no dependency, template interpreter package or build step. General UC page definitions remain open.

## UC-ADR-025 — Reviewed upgrades of greeting adapters

The same-framework review can replace a known earlier app.py after a full byte comparison. Changes to UC sources, tests or dependencies would exceed the requested adapter update. Preserve these files even if they differ from the latest template. Reuse the reviewed transaction and keep ordinary Generate independent of adapter updates. Edited native handlers still need manual migration.

## UC-ADR-024 — Explicit GET declarations

Carry an optional path in the typed program and emit plain Python metadata. This keeps framework imports and HTTP request processing in the user-owned adapter. Function names can change without moving an endpoint. Query parameter names remain observable. Explicit annotations prevent accidental registration of every exported helper. Restrict the first version to literal paths and String values so neither adapter has to infer conversions. Existing adapters require a reviewed manual update. No additional dependency is required.

## UC-ADR-023 — Switching web templates after review

The CLI recomputes the plan under the current compiler and requires an exact match with the reviewed JSON plus acceptance of every changed path. It constructs replacement bytes only from built-in templates and the existing framework line. The four native starter files must match the current adapter byte for byte. Any custom route, dependency, test or guide requires manual migration. The existing transaction stages expected bytes with backup and rollback. UC inputs and generated modules are read-only during a switch. There is no package installation or server lifecycle action.

## UC-ADR-022 — FastAPI template and comparison

The second Python adapter reuses the UC function contract and generated module. The native application owns HTTP conventions. Template dependencies are installed separately by the developer. The tested wheel metadata identifies FastAPI 0.168.0 (MIT) for routing and OpenAPI, Uvicorn 0.56.0 (BSD-3-Clause) for the local ASGI server and HTTPX 0.29.0 (BSD-3-Clause) for in-process ASGI tests. No Python dependencies are bundled with Studio.

A comparison reports exact byte differences from the current built-in templates. A difference may be a user edit, a line-ending change or an earlier template. The tool does not overwrite these files. Repeated query keys demonstrated why a shared UC signature alone cannot guarantee identical HTTP behavior.

## UC-ADR-021 — Explicit Flask binding in project format 6

A generated module could pass UC type checking while lacking the function imported by the Flask template. Version 6 declares the binding explicitly. A typed validation callback runs before generation, with source coordinates localized by UC core. Plain projects retain their existing formats. Automatic migration would assume ownership of user-edited Flask files, so earlier templates require an explicit manifest change.

## UC-ADR-020 — Flask project creation

Flask is an optional dependency of the example application. The [Flask 3.1.3 distribution](https://pypi.org/project/Flask/3.1.3/) declares BSD-3-Clause in its wheel metadata. UC ships a requirements file template without Flask code. Users install the framework in their own Python environments. The adapter reuses the compiler's Python symbol renderer. Native routes and tests are written once to a new directory so regeneration cannot silently replace user changes. Framework migration and native route validation remain open.

## UC-ADR-019 — Structural comparison for primitive arrays

Immutable arrays compare by length and ordered values. An empty literal can infer its type from a typed peer. Python tuples and Rust vectors already implement the required comparison for UC primitive types. JavaScript emits an inline function with two parameters so calls run exactly once and existing programs keep their generated baselines. The CLI recognizes only the exact generated comparison form for reverse import. No dependency or runtime package is added.

## UC-ADR-018 — Resolve project inputs in process

Studio and the CLI share the internal `uc-project` crate for manifest versions 1 through 5, source traversal, exclusions and output paths. It contains existing project code and depends only on the workspace's `uc-core`. No external package or additional third-party license is introduced. Every live validation resolves the current manifest and source tree. This avoids launching the CLI for discovery and keeps new sources visible without a cache invalidation protocol. The CLI remains responsible for planning, ownership checks and writing outputs.

## UC-ADR-001 — Small typed compiler slice before IDE work

**Status:** accepted for the initial prototype; dependency-free scope applies to `uc-core`.  
**Decision:** Implement a defined UC v0.1 subset and validate target semantics before building the desktop IDE, framework adapters, or bidirectional synchronization. Python was the first target; JavaScript followed after the Python runtime fixtures passed.  
**Reason:** Research shows that target count alone does not demonstrate semantic portability; source maps do not implement reverse compilation. Runtime fixtures make the language and capability boundary measurable.  
**Revisit when:** Both current targets pass a broader conformance suite and the multi-file project/manifest format is defined.

## UC-ADR-002 — Rust standard library compiler core

**Status:** accepted for the initial prototype.  
**Decision:** Use a Rust workspace and handwritten lexer/parser; keep `uc-core` free of third-party dependencies and keep the CLI dependency set small.  
**Reason:** This gives a portable native CLI and library boundary while keeping the dependency and license audit small. The grammar is currently small enough for a Pratt parser. Tree-sitter remains a later editor parsing candidate. The LSP layer now uses `serde_json`; see UC-ADR-006.  
**Revisit when:** Grammar growth or editor recovery demonstrates a concrete need for generated/incremental parsing.

## UC-ADR-003 — Python as first native target

**Status:** accepted for the initial prototype.  
**Decision:** Emit ordinary Python source and implement UC Int64 arithmetic checks in generated helpers.  
**Reason:** Python is readily available for runtime conformance checks, but its arbitrary-precision integers and division semantics differ from UC, so explicit lowering is necessary.  
**Revisit when:** Cross-platform conformance and native validation have run; TypeScript is the next candidate.

## UC-ADR-004 — MIT project license

LeafyPaw selected the [MIT License](LICENSE) for its own UC and UC Studio code on 15 December 2026. Copyright (c) 2026 LeafyPaw. LeafyPaw subsequently authorized public access to the GitHub repository. The Windows packages remain a draft pending distribution review. Third-party components retain their own licenses. Review notices and generated artifacts before distribution.

## UC-ADR-005 — JavaScript before TypeScript

**Status:** accepted for the prototype.  
**Decision:** Add a JavaScript backend using `BigInt` as the second target; defer TypeScript.  
**Reason:** The local environment includes Node.js for execution tests but does not include `tsc`. JavaScript's native `BigInt` supports exact range checks for UC `Int`; the backend still requires broader cross-platform fixtures.  
**Revisit when:** A TypeScript compiler baseline is available and the target needs typed output or project-level TypeScript features.

## UC-ADR-006 — Use serde_json for LSP transport

**Status:** accepted for the compiler-backed diagnostics server.  
**Decision:** Use `serde_json` in the CLI for LSP JSON-RPC payload parsing and serialization. Keep the compiler core dependency-free.  
**Reason:** LSP messages are nested JSON with Unicode and escaping rules; a mature parser is less error-prone than a custom implementation. `serde_json` 1.0.154 declares `MIT OR Apache-2.0`, and its runtime dependency tree is recorded in RESEARCH.md.  
**Revisit when:** dependency/license audits identify a conflict, or a maintained protocol crate provides a materially better fit.

## UC-ADR-007 — Rust as a checked native-source backend

**Status:** accepted for the prototype; conformance remains partial.
**Decision:** Add standalone Rust source generation with UC `Int` mapped to checked `i64` helpers and no generated runtime dependency.
**Reason:** The local Rust toolchain can compile and execute generated fixtures, providing a third backend with exact signed 64-bit arithmetic semantics.
**Revisit when:** broader cross-target conformance evidence is available or the Rust 1.85 minimum no longer matches generated-code requirements.

## UC-ADR-008 — Tauri and CodeMirror for the UC Studio prototype

**Status:** selected for the initial desktop-shell prototype; runtime and cross-platform acceptance are pending.  
**Decision:** build UC Studio with Tauri 2, CodeMirror 6, Vite, and small ES modules. Keep project/compiler work in the Rust backend and reuse the existing `uc` CLI through a fixed executable path and argument list. Keep Electron + Monaco as the fallback if system webview differences or editor feature gaps block the required workflow.  
**Reason:** the PRD prioritizes a resource-conscious, local-first desktop app, and the compiler is already Rust. Tauri uses platform webviews instead of packaging Chromium; CodeMirror is modular and allows the product to include only the editor behavior it needs. Electron + Monaco offers a more uniform renderer and broader editor surface, at the cost of packaging Chromium/Node and still not providing the VS Code extension system. The Windows installer uses Tauri's offline WebView2 installer to support setup without internet when the runtime is missing; the documented approximate 127 MB size increase is an accepted prototype tradeoff pending packaging measurements. See [UC_STUDIO_PLATFORM_SPIKE.md](UC_STUDIO_PLATFORM_SPIKE.md) for the comparison and measurement plan. [Tauri WebView2 offline installer](https://v2.tauri.app/distribute/windows-installer/#offline-installer).  
**Revisit when:** Windows, macOS, and Linux spikes have measured startup, memory, editor latency, keyboard/screen-reader behavior, and packaging.

## UC-ADR-009 — Isolate outputs for multi-target projects

**Status:** accepted for UC-PROJECT 5.
**Decision:** A project that selects two or more targets stores them in `targets=...`, keeps `target=...` as the default editor/LSP target, and places every backend's outputs beneath a target-named subdirectory. `plan` aggregates target-qualified outputs and diagnostics. `build` completes source checking and output-ownership preflight for all configured targets before writing; function-split inventories are written last within each target directory.
**Reason:** Separate output roots prevent collisions between backends, make each file's ownership metadata unambiguous, and keep versions 1–4 backward compatible. All-target preflight ensures a source or ownership error does not leave a build that was only partly generated by the normal error path.
**Revisit when:** Framework layouts, target-specific options, or whole-project crash recovery need a richer output-root and transaction model.

## UC-ADR-010 — Immutable primitive arrays for the v0.3 working extension

**Status:** accepted for the v0.3 working extension; broader collection design remains open.  
**Decision:** Add one-dimensional `Array<T>` values with `T` restricted to `Int`, `Float`, `Bool`, or `String`. Arrays are immutable, zero-based, bounds checked, and expose `length(array)`. Empty literals require an `Array<T>` context.  
**Reason:** Python tuples, frozen JavaScript arrays, and Rust-owned vectors can implement the same observable read-only value behavior without a UC runtime package. Keeping mutation and nested containers out of this slice avoids target-specific aliasing rules while preserving cross-target value semantics.  
**Revisit when:** A list/collection design defines mutation, ownership, aliasing, equality, iteration, and target behavior across all supported backends.

## UC-ADR-011 — Unicode scalar semantics for string length

**Status:** accepted for the v0.4 working extension.
**Decision:** Extend the reserved `length` built-in to accept `String` and return the number of Unicode scalar values. Combining marks and multi-scalar emoji count each scalar separately; user-perceived grapheme counting is not part of this primitive operation.
**Reason:** Python string length counts code points, JavaScript native `.length` counts UTF-16 code units, and Rust `str::len()` counts UTF-8 bytes. A defined scalar-counting rule gives the three backends the same portable result without Unicode normalization or a new dependency.
**Target behavior:** Python uses `len`, JavaScript iterates Unicode code points, and Rust counts `char` values. All return UC `Int`.
**Revisit when:** UC adds a separate grapheme-cluster operation or a richer Unicode text API.

## UC-ADR-012 — Unicode scalar indexing for strings

**Status:** accepted for the v0.5 working extension.
**Decision:** `String[index]` accepts a zero-based UC `Int` and returns a one-scalar `String`; negative and out-of-range values trap. Indexing uses Unicode scalar positions, not UTF-8 bytes, UTF-16 code units, or grapheme clusters.
**Reason:** The operation must select the same logical character on Python, JavaScript, and Rust without normalizing text or splitting surrogate pairs/UTF-8 encodings. It complements `length(string)` while keeping the type system primitive.
**Target behavior:** Python uses native Unicode string indexing after bounds checks, JavaScript iterates code points, and Rust uses `str::chars().nth()`.
**Revisit when:** UC adds a separate grapheme-cluster operation or a richer Unicode text API.

## UC-ADR-013 — Ordered immutable-array iteration

**Status:** accepted for the v0.6 working extension.
**Decision:** `for name in expression { ... }` iterates an `Array<T>` in element order. Evaluate the iterable expression exactly once before the first iteration. Bind `name` as an immutable local of type `T` in the loop body's scope; it may shadow an outer local but not a function name. Strings are not iterable, and a loop does not satisfy definite-return analysis because it may run zero times.
**Reason:** Array iteration is a small, predictable way to make the existing immutable collection useful without adding mutation, iterators, or target-specific collection behavior. Single evaluation preserves ordinary expression semantics when the iterable comes from a function call.
**Target behavior:** Python uses `for ... in`, JavaScript uses `for ... of`, and Rust stores the evaluated array once and iterates cloned values by reference so the source array remains available after the loop.
**Revisit when:** UC defines mutable collections, lazy iterators, or a broader iteration protocol.

## UC-ADR-014 — Innermost-loop control flow

**Status:** accepted for the v0.7 working extension.
**Decision:** `break;` exits the innermost active `while` or `for` loop. `continue;` skips the remainder of the current iteration of that same loop. Both are valid inside nested blocks within a loop and invalid outside a loop. Neither counts as a function return.
**Reason:** These familiar control-flow statements make both loop forms practical while keeping nesting behavior local and unambiguous. Matching the nearest loop gives the same rule across UC and all three generated targets.
**Target behavior:** Generate the corresponding native statement for Python, JavaScript, and Rust; nested-loop conformance tests verify that outer loops continue after inner-loop control.
**Revisit when:** UC adds labeled loops or a different loop construct with distinct control-flow rules.

## UC-ADR-015 — Lezer for the CodeMirror editor parser

**Status:** accepted for UC Studio's current CodeMirror editor.
**Decision:** Generate the Studio syntax parser from `apps/uc-studio/src/uc.grammar` using Lezer and connect it through CodeMirror's LR language support. Keep the handwritten Rust compiler parser and semantic checker authoritative. Pin `@lezer/lr` 1.4.13 and `@lezer/highlight` 1.2.5 as runtime dependencies and `@lezer/generator` 1.8.1 as a development dependency; all three packages declare MIT licenses.
**Reason:** Lezer integrates with CodeMirror's incremental parsing and syntax-highlighting model, supports useful malformed-input recovery, and avoids a second parser runtime for the selected editor. Tests check the v0.1 compiler fixture, all current examples, malformed input, editor updates, and highlighting.
**Revisit when:** UC adds a non-CodeMirror editor consumer, compiler grammar changes, or fixture coverage no longer gives sufficient confidence that editor syntax tracks compiler syntax.

## UC-ADR-016 — Keep synchronous Studio commands off the WebView thread

**Status:** accepted for the current Tauri prototype.  
**Decision:** Annotate synchronous Tauri handlers with `#[tauri::command(async)]` so Tauri runs their blocking work on its thread pool. Serialize live compiler validation in the frontend and retain only the newest pending edit. Serialize and flush workspace-session writes before project transitions and close. Queue application close requests until a busy operation completes; if the recovery prompt is open, preserve its snapshot so the user can decide on a later project open.
**Reason:** Compiler checks, filesystem operations, and Git subprocesses must not block WebView input, rendering, or window events. Serial validation avoids launching redundant compiler work while an earlier check is still running.
**Revisit when:** handlers become genuinely asynchronous or profiling shows the blocking pool needs workload-specific limits; preserve the frontend's latest-edit behavior and recovery-safe close semantics.

## UC-ADR-017 — String iteration

The v0.8 extension supersedes the string exclusion in UC-ADR-013. Iterating over a string follows the same scalar order as indexing and length. Every binding holds an immutable one-scalar String. Python and JavaScript provide this traversal directly. Rust converts each char to a String. Generated Python entry points configure UTF-8 stdout when supported to avoid code page errors when redirected. Importing the generated modules leaves host streams unchanged.
