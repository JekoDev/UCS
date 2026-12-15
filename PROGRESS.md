# UC progress

The [direct UC debugger](DEBUGGING.md#direct-uc-debugger) runs the checked project in Studio without a target runtime, including steps, conditional stops, pause, stack inspection and typed watches over model fields, arrays, strings and scalar expressions. The external DAP adapter is still Python-only.

Studio now offers [Run UC…](docs/direct-run.md#run-an-open-project-in-studio) for the open project. It checks the source snapshot, executes on a worker and links failures to source. This path does not start database or HTTP adapters.

The CLI supports [direct execution](docs/direct-run.md) of UC files, projects and tests. The [agent setup guide](docs/setup.md) covers Windows, macOS and Linux. Database operations still require the Python adapter.

The optional [local chat](docs/local-chat.md) offers four presets across two protocols, one-use request reviews, optional UC selection, project file snapshots from disk or editor, selectable semantic project context and in-memory history, cancellation and token counts. Edit selection supports one reviewed replacement with compiler checks and undo. Real-model conformance, authenticated providers and model tool use remain open.

[First-run setup](IDE_SPEC.md#first-run) now offers local preferences, PATH discovery and example creation. Existing sessions resume their workspace directly. Local provider configuration is optional.

The first [German interface](IDE_SPEC.md#interface-language) covers the Studio shell, project wizard, command palette, appearance and common save decisions. Dynamic messages and specialist tools still need translation.

Studio now supports live appearance previews, four built-in themes, custom accent and keyword colours, local fonts and editor zoom. The interface can be scaled separately from editor text and switches to one pane at a time in small viewports. General theme packages and an accessibility audit remain open.

The first [plugin API](PLUGIN_SDK_SPEC.md) supports four declarative linter rules, a CLI generator and fixture runner, explicit checks across saved project targets and local Studio management. Executable extensions and other SDK categories remain open.

The [Windows upgrade check](https://github.com/JekoDev/UCS/actions/runs/49471082285) passed for two packages built from the same commit with distinct MSI versions. It covered a project created before upgrade, downgrade rejection and removal. Compatibility with historical application data remains untested.

The first hosted Windows installer check verified silent installation, compiler generation, repair, removal and preservation of synthetic project and recovery data. The separate editor job exposed a tab-switch race. Source navigation now keeps an accepted graph visible while refreshing hints for unchanged buffers. The [hosted rerun](https://github.com/JekoDev/UCS/actions/runs/49468954116) passed both the installer and editor jobs with no retained package artifacts.

TypeScript migration checks variable indices for integrality, a nonnegative value and a strict upper bound on the same array. Reads relative to the end use a proven minimum length. Short-circuit expressions, early returns and nested scopes retain only applicable checks.

TypeScript migration now tracks array length checks through nested conditions, early returns and short-circuit evaluation. It accepts typed arrays of models or scalars and preserves the decimal representation of indexed UC wire integers.

The TypeScript migration scanner connects checked UC wire exports to their consumers. It restores the UC type in parameter lists and wrapper models and preserves the decimal representation when functions read a wire integer. Unresolved declarations leave dependent modules native.

UC model declaration exports now carry versioned type information and an edit checksum. The migration scanner reconstructs original field types and references from intact v1 declarations. It leaves unsupported or edited declarations native. This path recovers schemas only.

Standalone TypeScript model export shares the API client's field mappings. The CLI and Studio validate the configured project targets before offering declarations. The export includes models outside the API surface and contains no runtime code.

Studio's New Project dialog can initialize a local Git repository and set an Auto Generate delay. Each new dialog starts with manual generation and Git unchecked.

Studio offers a searchable local list of recent projects. Each entry can restore the project's open tab paths and active file. Switching projects still requires resolving unsaved changes.

Studio restores recent clean tabs after checking the saved source text. The command palette and Ctrl/Cmd+Shift+T reopen the latest available tab in the current workspace.

Project renames share one undo and redo step in the initiating Studio tab. A conflict with an independently edited caller leaves the history entry available for retry.

Studio compares each source tab with its saved content on undo, redo and ordinary changes. Returning the last draft to its baseline clears pending generation and restores the generated view without a save.

Studio project search now supports case matching, whole words and line-based regular expressions in included UC files and unsaved buffers.

The CLI and Studio wizard now inspect [npm manifests](docs/migration-guide.md#javascript-and-typescript-packages) in mixed projects. Package declarations and local name matches are separate from Python imports. [TypeScript record modules](docs/migration-guide.md#typescript-models) can contribute checked models across files. The wizard shows relative type imports, aliases and declaration locations. The [TypeScript function importer](docs/migration-guide.md#typescript-functions) accepts typed declarations and const arrows. Both support [block-scoped constants and early returns](docs/migration-guide.md#local-constants-and-early-returns), nested conditional returns, record reads and [direct function calls](docs/migration-guide.md#calls-between-typescript-functions). JavaScript and more complex TypeScript logic remain native.

The CLI and Studio import wizard list [declared Python dependencies](docs/migration-guide.md#declared-dependencies) separately from observed imports. Package groups, constraints, conditional flags and manual review counts are available per file. Resolution and installation remain outside the scan.

Studio stores live diagnostics only for paths with findings. It reuses the display records for each compiler reply and skips output indexing when only sources are open. Final window shutdown invalidates pending checks and cancels preview timers. A failed shutdown schedules a fresh validation.

Reverse preview, apply and undo now cover generated array appends with supported operands. Concurrent changes to the input array and the appended value can merge independently.

Local Python lists can now accumulate scalar results in loops. The importer accepts a fresh list with one initializer and checks all uses before emitting a UC reassignment. Aliases, parameter mutation and iteration over the growing list stay native. Large builders still need a performance review.

Rust generation omits redundant outer parentheses in conditions, bindings, returns and arguments. Nested infix operands retain their tree structure. Reverse preview reconstructs UC grouping for checked arithmetic calls and Boolean operators.

The [native project analysis](docs/migration-guide.md) reports Python declarations, import and route hints, repeated functions and candidate frozen schemas. The CLI keeps native files in place. Studio can create a separate project from checked schemas and typed functions. The first function subset covers decisions, scalar locals, comparisons and text operations. Checked integer operations use branch and short-circuit bounds, with nonnegative floor division and remainder. Finite binary64 calculations support literals, exact integer literal promotion and guarded arithmetic through true division. [Direct helper calls](docs/migration-guide.md#calls-between-python-functions) now cover local definitions, sibling imports and aliases. The scanner propagates return bounds through checked dependencies. [Local updates](docs/migration-guide.md#local-variables-and-branches) support scalar reassignment, conditional initialization and parameter copies. [Lists and loops](docs/migration-guide.md#lists-and-loops) support read-only scalar lists, Unicode iteration, length, while, break and continue. [Range loops and indexing](docs/migration-guide.md#ranges-and-indexing) include reverse traversal, guarded steps and negative offsets. [List comprehensions](docs/migration-guide.md#list-comprehensions) support multiple loops and ordered guards in direct assignments and returns. [Boolean sequence checks](docs/migration-guide.md#checking-boolean-sequences) support short-circuit generators and eager lists. External library calls, float remainder, general iterators and object mutation remain open.

Studio now visualizes the [SQLite storage layout](apps/uc-studio/README.md#inspect-sqlite-storage) from the same schema plan as the CLI. This is a preview and does not inspect a live database.

The [API routes diagram](apps/uc-studio/README.md#trace-an-api-request) links request models, UC handlers and responses. It distinguishes possible database writes from read-only UC access.

Studio has a [Data models view](apps/uc-studio/README.md#explore-data-models) with typed fields, model references, source navigation and export. The editor supports adding a model or field, including scalar and array references, with a checked preview and one undo step. An optional JSON initializer updates matching UC calls across files and targets.

Both catalog starters support editing and deleting products and their tags. Conflicting writes return HTTP 409. The client asks for confirmation before deleting.

The local catalog now pages through SQLite products using dbKeys. The browser keeps cursors as decimal strings and can navigate past the first 100 rows.

The development CLI now creates a working local catalog with `uc project init demo --framework flask --template catalog` or the equivalent FastAPI command. Follow CATALOG.md in the new directory. In Studio, choose either SQLite product catalog in New project.

The [local catalog](examples/catalog/README.md) runs UC model reads and writes through Flask and FastAPI. Both passed live HTTP tests with concurrent inserts and Chrome checks at desktop or phone width. Public deployment and multi-user authorization remain open.

15 December 2026 · LeafyPaw chose the [MIT License](LICENSE) for UC and UC Studio. The [repository](https://github.com/JekoDev/UCS) is public. The Windows alpha packages remain a draft.

The [UC Studio site](apps/landing/README.md) includes English and German pages, three local test recordings and five Studio screenshots. The download section links to the public source archive. The support links point to [LeafyPaw on Buy Me a Coffee](https://buymeacoffee.com/leafypaw). Hosting is pending.

The [SQLite schema export](docs/sqlite-schema.md) validates all targets and writes reviewed SQL for scalar, nested and array fields. The optional Python adapter supports transactional insertion, checked updates and deletion, key lookup and paginated reads with ordered arrays. The v0.17 development compiler adds [direct model reads](docs/sqlite-schema.md#reading-from-uc) for single-module Python. The v0.18 extension adds [transactional writes](docs/sqlite-schema.md#writing-from-uc), an explicit write grant and static checks on GET handlers. Automatic migrations remain open.

The v0.16 extension adds explicit POST routes with validated model and model-array bodies, generated TypeScript calls, OpenAPI request schemas and JSON submission in /ui. Both adapters retain GET behavior and reviewed updates for prior templates.

The v0.13 language extension supports arrays of named models in all three backends, including empty arrays with type context, iteration and indexed field selection. The v0.14 extension adds value equality for models and model arrays, including nested fields and ordered arrays. The v0.15 extension serializes models and arrays of models in Python GET responses. General serialization and model reverse import remain open.

The v0.12 language extension adds immutable models across Python, JavaScript and Rust. Studio provides constructor completion and parameter hints for open project files. Nested immutable models support forward references across files and chained field reads. Cycles and excessive expansion are diagnosed before generation. Model reverse import remains open.

**Updated:** 14 December 2026

## Completed in this iteration

- Added OpenAPI 3.1 export from saved UC declarations and function documentation. Both generated specifications passed FastAPI model parsing. Local server tests checked query behavior and HTTP 200 and 400 response shapes. Native Python additions remain outside the exported contract.

- Added TypeScript client preview and read-only comparison to the Studio generation plan. The CLI checks the reviewed bytes before creating a new file. Export uses saved UC routes. Existing clients remain user-owned.

- Added CLI generation and comparison of a TypeScript Fetch client for saved UC web projects. Verified strict consumer types, real requests to both starters, cancellation and response failures. General TypeScript code generation remains open.

- Added [repeatable browser checks](TEST_PLAN.md#local-browser-checks) for fresh projects generated by the portable compiler. Both frameworks passed in Chrome and Edge at 320, 768 and 1280 CSS pixels, including native GET submission without scripting and recovery after a failed request.

- Flask and FastAPI now serve responsive forms at /ui from the same UC definitions as their JSON endpoints. Retained reviewed app.py upgrades from both previous versions. General component definitions, model binding and persistence remain open.

- Added reviewed updates of greeting-only app.py files. Upgraded disposable copies of both earlier starters, ran their existing tests and added a working /api/welcome route. Edited native handlers require manual merging.

- Added v0.11 `@api` declarations, single-module Python metadata, Flask and FastAPI registration, editor support and route-aware agent proposals. Both adapters passed HTTP tests including missing and repeated parameters. Native handler migration and additional HTTP methods remain open.

- Added a reviewed switch between Flask and FastAPI for exact starter templates, with CLI and Studio checks and HTTP tests after switching both ways.

- Added the FastAPI adapter, OpenAPI and HTTP tests, and a read-only framework comparison for version 6 projects. The comparison checks the UC binding and template drift. Custom native migration remains manual.

- Added UC-PROJECT 6 for Flask. Validate the required UC function during generation, live preview and agent validation, and report file-local errors before output changes.

- Added the [Flask creation adapter](FRAMEWORK_ADAPTER_SPEC.md) with a native route calling UC, CLI and Studio selection, compatibility checks, a generated HTTP test and local runtime evidence.

- Verified delayed validation in the Windows split editor. Intermediate frames require unchanged file paths and targets, remain display-only and cannot approve a save, change diagnostics or advance the accepted preview revision.

- Added same-type array equality and inequality, contextual empty literals on either side, direct and split runtime tests, and canonical reverse mapping across the three targets.

- Verified MSI layout and eleven rejection cases locally. Added a separate Windows workflow job for install, repair, compiler generation and removal. Hosted execution remains pending.

- Highlight the exact UC statement token at each Python stop. Cancelling during a pending debugger reservation now releases the window immediately and retires a late reply.

- Exercised the Studio DAP client against the local Python adapter with a conditional breakpoint, mapped stack, locals, watches and process exit. Added a native process bridge and a Studio debugger dialog with read-only session sources.

- Added standalone debug snapshots for three targets and a [Python DAP adapter](DEBUGGING.md) in the source tree. Use the Tests panel to debug a Python program or test.

- Mapped failing test assertions back to source statements on all three targets. Opening the failure location preserves active results when the checked inputs are unchanged.

- Added bounded, project-specific test history for individual tests and filtered batches. Runs with unsaved edits, interruptions and partial cancellations are identified.

- Added filtered test batches bound to a checked workspace snapshot, streamed progress, per-test output inspection, and cancellation that keeps completed results.

- Added explicit single-test execution with selected tools, exact preview checks, bounded output, cancellation and transient results in Studio.

- Added target-aware `@test` discovery, standalone test launchers for all three backends, CLI listing and emission, Studio filtering, source navigation and preview.

- Extended recovery to open files removed from the source plan. The native side verifies missing originals before storing unchanged text. Added Save copy to the recovery preview.

- Protected clean and edited tabs when a source disappears. Added a native Save copy action with exclusive file creation and a separate Windows test for closing after an external move.

- Added disk change notices for open UC tabs, read-only comparison, explicit clean reload and draft merge review. Polling preserves drafts and pauses pending Auto Generate after detecting a source conflict.

- Extended output checks to filesystem change times on Windows and Unix. Added a regression test for an equal-length rewrite after restoring the previous modification time. Unix execution remains pending.

- Added bounded output polling and read-only conflict refresh. Verified external Python changes and restoration during an unsaved edit in Windows WebView2. All sixteen stages passed.

- Added explicit finish for applied project imports. Checked output-only acceptance, unchanged siblings, refused stale reviews and a normal rebuild on Python, JavaScript and Rust.

- Added project undo preview after restart. Checked the recorded output against configured targets, verified reversed before/after text on all three targets and rejected altered checkpoints, changed UC and forward approvals supplied to undo.

- Integrated project reverse import into the Studio generation plan. Verified the full thirteen-stage WebView2 test with snapshot generation and restart, independent UC and Python edits, comparison, accepted apply and undo. Isolated concurrent agent test folders with a process-local counter and exclusive directory creation.

- Verified project review binding with stale native edits, changes outside the accepted file, modified review content and matching review approval.

- Added opt-in plaintext project snapshots for concurrent reverse imports. Tested independent and overlapping arguments across Python, JavaScript and Rust, changed source sets, snapshot corruption and undo preserving local edits.

- Experimental project reverse preview, apply and undo map a single Python, JavaScript or Rust output back to multiple included sources. Project sources must match the build. Every changed UC path requires explicit acceptance.

- Direct Rust builds now store schema 2 baselines. Reverse preview, explicit apply, conflict detection and guarded undo support mapped Rust expressions, including helper calls, typed arrays and loop iterables.

- Direct Python and JavaScript reverse import verifies the original output byte for byte and uses compiler statement offsets to distinguish repeated expressions, calls, declarations and assignments.

- Direct Python and JavaScript reverse import now handles loop iterables and subsequent variable assignments. Tests verify independent edits to same-named loops, merge conflicts, ambiguous writes, explicit apply and undo.

- Direct Python and JavaScript reverse import now handles array literals, indexes and length for arrays and strings. Concurrent local and statement edits are rechecked at their typed source sites.

- Reverse import now handles assertion conditions and optional messages in direct Python and JavaScript outputs. The CLI merges the two arguments independently and rejects ambiguous assertions, invalid types, unsupported syntax and overlapping edits.

- The reverse CLI maps standalone calls to user-defined functions in direct Python and JavaScript builds. It checks generated function IDs and argument types, merges independent edits and rejects duplicate baseline calls in the same function.

- Windows packaging now reads the original MSI UI tables before extraction. It verified 22 dialogs and 131 control events. Four negative checks caught missing controls, navigation, launch action and success sequence. Interactive installation remains untested.

- Live split now schedules validation during continuous typing. The Windows test reproduced a frozen Python pane over 36 edits before the fix. With the fix it showed three intermediate values and the final one. See [measurements](BENCHMARKS.md).

- The Windows WebView2 test now covers eleven launches, including shutdown while a slow version query or native validation is running. It verifies the child process has exited and the validation directory is gone. The manual Windows packaging workflow includes this test.

- Tool version queries now use the same per-target cancellation as native validation. The Windows test verified Ctrl+Q during a Toolchains scan, followed by cancellation and retry of exit. All nine phases passed alongside 194 workspace, 62 native, 129 frontend and six inventory tests.

- Studio now offers a choice to stay or exit when recovery cleanup fails. All nine Windows preview phases passed, including repeated quit requests during failed and successful generation, and both decisions with an obstructed recovery path. All 194 workspace, 61 native, 128 frontend and six inventory tests passed.

- Session updates now use the same staged replacement as recovery snapshots and local history. Simulated storage exhaustion after partial writes preserved previous bytes. A Windows file lock prevented replacement and a retry succeeded after unlocking. All 61 native tests and 194 workspace tests passed with Rust 1.85.0, Python 3.12.13 and Node 24.13.1.

- Verified 384 tests on Windows with Python 3.12.13, Node 24.13.1 and Rust 1.85.0. Compiler tests validate the selected Python interpreter. The Windows alpha workflow now exercises native validators and the release compiler, and checks minimum tool versions. Hosted execution remains pending.

- Added reverse mapping for Python and JavaScript if and while conditions. The statement kind and function identity distinguish equal expressions in different kinds of headers. All 194 workspace tests passed, including 38 reverse tests.

- Added direct Python and JavaScript reverse proposals for return expressions. Statement kind distinguishes a print argument from a return value with identical text. Repeated identical returns in one function are rejected as ambiguous. All 192 Rust workspace tests passed, including 36 reverse tests.

- Extended direct Python and JavaScript reverse import to canonical print expressions with local references, operators and nested calls. The CLI rejects ambiguous matches, changed function IDs and replacements that would lose inline comments. All 190 workspace tests passed, including 34 reverse tests.

- Fixed the UC language button opening the first file in multi-source projects. Newer tab selections supersede delayed source reads. All 125 frontend tests, 188 workspace tests and seven Windows WebView2 phases passed. This does not establish the cause of the earlier intermittent single-buffer assertion.

- Windows Studio starts the compiler and language server with CREATE_NO_WINDOW. The twelve-update WebView2 test measured a median of 182 ms for Generate in a passing isolated run, down from 879.5 ms locally. Two complete runs passed after adding diagnostics for an intermittent missing-text assertion. See TEST_PLAN.md for measurement limits. All 188 workspace and 59 native tests passed.

- The Windows inventory covers 283 distinct package versions and 160 text sections. Eleven packages use pinned supplemental evidence. Both Windows packages include the draft and the packaging script checks the extracted bytes. Distribution review remains open.

- Verified a clean Windows source copy with 370 passing workspace, frontend and Studio tests. Added three source inventory tests, version checks and a manual Windows alpha workflow. Workflow YAML parsed locally. Hosted builds and publication remain pending.

- Built unsigned 0.1.0 x64 MSI and ZIP packages locally. WiX extraction verified the two application files and the signature of the embedded Microsoft WebView2 runtime. The ZIP compiler regenerated the edited Python string in a path containing spaces. No installation or external publication was performed. Clean-machine tests remain open.

- Added static per-function control flow from typed UC statements. Tests cover nested loops, both branch outcomes, break, continue, return and local source positions. 188 workspace tests and 123 frontend tests passed. See [release readiness](RELEASE_READINESS.md) for outstanding work.

- The Windows harness verified the unsaved import, call, declaration jump and edge removal across two files. The first run timed out during initial generation while the release build was running. A separate rerun passed all seven phases with 11 rendered split edits at a median of 99 ms. The cause of the initial timeout remains unconfirmed.

- Added direct UC calls and import diagrams, including dirty buffers, recursive calls, target variants, and multiple functions per source. Reused the typed call traversal for split generation, which still omits self-imports. All 187 workspace and 122 frontend tests passed.

- Added read-only file generation and generated dependency graphs. A two-source UC-PROJECT 5 function-split plan for Python, JavaScript and Rust produced three ownership links and two dependency links per target with no unresolved edges. The 121 frontend and 186 workspace tests passed. Other diagram types and bidirectional editing remain open.

- Added per-tab source editing history with invalidation on background replacement. The 118 frontend and 186 workspace tests passed. Windows WebView2 verified the selection and undo after Generate and a Python tab switch, the live Python correction, and redo after another switch. The subsequent Windows test restored the fold, cursor and exact scroll offset of 11,676 CSS pixels on a 1,283-line fixture. All seven Windows phases, 119 frontend tests and 186 workspace tests passed with folding enabled.

- Added project-wide next and previous problem navigation in Studio. Same-source jumps keep the existing CodeMirror view. A delayed source read cannot replace an already open buffer or populate a different project. All 116 frontend and 186 workspace tests passed.

- The Windows harness checked reuse after whitespace edits and full retransmission after a skipped reply. The first run timed out during Alt+F12 navigation. After adding the message and split state to timeout diagnostics, two consecutive runs passed all seven stages with 11/11 rendered edits each (99 ms median in both). The initial timeout remains unexplained.

- Studio reuses byte-identical output bodies from the last acknowledged preview. All 186 workspace, 114 frontend and 59 native tests passed including three opt-in toolchain checks. The local Python 3.11 interpreter remains below the supported baseline.

- Function-split generation now indexes output owners by name, locates source segments by binary search and resolves directive spans only on layout errors. Cross-target tests check launchers and function ownership with reordered, empty and Unicode sources. See [the split preview benchmark](BENCHMARKS.md#function-split-preview-across-three-targets) for timing and variance. Semantic checking and code generation still run for all configured targets.

- Added read-only recovery of unavailable drafts and retention across normal saves and shutdown. The seven-stage Windows test verified a moved source with Unicode draft text, mixed recovery, retention, explicit discard and a clean restart. System clipboard writes were intentionally left untested. Passed 186 workspace, 113 frontend and 58 Tauri tests including optional toolchain checks.

- Added pre-save recovery snapshots and paused automatic writes for restored drafts. The five-stage Windows test verified both dirty buffers at a merge conflict, then simulated an interrupted batch on a later launch. Only the unfinished draft was offered on restart. A further edit with Auto Generate enabled left disk unchanged. Passed 186 workspace tests, 56 Tauri tests and five runs of 113 frontend tests.

- Added batch source saving with conflict checks and guarded rollback. WebView2 exercised a conflict in the second file, merge review, explicit retry, generation and shutdown. Passed 186 workspace, 113 frontend and 56 Tauri tests (53 default plus three toolchain checks). The Windows hard-link fixture required a run outside the restricted sandbox. Unix file identity checks remain unverified here.

- Manual generation awaits validation of unsaved sources before the first save. In WebView2, generating immediately after an invalid edit and again from Python preserved the saved UC text and dirty tab. Correcting the source restored live preview and generation. Passed 186 workspace and 52 Tauri tests plus five runs of 113 frontend tests.

- Added a diagnostic banner to paused split previews and generated tabs. WebView2 checked that the Python tab retained the last valid code, the banner navigated to the unknown name at line 2 column 11 and an unsaved correction resumed generation. Passed 186 workspace and 52 Tauri tests. After intermittent folding and signature hint test failures, headless feature tests now wait for a complete syntax tree. Five consecutive frontend runs passed all 111 tests.

- Measured typing through the Python split preview in WebView2. The median for a one-character edit in the greeting fixture fell from 408 ms to 99 ms with adaptive scheduling. Both runs verified all eleven generated lines and the save, discard and clean exit paths. See BENCHMARKS.md for the measurement scope.

- Added bounded file-local syntax reuse to live validation and multi-target CLI builds and plans. Checked cached syntax errors, same-length edits, changed imports, source reordering, oversized inputs and output equality. The compiler-only benchmark is in BENCHMARKS.md. Passed 186 workspace, 109 frontend and 52 Tauri tests. The installed Python 3.11 remains below the supported 3.12 minimum.

- Added per-output build reports for all five tested project layouts and surfaced them in Studio. The WebView2 test verified creation, update and repeat generation of the same Python file. Passed 182 workspace, 109 frontend and 52 Tauri tests including three optional checks.

- Shared the source fingerprint across targets and split outputs. The new three-target regression checks unchanged timestamps and the edited main function in each language. Passed 181 workspace, 106 frontend and 52 Tauri tests.

- Added Alt+F12 from UC into the selected target. The WebView2 test reached both a saved Python output tab and a dirty Live split pane and returned to UC. Fixed function following after partial syntax parsing. Five consecutive frontend runs passed all 106 tests. The workspace passed 179 tests and Tauri passed 52 including three opt-in toolchain checks.

- Added generated statement navigation from both preview panes. The hidden WebView2 test reached the unsaved UC print statement from Python string contents via synthetic F12 and Shift+F12 events. Passed 178 workspace, 104 frontend and 51 Tauri tests including three optional native checks.

- Added in-memory UC statement maps to native validation. Passed 178 workspace, 103 frontend and 50 Tauri tests. The installed CPython 3.11.0 (below the project minimum), Node.js 24.13.1 and rustc 1.99.1 reported the injected statement in all six target/layout combinations. A separate WebView2 test used a simulated report to verify the dialog link and cursor position.

- Moved project discovery into a shared read-only crate. On Windows the median discovery time declined from 7.01 to 0.79 ms for one source and from 27.69 to 20.60 ms for 128. Automatic language requests skip recognized string contents and comments. The WebView2 test passed live preview, generation and all three exits.

- Verified guarded shutdown on Windows in hidden WebView2 windows. Tested a native close followed by cancel, another edit and Save and quit from the palette, Ctrl+Q with Discard and quit, and a clean native exit. The runner confirmed session state and saved UC and generated Python after each exit. The shortcut used a synthetic key event.

- Passed the isolated Windows preview test in WebView2. Live split and a direct switch to Python reflected the unsaved string without saving the UC file. Immediate Generate refreshed a background file tab. The final UC and Python files both contained "Hello from UC xD". The regular frontend bundle excluded the test fixture.

- Verified two consecutive Python builds with the "Hello from UC xD" edit. Opening a preview now flushes pending input. Native checks support cancellation per target. Passed 176 workspace, 101 frontend and 49 Tauri tests including three opt-in tests. Desktop interaction remains unverified.

- Implemented explicit native validation of generated code from current UC buffers. Ran 176 workspace, 97 frontend and 46 Tauri tests including both opt-in toolchain checks. The local Python interpreter was 3.11.0, below the declared minimum. Desktop interaction remains unverified.

- Added manual tool discovery and version checks. All 176 workspace, 95 frontend and 42 default Tauri tests passed. The separate opt-in check detected CPython 3.11.0 below the minimum, Node.js 24.13.1 and rustc 1.99.1. No tools were installed. The dialog still needs interactive verification.

- Added function documentation across hover, signature help and completion. Studio's native LSP client verified an unsaved imported description in all three responses. All 176 workspace, 92 frontend and 40 Tauri tests passed. Desktop rendering remains unverified.

- Implemented v0.9 assertions with eager argument evaluation, optional messages and LSP support. Verified passing and failing split programs with Python -O, Node.js and Rust -O. All 173 workspace, 91 frontend and 40 Tauri tests passed.

- Implemented v0.8 Unicode scalar iteration and verified runtime output on Python, JavaScript and Rust in single and function-split modes. The split Python test starts with CP1252 output encoding. All 169 workspace, 91 frontend and 40 Tauri tests passed.

- Implemented target-aware semantic highlighting in Studio and the language server. Release stdio tokens resolved to the expected CodeMirror ranges after Unicode and CRLF. All 167 workspace, 91 frontend and 40 Tauri tests passed. Desktop colors remain unverified.

- Added guarded UC saves and a three-way source merge for changes made outside Studio. Validated 210 independent line pairs and all 164 workspace, 87 frontend and 40 Tauri tests. The desktop dialog has not been exercised interactively.

- Added side-by-side comparison with an undoable single-change restore for UC. Verified one changed print line for the xD edit using release compiler plans for Python, JavaScript and Rust. All 164 workspace, 82 frontend and 39 Tauri tests passed. Desktop navigation and rendering still need interactive verification.

- The generation panel compares unsaved output against the saved plan. Added coverage for changes, undo, split paths and outdated responses across files. The Windows build and 164 workspace, 78 frontend and 39 Tauri tests passed. Desktop rendering remains unverified.

- Verified the Python project plan and executed output after changing "Hello from UC" to "Hello from UC xD". Live buffer, split and generated tab updates have automated coverage. Desktop interaction remains unverified for this change.
- Added UC formatting in the CLI, language server and Studio. All 164 workspace, 75 frontend and 39 Tauri tests passed.

- Added punctuation quick fixes with an explicit preview and an isolated undo step. A release stdio request and CodeMirror transaction repaired a missing semicolon after a Unicode string while preserving the trailing comment. The workspace, frontend and Tauri suites passed 158, 72 and 38 tests. The desktop dialog remains unverified.

- Added inferred type hints to UC Studio and the language server. The release CLI returned Int, Array<Int> and Int at the expected positions in a stdio request. The workspace, frontend and Tauri suites passed 156, 69 and 38 tests. Desktop rendering remains unverified.

- Generated identifiers now resolve to parameters, local variables and loop bindings using the typed symbol ID and the exact declaration span. Tests cover shadowing, UTF-16 columns, multiple source files and all three targets. A separate generated project verified 24 identifier occurrences. The workspace, frontend and Tauri suites passed 155, 66 and 37 tests. Desktop interaction remains unverified.

- Added generated function navigation from tabs and Live split. The compiler resolves the exact generated identifier against the selected target and unsaved sources. Tested declarations, calls, imports and exports in split output from a two-file project across all three targets. Native desktop shortcuts remain unverified.

- Function-split previews follow the UC cursor using source paths and symbols from the compiler. A two-source project confirmed that selecting the helper yields its Python, JavaScript and Rust code. The workspace, frontend and Tauri suites passed 155, 59 and 35 tests. Interactive navigation remains unverified.

- Manual preview now compiles dirty sources without saving them. Validation checks all participating buffers for changes before accepting a result. Both preview surfaces replace only the changed span. The 56 frontend and 155 workspace tests pass. A separate randomized check reconstructed 10,000 Unicode edits. Desktop interaction remains unverified.

- Added the optional live split for UC tabs with target filtering, output selection and changed-line navigation. 52 frontend tests and 155 workspace tests pass. Desktop layout and focus handling still require an interactive check.

- Fixed stale generated tabs after Generate and save. Live validation returns code for unsaved buffers and refreshes the active read-only editor as well as cached tabs. A two-build check verified the edited string against the plan and all three generated files. 155 workspace, 48 frontend and 35 Tauri tests passed. Desktop interaction remains unverified.

- Added the optional source and preview minimap. A 100,000-line fixture verifies the row and character sampling bounds. All 44 frontend and 155 workspace tests pass. Desktop performance and pointer interaction still need interactive verification.

- Added clickable breadcrumbs and nine contextual snippets. All 40 frontend tests and 155 workspace tests pass. Desktop click and keyboard checks remain open.

- Added target-aware signature help in the language server and UC Studio. Tests cover unfinished calls, nested arguments, UTF-16 offsets, imported symbols and parameter highlighting. The workspace, frontend and Tauri suites passed 155, 36 and 33 tests respectively. Interactive desktop tooltip verification remains open.

- Added native preview highlighting and folding for Python, JavaScript and Rust. Verified separate production chunks, syntax tags, read-only state, target selection and stale-load handling. The Windows UI has not been visually rechecked.

- Added editor search and replacement using CodeMirror search 6.5.11. Six state tests cover case and word filters, undo, captures, single edits, read-only mode and bulk limits. Desktop interaction with the new panel has not been verified.

- Added syntax folding, four-space block and array indentation, multiple cursors and read-only command protection. Four frontend tests exercise these cases with CodeMirror states. Desktop benchmark builds are isolated under the Studio target folder. The first interactive measurement was interrupted.

- Verified clean title-bar shutdown on Windows before extracting the close handler. Eight automated tests now cover the handler's decisions, busy requests and failure recovery. The rebuilt desktop still needs an interactive check of dirty close choices and typing latency. Workspace, frontend and Tauri suites passed (153, 33 and 33).
- Deferred editor text conversion, removed duplicate active content from language requests, and optimized recovery checksums. See BENCHMARKS.md for isolated timings and measurement limits.
- Python and JavaScript reverse tests cover all five Float binary helpers, grouped signed zero, independent operand merges, overlap conflicts, rejection of raw arithmetic and incorrect helpers, and undo.

- Expanded generated-byte preservation coverage to excluded-source changes in both UC-PROJECT 4 single-output and UC-PROJECT 5 multi-target function-split projects. Invalid excluded files can change without altering plan or build output bytes.
- Moved UC Studio's synchronous Tauri handlers to the blocking pool to keep compiler, filesystem, and Git work off the WebView event loop. Live validation now serializes compiler runs and coalesces pending edits to the newest buffer. Workspace-session writes serialize and flush before project transitions and close. Close requests queue behind busy operations; closing from the recovery prompt retains its snapshot for the next project open.
- Replaced UC Studio's handwritten stream tokenizer with a generated Lezer grammar integrated into CodeMirror. The parser covers the current v0.1-v0.7 syntax, and tests compare it with the v0.1 compiler fixture and every example, verify token styles and malformed-input recovery, and exercise an incremental editor update. The Rust compiler remains authoritative.
- Added v0.7 `break;` and `continue;` for the innermost active loop across Python, JavaScript, and Rust. The checker rejects either statement outside a loop and does not treat it as a function return. Nested-loop runtime, parser, semantic-diagnostic, and completion coverage is included in the workspace suite.
- Added incremental LSP document synchronization. Ordered range edits use UTF-16 positions, diagnostics refresh from the updated text, and stale versions or invalid edit sequences leave the open document unchanged. A protocol regression test covers edits after an astral Unicode character and atomic rejection; the workspace suite now has 150 tests.
- Added the initial Node-based frontend highlighting test for v0.1-v0.7 lexical coverage and included it in cross-platform CI; the editor now uses the generated grammar described above.
- Added the v0.6 array-iteration slice across Python, JavaScript, and Rust. `for name in expression { ... }` evaluates an `Array<T>` once, visits elements in order, and creates an immutable loop-local binding; diagnostics reject non-arrays, mutation, and out-of-scope uses. Cross-target runtime, parser, and semantic tests pass in the 143-test workspace suite.
- Added the v0.4 Unicode string-length extension across Python, JavaScript, and Rust. `length(string)` counts Unicode scalar values, including supplementary-plane characters, combining marks, and multi-scalar emoji; semantic diagnostics reject types other than arrays and strings.
- Added the v0.5 Unicode string-indexing extension. `String[index]` returns one scalar as a string, uses the same zero-based positions on every target, and traps on negative or out-of-range values. Cross-target tests cover supplementary-plane characters, combining marks, and ZWJ emoji sequences.
- Initialized a local Git repository on `main`, added text-file LF normalization, and excluded the UC Studio build cache. At initialization the repository had no commits or remotes.
- Added GitHub bug-report and feature-request issue forms plus a pull request checklist. A public release workflow remains deferred until the security contact, release scope and packaging checks are settled.

- Added the v0.2 Float working extension on top of the v0.1 baseline: finite IEEE 754 binary64 literals, inference/annotations/parameters/returns, same-type arithmetic and comparisons, checked finite results, zero-division traps, and canonical cross-target formatting. Reverse import now supports Float print literals and mapped local initializer values on Python and JavaScript; local initializers support binary Float arithmetic through the five generated checked helpers. Runtime coverage exercises signed zero, binary64 rounding, remainder sign, formatting thresholds, underflow, the smallest subnormal, the largest finite value, and non-finite traps on Python, JavaScript, and Rust.
- Added the v0.3 immutable-array language slice across Python, JavaScript, and Rust: homogeneous one-dimensional primitive `Array<T>` literals, contextual typing for empty arrays, zero-based bounds-checked indexing, and `length(array)`. Generated representations are Python tuples, frozen JavaScript arrays, and Rust `Vec<T>` values with value-preserving clones. Nested arrays, element mutation, and array reverse mapping remain unsupported. Cross-target tests cover all four element types, empty arrays, function arguments, rebinding, length, and negative/out-of-bounds traps.
- Researched existing compiler, parser, reverse-transformation, IDE protocol, editor, and desktop technologies; see [RESEARCH.md](RESEARCH.md).
- Defined a proposed compiler architecture and the UC v0.1 subset; see [ARCHITECTURE.md](ARCHITECTURE.md) and [LANGUAGE_SPEC.md](LANGUAGE_SPEC.md).
- Created the Rust workspace with a lexer, parser, typed static checker, Python, JavaScript, and Rust generators, and `uc check` / `uc build` commands.
- Added a standalone Rust backend using checked `i64` helpers, owned `String` values, mangled UC functions/locals, and a generated native `main` wrapper.
- Added per-output `.ucmanifest` ownership sidecars with source/output digests, conflict detection, explicit force replacement, symlink rejection, and temporary-file/backup commits.
- Added schema 2 baseline snapshots for direct Python and JavaScript single-file builds and `uc reverse preview` classification of clean, UC-only, native-only, and simultaneous drift. The narrow pilot proposes generated string, integer, or boolean print-literal edits and local initializer expressions composed of literals, local references, grouping, unary/binary operators, and uniquely resolved function calls with recursively mapped arguments. Local initializer changes map by stable local symbol ID; later assignments and Python assignment-shaped ambiguity remain unsupported. An edit that would discard a comment inside the replaced expression is rejected. Each proposed edit reports function and symbol kind/name/ID plus UC line/column and old/new source expression; legacy literal-named JSON fields remain aliases. Independent mapped changes in the same function are preserved when symbol identity and the remaining function text still match; conflicting UC/native edits are returned as structured expression details. The pilot runs UC static checking. `uc reverse apply --accept` writes only conflict-free proposals and creates an adjacent `.ucundo` checkpoint; `undo` restores the source only while UC, generated output, and manifest still match the apply-time state.
- Extended local-initializer mapping to recursively represent uniquely resolved UC function calls and their supported arguments. Generated call identity is checked by the mangled function name and stable symbol ID. Regression coverage exercises nested Python/JavaScript calls, argument mapping, symbol-ID mismatch rejection, three-way conflict reporting, and apply/undo.
- Added recursive three-way merging for independent edits inside mapped expression trees. Call nodes merge only when target function identity and argument shape agree; the final proposal and validation include both UC-side and native-side changes. Overlapping edits remain structured conflicts.
- Added stable reverse-preview diagnostic codes for unsupported native syntax, native layout changes, ambiguous symbol mapping, and mapped merge conflicts. Line-scoped diagnostics include baseline/current native text and the generated function identity when available; the JSON `diagnostics` array is additive to the existing `reason` and `conflicts` fields.
- The native-line preflight now aggregates multiple unsupported or locally ambiguous changed lines into one unavailable preview result, retaining per-line codes and baseline/current snippets rather than stopping at the first line.
- Added a clean-preview identity assertion: UC source bytes, generated baseline bytes, and manifest bytes remain exact when no side has changed.
- Added `uc project init`, `plan`, and `build` for versioned project manifests, a safe project scaffold, and write-free preview with conflict reporting.
- Added `UC-PROJECT 2` and Python/JavaScript/Rust one-function-per-file modes with call-graph dependencies, Python/JavaScript cycle diagnostics, per-output ownership, a generated-file inventory, obsolete-file preview, and guarded cleanup of unchanged obsolete files.
- Added `UC-PROJECT 3` recursive `.uc` source roots for single-output and function-split projects. Inputs are sorted by normalized path, checked as one program, and diagnostics retain their originating path and local line/column. Plans and split inventories list inputs; split outputs record defining source files.
- Added limited file-level imports and exports for source collections: `import "project/relative/path.uc";` plus `export fn` enables direct cross-file visibility while preserving one global function namespace. Missing, invalid, duplicate, self, and unresolved visibility cases have stable diagnostics.
- Added the `@file("path.ext")` top-level directive for function-split output across Python, JavaScript CommonJS, and Rust. Target-aware imports/module paths, Python package initializers, path normalization, extension/reserved-name checks, and collision diagnostics are covered.
- Added `@folder("path")` to select the output directory for subsequent functions in a source file. Function-split code generation resolves target-specific module paths, while `@file` overrides a function's folder-derived path.
- Added `@target(python|javascript|rust)` to filter functions before target-specific semantic checking, code generation, and split-output path validation; mutually exclusive implementations can reuse a function name, and inactive target paths cannot conflict with the selected backend.
- Declared CPython 3.12, Node.js 24, and `rustc` 1.85.0 as the generated-target minimums. CI now pins those floors for the Windows/Linux/macOS matrix and prints the installed versions before running native syntax/runtime fixtures; the exact-floor matrix has not yet run.
- Added `UC-PROJECT 4` exact `.uc` source exclusions via repeated manifest fields and `uc project init --exclude`. Excluded sources are visible in plans, omitted from diagnostics/import resolution/fingerprints, and do not bypass source-root symlink checks.
- Added `UC-PROJECT 5` multi-target projects with optional default-target selection, target-qualified output directories, aggregate write-free planning, and all-target diagnostics/output-ownership preflight. UC Studio can create multi-target projects, select the backend context for navigation/completion/rename, label previews and diagnostics by target, and validates proposed renames against every configured backend. Added CLI integration cases for single-file outputs, function-split outputs, and ensuring a target error prevents all writes.
- Added `uc lsp`, a stdio LSP server for full and incremental open/change/close synchronization, compiler diagnostics, top-level function symbols, function/local definition, hover, references, safe rename, and scope-aware local completion.
- Connected UC Studio's persistent LSP session to the exact included project source set, selected target/split mode, and all open source buffers. Import-aware function completion, definition, hover, references, and compiler-checked rename now span included files; excluded files stay outside the index, and local-variable operations remain within one file. Function rename validates the changed full project and returns grouped edits that remain unsaved in their source buffers.
- Added `uc project sources --json` to return the resolved included/excluded project inputs, target, and split mode without compiling source or writing files. UC Studio now uses this metadata and shared `uc-core` APIs to refresh project-wide diagnostics for unsaved buffers after a 400 ms debounce, mark problem lines inline, and navigate to accessible Problems-panel entries. Auto Generate uses a separate per-project quiet period before writing target files; excluded source files stay outside the active compilation unit.
- Connected CodeMirror to the persistent local `uc lsp` subprocess for function/local/keyword completion, initial same-file symbol navigation, hover, references, and compiler-checked rename. The following project-wide LSP slice extends function operations across included sources.
- Added `function.create` to `uc mcp [uc.project]`. It accepts exactly one top-level function without imports, appends it virtually to an existing included `.uc` file, checks every configured target including function-split planning, and returns a bounded insertion proposal only when the project validates. It never writes files or executes generated code. Coverage includes multi-target function-split proposals, bad inputs, conflict rejection, and filesystem non-mutation.
- Added `function.delete`. It resolves a typed function by stable ID, proposes removing its source declaration (including `export` where present), and checks the full candidate project for every configured target before returning edits. Referenced functions, required entry points, and removals that leave invalid directives are rejected; the operation never writes files.
- Added `function.update`, bringing the interface to ten tools. It replaces a typed function declaration in memory, requires the replacement to preserve the stable function name and export visibility, and returns changes only when all configured targets validate. Invalid signatures yield diagnostics without edits; source and generated files remain untouched.
- Added `uc agent preview`, which checks proposal schemas, exact source bytes, overlap, project scope, and all configured targets before showing escaped old/new text without writing. `uc agent apply` accepts saved MCP rename and function create/delete/update proposals only with explicit `--accept` entries matching every changed included source path, and commits sources, `.uc-agent-audit.jsonl`, and a one-step `.uc-agent-undo.json` checkpoint in one rollback-backed transaction. `uc agent undo` restores that apply only while changed files still match and the restored project validates; it requires the same exact path acceptance and records the undo. `uc agent audit [--json]` validates and displays the local apply/undo JSONL history. MCP remains read-only, generated files are not changed, and generated code is never executed.
- Added a v0.1 grammar fixture that compiles declarations, all statement forms, types, literals, calls, and operators for Python, JavaScript, and Rust; parser AST tests assert precedence and associativity, directive/import tests assert top-level syntax, and malformed syntax tests verify diagnostic codes and positions. Added 20 semantic diagnostic cases across 18 codes with source spans, plus positive shadowing and target-specific duplicate-name cases. Regression tests also assert that unsupported-directive help lists `@target`, inactive target output paths do not invalidate a selected split build, and `uc project plan --json` reports explicit traversal/collision failures without creating outputs.
- Expanded malformed-input coverage for escapes, comments, incomplete constructs, and trailing delimiters; checked signed-Int literal boundaries across all backends. Fixed LF/CRLF/lone-CR line accounting and bare-CR comment termination in the lexer, and specified these diagnostic-position rules.
- Selected Tauri 2 + CodeMirror 6 + Vite for the first UC Studio prototype and recorded the stack comparison, security boundary, and cross-platform measurement plan in [UC_STUDIO_PLATFORM_SPIKE.md](UC_STUDIO_PLATFORM_SPIKE.md). Implemented the initial desktop shell under `apps/uc-studio`: local project open/create, UC source editing, plan-backed source/output panels, generated-text preview, compiler diagnostics, conflict-aware generation, logs, workspace persistence, fixed-CLI Rust commands, a local app icon, and a Windows offline WebView2 installer configuration. This is not a completed runtime benchmark or release-ready IDE.
- Added per-project, opt-in Auto Generate for UC Studio with configurable 0.5/1/2/3 second debounce. It validates unsaved project buffers across configured targets, pauses on errors, conflicts, and builds that would remove obsolete outputs, saves only after validation, and invokes the existing ownership-checked build. Generated output bytes that are already current are left untouched; metadata-only source changes update the ownership sidecar without rewriting target code.
- Replaced the single Build Log text block with a structured console for Studio, Workspace, Compiler, Build, and Generation messages. Added severity/channel filters, search, timestamped grouping, Copy, JSON Export, Clear, Auto Scroll, common-secret-pattern redaction, and clickable included-source path/line/column links. Entries are appended to a JSON Lines log in the application configuration directory; the current file is capped at 2 MiB with three rotated backups, and startup restores the latest 2,000 entries. The frontend and backend redact common secret patterns. Crash-recovery reports and additional runtime/debug/test/agent/plugin/synchronization/reverse-output channels remain planned.
- Added `uc project plan --json --include-generated` to expose generated output contents alongside output status and conflicts without writing; the option supports both single and function-split projects.
- Added a JavaScript split-project end-to-end test covering plan, build, inventory, and Node.js execution.
- Added byte snapshots for write-free plans and clean rebuilds of function-split projects using explicit `@folder`/`@file` layouts on Python, JavaScript, and Rust.
- Added recursive reverse-merge regression coverage for edits in independent branches of nested call arguments, operator changes combined with independent operand edits, conflicting operator changes, and overlapping edits inside nested call arguments on Python and JavaScript. Added clean multi-source project plan/rebuild byte-identity checks for Python, JavaScript, and Rust.
- Added multi-source project regressions for duplicate exported functions with diagnostics attributed to the defining source, and source-file renames with import updates, stale-output detection, and successful rebuilds.
- Added cross-platform source-root, nested-directory, and source-file symlink rejection checks. This Windows environment denied symlink creation with OS error 1314, so the test reported the permission-based skip; run the assertions on a CI worker with symlink privileges.
- Added UC Studio project-wide LSP tests for imported/exported function navigation, selected-target completion, excluded sources, and unsaved cross-file buffers; function edits remain grouped by file and buffer contents stay in memory until the editor saves them.
- Added UC Studio Explorer source creation for recursive-source-root projects. `uc project sources` and plan JSON now expose optional `sourceRoot` metadata; the UI creates nested folders, opens the new empty UC file, and the backend rejects paths outside the source root, excluded paths, symlink directories, and existing-file replacement.
- Replaced the flat UC Studio Explorer list with collapsible directory trees for source and generated-preview paths. The selected file is highlighted, and opening a nested file expands its parent folders.
- Added UC Studio quick open (Ctrl/Cmd+P) to search project sources and generated previews with keyboard selection.
- Added UC Studio find-in-files (Ctrl/Cmd+Shift+F) over included sources with unsaved-buffer overlays, UTF-16 navigation positions, a 128 MiB scan cap, and a 500-match cap with visible partial-results reporting.
- Added a keyboard-searchable UC Studio command palette (Ctrl/Cmd+Shift+P) for the currently available workspace, file, editor, navigation, and build actions.
- Added UC Studio session restoration for up to 128 open source/preview tabs, including active-tab restoration. Tauri validates stored source paths and project-switch state. Crash recovery now snapshots dirty source buffers after a 750 ms quiet period and immediately before source saves into a separate app-local JSON store, capped at 128 files, 10 MiB per file, and 32 MiB per project. Restore is explicit, loads only into unsaved editor buffers, labels files that changed on disk, and never writes project sources automatically. Snapshot writes use an atomic replacement; four Tauri tests cover workspace/path/hash validation, atomic replacement, and bounded disk reads.
- Added local UC source history independent of Git. Before a save replaces different on-disk contents, Studio stores the previous source version in application data; the History dialog previews it and loads it into the editor as an unsaved change. Retention is capped at 20 versions per source, 200 versions and 16 MiB per project; files over 1 MiB are skipped with a warning.
- Added file-tab closing with a path-specific confirmation for dirty sources, Save & close support for both active and background tabs, adjacent-tab activation, and session-state update after closing.
- Added dirty-buffer protection when opening another workspace or creating a project: Studio lists affected paths and waits for Save, Discard, or Cancel; failed opens preserve the current tabs. CodeMirror is read-only while operations are busy, preventing edits from racing the save and transition sequence.
- Added keyboard navigation for file tabs with Left/Right and Home/End, roving tab focus, and an accessible relationship between the active tab and editor panel.
- Added a Tauri window-close guard: dirty source paths get Save, Discard, or Stay choices, and app shutdown waits until active operations finish.
- Added UC source rename/move for UC-PROJECT 1/2 and recursive-source-root projects. Single-source moves update only the manifest `source=` field in the same rollback-backed transaction; recursive moves resolve import declarations through `uc-core` parser spans and update only matching import paths. Both paths reject unsafe destinations and refresh the project plan; Studio saves dirty buffers and restores open tabs from the renamed project.
- Added path-confirmed UC source deletion for recursive-source-root projects. The backend stages the file until plan refresh succeeds, refuses path escapes, excluded sources, invalid included syntax, and sources imported by another included file; rollback and successful cleanup are covered. Studio saves dirty buffers, displays project-relative and absolute paths for confirmation, and restores remaining tabs after deletion.
- Added a Windows/Linux/macOS CI workflow and project instructions.

- Added a Recovery console channel for snapshot discovery, restore/discard counts, and storage failures. It does not record source contents or paths.
- Visually launched the Windows release-mode UC Studio binary; the embedded Welcome screen rendered. Full project interaction and app-data persistence remain unverified because the sandbox denied configuration-directory writes, the Vite loopback run was denied by Windows socket policy, and packaging-tool execution was denied.

## UC Studio agent review

- Added the Agent review dock for opening a saved proposal JSON, showing all-target validation and per-file old/new edits, requiring explicit acceptance of every changed source, applying through fixed local CLI commands, refreshing audit history, and undoing the latest apply. Studio rechecks that the proposal preview still exactly matches the reviewed result immediately before apply. Affected open source buffers reload after apply and undo; no provider, model, shell, or network access is included.
- Replaced the one-step agent undo checkpoint with a transactional history capped at 20 applies. Each undo restores and removes only the newest entry, leaving earlier entries available for sequential undo; new applies are rejected when full. Legacy one-step checkpoints are read as one-entry histories, and `uc agent audit --json` exposes `undoAvailable`, `undoDepth`, and `nextUndoFiles` for Studio and other clients.
- Added uc agent preview --json so the review panel can consume the compiler-validated proposal preview as structured data.
- cargo check --locked --offline --workspace, the UC Studio Tauri crate check using its local offline registry, node --check src/main.js, and npm run build pass after these changes. No tests were run for this slice.

## UC Studio project wizard

- Extended New Project with the existing compiler's single-file or function-per-file split modes and an optional recursive UC source root. Existing default and additional target selection remains available; source roots are opt-in and passed as a fixed CLI argument for validation.
- `cargo check --locked --offline` for the Tauri crate, JavaScript syntax checks, and `npm run build` pass. The root workspace suite now passes 150 tests, and the Tauri suite 33. Tauri tests exercise the wizard's multi-target, function-split, and source-root options through real compiler scaffold creation and reject invalid target/split/source-root selections; full desktop UI interaction remains a separate manual gate.

## UC Studio local source history

- Added a local version store in UC Studio application data, separate from Git and the project directory. Changed source contents are snapshotted before overwrite; the file History dialog can preview and load a chosen version into the active editor for review and explicit saving. Its UI now loads on demand in a separate chunk.
- History files reject symlinks, validate their workspace identity and schema, and are bounded to 1 MiB per version, 20 per source, 200 per workspace, and 16 MiB per workspace store. History storage is not encrypted. New Tauri tests cover on-disk round-trip, workspace/path validation, size rejection, and per-file/workspace retention; the full AppData-backed UI flow remains visually unverified.
- `cargo check --locked --offline`, `node --check src/main.js`, and `npm run build` pass. The history chunk is 4.29 kB and lazy loaded; CodeMirror and Lezer modules are grouped in a 342.78 kB chunk, and the app entry chunk is 161.66 kB. Vite emits no chunk-size advisory.

## UC Studio Git diff

- Added explicit local repository initialization for a UC project. The backend refuses an existing repository, a project nested inside another repository, bare repositories, and a pre-existing `.git` entry; it does not add files to the index or contact a remote.
- Added bounded local commit history, per-file staged and unstaged diff viewing, and explicit Stage and Unstage actions in the Git status dock. The backend accepts only a normalized changed path from the current status list, uses local Git with fixed arguments and sanitized environment variables, disables external diff/text conversions, and caps each output at 2 MiB. Stage and Unstage affect only the selected local index path; the app does not contact a remote. Untracked files are labeled because Git has no diff until they are staged.
- Added explicit local commit creation from reviewed staged paths. The review shows the exact paths, branch, and paths with remaining unstaged edits; commit is blocked for dirty staged UC buffers, conflicts, truncated status, or a stale branch/HEAD/path snapshot. The backend commits only the index and disables repository hooks and external signing for this action; remotes are not contacted.
- Added local branch listing, create-and-switch, and switching to an existing local branch. Both operations require a clean worktree and no unsaved UC buffers, recheck branch and HEAD, and disable hooks. Switching refuses a branch with a different `uc.project` manifest and reloads open UC sources and generated previews afterward. Remote branches remain unavailable.
- Added local fast-forward merge from a reviewed local branch commit. It requires a clean worktree and saved UC buffers, rechecks both branch heads, rejects a differing `uc.project`, uses `--ff-only` with hooks disabled, and reloads open sources and previews after success. Merge commits and conflicts are not supported.
- Added confirmed deletion of a reviewed local branch. It requires a clean worktree and saved UC buffers, rechecks the active branch, HEAD, and target branch commit, refuses the active branch, and uses Git's safe `branch --delete` so unmerged branches are retained. Forced deletion and remote branch actions are not exposed.
- Added read-only line blame for tracked modified files. It shows author, commit date and subject, short commit ID, and line content, with caps of 2 MiB and 2,000 lines; added, deleted, renamed, conflicted, and untracked paths are excluded.
- Added local tag listing and annotated tag creation at a reviewed branch/HEAD snapshot. The tag name is checked by Git, annotations are bounded, Git hooks and tag signing are disabled, and only the local HEAD is targeted; uncommitted changes are not included and no remote is contacted. Existing annotated tags show their subject line.
- Added a bounded local stash list, creation with reviewed tracked and untracked paths, clean-worktree apply that retains the stash, and explicit confirmed drop. Backend operations recheck the branch, HEAD, exact stash or path snapshot, and disable Git hooks; application refreshes open UC sources and refuses stashes that change `uc.project`.
- After the local commit, branch, blame, tag, stash, fast-forward merge, safe branch deletion, and repository initialization slices, the UC Studio Tauri crate check, `node --check src/main.js`, and `npm run build` pass. Tests were not run for these slices.
- The UC Studio Tauri crate check, node --check src/main.js, and npm run build pass after the Git history and Stage/Unstage implementation. No tests were run.

## Current verification

- Responsiveness and close fix: `node --check src/main.js`, `npm run build`, `cargo check --locked --offline --manifest-path apps/uc-studio/src-tauri/Cargo.toml`, and `npm run tauri:build:app` pass. The frontend and Tauri suites pass 113 and 55 tests. The workspace suite passes 186 tests. `cargo fmt --check` could not run because rustfmt is not installed.
- `cargo test --locked --offline --workspace`: 186 passed (45 CLI binary unit, 74 CLI integration, 50 core unit, 4 formatting, 7 grammar, 6 semantic). This run includes Python/JavaScript/Rust array literal, empty-array, indexing, length, ordered iteration and one-time iterable evaluation, nearest-loop `break`/`continue`, Unicode scalar string length and indexing, and bounds-trap behavior alongside Float literal and arithmetic output agreement, formatting checks over 256 deterministic binary64 bit patterns (non-finite patterns are skipped), finite-range formatting boundaries, and runtime traps. Loop bindings are covered in LSP definition/hover/references/rename and agent symbol rename; incremental LSP range changes are applied in order with UTF-16 positions, and invalid sequences are rejected atomically. Function-split dependency tracking includes calls in loop iterables and bodies. MCP discovery/version negotiation and all ten read-only tool calls pass; coverage includes typed symbol results/diagnostics, stable-ID inspection, function/parameter/local rename proposals, function addition/update/removal proposals, function-split validation and configured targets, nested-scope shadowing, no-op behavior, edit-limit rejection, invalid names/IDs and function snippets, and compiler-conflict rejection. Process-level filesystem snapshots confirm the calls do not write files. All three UC-PROJECT 5 multi-target integration cases passed. Output idempotency is additionally verified for invalid excluded-source edits in single-output and multi-target function-split projects.
- `npm run build` and `node --check src/main.js` pass; both were rerun in this iteration.
- `npm test` passes all six frontend parser/highlighting tests, including valid-fixture agreement, malformed-input recovery, rejection of chained comparisons/invalid argument lists, incremental CodeMirror editing, and expected token classes.
- `cargo build --locked --offline --workspace --release` passes on Windows. The optimized CLI reports version/help and successfully checks `examples/unicode_length.uc` and the new `examples/unicode_index.uc`; the debug CLI also checks the indexing example successfully.
- The Windows run used Python 3.11.0, Node.js 24.13.1, and rustc 1.99.1. The declared Python 3.12/Node.js 24/rustc 1.85 exact-floor matrix remains pending.
- The UC Studio Tauri suite passes 55 tests, including project-wizard scaffold creation and invalid-option rejection, local source-history round-trip, workspace/path validation, size rejection and retention, recovery snapshot workspace/path/hash validation, JSON Lines persistence/readback, backend secret redaction, bounded size rotation, and read-only Git status parsing and repository inspection. The local offline registry is selected through `apps/uc-studio/target/studio-cargo-home` for this crate.
- `.github/workflows/ci.yml` now runs the root compiler suite, release compiler build, Studio frontend build/syntax check, and Tauri backend suite on Windows, Linux, and macOS with the declared minimum toolchains. The hosted matrix has not run yet; the local machine lacks Python 3.12 and Rust 1.85. Linux installs Tauri's documented development packages before building.
- Windows denied symlink creation with OS error 1314, so symlink rejection assertions remain for a CI worker with link privileges. The release Welcome screen was visually checked; full project interaction and app-data persistence remain unverified in this sandbox. Installer packaging remains incomplete.
- The Recovery console-channel change was not built or tested in this turn.
- rustfmt and clippy are not installed. Cargo emits only non-blocking incremental-cache hard-link warnings in this workspace.
- `cargo test --locked --offline --workspace` now includes proposal preview/apply/undo and passes the workspace suite. rustfmt and clippy are not installed. Cargo emits only non-blocking incremental-cache hard-link warnings in this workspace.

## Not implemented

UC directives beyond `@file`, `@folder`, and `@target` (`@framework`, `@exclude` in UC source, and related rules), module namespaces/import aliases/re-exports, glob/directory source exclusions, additional framework layouts and split modes, whole-project crash recovery, additional targets beyond Python, JavaScript, and Rust, broad conformance, general Python/JavaScript reverse compilation and synchronization, the remaining UC Studio milestone (launch/package validation, cross-platform/accessibility measurements, and advanced IDE features), further framework adapters, AI provider, broader semantic agent edits, configurable permissions/audit retention, provider integration, executable plugin system, debugging generated JavaScript and Rust, non-fast-forward merge and conflict resolution, remote Git actions, UML editor, clean-machine installer verification and hosted release workflow verification remain future work. The local MCP API currently offers ten read-only tools for project/source inspection, validation, typed symbol listing/search/inspection, and compiler-validated rename, single-function addition/update, and function-removal proposals; the separate CLI applies and can undo the latest accepted proposal with exact source-path acceptance, all-target revalidation, and a bounded audit log/checkpoint, and provides read-only audit history. Reverse apply/undo is limited to in-place generated Python or JavaScript string, integer, Float, and boolean print literals and supported local initializer expressions for direct single-file baselines; general native syntax, and Rust/project-output synchronization remain unsupported.

## Next gate

Run the exact-floor cross-platform CI matrix and execute the symlink-rejection assertions on a worker with link-creation privileges. Exercise a full project workflow and app-data persistence in an environment that permits application-data writes, retry Windows installer packaging where its downloaded tools can execute, and schedule macOS/Linux packaging and accessibility checks. Broaden byte-preservation tests to more generated layouts and project exclusion variants.
