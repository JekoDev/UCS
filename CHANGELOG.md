# Changelog

## Unreleased

- [Debug UC directly](DEBUGGING.md#direct-uc-debugger) across all three profiles, including step controls, conditional breakpoints, call frames, typed read-only watch expressions and runtime failures.
- [Run UC directly in Studio](docs/direct-run.md#run-an-open-project-in-studio) with saved sources or unsaved edits, named tests, cancellation and source navigation.
- Run checked UC files, projects and individual tests directly with [uc run](docs/direct-run.md). The [agent setup guide](docs/setup.md) includes a verified example.
- Choose project settings, calls and imports, model fields or API routes for a single local chat request.
- Attach saved UC files or snapshots of open editor buffers to a reviewed local chat request.
- Compare and validate local model suggestions for one UC selection before applying them in one undo step.
- Review and send questions to a [local model](docs/local-chat.md) from Studio with optional selected UC text and conversation history.

- Add optional [first-run setup](IDE_SPEC.md#first-run) with local tool discovery, reusable project defaults and a reviewed example.

- Switch the Studio workspace between English and German without restarting. German command search also accepts English labels. See [coverage and limitations](IDE_SPEC.md#interface-language).

- Scale the entire Studio interface from 80% to 200% and switch between four panes when space is limited.

- Preview and save Studio themes, editor fonts and text sizes through [Appearance](IDE_SPEC.md#appearance).

- Add manual [linter extensions](docs/plugin-development.md) to the CLI and Studio, with built-in fixture checks and navigation to warnings.

- Keep the unsaved generation graph visible when switching between an unchanged UC source and its live output.

- Import guarded TypeScript array reads with variable indices or offsets from the end, including reads of UC integer keys.

- Import TypeScript functions that read array lengths and access literal indices after checking that those elements exist.

- Import TypeScript consumers of UC model declarations, including aliased type imports, nested property reads and integer IDs used as text.

- Restore original model names, integer types and references from versioned UC `.d.ts` exports in the migration wizard and CLI.

- Export standalone TypeScript declarations for all saved models from Studio or `uc project typescript-models`, including projects without web routes.

- Choose an Auto Generate delay and optionally initialize Git in New Project. Both actions are opt-in.

Studio now lets you search, pin and reopen recent projects with their own source and generated tabs.

Studio reopens recent clean tabs with Ctrl/Cmd+Shift+T. Unchanged source files can resume their history, including coordinated rename and model edits.

Studio now undoes and redoes a function rename across files in one step. A conflicting tab blocks the whole step for renames and model constructor updates.

Studio clears the unsaved marker when edits return to the saved content. Undoing the last draft restores the saved preview and cancels pending Auto Generate work.

Find in files now offers Match case, Whole word and Regex. Option changes invalidate stale results and incomplete scans report their limits.

TypeScript imports now preserve local constants, early returns and nested if/else branches in declarations and arrow functions.

Studio and the CLI import explicitly typed TypeScript const arrows and nested conditional returns.

TypeScript migration now resolves direct calls to private helpers and named function imports. Studio shows the original call sites and any renamed helpers.

Studio and the CLI import typed TypeScript functions that read model fields and return scalar expressions or conditional results.

Studio and the CLI can import TypeScript interfaces and object type aliases as immutable UC models. Named relative type imports resolve across scanned files, including local aliases.

Studio and the CLI show npm dependency groups, declared frameworks and local workspace name matches when inspecting mixed projects.

The Python import wizard and CLI report declared dependencies from requirements files and standard pyproject.toml tables, including entries that need manual review.

Studio avoids repeated source and output scans during live preview and ignores late validation replies after the user confirms exit.

Python migration now supports `any` and `all` with Boolean lists and generator expressions in assignments, returns and direct conditions.

Python migration converts typed list comprehensions in assignments and returns, including multiple loops, ordered filters and scoped iterator names.

UC now reserves `arrayAppend` for immutable array extension. Rename existing functions with this name before upgrading. Reverse import supports edits to both operands in canonical generated expressions. Python migration recognizes direct appends to fresh local scalar lists with no aliases.

Rust generation removes redundant expression parentheses while preserving nested operand order. Reverse import restores required UC grouping. Resolve outstanding native edits with the originating compiler before refreshing Rust outputs.

Inspect existing Python projects with uc migrate or the Studio import wizard. Review frozen dataclasses and typed decision functions, then create a separate project from the selected draft. Use --source for the combined CLI preview. Guarded integer calculations are converted when all intermediate results fit signed 64-bit integers. Float import preserves signed zero and checks that every intermediate result remains finite. Direct calls between checked Python functions retain source locations in the inventory, including calls through sibling import aliases. The importer now handles type-preserving local updates, conditional returns, scalar lists, Unicode iteration, length and loop control. Python range loops support both directions, and list and string reads preserve negative indices.

Add a model or append a field directly from Data models. Review affected constructor calls and optionally provide a JSON initial value. Studio validates all affected sources across targets before applying the edit.

Added SQLite schema diagrams with column types, key relationships and navigation from generated columns to UC declarations.

Added API routes to Architecture with request and response types, direct source navigation and database access labels.

Added Data models to the Architecture panel. Inspect field types, follow references to source and export a filtered diagram.

The catalog starter supports editing products and individual tags, confirming deletions and detecting conflicting changes.

Added dbKeys for ordered SQLite key reads and Previous and Next buttons in the catalog starter.

Studio now offers both SQLite product catalogs under New project with a reminder to open CATALOG.md in the project folder.

Added `uc project init <directory> --framework flask|fastapi --template catalog` with local setup instructions and starter files.

Added per-route Python database context factories and a local [product catalog](examples/catalog/README.md) with a browser UI and HTTP integration tests for both web starters.

Added `dbInsert`, `dbUpdate` and `dbDelete` to single-module Python output. The host must explicitly authorize each writable model in an existing transaction. The compiler rejects writes from GET handlers.

Added `dbGet` and `dbPage` for single-module Python with an explicit database context. See [the example](docs/sqlite-schema.md#reading-from-uc).

Added reviewed Python adapter export with insert, get, page, update and delete operations on UC model tuples. Updates and deletes require the last observed value.

Added [SQLite schema export](docs/sqlite-schema.md) in Studio and the CLI for saved projects with models.

## Unreleased model support

Added `@post` with typed JSON bodies, request validation, OpenAPI schemas, TypeScript methods and JSON forms in both web starters.

Flask and FastAPI GET routes now return models and model arrays. Added checked TypeScript responses, OpenAPI model schemas, JSON form output and reviewed updates for earlier form templates.

Added value equality and inequality for models and arrays of models on Python, JavaScript and Rust.

Added arrays of named models, iteration over model values and indexed field reads in all three backends.

Added immutable UC models with nested fields and cycle detection, positional constructors, field reads, formatting and Studio constructor hints. See [models.uc](examples/models.uc).

## Unreleased

- Preview, compare and export OpenAPI 3.1 JSON for UC GET endpoints using Studio or `uc project openapi`. Attached `///` comments become operation descriptions.

- Studio can preview TypeScript clients, compare them with existing project files and export to a new filename from Generation plan.

- Generate and check a typed Fetch client for UC GET routes with `uc project api-client`. Both Python adapters share the same client.

- Open `/ui` on either web starter to try forms derived from the UC route declarations. Existing GET-only and greeting-only app.py templates support reviewed updates.

- Added `@api` GET handlers to single-module Python and the Flask and FastAPI starters, including query validation, editor completion and agent symbol metadata. [Review an update to a greeting-only adapter](docs/framework-adapter-guide.md#update-a-greeting-only-starter).

- Switch between unchanged Flask and FastAPI starters after comparing and accepting each affected file in Studio or via `uc project framework-switch`.

- Create FastAPI projects in Studio or with `uc project init hello-api --framework fastapi`. Inspect a potential switch using `uc project framework-plan flask --json` from an existing web project.

- New Flask projects record their framework in UC-PROJECT 6. Studio and project builds report missing or incompatible UC route functions. Earlier manifests keep their previous behavior.

- Choose the Flask template in New project or use `uc project init hello-api --framework flask`. Generate the Python module and follow the project's README to run the example JSON API.

- Keep the split preview moving during continuous typing when compiler replies take longer than the interval between keystrokes. Intermediate output is marked “Updating…” until the current draft validates.

- Compare immutable arrays with `==` and `!=` in Python, JavaScript and Rust. An empty literal can take its element type from the opposite operand.

- Check Windows installation destinations and upgrade rules during packaging. The manual Windows workflow also tests installation, repair and removal on a separate runner.

- Include the third-party notice draft with the Windows installer and portable ZIP. Verify the bundled copies against the local inventory.

- Distinguish adjacent statements while stepping through a UC line. Closing the debugger during startup no longer waits for a delayed reservation.

- Debug Python from the Tests panel, including unsaved edits. Inspect source snapshots, breakpoints, stack frames, local values and output.

- Export standalone programs with statement offsets using `uc debug-map`. Debug Python at UC statements through the local DAP script in the checkout.

- Use Go to assertion on a failed test or batch result to jump to the UC assertion when a verified location is available.

- Open Tests → History to inspect previous outcomes, including interrupted runs. Clear history per project.

- Use Run visible to execute the filtered test list. Inspect individual outputs and see how many tests passed, failed or remained unfinished.

- Studio can run a single previewed test with a trusted Python, Node.js or Rust tool. Review the result and output in Tests or stop a running test.

- Mark zero-argument Unit functions with `@test`. Use `uc test --list`, `uc test --emit NAME` and the Studio Tests panel to find and preview tests.

- Recovery now keeps the last open text when an included file disappears, including edits made after refreshing the plan. Save a separate copy directly from View draft.

- Studio asks before closing an unavailable source, even without edits. Use Save copy to keep the open text in a new .uc file.

- Open UC tabs now mark changes on disk. Compare before reloading or merging a draft.

- Studio can detect equal-size external edits with restored modification times when the filesystem exposes a distinct change time.

- Studio refreshes generation conflicts after external output changes while preserving drafts and live previews.

- Review and finish an applied project import in Studio or the CLI to clear its output conflict and allow ordinary generation. Finishing ends undo for that import.

- Studio can generate a private snapshot on request, compare reverse imports per file, apply reviewed changes and review and undo the import even after restarting Studio.

- Project reverse apply can now reject stale approvals with `--reviewed-stdin`.

- Import supported edits from one generated project file into multiple UC files with per-file acceptance and guarded undo. Use `uc project build --reverse-baseline` before editing to merge independent changes in UC and generated code. Requires a stable source-root file set and one output per target.

- Reverse preview, apply and undo now accept directly generated Rust files. New direct Rust sidecars contain snapshots of both UC source and Rust output. Older Rust sidecars need a fresh build.

- Reverse import can now distinguish identical calls and assignments. If the current compiler cannot reproduce the original generated file exactly, preview reports UC-RV-0003 and refuses to apply changes.

- Reverse import can update the array or string in a `for` loop and the expression assigned to an existing variable. It rejects changes to the target variable.

- Reverse import handles Python tuples and JavaScript frozen arrays, plus string and array indexing and length. Concurrent edits at separate array positions can merge.

- Preview, apply and undo edits to generated Python and JavaScript assertion conditions and messages. A concurrent change to the condition can be retained when the message changes.

- Preview, apply and undo standalone function call changes in directly generated Python and JavaScript files. Edits to different arguments can merge with concurrent UC changes.
- Live split now refreshes during continuous typing.

- Cancel a running tool version check from Toolchains. Closing the dialog, rescanning or quitting Studio also cancels it. Ctrl/Cmd+Q works while Toolchains is open.

- If Studio cannot update recovery data while closing, you can stay or quit with the existing data. A failed source save still leaves the window open.

- Studio preserves the previous open-tab session when writing its replacement fails. Local session, recovery and history files now share the same write and replacement checks.

- Preview, apply and undo edits to conditions in directly generated Python and JavaScript files. The reverse CLI checks the original block structure and requires a UC Bool expression.

- The reverse CLI now previews, applies and undoes supported Python and JavaScript edits to generated return values, including expressions inside conditional branches.

- Preview, apply and undo supported changes inside generated Python and JavaScript print expressions. For example, UC can merge a change to the argument of `identity(2)` in `print(n + identity(2))` with an independent UC change from addition to subtraction.

- Switching from generated code to UC returns to the last active open source. A delayed file read can no longer replace a newer tab selection.

- Added source inventory and version checks to CI and a manual GitHub Actions workflow for unsigned Windows review packages.

- Added Windows x64 alpha packaging with an offline WebView2 MSI, portable ZIP and SHA-256 checksums. Platform-specific resource lists include only the compiler executable.

- Inspect per-function statement transitions under Architecture → Workflow. Follow branch outcomes, loop jumps and returns to their UC locations.

- Architecture now shows target-specific UC calls and declared imports, with navigation to source declarations even in single-output projects.

- Inspect file generation and generated dependencies in the Architecture dock. Search, navigate to files and export the current page as SVG or PNG.

- Switching to a generated preview or another UC file preserves folded blocks, source selections, scroll position and per-tab undo and redo history.

- Jump between source problems with F8 and Shift+F8. In-file diagnostic jumps now keep the editor and undo history. Alt+F12 queues generation mapping immediately.

- Live preview skips retransmitting unchanged generated texts when the editor has the matching revision. Skipped replies trigger a full refresh on the next request.

- View and copy drafts whose original UC files are unavailable. Restoring the remaining sources keeps these drafts for later.

- Studio backs up pending project edits before saving and skips already saved drafts during recovery. Restored edits pause Auto Generate until reviewed.

- Studio checks all dirty sources for external changes before a multi-file save, refreshes the project once and attempts rollback on write failure.

- Generate now checks unsaved edits before saving. Compiler errors open Problems and leave the draft in the editor.

- A paused live preview now displays the blocking UC error and a shortcut back to its source location.

- Live split now starts validation after a 90 ms typing pause and adjusts up to 400 ms for slower validations. Auto Generate keeps its separate delay.

- Live validation reuses parsed UC files across edits. Multi-target plans and builds also share syntax trees within each invocation.

- Generate and Auto Generate now report actual file changes. Use `uc project build --report` for a complete JSON list of results.

- Project planning and generation reuse a single source fingerprint across split files and target languages.

- Press Alt+F12 in a UC statement to show the matching line in the selected target. Live split now follows the current function when background parsing finishes.

- Jump from a generated line to its UC statement with Shift+F12. F12 also works on string contents and retains declaration navigation on generated names.

- Jump from a native validation error to its UC statement in Python, JavaScript and Rust projects when the checker reports a mapped line.

- Resolve project inputs in Studio without a separate compiler process per live check. Skip automatic completion and parameter popups while typing string contents and comments.

- Quit from the command palette or with Ctrl/Cmd+Q. Both paths use the window's unsaved-file prompt. A delayed dialog event can no longer cancel a second close request.

- Start a pending live refresh immediately when opening a generated tab or **Live split**. Allow cancellation of native checks in **Toolchains**.

- Validate current UC buffers with CPython, Node.js or rustc from **Toolchains**. The check uses temporary generated files and leaves project outputs untouched.

- Open **Toolchains** to inspect detected CPython, Node.js and Rust installations and check their versions against project minimums.

- Add `///` above a function for documentation in hover, signature help and completion. Formatting preserves blank lines that separate documentation from unrelated declarations.

- Added `assert(condition)` and `assert(condition, message)` to Python, JavaScript and Rust generation. Existing UC bindings or functions named `assert` must be renamed.

- Iterate over strings with `for scalar in text`. Each value is a one-scalar UC string. Python launchers select UTF-8 output so redirected Unicode output works on Windows.

- Highlight resolved functions, parameters and variables in UC. Assignments have a dotted underline. LSP clients can request full semantic tokens.

- Studio checks UC files for external changes before saving. Review the merged source, resolve overlapping edits and apply the result to the editor before saving again.

- Compare generated outputs with **Diff** in the generation panel. Use **Compare with saved source** to restore a single UC change in the editor.

- See added, changed and absent outputs in the generation panel while editing. Open a changed or added file to inspect its latest generated code.

- Format a UC source tab with Shift+Alt+F, request document formatting over LSP or check a file with `uc fmt file.uc --check`.

- Press Ctrl/Cmd+period in UC source to preview and apply a suggested punctuation fix. Undo reverts the insertion independently.

- See inferred types beside UC variables and loop bindings in the editor. Use the command palette to hide or show type hints.

- F12 and Ctrl/Cmd-click in generated previews now open the UC declaration of parameters, local variables and for-loop bindings. Nested scopes with repeated names resolve separately.

- Press F12 or Ctrl/Cmd-click a generated UC function in a preview to jump to its UC declaration.

- Live split follows the enclosing UC function in function-split projects. Select a file to pin it or choose Auto to follow the cursor again.

- Preview generation now uses unsaved source buffers without saving them first. Results from outdated editor buffers are discarded. Preview tabs and Live split apply smaller changes to generated text.

- Use Live split to see the selected target beside UC while typing. The preview follows the first changed output line.

- Output tabs follow unsaved UC edits during live validation. Saving, discarding and generating refresh open previews, including tabs in the background.

- Navigate source and previews with a minimap that shows the visible range and remembers whether it is enabled.

- Jump from the editor path to the top of a file, an enclosing UC function or a control statement. Insert function, binding, branch, loop and print snippets from completion.

- UC Studio shows function signatures and highlights the current argument while editing UC calls. Press Ctrl/Cmd+Shift+Space to request a hint or Escape to dismiss it.

- Added on-demand Python, JavaScript and Rust syntax highlighting and folding to generated previews. UC-specific completion and navigation now run only in source editors.

- Added current-tab search and replacement with word and case filters, regex captures, one-step undo for replace all, read-only preview search, and go-to-line navigation.

- Added UC syntax folding, block and array indentation, multiple cursors and keyboard-command protection for read-only buffers. The optional desktop benchmark uses separate native and frontend build directories.

- Deferred source text conversion until needed, removed duplicate active source payloads, and reused completion lists while typing an identifier. Recovery uses the same 64-bit FNV-1a format with fewer allocations.

- Deferred automatic saves during the close prompt and prevented stale unsaved-file warnings after discarding on quit.

- Fixed guarded window shutdown in UC Studio and reduced repeated tab, diagnostic, log and recovery work during editing.
- Added reverse import of generated binary Float arithmetic in Python and JavaScript local initializers.

- Added byte-preservation integration coverage for excluded-source edits in single-output and multi-target function-split projects; the workspace suite now has 151 passing tests.

- Kept UC Studio responsive during compiler, disk, and Git commands by dispatching synchronous Tauri handlers to its blocking pool. Live validation now runs one request at a time and retains only the newest queued edit; workspace-session writes serialize before project changes and close. Close requests wait for busy operations and preserve an unresolved recovery snapshot.

- Replaced UC Studio's stream tokenizer with a generated Lezer grammar and CodeMirror incremental parser. Added fixture/example conformance, highlighting, malformed-input recovery, and editor-update coverage.

- Added incremental LSP document synchronization. Ordered range edits use UTF-16 positions; stale versions are ignored and invalid edit sequences leave the open document unchanged.

- Added v0.7 `break` and `continue` statements for Python, JavaScript, and Rust. They target the innermost active loop and report diagnostics when used outside a loop; runtime coverage exercises nested loops on all targets.

- Added the v0.6 `for ... in ...` array-iteration extension across Python, JavaScript, and Rust. The iterable is evaluated once, elements are visited in order, and the immutable loop binding is scoped to the loop body. Added cross-target runtime and diagnostic coverage.

- Added the v0.5 Unicode string-indexing extension: `String[index]` returns one Unicode scalar as a `String` and traps for negative or out-of-range indexes across Python, JavaScript, and Rust.

- Added the v0.4 Unicode string-length extension: `length(string)` returns the number of Unicode scalar values across Python, JavaScript, and Rust, including supplementary-plane characters, combining marks, and multi-scalar emoji.

- Added the v0.3 immutable-array working extension: homogeneous one-dimensional `Array<T>` literals for primitive element types, contextual typing for empty arrays, zero-based indexing with matching bounds traps, and `length(array)` across Python, JavaScript, and Rust. Arrays use target-native immutable representations; nested arrays, element mutation, and array reverse mapping remain unsupported.
- Added the v0.2 Float working extension: finite IEEE 754 binary64 literals, static typing without implicit Int conversions, checked finite arithmetic, signed-zero-aware output, and matching Python, JavaScript, and Rust runtime helpers. Added cross-target literal, arithmetic, boundary, formatting, and trap coverage. The Python/JavaScript reverse pilot now maps Float print literals and supported local initializer values; local initializers support binary Float arithmetic through the five generated checked helpers.
- UC Studio adds a Recovery console channel for snapshot discovery, restore/discard counts, and storage failures; entries omit source contents and paths.

- Added `uc mcp [uc.project]`, a local MCP stdio server with versioned read-only project inspection, included UC source reading, all-target compiler validation, typed symbol listing, symbol inspection by ID, filtered symbol search, and a compiler-validated semantic rename proposal that returns source edits without applying them.
- Added the read-only `function.create` MCP proposal: agents can append one parsed function to an existing included UC source, with an insertion diff returned only when all configured targets validate. The proposal never writes files or executes generated code.
- Added the read-only `function.delete` MCP proposal: agents can remove a typed function declaration by stable ID only when the full changed project remains valid for every configured target. Referenced functions and required entry points produce no edit proposal.
- Added the read-only `function.update` MCP proposal: it replaces a typed function while preserving its name and export visibility, and returns changes only when every configured target validates.
- Added `uc agent preview`, `uc agent apply`, `uc agent undo`, and `uc agent audit` for saved rename and function create/delete/update proposals. Preview checks byte ranges and all configured targets before showing a write-free diff. Apply requires exact `--accept` paths for every changed included source and publishes source changes, a bounded JSONL audit record, and a one-step source checkpoint through a rollback-backed transaction. Undo requires the same exact paths and refuses if source changed or restored code fails validation. Audit validates and displays the local JSONL history. MCP tools remain read-only; generated code is never executed.
- UC Studio adds an explicitly refreshed, read-only Git status dock with branch summary, bounded path categories, and navigation to included UC sources. It requires the UC project root to be the repository root and performs no Git writes or network operations, including lazy fetches.
- UC Studio replaces the plain Build Log with a structured session console: severity/channel filtering, search, grouping, timestamps, Copy, JSON Export, Clear, Auto Scroll, common-secret-pattern redaction, and clickable UC source positions.
- UC Studio persists structured console entries as JSON Lines under its application configuration directory, redacts common secrets in the Rust backend, and rotates the current 2 MiB log while retaining three backups. The latest 2,000 entries are restored at startup, while Clear only affects the in-memory view.
- UC Studio adds per-project Auto Generate with configurable debounce, full-project multi-target validation, and generation pauses for compiler errors, ownership conflicts, or obsolete outputs that would be removed. Identical generated outputs are left untouched; source-only metadata changes refresh only the ownership sidecar.
- UC Studio adds Ctrl/Cmd+Shift+F search across included project sources. Search uses unsaved open buffers, navigates to matches, and reports when its scan or result cap truncates output.
- UC Studio can rename or move the source in UC-PROJECT 1/2 projects and transactionally update the manifest path; recursive-root source rename and path-confirmed deletion are also available with import and safety guards.
- Added UC-PROJECT 5 multi-target projects with target-specific output directories, aggregate write-free planning, and all-target diagnostic and ownership preflight. UC Studio can create these projects, switch its LSP target context, and shows target-qualified outputs and diagnostics; proposed renames are checked against every configured target.

## 0.1.0 — initial prototype

- Added the initial UC v0.1 language specification.
- Added a Rust lexer, parser, static checker, typed representation, Python generator, and CLI.
- Added JavaScript `BigInt` and Rust `i64` code generation with runtime conformance fixtures.
- Added deterministic code generation and checked signed 64-bit arithmetic helpers.
- Added Python, JavaScript, and Rust compiler/runtime tests.
- Added per-output `.ucmanifest` sidecars with digest-based edit detection and explicit conflict handling.
- Extended schema 2 reverse preview to map direct local initializers with literal, local-reference, grouped, unary, and binary expressions in generated Python and JavaScript, alongside existing print-literal edits. Preview returns function and symbol kind/name/ID, current UC source locations, old/new UC expressions, and structured same-symbol conflicts; legacy literal-named JSON fields remain aliases. Independent same-function edits merge when mapping remains exact; Python assignment-shaped ambiguity and edits that would discard comments inside replaced expressions are rejected. `uc reverse apply --accept` writes conflict-free proposals with a `.ucundo` checkpoint, and `uc reverse undo` restores it only if UC, generated output, and manifest files have not changed since apply; general semantic reverse import remains unimplemented.
- Extended local-initializer expression mapping to uniquely resolved UC function calls and recursively mapped arguments. Native calls are matched by stable generated function symbol ID and name; regression tests cover nested arguments, both targets, apply/undo, symbol-ID mismatch rejection, and three-way conflict reporting.
- Added stable reverse-preview diagnostic codes and JSON entries for unsupported native syntax, changed line layout, ambiguous symbol mapping, and mapped merge conflicts. Line-scoped diagnostics include baseline/current native line text and function identity when available; tests cover all codes and aggregation across multiple changed lines.
- Reverse preview now aggregates multiple line-local unsupported-syntax or ambiguous-mapping diagnostics in one result and suppresses the proposal when any such line cannot be mapped safely.
- Added recursive three-way merging for independent changes inside supported mapped expressions. Calls merge only when their generated function identity and argument layout remain stable; overlapping leaf edits remain conflicts. Added `uc project plan --json --include-generated` for write-free generated-source previews with output status and conflict metadata, covering single and function-split projects. Added regressions for nested Python/JavaScript call initializers, independent argument and call-site edits, symbol-ID mismatch, single and multiple call-site conflicts, diagnostic aggregation, formatting-only drift, and byte-identical clean previews across both targets. The full offline workspace suite passes with 82 tests.
- Added `uc project init/plan/build` with the versioned, single-entry `UC-PROJECT 1` format and write-free conflict preview.
- Added `UC-PROJECT 2` Python/JavaScript/Rust function splitting, dependency inventory, obsolete-file preview, and guarded cleanup of unchanged generated files.
- Added `UC-PROJECT 3` recursive multi-source roots for single-output and function-split projects, with deterministic input ordering, cross-file function resolution, file-local diagnostics, and source provenance in split inventories.
- Added `import "project/relative/path.uc";` and `export fn` for direct cross-file function visibility in multi-source compilation, with path validation and importer-local diagnostics.
- Added `@file("path.ext")` for function-split output across Python, JavaScript CommonJS, and Rust, including target-aware imports, Python package initializers, and path/collision checks.
- Added `@folder("path")` to place following function modules under a selected output directory, with `@file` overrides, path validation, and Python package initialization.
- Added `@target(python|javascript|rust)` to select target-specific function implementations, including mutually exclusive same-name implementations.
- Added `UC-PROJECT 4` exact `.uc` source exclusions through repeated `exclude=` manifest fields and the `uc project init --exclude` option; plans show included and excluded inputs.
- Added a stdio LSP server for full-text document sync, diagnostics, top-level and local symbol navigation, hover, references, safe rename, and scope-aware local completion on unsaved UC text.
- Added `uc project sources --json` for write-free resolution of included/excluded inputs, target, and split mode. UC Studio uses this metadata with shared `uc-core` compilation to show debounced project-wide diagnostics while source buffers are unsaved.
- Connected CodeMirror to the persistent local `uc lsp` process for function/local/keyword completion, same-file definition navigation, hover, references, and compiler-checked rename. Rename edits remain in the open buffer until explicitly saved; cross-file indexing and edits are not implemented.
- Added `serde_json` as the CLI's only direct third-party dependency and recorded the current runtime license snapshot.
- Added CLI coverage for manifest ownership, project scaffolding, project generation, traversal rejection, and end-to-end LSP stdio.
- Added a v0.1 grammar fixture compiled for Python, JavaScript, and Rust, explicit AST precedence/associativity checks, malformed-syntax span cases, and 20 semantic diagnostic cases across 18 codes.
- Added the initial UC Studio desktop-shell prototype with Tauri 2, CodeMirror 6, Vite, local project open/create, source editing, write-free generated output previews, compiler diagnostics, conflict-aware generation, logs, recent-workspace persistence, and Windows/macOS/Linux icon assets. The frontend bundle and backend tests pass; visual launch, installer packaging, cross-file language services, and cross-platform measurements remain open.
- At the initial prototype release, reverse synchronization, directives beyond `@file`, `@folder`, and `@target`, module namespaces, import aliases, re-exports, multi-target builds in one project command, additional split modes, and additional target languages remained unimplemented.
