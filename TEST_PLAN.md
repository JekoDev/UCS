# Test plan

Run the [direct debugging example](DEBUGGING.md#try-it) and check lexical scope cleanup, conditional stops, stepping, stack positions, output, watches and failure inspection. Inspect a field past the abbreviated array preview, index a Unicode string, reject calls and invalid indexes, and discard stale replies across stops. Verify unchanged program output. Exercise Pause and Stop in a named test. Verify late events cannot revive closed sessions and keep the separate Python DAP checks.

Verify [Run UC…](docs/direct-run.md) with a saved example and a different unsaved program. Confirm no execution on opening, opt-in draft test discovery, main and test output, stop and refresh, Unicode error navigation, snapshot checks and output limits.

For [direct execution](docs/direct-run.md), run fixtures with an empty PATH and compare the directory before and after execution. Compare model arrays, numeric output and Unicode with optimized generated Python, JavaScript and Rust. Cover target selection, named tests, imports, diagnostics, runtime traps and execution limits. Verify the [setup helper](docs/setup.md) on Windows, Linux and macOS.

[Local chat](docs/local-chat.md) tests use isolated loopback fixtures, never a user's configured provider. Verify exact reviewed bytes for both protocols, one-use approval, cancellation during a blocked read, rejected redirects and oversized responses, context opt-ins and inert answer rendering. The Windows catalog harness checks a cancelled request, a confirmed question and an edit request with diff cancellation, approval and undo. Preview an unsaved editor snapshot, cancel, remove it and send the saved version. Check that the server receives no draft text and the list resets. For project context compare saved and unsaved call graphs and confirm that function bodies stay out of both requests. Verify that only chosen sections are included and a target change invalidates analysis. Reject stale documents, invalid responses and compiler errors on either validation pass. Real provider builds need separate opt-in testing.

For [first-run setup](IDE_SPEC.md#first-run), cover missing and malformed preferences, skip, storage failures, target selection and folder reset. The Windows catalog harness uses a fixture-specific profile key to check setup, German labels, tool discovery and reviewed JavaScript sample creation. Check session restoration separately.

Check [language switching](IDE_SPEC.md#interface-language) with a German project wizard, unchanged option values, accessible labels, bilingual command lookup and a cancelled close on an unsaved file. Verify text, selection and undo history after switching back. Catalog coverage checks include the main static template and command labels, not every dynamic message.

Check interface zoom boundaries, migration of old settings, request ordering and failure recovery. In the native Windows scenario, preview 200%, cancel and reapply, check the dialog bounds, switch all four compact panes and restore the original width with an unsaved source.

Check appearance palette readability, input validation, font fallback and zoom bounds. The native Windows catalog scenario exercises theme preview, apply, cancel, zoom and undo with an unsaved source. Check exported diagrams separately because they retain their own palette.

For [linter extensions](PLUGIN_SDK_SPEC.md), cover invalid manifests, self-test coverage, target-specific findings, exit codes, no generated writes and local storage. The Windows catalog preview exercises install, explicit lint, source navigation, disable and removal.

## Windows x64 upgrade and downgrade checks

The [hosted run at 2199acf](https://github.com/JekoDev/UCS/actions/runs/49471082285) passed both jobs on 15 December 2026. The install log records successful source validation after the upgrade, rejection of the downgrade and preservation of the fixtures after removal. The editor job passed all 84 native tests and rendered all eleven split-preview samples with a 103 ms median. No candidate artifacts were retained. The [source CI matrix](https://github.com/JekoDev/UCS/actions/runs/49471066448) passed on Windows, Ubuntu and macOS.

Use the manual Windows alpha workflow with package retention disabled. The disposable installer job builds the same source twice. A temporary Tauri configuration sets the older MSI version to `0.0.99`. The real candidate uses the project version. Verify distinct product codes, the same upgrade family, the expected install directories and the MSI launch conditions before the first installation.

After testing a clean installation and removal, install the older fixture. Create and build a UC project with the installed compiler. Record the hashes of the project, generated output, synthetic settings and recovery data. Upgrade in place and verify the new registration, removal of the old registration, shortcuts, installed payloads and source validation. Attempt to reinstall the older fixture. Require Windows Installer error 1603 and the specific newer-version message. Check the installed candidate again, uninstall it and verify preserved data and removed registrations.

This checks the installer lifecycle only. A future release must also exercise genuine earlier binaries and persisted data formats. Never run the machine-wide phase on a developer workstation.

## Windows x64 hosted candidate check · 15 December 2026

[Installation job 152276393321](https://github.com/JekoDev/UCS/actions/runs/49466579966/job/152276393321) ran on commit `e571742`. Its ephemeral build produced these SHA-256 values. They identify that job's output only. Do not use them to verify a local ZIP or a later release.

| Hosted candidate | SHA-256 |
| --- | --- |
| MSI | `305e596c693e49e06c0a6c5039d3cfdfd16227ee881dc41460073731a2878a58` |
| Portable ZIP | `6e0edcbc476ec279832dfa4bff1f3254912e58e4e4080c8df7c81d012177ab2a` |

The runner checked the installed files, Windows registration and shortcut targets, then used the installed compiler to create a project and generate Python. It forced repair, checked the installation again and uninstalled. Hashes of the sample project and synthetic app data matched after removal. This test did not simulate missing files, disable networking, validate an upgrade or open the production UI.

Repeat with **Windows alpha candidate** on the reviewed commit and leave `retain_packages` off. Inspect both jobs independently and check the artifacts count. A successful installer test cannot establish editor test results or distribution approval.

The [first hosted editor job](https://github.com/JekoDev/UCS/actions/runs/49466579966/job/152276393713) passed all 84 native tests and then failed when switching from an unsaved Python preview to UC and back. Keep the immediate five-node graph assertion in the Windows harness. Navigation must leave the accepted graph available without waiting for another response. Check that edits, renamed paths, stale states and intermediate frames invalidate reuse.

After the navigation fix, the local Windows WebView2 run completed all stages on 15 December. The eleven split-preview samples had a 99 ms median. Twelve generation rounds took 414 to 580 ms each. These fixture measurements are not general performance guarantees.

The [hosted rerun at 6fc43f2](https://github.com/JekoDev/UCS/actions/runs/49468954116) passed both jobs without retaining artifacts. All 84 native tests passed. WebView2 rendered all eleven split samples with a 104 ms median, completed twelve generation cycles in 165 to 210 ms each and passed the unchanged immediate graph assertion. The version and validation checker exit measurements were 116 and 101 ms. Both catalog wizards passed. The optional migration stage used the explicitly configured Python interpreter locally and did not run in this hosted WebView2 job.

Compare TypeScript dynamic index reads on all three targets for empty lists, fractional indices, negative zero, nested rows and both safe integer limits. Reject missing checks, unrelated arrays, zero offsets, insufficient lengths and shadowed names. In Studio, verify last and selected catalog keys preserve decimal text.

Compare the TypeScript array fixture with optimized function-split Python, JavaScript and Rust programs. Cover empty and populated arrays, nested fields, aliases, calls and early returns. Reject stale or unrelated bounds, shadowed locals, partial disjunctions and an unguarded inner list. Verify the Windows catalog import offers only the guarded key reader.

Import a TypeScript wrapper and functions that reference a UC declaration through an alias and a directory index. Execute the converted functions for minimum and maximum Int and zero on all three targets. Verify that edited declarations, missing exports, runtime bindings and competing paths cannot create dangling candidates. Check the original UC name and declaration line in Studio.

Export scalar and array Int and String fields, nested model references and a name already starting with `UcModel_`. Convert to CRLF, import and compare the re-export byte for byte. Test edits, old formats, duplicate models, unknown types, malformed arrays and extra statements, including inputs with recomputed checksums. The Windows fixture imports the actual Flask catalog declarations and checks the generated project's key list.

Check `uc project typescript-models` for both layouts across Python, JavaScript and Rust. A Rust-only error must prevent output. Verify stale preview rejection, edited files, strict TypeScript consumption and read-only arrays. The Windows catalog test creates and reopens `models.d.ts` in Studio.

Run the Windows catalog preview with `UC_PREVIEW_CATALOG=1`. The Flask fixture selects two seconds and local Git. Verify the stored delay, toolbar state, empty Git index and absence of remotes. The FastAPI fixture must start in manual mode with no repository.

Open a test project, create a catalog, search by folder and pin the original. Attempt to switch with edits, cancel, check the draft and undo it. Switch back through Recent and check that open tabs and the selected caller are restored. Reopen the catalog and remove the original from Recent. Test pin and list limits, malformed storage and exclusion of source text and generated contents.

Close the caller and declaration after undoing a rename. Check that redo stays blocked until both tabs are open. Restore one with Ctrl/Cmd+Shift+T and the other through Commands. Verify the cursor and multi-file redo. Test exact text, changed line endings, conflicting tabs, discarded drafts, workspace resets, cache limits and current generated paths.

Rename an exported function with a caller in a second file. Undo and redo from the initiating tab. Edit the caller independently, verify the next undo changes neither file, undo the caller edit and retry. Check reopened or missing tabs, disk conflicts, previously unsaved caller text, malformed ranges, CRLF and UTF-16 positions.

Check exact restoration after manual edits, undo, redo and coordinated model edits. Verify Unicode and CRLF, changed save baselines, other unsaved tabs and immutable document comparison without flattening. Exercise split preview, queued Auto Generate cancellation and project switching without an intervening save in the Windows harness.

In Find in files, search an unsaved line with an emoji, mixed case and identifier suffixes. Switch modes, check invalid regex feedback and navigate to the exact UTF-16 range. Confirm the file on disk did not change. Check overlapping literals, Unicode word boundaries and empty matches.

Compare TypeScript block scopes, typed record aliases, shadowed constants, early exits and nested branches across all three targets. Cover missing returns, unreachable code, non-Boolean tests, invalid annotations and reads before initialization or outside the declaring block.

Exercise typed TypeScript const arrows across files with a private helper, an alias and all four leaves of a nested conditional. Reject mutable bindings, missing annotations, newline-sensitive returns, invalid separators, non-Boolean tests and mixed branch types. Compare the original with Python, JavaScript and Rust output.

Check TypeScript calls across modules with renamed imports, forward references, nested calls and same-named private helpers. Test wrong argument types and counts, attempts to import private functions, cycles, parameter shadowing and transitive rejection. Compare the generated runtimes with the original TypeScript program.

Compare the original typed TypeScript functions under Node with generated Python, JavaScript and Rust. Exercise nested aliases, Boolean precedence, strict comparisons, numeric boundaries and conditional strings. Reject object equality, implicit coercion, unbound names, unknown fields and a newline directly after return. Check Studio model-only and combined drafts separately.

Check relative TypeScript model imports in sibling and parent folders, direct and inline type aliases, directory index files, missing exports, competing files, invalid dependencies and acyclic records across cyclic module imports. Verify that missing dependencies propagate and that independent modules remain available.

Import TypeScript interfaces and object type aliases with forward references, comments, readonly arrays and quoted keys. Check field order and constructor use on all three targets. Reject partial files, optional fields, methods, unresolved names and cycles. Verify Windows wizard review and creation alongside Python candidates.

Inspect a mixed Python and npm project. Verify scoped package names, all four groups, duplicate keys, ambiguous and unique workspace hints, omitted private references, skipped node_modules and unchanged sources. The Windows wizard must retain the Python draft after selecting a frontend manifest.

Verify requirements variants, conditional constraints, extras, direct references, optional groups, malformed TOML and unsupported includes. Check that the copied report excludes private index URLs and that source bytes stay unchanged. Windows migration checks cover the overview count, manifest details, manual review count and creation of a separate project.

Run the Studio live preview tests for saved and live diagnostic ordering, empty workspaces, source list replacement and output metadata changes. Compare the selected JavaScript steps using `node apps/uc-studio/benchmarks/live-bookkeeping.js`. Keep those measurements separate from the Windows WebView2 edit and close tests.

Compare Python `any` and `all` with migrated Boolean generators. Cover empty inputs, nested loop exits, filters, negation, reassignment and repeated while conditions. Use a later invalid index to distinguish early generator exit from eager list evaluation. Reject shadowed built-ins, implicit truth tests and escaped iteration names.

Compare direct Python list comprehensions with migrated output for multiple generators, sequential filters, shadowing, reassignment, Unicode text and empty inputs. Reject unsafe arithmetic, non-Boolean filters, escaped bindings, nested list output, unpacking and annotation mismatches.

Round-trip nested appends and reassignments on Python, JavaScript and Rust. Verify quoted delimiters, disjoint edits, overlapping conflicts, rejection of noncanonical code, unchanged native bytes and undo to the concurrent UC version.

Check `arrayAppend` for source preservation, model elements, empty literals, evaluation order and rejection before emission (UC2101 and UC2102). Compare migrated filters and Unicode builders with Python. Parameter writes, aliases, iteration over the receiver, argument escapes and mismatched items must stay native.

Compile the Rust runtime fixture with -Dunused-parens. Cover grouped conditions, short-circuiting, assignments, assertions, comparisons, negation and returns. For reverse import, edit nested arithmetic and Boolean expressions, check proposal precedence, refuse ambiguous edits, regenerate identical Rust bytes and undo.

With UC_TEST_PYTHON set to an absolute interpreter path on PATH, the Windows WebView test also opens the import wizard, reviews a route hint and a typed array, switches from models to the combined draft, checks decorator exclusion, rejects the source directory as destination, creates a separate project and checks generated Python. Native unit tests cover review IDs and existing file preservation.

Compare range traversal in both directions, step bounds, changed stop variables, continue, break, empty ranges and signed cursor extremes. Check positive and negative indexing, Unicode, helper name collisions, helper reuse and a too-negative index trap. Refuse possible zero steps, shadowed range, leaked targets, stale bounds after empty ranges and counter overflow.

Compare Python list and string loops with the converted program for empty inputs, prior loop-target values, nested control flow, Unicode scalar length, early returns and guarded while updates. Refuse leaked bindings, stale numeric ranges, nested counter overflow, loop else, shadowed len, mixed element types and mutation.

Run the Python local update fixture before and after conversion. Check repeated assignments, conditionally initialized strings, early returns, Boolean and Float updates, parameter name collisions and conditional returns. Reject stale bounds after a write, overflows on a single path, uninitialized reads, object writes and type changes.

Compare calls through module aliases, named imports, relative sibling imports and forward references against the Python fixture. Check inferred return ranges, argument mismatch, shadowing, duplicate aliases, dependency refusal and cycles. Verify original call lines and target locations in Studio.

Compare original Python and migrated Float output as binary64 bits, including signed zero, subnormal input, rounding after multiplication, and the largest finite value. Reject possible intermediate overflow, divisors spanning zero, unrepresentable integer promotion and non-finite literals.

Test guarded integer import at both signed 64-bit limits, with early returns, reversed comparisons, Boolean guards, locals, products and floor division. Reject overflow before cancellation, unsafe negation, unsafe short-circuit ordering, zero divisors and signed floor division. Compare the original Python fixture with the generated program.

Compare an original typed Python decision function against generated Python for both branches and short-circuit conditions. Check function conflicts, rejected truthiness, external references and independent model export.

Run the native migration fixture with a configured Python interpreter. Check route and framework hints, matching functions, unsupported modules, syntax errors, hidden files, no project execution or bytecode, nested schema output, duplicate rejection and empty stdout on a refused export.

In both catalog fixtures, reject a field that breaks existing constructor calls, retry with a quoted string initializer, check both ProductPage branches, undo the coordinated change, insert Order with an array of Product references, append a quantity field, verify the saved source is unchanged with Auto Generate off, and undo each addition. Test nested and target-specific calls, cross-file undo and redo, stale buffers, typed JSON values, comments, Unicode column offsets, one-line braces, duplicate names and invalid identifiers.

Compare the SQLite plan and rendered DDL against table_list, table_info and foreign_key_list in SQLite. Verify compound key order, owner cascades, model reference targets, type checks, ASCII case collisions, array column navigation and SVG/PNG export from both catalog starters.

Verify route graph source locations, typed signatures, rejected invalid bindings and transitive database effects. Filter by method, path, input name, model source, result type and database access. For both catalog frameworks, export the filtered API graph to SVG and PNG, jump to request model, handler and response model, and distinguish page reads from writes.

Check model graph locations in a second source for all three targets. Invalid types must block the diagram. Verify scalar fields, array links, filtering and pagination in Studio. In the Windows catalog preview, filter ProductPage.items, export SVG and PNG, and press Enter to jump to the field.

In both live catalogs, race two updates against one snapshot. Require a single winner, reject stale deletes and repeated deletes, and verify tag cleanup. Test a duplicate-name rollback, a missing replacement, an unauthorized delete and keys above 2^53. In the browser, cancel deletion before confirming it on the last page.

Check dbKeys limits, literal model names, argument types, grants and unsupported targets. Test both HTTP adapters with sparse keys above 2^53, a deleted cursor, an empty table and a final page of exactly 20 records.

For the isolated Windows WebView2 catalog checks, set UC_PREVIEW_CATALOG=1 for `npm run test:preview:windows` in apps/uc-studio. The default suite also exercises the catalog choices after the API wizard scenarios. Check generated routes, a clean session on exit and absence of an implicit database.

Create catalog projects with default and custom source layouts. Check invalid options, name collisions, existing files and absence of generated outputs. Switch both frameworks and back with explicit review, verify unchanged catalog assets and run live HTTP tests on the resulting builds.

Run `cargo test -p uc --test cli catalog_serves -- --nocapture` with both web interpreters. Require both server verification lines. The test checks loopback HTTP, token rejection, static asset handling, duplicate products, four concurrent writes, FastAPI response metadata, persistent rows and foreign keys after shutdown. Local Chrome covered connection, insertion, duplicate handling, refresh and disconnect at 1280 × 880 on Flask and 390 × 844 on FastAPI.

Run the `database_writes` and `framework_root_get` tests with UC_TEST_FLASK_PYTHON configured. Verify snapshot rollback across a writable scope, nested permissions, stale copied contexts, a Flask POST, nominal type mismatches and indirect writes through GET handlers including cycles.

Run `cargo test -p uc --test cli database_reads` with UC_TEST_FLASK_PYTHON configured. Check model and argument errors, target restrictions, missing rows, adapter mismatches, nested and copied contexts, immutable field reads, paging and Flask test client responses.

For [the product site](apps/landing/README.md), verify each localized page and all three clips. Local Chrome checks covered widths of 320, 390, 768, 1200 and 1440 pixels. The inventory tests check media hashes and referenced local assets.

The `sqlite_python_adapter_` integration test decodes a generated API body, writes a nested value to a temporary database, reopens it and verifies its wire representation. It checks rollback, pagination, malformed arrays, stale snapshots across two connections, typed equality, preservation of referenced models, failed writes after partial replacement and foreign key integrity after deletion. Both Windows web fixtures request a reviewed adapter file.

Run the two `sqlite_schema_` CLI tests with Python sqlite3 support. They cover constraints in memory, array ordering, nested references, collisions, review changes and validation across targets. Both Windows web fixtures also check reviewed export and comparison.

The POST build passed 247 workspace tests, 162 frontend tests, 78 native tests, 24 Windows stages, five form tests and four Chrome tests with the portable compiler on 14 December. The source-root symlink subcase was skipped with Windows error 1314. A separate POST-only fixture verified input-only model export and the minimum signed Int.

The typed POST checks cover malformed JSON, duplicate keys, numeric limits, field types, media types, request size, method isolation, model and array round trips, schema generation and previous-adapter upgrades. Run the browser test with TypeScript enabled to submit the catalog form and call both POST methods. The Windows preview tests replace an invalid String body with a model and verify that the generated route table updates without a save.

The model response run on 14 December passed 246 workspace tests, 161 Studio frontend tests, 78 native tests, 24 Windows stages, four form tests and four Chrome tests using local Flask and FastAPI servers. One source-root symlink subcase was skipped with Windows error 1314. Copies of the previous form starter for each framework passed the reviewed app.py update.

For structured GET responses, run the workspace with both framework interpreters, the form tests and scripts/test-web-browser.cjs with Chrome and TypeScript configured. The browser test exercises the catalog example alongside both default starters. Verify field names, 64-bit decimal text, nested arrays, HTML-safe display, invalid client responses and OpenAPI parsing. The adapter update tests cover all three previous starter generations and reject stale edits.

The model comparison build passed 244 workspace tests, 161 frontend tests, 78 native tests and 24 Windows stages on 14 December 2026. The source-root symlink subcase was skipped with Windows error 1314. The split comparison matrix exercises all 64 ordered pairs of eight catalogs on each target, checking model equality and model-array inequality for each pair. The portable compiler also passed the model example on all targets.

Check model equality using examples/models.uc in both single and split outputs. The expected labels left and right must each print once in that order. Assertions cover independently constructed nested values, reordered elements, array length, signed zero, empty array inference and inequality. Negative checks require UC2050 for different model names, incompatible array types and ordering. The Windows web drafts compare an array with a single model, then replace the second operand with an array and wait for the corrected preview.

On 14 December 2026 the model array build passed 242 workspace tests, 161 frontend tests, 78 native tests and 24 Windows stages. The source-root symlink subcase was skipped with Windows error 1314. Eleven preview edits had a 100 ms median. Twelve generation runs took 399–552 ms. A separate local runtime check constructed two entries with observable calls and rebound their containing model inside a loop. All three targets printed both constructor labels in order, then both original labels and a final length of zero.

The model array example runs in both single-file and split mode on all targets. Assertions cover empty arguments, constructor field inference, loop totals and preserved values after rebinding. Negative tests cover nominal type mismatches, recursion through an array, unknown element types, mutation and comparisons. Both WebView2 web scenarios correct an invalid field after indexing a model array.

### Windows model verification on 14 December 2026

The workspace passed 239 tests. One source-root symlink subcase was skipped with Windows error 1314. All 160 frontend tests passed. The 24-stage WebView2 test completed, including the two model draft checks below. Eleven split-preview edits rendered with a median of 99 ms. Twelve Generate cycles took 447–559 ms. This sample measures the local test build and does not establish long-session performance.

The follow-up run for nested models passed 241 workspace tests with the same symlink limitation. All 24 WebView2 stages passed with nested field corrections in both templates. The median for 11 edits was 100 ms and generation took 462–575 ms. Local Rust executables verified a 32-level chain and a 512-leaf binary layout. The portable compiler rejected a cyclic pair on all targets without creating output.

The nested model tests include a cross-file cycle with an exact source position, forward references, repeated types, nominal mismatches, failed writes and both sides of each layout limit. The formatter must preserve a newline between two model-typed fields. Verify the complete example with `uc fmt examples/models.uc --check`.

For models, run the workspace tests for constructor evaluation, rebinding, cross-file diagnostics, split generation and workspace-scoped signature help. The Flask and FastAPI preview tests introduce an unknown field, correct it and check the generated Python while the saved source stays unchanged.

## Current evidence

Run `node --test scripts/web-ui.test.mjs` for the form script with simulated DOM and fetch. Check Unicode and reserved characters, plain text results, timeouts, duplicate submits and error recovery. Both Python integration clients check generated HTML, route removal and addition, input order and per-response policy changes. See the browser checks below. Screen reader output and physical touch devices remain open.

### OpenAPI verification

The CLI test `openapi_uses_active_typed_routes_and_their_own_docs` covers both frameworks, multiple sources, Unicode, CRLF, target filtering, operation documentation, checked creation, drift and failed generation. In each WebView project export openapi.json before editing the status route. After generation compare the changed preview and verify the original file survives. The browser test requires both Python environments. It parses each export with FastAPI's OpenAPI model, compares FastAPI query keys to the live schema, then checks required response properties for normal, empty, missing and repeated parameters against both servers. This does not certify third-party tooling or custom application routes.

### TypeScript client verification

In each WebView web project, dismiss the first preview, create client.ts, reopen and check equality. During draft edits verify the action is disabled. Change the status route to health, generate, compare the stale client, enter client.next.ts and preview again. Verify both contents after closing Studio. CLI tests independently reject stale reviewed bytes and existing destinations. The native test checks the filename and file size boundaries. Both WebView projects passed this sequence on 14 December. All four exported files passed TypeScript 5.9.3 strict checking. The CLI comparison accepted each client.next.ts and rejected each earlier client.ts after switching frameworks.

The workspace test `api_client_checks_project_and_preserves_existing_files` compares both templates, exercises source-root changes and verifies that invalid input produces no client. It also checks exclusive creation and read-only comparison. To test live calls, set `UC_TEST_TSC_JS` to an absolute path to the JavaScript entry file of a local TypeScript compiler and run the browser checks below. Without that variable the consumer test is omitted. Require the log message "Verified strict TypeScript consumer" for both frameworks. Version 5.9.3 passed strict compilation with expected failures for unknown paths, extra, missing or mistyped arguments and unsupported query objects. Node 24 exercised actual HTTP, empty and Unicode values, cancellation, a simulated 503 and malformed response data.

### Local browser checks

On Windows, run `node --test scripts/test-web-browser.cjs` with Node 24, a separately available Puppeteer 24.37.5 and absolute paths in these environment variables. An unset browser variable skips these optional tests.

| Variable | Executable |
| --- | --- |
| `UC_TEST_COMPILER` | Trusted UC release compiler |
| `UC_TEST_BROWSER` | Chrome or Edge |
| `UC_TEST_FLASK_PYTHON` | Python in the Flask starter environment |
| `UC_TEST_FASTAPI_PYTHON` | Python in the FastAPI starter environment with Uvicorn |

The test creates disposable projects under `target/browser-*`, starts loopback servers on ephemeral ports, opens a separate headless browser profile per project and retains screenshots in the printed folders. It runs only fresh starter code. It rejects page requests outside the fixture origin. No dependency installation occurs during tests.

On 14 December 2026 both starters passed in Chrome 159.0.8154.58 and Edge 159.0.4402.55 with the portable Windows compiler. The test verifies one, two and three columns at widths 320, 768 and 1280 CSS pixels, no horizontal overflow with a 512-character unbroken input, accessible textbox names, tab order, focus outlines, fragment navigation, Enter and Space, Unicode, literal markup, HTTP 503 and retry. A separate submission with scripting disabled reached the JSON endpoint. Sample captures at all three widths were inspected. Both browsers use Chromium. Other engines remain untested.

For both frameworks run the same-framework plan against the old greeting starter. Expect one app.py comparison. Refuse extra paths, stale reviews, modified handlers and repeated updates. On copies of the previous packaged starters, seven other files retained identical hashes, the original HTTP tests passed and the new /api/welcome route returned the expected greeting after regeneration. For fresh starters the WebView check requires a disabled action and no proposed writes.

Exercise `examples/api.uc` under both Python adapters. Check query order, Unicode, missing and repeated keys, route edits and removal, duplicate diagnostics and unchanged output on failure. Verify that updating a handler preserves its directives and deleting it leaves the next function unexposed. The Windows web scenarios correct duplicate paths in a draft before generation and framework switching.

Run `cargo test -p uc --test cli web_framework_switch -- --nocapture` with both web interpreters. Check rejection of missing or wrong paths, stale source and manifest reviews, modified routes, and an altered review payload. Switch in both directions and compare bytes including manifest comments and CRLF, unrelated files, UC sources, output and sidecar. Verify both native HTTP suites. In a disposable Windows project, holding uc.project open with FileShare.Read caused backup preparation to fail with error 32. All five destination hashes matched the originals and no staging files remained.

Set `UC_TEST_FASTAPI_PYTHON` to an absolute interpreter path with FastAPI 0.168.0, Uvicorn 0.56.0 and HTTPX 0.29.0. With both web environments configured, run `cargo test -p uc --test cli web_framework -- --nocapture`. Verify common greeting responses, different repeated query values, byte-identical UC modules, OpenAPI schema, typed binding failures, template differences and read-only reports in both directions. Each unavailable interpreter skips its runtime checks.

Set `UC_TEST_FLASK_PYTHON` to an absolute Python 3.12 executable in a virtual environment with Flask 3.1.3. Run `cargo test -p uc --test cli flask_ -- --nocapture`. Local Windows tests used the actual Flask test client on three layouts, verified updated UC responses and preserved native changes. Without this variable only scaffold and compiler checks run. The version 6 tests cover missing and mistyped bindings, target filtering, invalid manifests, file-local positions, output preservation, cache reuse and agent validation. WebView2 checks the wizard constraints and restores the previous choices on switching back.

Run `cargo test --workspace array_equality` with all three local runtimes. Verify length and order, primitive values, signed zero, non-normalized Unicode, large Int values, left-to-right evaluation, rebinding, contextual empty literals and rejection of incompatible types. Compare optimized split execution with ordinary output. Reverse tests apply element edits and reject a JavaScript identity comparison. The Windows test exercises both operators in a Python draft.

Local Windows verification on 14 December 2026 passed 233 workspace tests, 78 native tests including the embedded Python process, 159 frontend tests, ten source and notice checks, five Python DAP tests, the Node client integration check and 24 WebView2 scenarios. One symlink subcase could not run because Windows denied symlink creation. This evidence does not include clean-machine installation.

The Windows split test holds two successive compiler replies. Type a second edit before releasing the first reply. Check that the first valid frame appears with “Updating…” while the second reply is held, that the saved source is unchanged and that releasing the second shows the latest draft. On 14 December the small fixture rendered 11 of 11 individual edits with a median of 100 ms. Twelve Generate cycles took 453–567 ms each. These timings do not establish large-project performance.

Debug the unsaved Python test from Tests in Windows WebView2. Refuse an unconfirmed start. Verify entry, source snapshot, step, stdout, successful exit, unchanged files and stopping a live loop. Exercise cancellation before launch and stale session tickets in the native tests. Verify the adapter uses the staged text after a file changes.

Also launch main from a draft with no tests. Verify a conditional breakpoint in the second call to a helper, inspect the watch in both helper and caller, check the read-only generated Python view, pause and continue a loop, and quit with Ctrl+Q. Confirm discard leaves the saved source intact and the adapter PID no longer exists after Studio exits.

The Studio DAP client tests cover delayed launch acknowledgement, early stops, out-of-order replies, stale frames and breakpoint results, disconnects, protocol timeouts and bounded console output. The [real adapter check](DEBUGGING.md#snapshot-format-and-checks) runs separately from the mocked client tests. It uses the checked-in hello example and requires Python and the UC compiler.

Run the [Python DAP protocol tests](DEBUGGING.md#snapshot-format-and-checks) against the release compiler. Exercise an imported helper in a split project, CRLF and supplementary characters, changing disk text after launch, step into/over/out, named locals, expired handles, exception stops, conditional breakpoints, zero-based columns, pause and termination. The CLI suite checks all three target snapshots against test emission and verifies invalid inputs leave the workspace unchanged.

The Windows preview test issues Ctrl+Q while Toolchains is scanning and checks that the modal closes before the recovery cleanup decision. The separate optional backend test `stopping_version_probe_interrupts_a_slow_process` asks the selected Python interpreter to sleep for 20 seconds, cancels after 150 ms and requires a cancellation response within four seconds. The frontend test delays the version response and checks that shutdown awaits it, issues only one cancellation and ignores the late result. These are separate checks. No external tool is started by the WebView2 scan test.

The Studio backend test `storage_full_after_partial_write_preserves_previous_session_and_drafts` injects a storage-full error after bytes have reached a staging file. It checks first writes, exact previous bytes, cleanup and session retry. On Windows, `locked_session_keeps_previous_json_and_allows_retry_after_unlock` denies replacement using an open file handle and checks the old JSON and successful retry. These tests cover individual local files. They do not simulate a power cut, a full physical volume or a crash during a multi-file project save.

### Windows toolchain verification

The local Windows x64 run used CPython 3.12.13, Node.js 24.13.1 and Rust/Cargo 1.85.0 with isolated interpreter, Rust and build directories. All 194 workspace tests passed with no runtime skip messages. All 59 Studio backend tests passed with the release compiler built by Rust 1.85.0, including native validation of valid and invalid single and split outputs. All 125 frontend and six inventory tests passed. This checks the selected Python minor and Node major. It does not cover 3.12.0, 24.0.0, other operating systems, a clean Git checkout or the packaged application.

Set `UC_TEST_PYTHON` to a trusted Python executable and `UC_TEST_PYTHON_VERSION` to `3.12` before `cargo test --locked --workspace`. The interpreter must run an isolated version probe successfully. Negative runs rejected Python 3.12 when 3.11 was requested and Node when used as the interpreter. Without explicit settings the tests discover Python 3 on PATH.

Build `cargo build --locked --release -p uc` and set `UC_TEST_COMPILER` to the absolute path of that executable for Studio wizard and language server tests. The default remains the workspace debug compiler. Set the three native tool paths as described below, then run `cargo test --locked --manifest-path apps/uc-studio/src-tauri/Cargo.toml -- --include-ignored --nocapture`. The manual Windows workflow runs these optional tests.

Run `cargo test -p uc --test cli reverse_project` to check two-file edits across imports, UTF-8 and CRLF preservation, unrelated files, missing approvals, unconfigured outputs, stale project inputs, snapshot reuse and corruption, changed source sets, cross-file offsets, concurrent argument edits and conflicts on three targets, replay-guarded undo and a Python edit that would fail on Rust.
- Exercise `--reviewed-stdin` with stale native and unrelated source edits, a modified after value, invalid input and incorrect path approval. Compare the entire sandbox before and after each refusal, then accept the original review with matching inputs.

Run `cargo test -p uc --test cli reverse_rust` for Rust string, Float, assertion, index and loop edits. Reject missing clones or borrows, nonfinite bit patterns, incorrect helper names, mutable syntax changes and invalid conditions. Check that undo refuses changed output. The repeated statement, array merge and loop merge tests run on all three targets.

Run `cargo test -p uc --test cli reverse_repeated` and `cargo test -p uc-core verified_origins` to check byte-identical baseline regeneration, repeated calls after Unicode text, identical assignments across scopes, repeated returns, conditions and assertions. Verify that disjoint edits merge, edits to the same occurrence conflict, and undo retains concurrent UC changes.

Run `cargo test -p uc --test cli reverse_for_and_assignment` to check two loops with the same binder spelling and iterable, a string loop, edits to both a variable declaration and a subsequent write, operator and operand merging, conflicts, apply and undo. Reject changed bindings, malformed headers and invalid types.

Run `cargo test -p uc --test cli reverse_arrays` for Python tuples, JavaScript frozen arrays, empty and singleton arrays, array and string indexing and length. Check disjoint position merges, incompatible length changes, conflicting values, apply and undo. Invalid helper names, mutable arrays, wrong element types and non-Int indexes must leave both files untouched.

Run `cargo test -p uc --test cli reverse_assertions` to check Python and JavaScript assertion edits. Verify a concurrent message change survives a condition edit, a comma inside the message is preserved, adding and removing a message work, and editing a removed message conflicts. Check that wrong arity, wrong types, changed statement kind and noncanonical spacing leave both files unchanged on rejected apply.

Run `cargo test -p uc --test cli reverse_standalone` for direct Python and JavaScript calls. The test changes a nested argument, merges a concurrent change to another argument, checks an overlapping conflict and exercises explicit apply and undo. Wrong types, changed arity, mismatched function names and noncanonical spacing must leave UC unchanged.

Run `cargo test -p uc --test cli reverse_conditions` for direct Python and JavaScript builds. The tests edit a loop and its nested branch with initially identical comparisons. They cover independent operator and operand edits, overlapping changes, apply and undo. Rejection cases verify unchanged files for non-boolean conditions, changed keywords, missing block delimiters and noncanonical spacing.

Run `cargo test -p uc --test cli reverse_return_edits` for direct Python and JavaScript return mapping. The tests change two returns in one function, retain an equal print argument, combine a UC operator change with a native operand change and verify conflicts, explicit apply and undo. Python rejection cases cover wrong types, changed statement kinds and noncanonical spacing. Rejected writes preserve both files.

Run `cargo test -p uc --test cli reverse_print_expressions` to check direct Python and JavaScript builds. Coverage includes a nested print in a branch, a local reference, a changed native argument, a forged function ID, concurrent UC operator edits, conflicting changes to the same argument, preview without writing, explicit apply and guarded undo. Python also has rejection cases for inline comments inside repeated expressions. General native code import and function-split reverse mapping remain open.

The Windows WebView2 test switches back through the UC language button from a generated tab to a 1,283-line source and checks its fold, cursor and scroll offset. With two dirty sources it switches through the target and UC buttons and checks the second source’s exact text and selected range before testing a save conflict. All seven phases passed on 13 December 2026. Separate Node tests exercise delayed read cancellation, tab closure, removed sources and project reset.

### Isolated Windows build

On 13 December 2026 the two working copies agreed on all 222 Git-visible source files before the release checks were added. The isolated copy was built without inherited node_modules, parser, dist or Cargo build directories. Cargo used the local dependency registry offline. npm used the lockfile with install scripts disabled. The run passed 188 workspace tests, 123 frontend tests and 59 release-mode Studio tests including three optional toolchain tests. The new Windows x64 application contained only uc.exe in its compiler directory. The compiler hash matched the local release build in the isolated copy and a two-step generation check reflected an edited string.

The run used Rust 1.99.1, Node 24.13.1 and Python 3.11.0. Python was below the declared minimum. The source copy came from an uncommitted repository. Clean Git checkout, hosted workflow and exact minimum-version results are pending.

For source inventory checks run `node --test scripts/check-source.test.mjs` and `node scripts/check-source.mjs` at the repository root. Check that the release workflow has only a manual trigger and read-only repository permissions.

### Editor checks

The source save tests cover late conflicts, missing paths, duplicate names, hard-link aliases, a partially written second file and recovery that refuses to overwrite unexpected bytes. The hard-link fixture needs permission to create two names for one temporary file. The Windows preview test simulates a second writer and verifies the first file before and after merge review, then checks both files on explicit retry.

The Windows preview test uses Alt+F12 in UC before and after an edit. It checks the Python tab and the Live split cursor at the first non-whitespace character of the generated print statement. Backend tests place the cursor in the second of two nested calls on the same line after a non-BMP character, in a second file with CRLF, across all targets and layouts. The split-pane tests also exercise a function after 3,000 comment lines.

The save phase records twelve successive dirty split jumps, Generate updates and full-tab jumps in `rounds-ms`. Each wait samples editor state or the build log every 40 ms. These durations include polling overhead. A timeout records the toolbar, button, split, dialog and toast state. On 13 December 2026 the same local fixture took 857–947 ms per update before disabling compiler console creation on Windows. The next run took 158–212 ms but failed a subsequent UC text assertion. With additional fixture diagnostics, two complete seven-phase runs passed (170–197 ms and 209–274 ms per update). The second test was launched alongside Rust tests. Neither reproduced the historical timeouts. Repeat on other machines and investigate any missing text after switching tabs.

The Windows preview test sends F12 from the live Python split and Shift+F12 from the output tab with the cursor inside a generated string. Both should select the UC print statement while the source on disk remains unchanged. Backend tests cover all six target/layout combinations, custom output paths, wrong hashes, unrelated paths and unmapped lines.

The mapping test compares generated bytes in all six target/layout combinations and checks nested statements, CRLF and non-BMP text in a second source. Installed checker tests replace one staged statement with invalid syntax and require the detected line to resolve to the original UC assertion. The Windows WebView2 test uses a simulated checker response to test the link and cursor separately.

`live_project_resolution_tracks_disk_changes_and_matches_cli` compares in-process discovery and CLI JSON for a three-target project. It checks new files, exclusions, split changes, invalid manifests and the absence of generated files. Set `UC_BENCH_RESOLUTION=1` for repeated timing samples.

WebView2 verifies cancellation, all five comparisons and acceptances, unchanged UC text, the new adapter and on-disk native imports in each direction. The Windows preview test starts the same isolated app twenty-four times. Each of the final two sessions creates a project (Flask, then FastAPI) in the fixture directory, detects a missing binding in an unsaved draft, verifies that the source is unchanged, restores the route, generates the updated greeting and exits. A simulated interruption stores three drafts. One matches disk, one is dirty and one source moves outside the source root. The test checks a read-only Unicode preview, retention after restoring the available file, Keep for later, explicit discard and a clean restart. It leaves the system clipboard untouched. After another edit and 3.5 seconds with Auto Generate enabled, the project files must remain unchanged on disk. It cancels a native close request, edits again, saves through the palette quit command, discards another edit through a synthetic Ctrl+Q event, then closes a clean window. With Auto Generate enabled, both dirty prompts stay open past the debounce and recovery intervals. Each process must exit normally. The runner checks source and generated text, the workspace identity and empty dirty paths. Restarts check that no stale recovery files remain. Only the test configuration grants permission to issue a native close request from the WebView.

Four Windows stages generate a private baseline in Studio, restart with external edits to Python and UC, check that comparison precedes acceptance, apply the reviewed change, restart again, inspect and approve the undo comparison, and verify that the undo control disappears after restoration. Verify the open editor and disk at each step. The local Unicode comment survives undo and the edited Python stays unchanged. After undo, repeat import, review the output, finish and confirm ordinary generation works. CLI tests cover exact matches and regenerated outputs, wrong paths, stale native edits, altered review data and unchanged sibling targets. The test substitutes confirmation responses in the isolated WebView.

The output watch stage disables Auto Generate and creates an unsaved draft with a live Python preview. The runner replaces a Python string externally with one of identical byte length and restores the original modification time. It verifies size, birth time and modification time after both writes, waits for a WebView conflict and disabled Generate, verifies the external bytes and restores the original file. Studio must clear the conflict, re-enable Generate and preserve editor identity, draft, preview and saved UC. Unit tests cover rotating batches, sidecars, checkpoints, path rejection, acknowledged revisions, delayed responses, layout mismatches and failed checks.

The source watch stage edits an open UC source on disk. Check the tab marker, cancel the comparison, reject a second change during review, then reload and verify the split preview. With an unsaved draft, change the same line externally, check that Auto Generate remains paused and merge the editor choice without writing to disk. Verify the draft can be discarded on quit. Unit tests cover rotating batches, unavailable and restored files, discarded results and transient read failures.

The missing source stage moves the clean active file outside the source root. Check that Save copy appears, tab close and application close both ask before discard, cancel preserves the text and explicit discard exits without recreating the file or changing the moved original.

Two further launches move a second source, refresh the plan, inspect the clean recovery record and edit the unavailable tab. Destroy the window after the updated snapshot arrives. Reopen, verify the exact Unicode draft and Save copy action, discard recovery and check that the original file remains outside the source root unchanged. Manually check the native picker for cancellation, a new destination and an existing destination.

The Tests panel stage adds an unsaved Python-visible test and a Rust-only test, checks filtering, navigates to the declaration and previews the selected launcher. An invalid parameter must clear the preview and show UC2077. CLI tests execute passing and failing standalone programs and ordinary builds under Python, JavaScript and optimized Rust. They also verify project-relative positions, no writes, target filtering and refusal of unmarked functions.

The Windows test uses Python on PATH for a fixed preview fixture. Decline the first run, verify Unicode output from a passing case, observe a failed assertion, stop an infinite loop and confirm the draft stayed off disk. The native suite exercises successful and failing UC fixtures on all three targets, stale preview rejection, bounded streams, cancellation and a timeout. The UI test substitutes a deterministic confirmation callback. Check native confirmation manually before release.

The same stage runs two filtered tests with the failing case first, inspects both outputs and then runs four cases. Stop the third case in a loop and verify two completed and two unfinished. Native tests reject stale paths, text, target and workspace and preflight all test names before execution. JS tests check filtering, partial results and total output retention.

Verify the exact assertion cursor in single and batch results and clear the jump on a passing selection. Native runtime fixtures use two assertions on a CRLF line after a supplementary Unicode character in an imported file. Check source-relative UTF-16 coordinates on all three targets. Reject other staged paths, incomplete frames, changed programs and different test entry points.

The next Windows launch checks five persisted summaries, draft markers, incomplete cases, selection of an earlier result and cancellation of history deletion before clearing the fixture history. Unit tests cover isolation, size limits, corrupt data and storage failures.

The last two launches put a disposable Rust test executable named `python.exe` on the test process PATH. The test selects that exact path. The helper validates the Python command shape and, for validation, reads the staged file to check the latest edit. It records its PID and waits 20 seconds without executing generated code. Only after the helper signals startup does the test request native close during version lookup or Ctrl+Q during validation. After Studio exits the runner requires the PID to be gone within 4.5 seconds of the marker write and the validation directory to be absent. The initial local run measured 64 ms and 87 ms respectively, including test logging and process teardown. This measures a controlled child, not real-world tool runtimes.

In the eighth process the test dispatches Ctrl+Q twice while Generate is busy. Invalid input must stay editable after cancelling the queued close prompt. A valid retry must persist the edited source and Python output before the process exits. In the ninth, the runner creates an empty directory exclusively at this fixture’s cleared recovery file path. The native close request must offer a safe default to stay, allow editing again and then accept an explicit quit on the next attempt. The runner removes only that empty directory. Separate handler tests confirm that failed source saves cannot reach this fallback.

On Windows, run `npm run test:preview:windows` from `apps/uc-studio`. This builds a separate hidden Tauri application and creates a fresh project under `target/preview-test-*`. It generates Python, edits the real UC CodeMirror document, checks the split and a fast tab switch, and reads the saved UC source before allowing Generate. It checks immediate generation with an existing background Python tab, removes the extra punctuation and verifies both files on disk. A matching per-run log entry and exact print calls are required. This covers WebView2 editor state and IPC, excluding keyboard latency and pixel placement.

The third opt-in test, `installed_checker_cancellation_stops_a_running_child`, stops a sleeping Python checker. For a desktop preview smoke test, append " xD" to "Hello from UC" and immediately switch to Python. Repeat with Live split open. Generate and check that both the open tab and the Python file contain the edit.

The second opt-in check, `installed_native_validators`, uses the same three paths. Run all three with `cargo test --manifest-path src-tauri/Cargo.toml --lib installed_ -- --ignored --nocapture`. Each tool must accept a valid program containing an unconditional failing assertion and reject a syntax error introduced into the generated function, in single and split modes. The assertion must never run.

The optional native test `installed_toolchain_versions` runs only on explicit request. Set `UC_TEST_PYTHON`, `UC_TEST_JAVASCRIPT` and `UC_TEST_RUST` to trusted absolute paths already on PATH. From the Studio directory run `cargo test --manifest-path src-tauri/Cargo.toml --lib installed_toolchain_versions -- --ignored --nocapture`. This test now fails if a selected version is below the supported minimum. The default tests exercise comparison and discovery without launching these candidates.

The Windows preview test checks F8 and Shift+F8 on unsaved invalid code. Both must place the cursor at the error without replacing the editor or losing undo depth.

The Windows test folds a function in a 1,283-line UC document, centers line 620, then scrolls another 17 CSS pixels. Returning from Python must restore the fold, cursor and vertical position within two CSS pixels. The source must stay byte-identical across all seven launches.

The Windows preview test selects an edit, generates Python, switches back and undoes it. It then verifies the updated Python, returns to UC and exercises redo and undo again.

## Windows package checks

On Windows run `./tests/msi-layout.ps1 -Msi "target/packages/0.1.0/UC Studio_0.1.0_x64_en-US.msi"` and `./tests/hosted-install.ps1 -PackageDir target/packages/0.1.0` from Studio. The first command checks the original database and rejects eleven altered in-memory rows. The second checks the candidate pair without installing it. A local WiX extraction verified the expected payload hashes including the Tauri marker substitution.

The manual workflow passes the artifacts to another Windows runner. Its install job checks for existing registrations and files, seeds settings and recovery sentinels, performs a silent per-machine install, verifies the registration, shortcuts and payloads, and generates Python in a project whose path includes spaces. It requests a full file repair and uninstalls by product code. The seeded files and generated project must keep their hashes. These sentinels test file retention only. Verify real recovery loading, UI startup, offline provisioning and cross-version upgrades separately.

Run `node --test scripts/notices.test.mjs scripts/check-source.test.mjs` and `node scripts/notices.mjs` with both Cargo graphs and production npm packages installed. Mismatched revisions, license declarations, repositories and altered notice bytes must fail. Check the `selectors` header separately. Require the exact three installed files and verify `THIRD_PARTY_NOTICES.txt` against the repository file in the release directory, extracted MSI and unpacked portable archive. `tests/portable.ps1` also checks the ZIP entries and notice stream before launching the compiler.

Run `npm run package:windows` in `apps/uc-studio` on Windows x64. Inspect the extracted MSI through WiX dark, compare the compiler byte-for-byte, and verify Studio against the expected Tauri MSI bundle marker. Verify the offline runtime signature and both unpacked ZIP executables. On separate clean Windows systems, test offline installation with and without WebView2, shortcuts, first launch, generation, upgrade and uninstall. Verify project files and recovery data survive. Test the portable directory separately with WebView2 installed.

Run `./tests/msi-ui.ps1 -Msi "target/packages/0.1.0/UC Studio_0.1.0_x64_en-US.msi"` from Studio in PowerShell 7. The test reads the original Windows Installer database, checks dialog references and button events, then removes selected rows in memory to verify rejection. WiX dark reports DARK1059 for some controls during decompilation. The original package contains those controls. Check the actual dialog order, conditional button visibility and optional launch manually on clean Windows.

## Studio integration checks

The Windows graph test inserts an unsaved UC import and function, verifies both source diagrams, opens the callee declaration in a second file, removes the edit and checks the connection disappears. The compiler fixture covers recursion, duplicate calls, target filtering, source-local declaration positions and rejection of missing imports.

The Architecture panel test filters a live four-source graph to one edge, creates SVG and PNG blobs in memory, opens the UC input and waits for revalidation before opening its generated Python output. No download is triggered.

The 123 frontend tests include four architecture graph cases, three tab history and folding cases, project-wide diagnostic traversal, Unicode columns, revision-aware preview reuse, two validation queue cases, a paused preview warning case, an adaptive preview delay case, three build report cases, nine toolchain cases, four semantic highlighting cases, five source merge cases, four comparison cases, three formatting cases, three quick fix cases, three type hint cases, nine live split cases, twelve live preview cases, four minimap cases, four breadcrumb and snippet cases, five signature help cases, thirteen native preview cases, six current-file search and replace cases, four structural editing and read-only cases, four buffer and checksum cases, six parser and editor cases, and eight close-handler checks with simulated native actions. Buffer tests cover delayed text conversion, replacement and recovery, exclusion of active and generated documents from overrides, and compatibility with the earlier hash. Close tests cover clean exit, save, discard, cancel, failed save, pending recovery, failed native shutdown and coalesced requests during an operation. For desktop verification, enable Auto Generate in a disposable project, edit a source and close before the debounce expires. Wait past the configured delay while the prompt is open and verify disk bytes are unchanged. Cancel to continue editing. Repeat with discard and verify no stale dirty warning after restart. Repeat with save and check persisted bytes.

The UC Studio Tauri crate passes 56 tests, including project-wizard scaffold creation and invalid-option rejection, workspace sessions and source-history persistence, path validation and retention limits, recovery snapshot validation, JSON Lines log persistence/readback, backend secret redaction, bounded rotation, and read-only Git status parsing and repository inspection. The frontend `npm test` passes six tests for Lezer parsing against the compiler fixture and examples, supported/rejected syntax, malformed-input recovery, CodeMirror incremental edits, and highlighting; `npm run build` and `node --check src/main.js` pass. The local Git write operations described below have not received full interactive UI validation.

The latest `cargo test --locked --offline --workspace` run passes 194 tests: 45 CLI binary unit tests, 80 CLI integration tests, 52 compiler unit tests, 4 formatting tests, 7 grammar tests, and 6 semantic tests. The v0.6 cases confirm array-iteration runtime behavior across Python, JavaScript, and Rust, including one-time iterable evaluation, ordered visitation, empty arrays, nested/shadowed loop variables, and continued use of the original array. The v0.7 cases verify nearest-loop `break`/`continue` behavior in nested loops on all targets and reject loop control outside a loop. Additional checks cover parser and diagnostic behavior, loop-binder definition/hover/references/rename in LSP, incremental LSP edits in order around UTF-16 surrogate pairs, atomic rejection of invalid edit sequences, stale-version handling, agent symbol rename, function-split dependencies called from loop expressions and bodies, and LSP completion keywords. Byte-preservation coverage includes changed invalid excluded sources in UC-PROJECT 4 single-output and UC-PROJECT 5 multi-target function-split projects. The latest baseline used Python 3.11.0, Node.js 24.13.1, and rustc 1.99.1; the configured exact-floor cross-platform job remains pending, so it does not establish Python 3.12 floor evidence. The source-root, nested-directory, and source-file symlink assertions remain unverified locally because Windows denied link creation with OS error 1314.

The passing workspace run includes `uc agent preview`, `uc agent apply`, `uc agent undo`, and their current lifecycle regression coverage.

The runtime tests run Python, Node.js, and rustc when available. They are skipped with a message if a runtime is absent; such a run does not count as runtime conformance evidence for that target.

## Next test gates

- Verify `uc mcp` interoperability with at least one modern MCP host and one supported legacy handshake client; confirm the host shows the ten read-only tools and can deny calls.
- Add and run CLI proposal preview/apply/undo/audit coverage for all four schemas, preview/audit non-mutation, malformed JSONL rejection, exact/missing/extra accepted paths, stale byte ranges, overlapping edits, multi-target and function-split validation, excluded/symlink sources, audit/checkpoint bounds and symlinks, and source-plus-audit-plus-checkpoint rollback after a staged publish failure. Assert rejection leaves source, audit, and checkpoint bytes unchanged; success changes only accepted source paths plus the two project records; undo refuses stale sources and repeated undo; restored sources validate; and generated code is never executed.
- Add and run CLI proposal-apply coverage for all four schemas, exact/missing/extra accepted paths, stale byte ranges, overlapping edits, multi-target and function-split validation, excluded/symlink sources, audit-log bounds/symlinks, and source-plus-audit rollback after a staged publish failure. Assert rejection leaves source bytes and audit bytes unchanged, success changes only accepted source paths plus the audit log, and generated code is never executed.
- Verify MCP project/source reads reject excluded, non-UC, traversal, and symlink paths, and that malformed, oversized, and truncated protocol messages fail without filesystem changes.
- Manually verify UC Studio project creation with one, two, and three targets; confirm the first/default target appears in the editor selector, target changes update completion/navigation and generated preview, Problems entries identify their target and switch context when opened, and a proposed rename is refused if it introduces an error for any configured target.

- Manually verify Auto Generate per-project toggle and 0.5/1/2/3 second debounce; confirm valid edits generate only after the selected quiet period, syntax/type errors preserve the last generated files, output conflicts pause safely, obsolete outputs require review, and unchanged generated bytes are not replaced.
- Manually verify console severity/channel filters, search, grouping, timestamp rendering, Copy, JSON Export, Clear, Auto Scroll, secret redaction, and navigation from a logged UC file position. Confirm each entry is appended to the application config `logs/uc-studio.jsonl`, Clear does not erase the file, restart restores recent entries and appends to the same file, and old backups rotate at the 2 MiB limit while retaining only three backups.
- Verify find-in-files searches only included files, uses unsaved text from open buffers, navigates to the matching range after Unicode prefixes, and reports partial results at the scan and match caps.
- Manually verify the Git dock's local-only workflows: repository initialization and root checks; status refresh, path categories, truncation, and source navigation; reviewed per-file diffs and Stage/Unstage; commit review of the exact staged path set; clean-worktree branch switching and fast-forward merge; safe deletion refusing unmerged branches; blame; annotated tag creation; and stash create/apply/drop confirmations. Confirm stale branch, HEAD, path, and stash snapshots are rejected, open buffers reload safely after branch changes, and no operation contacts a remote. The backend has unit coverage for status parsing, but these complete UI workflows remain unverified.

- Manually verify tab close for clean and dirty source files: Cancel preserves the tab, Discard closes only the named in-memory buffer, Save & close writes that source before closing, and closing the active tab selects an adjacent tab. Verify Left/Right and Home/End tab navigation and confirm the active tab is announced as controlling the editor panel. Verify workspace open/create and app close with dirty buffers list paths, Save persists them, Discard only drops them after a successful transition/quit, Cancel preserves the current workspace/app, and an invalid open leaves tabs intact. Confirm the editor becomes read-only during asynchronous save/open/create/generate operations and that close requests wait for in-flight operations. Also verify the UC Studio Explorer's nested folder expansion, active-file reveal, and collapse-state retention across a refreshed plan; verify Ctrl/Cmd+P filtering, Up/Down selection, Enter-to-open for source/output entries and the no-match state; verify Ctrl/Cmd+Shift+P lists only available commands and runs each selected action; reopen a workspace and confirm source/output tabs and the active tab restore, while previously dirty files trigger the on-disk-content warning. Only the release Welcome screen was visually checked; project interaction and persistence were not exercised.
- Manually verify source rename/move in a recursive-source-root project: dirty open buffers are saved first, imports change only in UC import declarations, other matching text stays untouched, the destination folder must exist under the root, and open tabs restore with the new path and disk contents. Confirm excluded sources and syntax-invalid project files prevent a rename without changing files, and generated outputs become stale afterward.
- Manually verify renaming a UC-PROJECT 1 and UC-PROJECT 2 source: only the `source=` manifest field changes, comments and line endings remain intact, both source and manifest roll back if plan refresh fails, and open tabs restore at the new path.
- Manually verify source deletion in a recursive-source-root project: the confirmation names the project-relative and absolute path, dirty buffers are saved first, imported sources and syntax-invalid projects are refused without changing files, successful deletion closes the deleted tab while preserving remaining tabs, and generated outputs are marked stale.
- Manually verify Cancel and close controls in project creation, symbol rename, source creation, and file rename dialogs close without creating or changing files.

- Partially covered: byte-preservation checks now include invalid excluded-source edits in single-output and multi-target function-split projects; additional generated-output combinations remain open.
- Expand rejection fixtures for unsupported expression forms and parser recovery boundaries.
- Test all semantic combinations, shadowing, return paths, and diagnostic spans/codes.
- Run the configured minimum Python, JavaScript, and Rust versions across operating systems and record the exact-floor matrix result.
- Expand integer boundary, division/remainder, string scalar, evaluation order, and trap behavior fixtures.
- Expand Float conformance with property-based rounding checks and additional cross-platform runtime versions.
- Test output path traversal, symlinks, interrupted writes, and manual edits under all supported filesystems; add crash-recovery for the two-file output/sidecar transaction.
- Run the source-root, nested-directory, and source-file symlink rejection assertions on CI workers with link-creation privileges; the local Windows worker denied link creation with OS error 1314.
- Add property/fuzz tests after parser behavior stabilizes.
- Add TypeScript cross-target semantic tests before capability claims.
- Add round-trip, LSP, UI, and plugin tests as those features mature; agent proposal lifecycle coverage is tracked in the dedicated gate above.

No skipped native toolchain job may be reported as a pass. Tests must not access the network or run untrusted project scripts implicitly.
