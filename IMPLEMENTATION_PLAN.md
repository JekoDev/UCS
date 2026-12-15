# UC / UC Studio Implementation Plan

Direct execution is approved for the CLI. [uc run](docs/direct-run.md) evaluates checked UC without generating source. The [setup helper](docs/setup.md) exercises this path. Separate target runtime conformance remains required.

Implemented immutable `arrayAppend` and restricted Python local list building. Canonical append expressions support reverse editing across all three targets. Python list comprehensions in assignments and returns lower to scoped UC loops. Boolean generators consumed by `any` or `all` lower to loops with early exit. Mutable collections, reusable iterators and comprehensions in arbitrary expression positions remain open.

The [native migration CLI](docs/migration-guide.md) covers read-only inventory and structural conversion of simple frozen Python dataclasses. Studio supports inventory review and creation of a separate UC project from checked schemas and typed functions, including guarded integer and floating-point calculations and static calls to checked Python helpers. Scalar assignments, conditional merges, read-only scalar lists, integer indexing and loops over ranges, lists and strings are supported alongside while loops. The scanner converts typed TypeScript function declarations and const arrows. It checks immutable locals, Boolean branches and all return paths. Scalar results can include nested conditional branches and checked local or imported calls. It maps exported TypeScript interfaces and object aliases with named relative type imports to UC models. It lists Python and npm declarations and matches unambiguous workspace package names. Remaining work includes dependency resolution, additional languages and broader conversion of executable logic.

The read-only API diagram covers checked UC handlers, input and response types, and reachable UC database operations. Native routes and runtime tracing remain outside this view.

The Architecture dock includes a view of UC models and typed field relationships. The SQLite view shows physical tables and foreign keys from the shared export plan. The first diagram edits add models and fields. Optional initial values update UC constructors across project targets. Database migrations and broader UML operations remain open.

The first [SQLite export](docs/sqlite-schema.md) covers schema generation and comparison. Python adapter export adds transactional storage, checked updates and deletes, and bounded reads. The UC read pilot covers dbGet and dbPage in single-module Python. The write extension adds insert, update and delete with optimistic checks and host-managed transactions. The local catalog verifies both live servers. Migration planning, multi-user access and deployment remain open.

The first model implementation covers immutable nominal values with primitive fields, nested models and immutable arrays of primitives or models. Same-type value comparisons include nested models and arrays. HTTP response serialization and output schemas are available on Python web projects. Typed model request bodies are available on explicit POST routes. General codecs and persistence remain future work.

Status: prioritized plan, updated 10 December 2026  
This is a sequence of evidence gates, not a declaration that every milestone is complete. The workspace began empty. M0/M1/M2/M3 are implemented as a local prototype; the language now includes v0.2 Float through v0.10 array equality working extensions, while most PRD language features remain unimplemented. M4 remains partial, with single-file and project output ownership, path checks, write-free previews, guarded writes, and bounded local dirty-buffer recovery but no complete cross-platform crash recovery. M5 is a partial prototype with UC-PROJECT 1–5, recursive source roots, exact source exclusions, direct imports/exports, multi-target generation, `@target`, `@folder`/`@file`, and Python/JavaScript/Rust function splitting; namespaces, aliases, re-exports, other split modes, and full project transaction recovery remain open. JavaScript and Rust are additional runtime-tested backends, but their conformance is partial. Update this document and PROGRESS.md when code, test evidence, or target status changes.

The [GET route pilot](FRAMEWORK_ADAPTER_SPEC.md#uc-get-routes) covers explicit UC handlers in single-module Python. The local `/ui` explorer derives navigation and forms from the same route definitions. The CLI exports and checks a TypeScript client for these GET routes. Remaining framework work includes richer HTTP types and methods, native route migration, authentication and full-stack applications.

## 1. Delivery strategy

Build a small, correct UC compiler before the desktop IDE. Use a reusable Rust library behind a CLI, implement the v0.1 language subset in LANGUAGE_SPEC.md, and validate target semantics with executable tests. Python is the first backend; JavaScript `BigInt` and Rust `i64` were added as subsequent backends after their local runtimes were confirmed. Add further targets only after their support matrix and conformance evidence are in place.

Each milestone ends in a reviewable artifact and acceptance evidence. Prefer short vertical slices: source file → diagnostics → target file → executed behavior. Do not label planned capabilities as supported. Record decisions and changes in DECISIONS.md and PROGRESS.md.

Priority labels:

- **P0:** required to have a credible executable language foundation.
- **P1:** next high-value milestones after the core is stable.
- **P2:** product expansion after evidence and design gates.
- **Research:** requires a prototype or unresolved design decision before implementation commitment.

## 2. Ordered milestones

### M0 — Repository and build foundation (P0)

**Deliver:** Rust workspace with compiler library and CLI, repository instructions, formatting/lint setup, versioning, a minimal sample, and a documented local build command.

**Acceptance:**

- Clean checkout builds on Windows, Linux, and macOS using the declared Rust toolchain.
- CLI prints version/help and returns documented exit codes.
- Source files use UTF-8 and generated text uses normalized LF.
- Third-party dependencies and licenses are inventoried; keep the first dependency set small.
- CI is reproducible and does not run untrusted project code.

### M1 — UC v0.1 lexer, parser, and diagnostics (P0)

**Deliver:** scanner, parser, AST, source spans, parse diagnostics, grammar fixtures, and format-independent JSON diagnostics.

**Acceptance:**

- Valid and invalid fixtures cover every grammar production and precedence level.
- Malformed input does not panic; diagnostics identify the source location and stable error code.
- The parser does not accept syntax outside LANGUAGE_SPEC.md.
- Parser output is deterministic and includes enough source identity to continue semantic analysis.

### M2 — Name resolution and static semantics (P0)

**Deliver:** symbol tables, scope resolution, inference, type checking, return-path validation, entry-point validation, and typed HIR.

**Acceptance:**

- Positive and negative fixtures cover declaration, mutability, shadowing, function calls, type mismatch, returns, and main rules.
- Unsupported constructs fail before file planning.
- Diagnostic codes and JSON shape are documented.
- HIR retains spans and resolved symbol references; no target behavior is embedded into parser rules.

### M3 — Python backend and executable examples (P0)

**Deliver:** deterministic Python generator for the full accepted v0.1 subset, including helpers needed to preserve Int semantics.

**Acceptance:**

- Golden files verify stable output, ordering, formatting, and absence of timestamps.
- Generated Python parses with the declared minimum interpreter version.
- A conformance corpus verifies checked overflow, division/remainder edge cases, evaluation order, short-circuiting, string behavior, print behavior, and control flow.
- A runtime result is called successful only when the configured Python interpreter actually ran the generated program and the expected output/exit behavior matched.
- No accepted syntax silently falls through to a placeholder or comment.

### M4 — Safe CLI generation and manifest (P0)

**Deliver:** check and generate commands; a plan-before-write workflow; generated-file ownership manifest; path and overwrite protection.

**Acceptance:**

- All output paths are normalized and confined to the requested root; traversal, absolute-path escapes, duplicate paths, and symlink escapes are rejected.
- Existing unmanaged files are never overwritten.
- A managed file changed after generation yields a conflict and is preserved.
- Writes use a temporary file and atomic replacement where the platform allows it.
- Manifest digests and compiler/target versions allow stale output detection.
- Failed parsing, type checking, planning, or conflict checks leave existing project files unchanged.

### M5 — Project configuration and explicit file layout (P1)

**Deliver:** versioned project manifest, source roots, target selection, output layout rules, generation preview, and stable file ownership. `UC-PROJECT 1` supports one source/output; `UC-PROJECT 2` adds one-source function-per-file output; `UC-PROJECT 3` adds recursive multi-source roots and direct import/export visibility; `UC-PROJECT 4` adds exact source exclusions; `UC-PROJECT 5` builds multiple targets in one invocation under target-specific output directories. `@target` selects backend-specific functions, while `@folder` selects a default safe output directory and `@file` assigns a target-specific function path in split mode. Python, JavaScript, and Rust function-split slices include dependency/input inventories, plan preview, sidecars, and guarded obsolete-file cleanup. The full milestone remains partial.

**Acceptance:**

- A sample project defines all generation settings without undocumented defaults.
- CLI overrides are shown in the plan; contradictory configuration is diagnosed.
- Split modes begin with a small useful set (single file, one function/module per file, explicit path); each generated file has a source owner and dependency record.
- File deletion occurs only for unchanged files still owned by the manifest.
- Configuration schema migration is explicit and recoverable.
- A multi-target plan reports target-qualified outputs and diagnostics, and any target's source error prevents writes for the whole build.

Module namespaces, import aliases, transitive re-exports, other explicit directives/path overrides, framework layouts, other split modes/targets, and whole-project crash recovery remain design gates; see PROJECT_FORMAT.md.

### M6 — Additional targets and capability matrix (P1 / Research)

**Deliver:** the prototype now has JavaScript `BigInt` and Rust `i64` backends and a basic capability matrix. Minimum target versions are CPython 3.12, Node.js 24, and `rustc` 1.85.0; CI is configured to compile and run generated programs at those versions on Windows, Linux, and macOS. The exact-floor matrix still needs to pass. Remaining work includes broader conformance coverage and a TypeScript candidate study.

**Acceptance:**

- Shared constructs have equivalent behavior on Python and each additional target for the published test corpus.
- Integer semantics are preserved through checked helpers or the unsupported operations are rejected.
- Generated files compile with the declared toolchain versions.
- Capability claims distinguish parsing, checking, forward generation, build, reverse, round-trip, debug, and framework integration.
- Framework claims remain separate from language claims.

If the prototype shows the mapping is brittle or changes UC semantics, narrow the shared language subset instead of adding backend-specific guesses.

### M7 — LSP and editor-ready core (P1)

**Deliver:** LSP server using uc-core for diagnostics, document symbols, completion, and navigation; an incremental Lezer grammar integrated with CodeMirror in UC Studio. The Lezer grammar mirrors the documented UC grammar and is checked against the compiler's v0.1 fixture and all examples; compiler semantics remain authoritative. A stdio LSP slice currently handles initialize/shutdown, full and incremental document open/change/close synchronization, diagnostics, top-level function symbols, function/local definitions, type/signature hover, references, safe rename, scope-aware local-variable completion, and basic function/keyword completion. UC Studio synchronizes the included project sources, selected target/split configuration, and unsaved buffers so function completion/navigation/hover/references/rename work across included files; local-variable operations remain within one file. M7 remains partial.

**Acceptance:**

- Unsaved document contents can be checked without writing generated files. (Implemented for full and incremental sync.)
- Full-text and incremental range edits are applied in sequence using UTF-16 positions; stale versions and invalid edit sequences do not mutate the open document. Diagnostics are recomputed from the resulting text.
- Function and local-symbol definitions, hover, references, safe rename, and in-scope local completion are covered by protocol tests.
- The editor parser accepts the compiler v0.1 fixture and all current examples without syntax errors, recovers after malformed edits, and reparses CodeMirror document changes. The compiler remains authoritative for semantic and target behavior.
- The compiler remains usable without the language server.

### M8 — Bounded reverse-import pilot (P2 / Research)

**Deliver:** a design prototype for a narrow Python construct set, baseline recording, native syntax preservation, semantic diff, and conflict preview.

**Project pilot.** Source-root projects can import a configured single-file output into multiple UC inputs and merge independent edits when built with `--reverse-baseline`. See [project requirements](REVERSE_COMPILATION_SPEC.md#source-root-projects). Studio offers optional snapshot generation, per-file comparisons, reviewed apply and checkpoint-based undo or finish after reopening. Studio polls output metadata and verifies changes with a read-only compiler plan. Automatic native import and project-wide synchronization remain pending. Open UC tabs can compare disk changes and reload or merge after review.

**Current partial artifact:** direct single-file Python, JavaScript and Rust builds store schema 2 source/output snapshots; `uc reverse preview` classifies drift and proposes supported in-place edits to generated print arguments, standalone function calls, assertions, return expressions, `if` and `while` conditions, `for` iterables, assignment values and direct local initializers, including array literals, indexing, length, local references, grouping, unary/binary operators, and calls to uniquely resolved UC functions with recursively mapped arguments. Mapped expressions support binary Float arithmetic through the five generated checked helpers. Call mapping binds the generated name to a typed function's stable symbol ID. Preview reports stable diagnostic codes for unsupported syntax, changed layout, ambiguous mapping, and mapped conflicts; its line preflight aggregates multiple local diagnostics with native line context. Recursive expression-tree merging combines disjoint edits when mapped operators, call identities, and argument layouts remain compatible; incompatible overlapping edits return structured conflict values. Regression coverage includes Float literal print/local proposals on Python and JavaScript, independent branches inside nested call arguments, operator changes combined with operand edits, operator conflicts, overlapping nested-call edits on both targets, symbol-ID rejection, clean-preview byte identity, apply/undo, diagnostic codes, and multi-line aggregation; the full current workspace suite passes. Each preview edit reports function and symbol kind/name/ID, current UC line/column, and the final merged old/new UC expressions, with legacy literal-named JSON fields retained as aliases. It rejects proposals that would drop comments inside a replaced expression and returns structured baseline/current/native-proposal values for conflicts. `apply --accept` writes conflict-free proposals with a `.ucundo` checkpoint, while `undo` restores only if UC, generated-output, and manifest bytes still match the apply-time state. General native parsing, broader semantic diffing, and M8 acceptance remain incomplete.

**Acceptance gate before product support:**

- Mapping scope is documented per symbol and construct.
- No-op round trip preserves comments, formatting, and opaque native syntax in the supported fixtures.
- Three-way merge detects independent UC/native changes and reports ambiguous overlap.
- Supported reverse edits pass static checking and forward regeneration tests.
- Unsupported syntax is preserved or rejected with an actionable diagnostic; no silent loss.
- Checkpoint/undo restores the prior workspace state.

Do not advertise general bidirectionality based on import parsing, source maps, or a demo round trip.

### M9 — Desktop UC Studio foundation (P2 / Research; partial prototype implemented)

New Project now accepts an initial Auto Generate delay and optional local Git initialization. Templates preserve both selections. Imports use manual generation and skip Git setup.

The Recent dialog supports switching among local projects and restoring per-project tabs. Only one project is active at a time. Simultaneous multi-project workspaces remain open.

**Deliver:** project open/create, file explorer, editor, UC/target tabs, diagnostics, generate preview, logs, workspace persistence. The first implementation slice exists under `apps/uc-studio`; it is not a release-ready IDE.

**Current implementation:** local project open/create, a New Project wizard for default/additional targets, single-file/function-per-file generation, and optional recursive source roots, UC source editing, real source/output lists, generated-content preview, conflict-aware generation, a structured console with redacted JSON Lines persistence and rotation (the latest 2,000 entries are restored at startup), including a Recovery channel that records buffer/reference counts and storage failures without source contents or paths, workspace-session persistence, bounded local history for saved UC source versions, and a Git dock with explicit local repository initialization, status, per-file staged/unstaged diffs, explicit per-file Stage/Unstage actions, bounded local commit history, local commits from the exact reviewed staged path set, and local branch listing, create-and-switch, clean-worktree switching, clean-worktree fast-forward merging of reviewed local branches, confirmed safe deletion of reviewed merged local branches, local annotated tag listing and creation at the current HEAD, bounded local stash listing, stash creation from reviewed tracked and untracked paths, clean-worktree stash apply that retains the entry, and explicitly confirmed stash drop. Source history stores previous on-disk UC contents in application data before a save overwrites them; a selected version loads into the editor as an unsaved change. It retains up to 20 versions per source and 200 versions per project within a 16 MiB store; files over 1 MiB are skipped. The history is not encrypted. Repository initialization requires the workspace not to be inside an existing repository and refuses a pre-existing `.git` entry; it only creates local metadata. Branch deletion rechecks the active branch, HEAD, and selected branch commit and relies on Git's safe delete to retain unmerged branches. Commit rechecks the branch, HEAD, and staged paths, blocks unresolved conflicts and dirty staged UC buffers, and skips repository hooks and external signing. Git status is read after the user selects Refresh and after repository initialization, requires the UC project root to be the repository root, and groups a bounded status snapshot into UC, generated, project configuration, and other files. Up to 128 source and generated-preview tab references plus the active tab are restored from the application state file when the last workspace opens. Dirty source buffers are now snapshotted separately in application data after a 750 ms quiet period and immediately before source saves, with 128-file, 10 MiB-per-file, and 32 MiB-per-workspace limits. Startup offers explicit restore or discard; restored text stays unsaved and disk changes are identified before restoration. Preview is write-free. All open unsaved source buffers receive debounced project-wide diagnostics through shared `uc-core`, with inline marks and keyboard-accessible problem navigation; `uc project sources --json` provides the selected source set, target, and split mode without compiling or writing. Excluded files stay outside those diagnostics. The per-project Auto Generate toggle defaults off and accepts 0.5, 1, 2, or 3 seconds of debounce. It validates unsaved project buffers for every configured target, pauses on compiler errors and ownership conflicts, and pauses when a build would remove obsolete generated outputs. It saves only after successful validation and runs the existing project build. The output writer skips replacement of identical generated bytes and can update only the ownership sidecar when source metadata changes without changing generated code. CodeMirror uses a persistent local `uc lsp` process for import-aware project function completion, local-variable/keyword completion, cross-file function definition, hover, references, and compiler-checked rename across included project sources. Rename validates the complete project and returns grouped edits for unsaved source buffers; local-variable operations remain within one file. For planning and generation, the Rust backend invokes only the bundled/fixed UC CLI path with argument arrays; source path escapes and symlinks are rejected, and compiler errors/output conflicts are checked before generation. The Windows installer is configured for Tauri's offline WebView2 installer, which adds about 127 MB to the installer but permits offline setup when WebView2 is absent. Docking, non-fast-forward merge and conflict resolution, forced branch deletion, remote Git actions, debugging, UML, AI, and a terminal remain future work.

**Explorer addition:** recursive-source-root projects can create an empty UC file under the resolved source root, including nested parent folders. The backend rejects traversal, excluded paths, symlink directories, and existing-file replacement; the new file appears in the refreshed compiler snapshot and opens in the editor.

**Explorer tree:** source files and generated previews render under expandable directory rows; the active file is highlighted, and opening nested files reveals their parent folders. UC files in UC-PROJECT 1/2 projects can be renamed or moved to an existing folder under the workspace; the backend updates the manifest source path in the same rollback-backed operation. Recursive-source-root projects can rename/move included sources while transactionally updating parser-identified import literals. Included UC files can also be deleted after a path-specific confirmation; the backend stages the file until plan refresh succeeds and refuses deletion when another included source imports it or syntax is invalid.

**Quick open:** Ctrl/Cmd+P opens a searchable project-file picker for source and generated previews, with Up/Down selection and Enter to open. Results are capped at 200 rows for responsiveness.

**Find in files:** Ctrl/Cmd+Shift+F searches included UC source files and uses unsaved open buffers in place of their disk contents. Search supports case matching, whole words and line-based Rust regex. Discard stale responses on option changes and report partial results at scan, match, regex size or time limits.

**Command palette:** Ctrl/Cmd+Shift+P opens a searchable keyboard command list backed by existing actions. Commands are filtered against the current editor/project state so unavailable operations are omitted.

**File tabs:** tabs close with a visible affordance or Delete when the tab has focus. Left/Right and Home/End navigate open tabs; the editor panel is labeled by its active tab. Dirty sources require a path-specific Save & close, Discard, or Cancel choice; active-tab closure selects an adjacent tab. Unsaved-buffer contents are not serialized into the application session.

**Workspace transition guard:** opening another project or creating one while buffers are dirty presents the exact changed source paths and offers Save, Discard, or Cancel. A failed open does not reset the current editor tabs. Closing the app uses the same path-specific choices, and close requests wait for busy operations. CodeMirror becomes read-only during in-flight operations, so new edits cannot slip in after the save decision.

**Local source history implemented:** before saving different source contents over an existing UC file, Studio stores the previous version in a workspace-keyed history file under application data. The file History dialog previews versions and loads a selection into the editor as an unsaved change; saving remains an explicit separate action. Retention is bounded to 20 versions per source, 200 per workspace, 16 MiB per workspace store, and 1 MiB per source version. History storage is not encrypted and is separate from Git.

**Pre-work and remaining gate:** Tauri 2 + CodeMirror 6 + Vite remains provisional; see [UC_STUDIO_PLATFORM_SPIKE.md](UC_STUDIO_PLATFORM_SPIKE.md) and UC-ADR-008. The frontend production bundle and Tauri Rust crate type-check, and the Windows `uc-studio.exe` builds. MSI and NSIS installer generation reached the platform bundlers but failed when this isolated environment denied execution of their downloaded packaging tools. A release-mode Windows launch rendered the embedded Welcome screen. Full project interaction and app-data persistence were not verified because the sandbox denied writes to the app configuration directory; the Vite loopback run was also denied by the Windows socket policy. The comparative runtime benchmark remains open: collect Windows/Linux/macOS packaging, keyboard/screen-reader, editor latency, startup, memory, and WebView-difference evidence before treating the stack as final.

**Acceptance:**

- UI calls the compiler library or LSP; it does not duplicate type checking.
- Generated-file preview and conflict states are visible before writes.
- Panels and tabs correspond to the real manifest and diagnostics.
- No decorative controls are exposed as working features.
- Basic use works offline with no account or AI provider.

**Current evidence:** the latest `cargo test --locked --offline --workspace` run passes 209 tests (45 CLI unit, 94 CLI integration, 53 core unit, 4 formatting, 7 grammar, and 6 semantic). The suite includes cross-target array-iteration ordering and single-evaluation behavior, nearest-loop `break`/`continue`, parser spans, loop scope/mutability/return diagnostics, loop-binder LSP navigation/rename, agent symbol rename, function-split dependencies from loop expressions and bodies, Unicode scalar string-length and indexing behavior, binary64 Float output, Float reverse proposals/applies on Python and JavaScript, formatting checks over 256 deterministic bit patterns (non-finite patterns are skipped), and trap cases, plus MCP discovery/version negotiation, all ten tool calls, stable-ID symbol inspection, function/parameter/local rename proposals across source files, single-function addition/update/removal proposals, function-split validation and configured targets, nested-scope shadowing, no-op behavior, edit-limit rejection, compiler-conflict rejection, and a spawned process filesystem snapshot asserting no writes. The frontend `npm test`, `npm run build`, and JavaScript syntax checks pass locally alongside the 56-test default UC Studio Tauri suite. Tauri tests cover project-wizard multi-target/function-split/source-root scaffold creation and invalid-option rejection; local source-history round-trip, workspace/path validation, size rejection and retention; recovery snapshot validation; workspace-session state/path validation; nested source creation; path confinement; transactional source renames; guarded source deletion; project-wide LSP operations; JSONL log redaction and rotation; and read-only Git status parsing/category detection with an unchanged Git index. `.github/workflows/ci.yml` now configures these compiler, frontend, and Tauri checks for Windows, Linux, and macOS at the declared minimum toolchains; its first hosted run remains pending. The wizard UI and full project/app-data workflow remain visually unverified. The symlink rejection test could not exercise link assertions because this Windows environment denied creating symlinks. Windows x64 MSI and ZIP packaging passed locally. Clean-system installation and the full interactive workflow remain unverified.

### M10 — Build, debugging, Git, and project targets (P2)

**Local repository initialization implemented:** the Git dock offers an explicit Initialize Git action. It refuses to reinitialize an existing repository, refuses a UC project nested inside a different repository, rejects bare repositories and any pre-existing `.git` entry, and reports local status after initialization. It creates repository metadata only; files remain untracked and no remote is contacted.

**First Git slice implemented:** the Git dock opens a bounded local commit history and per-file diffs with staged and unstaged sections, and offers explicit Stage and Unstage actions. It accepts only paths already present in the bounded status snapshot, calls local Git with fixed flags and argument arrays, disables external diff/text conversion, and caps each diff at 2 MiB. Stage and Unstage affect only the selected local index path; the app does not contact a remote.

**Local commit slice implemented:** the user reviews the exact staged path set and enters a message before committing. The backend rechecks the repository root, branch, HEAD, status limit, conflicts, and staged paths immediately before commit. It commits only the index, disables repository hooks and signing for this action, and refreshes the local status afterward. No remote action is exposed.

**Local branch slice implemented:** the Git dock lists local branches and supports create-and-switch plus switching to an existing local branch. Both operations require a clean Git worktree and saved UC buffers, recheck branch and HEAD, and skip hooks. Switching is blocked if `uc.project` differs from the current branch; open source and generated-preview tabs reload from the selected branch. The dock also offers confirmed safe deletion of a reviewed non-active branch; it rechecks the branch commit and asks Git to refuse unmerged branches. Forced deletion and remote branches remain unavailable.

**Local blame slice implemented:** changed tracked files with committed history can open a read-only line-by-line blame view showing author, date, commit, subject, and source text. Output is capped at 2 MiB and 2,000 lines; added, deleted, renamed, conflicted, and untracked paths are not offered. No remote or external diff command is used.

**Local tags slice implemented:** the Git dock lists local annotated and lightweight tags and creates annotated tags at a reviewed current branch/HEAD snapshot. Names are validated by Git, annotations are bounded, hooks and tag signing are disabled, uncommitted changes are not included, and the operation does not contact a remote.

**Local stash slice implemented:** the Git dock lists bounded local stash entries, creates a stash from the exact reviewed tracked and untracked paths, applies a selected stash only to a clean worktree while retaining it, and drops entries only after confirmation. Every mutation rechecks branch/HEAD and stash identity or the full path/status snapshot, disables Git hooks, reloads the UC workspace after apply, and refuses stashes that change `uc.project`. No remote action is exposed.

**Local fast-forward merge slice implemented:** the branch dialog can merge a reviewed local branch commit into the current branch when it is a descendant of the current HEAD. It requires a clean worktree and saved UC buffers, verifies both reviewed commit IDs and the `uc.project` manifest, disables Git hooks, and reloads open UC sources and previews after success. Merge commits and conflict resolution are not exposed.

**Safe local branch deletion implemented:** the branch dialog asks for confirmation, then rechecks the clean worktree, active branch, HEAD, and reviewed target branch commit. It refuses to delete the active branch and uses Git's safe delete, which rejects a branch not merged into the current branch. Forced deletion is not exposed.

Add each capability only with an adapter, truthful availability reporting, and integration tests. Introduce DAP after source mapping can move execution locations back to UC. Never execute build hooks just by opening an imported project.

### M11 — Agent API, permissions, and optional AI (P2)

**First slice implemented:** `uc mcp [uc.project]` starts a local stdio MCP server with ten versioned read-only tools for project inspection, included UC source reading, single-function addition/update/removal proposals, compiler validation, typed function/parameter/local symbol listing, stable-ID symbol inspection, compiler-validated rename proposals, and filtered symbol search across configured targets. Function addition accepts one complete function without imports and proposes an insertion only into an existing included `.uc` file when all configured targets validate. Function update preserves the selected function's name and export visibility; function removal resolves a typed declaration by stable ID. Both return edits only when the changed project validates for every configured target. Search can filter by name substring, symbol kind, included source path, and configured target. It supports modern `2026-07-28` and legacy handshake clients, keeps stdout protocol-only, bounds message/source/result sizes, and does not write files, execute generated code, or expose shell/network access. Rename and function proposal tests cover cross-source edits, function-split validation, multiple targets, nested scopes, no-op and conflict cases, and filesystem non-mutation. See [AGENT_INTERFACE_SPEC.md](AGENT_INTERFACE_SPEC.md) and [AGENT_INTEGRATION_GUIDE.md](AGENT_INTEGRATION_GUIDE.md).

**Proposal review, application, and guarded recovery implemented:** `uc agent preview <proposal.json>` validates current byte ranges, overlaps, project scope, and every configured target, then displays a write-free diff. `uc agent apply <proposal.json> --accept <source/path>... [--project uc.project]` accepts saved rename and function create/delete/update proposals only when the complete accepted path set matches changed included sources. It publishes changed sources, a bounded project-root `.uc-agent-audit.jsonl`, and a rollback-transactional `.uc-agent-undo.json` history of up to 20 applies. `uc agent undo --accept <source/path>...` restores the newest apply only while changed sources still match the applied snapshot and the restored project validates, then pops that entry so earlier applies can be undone sequentially. Legacy one-step checkpoints are read as one-entry histories. `uc agent audit --json` reports `undoAvailable`, `undoDepth`, and `nextUndoFiles`. MCP stays read-only; these CLI actions do not write generated output or run generated code. The current workspace suite covers proposal preview/apply/undo, exact source-path acceptance, all-target revalidation, and audit history; see [TEST_PLAN.md](TEST_PLAN.md).

**Studio proposal review implemented:** the Agent review dock opens a saved proposal JSON, shows validated per-file old/new edits and all-target validation, and requires explicit acceptance of every changed source path before apply. Studio repeats the JSON preview and compares it with the reviewed result immediately before applying; stale proposal files or source bytes are rejected. The panel refreshes the local audit and can undo the latest apply, then reloads affected open source buffers. Its Tauri commands invoke only fixed UC CLI subcommands with argument arrays; no shell, network, model, or generated-code execution is exposed.

**Remaining:** broader semantic edits beyond function declarations, configurable permission levels, audit retention controls, provider/model configuration, context sharing controls, and optional AI. Keep the agent API separate from LSP; do not expose unrestricted shell, filesystem, or network access.

### M12 — Plugin SDK, language expansion, packaging, and release (P2)

GitHub bug-report and feature-request forms plus a pull request template are in place. A release workflow and vulnerability contact remain open pending a defined release scope and verified packaging and security checks.

Create extension points only after at least two built-in targets or adapters establish a stable contract. Audit plugin isolation before community loading. Add additional targets according to demonstrated demand and conformance cost, not by file-extension count. Before release, complete dependency/license inventory, threat review, offline installation check, rollback plan, contribution policy, and platform-specific packaging.

## 3. Continuous quality gates

- Every grammar or semantic change adds positive and negative specification fixtures.
- Every generator change includes golden output and behavior coverage where semantics are affected.
- Run formatter, static checks, unit tests, and workspace tests in CI. Tests are required by the product plan.
- Build generated examples with the named native toolchain in dedicated integration jobs; report skipped jobs distinctly from passes.
- Keep target capability status in TARGET_CAPABILITIES.md. A compile-only check does not imply runtime equivalence or reverse support.
- Track regressions with minimized reproducers. Add fuzzing/property tests after parser and type rules stabilize.
- No test may silently access the network, mutate an external project, or run untrusted scripts.

## 4. Initial target order

1. **Python 3:** first executable backend for the restricted v0.1 language. Its integer representation differs from UC, so code generation enforces UC's checked Int rules.
2. **JavaScript:** implemented as the second backend using `BigInt`; current runtime coverage is partial and uses local Node.js.
3. **TypeScript:** next candidate. Select a compiler baseline and add native compilation tests before advertising support.
4. **SQL, HTML, and CSS:** treat as separate declarative project models and adapters, not general code-generation targets for every imperative feature.
5. **Frameworks:** the [web adapters](FRAMEWORK_ADAPTER_SPEC.md) cover Flask and FastAPI templates, version 6 binding checks, HTTP tests, comparisons and reviewed template switches. Custom route migration, general HTTP abstractions and other adapters remain open.

Target order changed based on available toolchains: Node.js was installed locally, while `tsc` was not. See DECISIONS.md. Reorder future targets through a recorded decision that cites user need, toolchain availability, and capability-test cost.

## 5. Immediate next actions

1. **Done (first pass):** extend rejected-syntax and semantic-boundary fixtures beyond the new all-productions grammar fixture and 20-code span matrix; broader combinations remain in TEST_PLAN.md.
2. **Done:** define directive syntax and source/target conflict precedence, then add plan diagnostics for invalid or colliding explicit paths.
3. **Configured; exact-floor CI pending:** declare Python and JavaScript runtime baselines and add cross-platform native syntax/build validation.
4. **Published; evidence remains partial:** maintain the capability matrix with evidence levels; target conformance is still partial.
5. Study TypeScript only after the current targets and output ownership rules are stable.

## 6. Status discipline

The compiler, tests, Python/JavaScript/Rust backends, basic CLI, per-file sidecar, UC-PROJECT 1–4, experimental multi-source projects, Python/JavaScript/Rust function splitters, a narrow Python/JavaScript reverse-import pilot, and the first UC Studio desktop-shell slice exist as prototypes. General reverse mapping, AI provider, plugin system, and the remaining UC Studio milestone gates are not implemented. Move an item to implemented only when the artifact exists and its acceptance evidence is recorded.
