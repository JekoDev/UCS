# UC and UC Studio release readiness

The [SQLite schema export](docs/sqlite-schema.md) passed both CLI tests and Windows web template checks. The Python adapter passed local tests for storage, conflicting edits across two connections and deletion with foreign keys. Application authorization and migrations remain the developer's responsibility.

Assessment on 15 December 2026. Package version 0.1.0. Internal Windows alpha. No public release has been made from this checkout.

## Verified capabilities

- [Immutable models](examples/models.uc) compile for all three targets, including acyclic nested fields, arrays of models and same-type value comparisons. Both Windows web template tests verified the transition from an unknown field to a corrected Python preview without saving the draft. Model responses are supported in Python web projects. General serialization and model reverse import remain unsupported.

- The OpenAPI 3.1 export describes UC GET and POST handlers. Both templates passed local model parsing and live HTTP checks. Review exported comments before distribution.

- Studio and the CLI export TypeScript clients for saved Flask and FastAPI routes. A strict TypeScript 5.9.3 consumer and live Node 24 requests passed on both local servers. Cross-origin browser deployments remain unverified.

- Both Python web adapters serve HTML forms from UC route metadata at /ui. Both HTTP clients verified changes to the form set after regeneration. Five Node tests use simulated DOM and request objects. [Local browser checks](TEST_PLAN.md#local-browser-checks) passed for Chrome and Edge at three widths with both templates, including keyboard navigation and the native form fallback. Screen readers and other browser engines remain unverified. The reviewed app.py upgrade was checked for the greeting, route-only, string-form and model-response generations on both frameworks. Local Chrome tests verified structured responses, generated TypeScript consumers and safe text rendering.

- The web templates have local Python 3.12 coverage with Flask 3.1.3 and FastAPI 0.168.0 in separate environments. Each Windows web test creates a project through the wizard using a fixture parent folder, verifies a draft binding error, generates after correction and checks the written module after exit. The two web sessions also cancel, reopen and accept a five-file switch in opposite directions. A locked manifest prevented the CLI transaction without changing destination hashes. Full framework lifecycle support remains open.

- The [Python debugger](DEBUGGING.md) is available in the Tests panel. Windows WebView2 exercised confirmation, stepping through a draft, output, exit and stopping a live loop. The WebView test also verified a conditional breakpoint, the watch value across two stack frames, generated Python inspection, pause and Ctrl+Q during a loop. The host confirmed the Python process was gone after exit. Debugging on other targets, remote debugging and clean-machine verification remain pending.

- Python, JavaScript and Rust generation, project plans, file ownership checks and function splitting have automated coverage. See [target capabilities](TARGET_CAPABILITIES.md) for language limits.
- Windows Studio builds as an executable with its compiler. The WebView2 test uses a disposable project to exercise live edits, generation, save conflicts, session restore, recovery and exit. It uses a separate test build.
- The [CI matrix for 8427f24](https://github.com/JekoDev/UCS/actions/runs/49465409668) passed on Windows, Ubuntu and macOS. The [matrix for 6fc43f2](https://github.com/JekoDev/UCS/actions/runs/49468937273) also passed. This covers source builds and tests. See [draft Windows alpha notes](docs/windows-alpha.md) for the candidate workflow and limits.
- Local Git actions, read-only MCP tools and reviewed agent proposals exist. Reverse import covers a limited subset of generated Python, JavaScript and Rust. The project pilot requires a stable source-root file set and one output per target. Concurrent edits require an opt-in `--reverse-baseline` build.

## Before sharing a source alpha

- [x] Run Windows workspace and Studio tests locally with CPython 3.12.13, Node.js 24.13.1 and Rust 1.85.0. See [toolchain verification](TEST_PLAN.md#windows-toolchain-verification). See the CI matrix above for the separate hosted checks.

- [x] Build the Windows app from a fresh copy of the Git-visible source files, regenerate the parser and verify the bundled compiler. This used a cached Cargo registry and a fresh npm install, with no inherited build output. See [test details](TEST_PLAN.md#isolated-windows-build).
- [x] Add source inventory checks and a manual Windows packaging workflow. The source inventory passed local checks for paths, file types, selected token formats and version agreement on 14 December. Repeat the check on the reviewed release commit. The hosted Windows test is tracked below.

- [x] Generate a [draft dependency inventory](THIRD_PARTY_NOTICES.txt) for Windows x64. After both locked Cargo builds and Studio npm ci, run `node scripts/notices.mjs` to check it offline. Use `node scripts/notices.mjs --write` to refresh it and inspect the diff.
- [x] Add pinned upstream references for the 11 packages without root notices and verify the draft in both Windows artifacts. The [supplemental records](scripts/notice-sources.json) bind each crate version to the repository, revision and declared license. SHA-256 keys identify original UTF-8 texts. For `selectors`, use its `lib.rs` header and the published Mozilla MPL 2.0 text. The generated inventory normalizes line endings and trailing whitespace for shared sections.
- [x] LeafyPaw selected the [MIT License](LICENSE) for first-party code on 15 December 2026.
- [ ] Review all supplemental evidence, nested assets, toolchains, WebView2, generated templates and source availability. Approve the final notices and rebuild before public distribution. A zero missing-evidence count does not establish legal clearance.
- [ ] Establish a vulnerability reporting channel in [SECURITY.md](SECURITY.md).
- [ ] Review the exact Git file set for private data, machine paths, build artifacts and credentials. The public [UCS repository](https://github.com/JekoDev/UCS) and its local source checks do not constitute a public release.
- [x] Verify clean checkouts and ignored parser regeneration on [all three runners](https://github.com/JekoDev/UCS/actions/runs/49465409668). Each built with Rust 1.85.0 and regenerated both parser files. Ubuntu used Python 3.12.16 and Node 24.22.3. Windows and macOS used Python 3.12.10 and Node 24.23.0.
- [ ] Review a final candidate, verify the artifacts intended for distribution and approve the [draft release notes](docs/windows-alpha.md). Publishing requires explicit approval.

Run `node scripts/check-source.mjs` from the repository root. It checks tracked and non-ignored untracked paths, versions and common indicators of private data. It does not inspect history, ignored files or image metadata. Review the final staged diff and dependency notices manually.

The [Windows alpha workflow](.github/workflows/windows-alpha.yml) runs only on manual dispatch. The verify job runs the test suites. A separate disposable Windows x64 runner builds, checks and installs the candidate. The default run keeps no package artifacts. Only enable `retain_packages` after approval for hosting unsigned artifacts with checksums for seven days on the public repository. It creates no tag or GitHub Release.

## Before distributing the Windows app

- [x] Inspect the MSI install destinations, registered shortcut targets, explicit removal rules, upgrade and downgrade rows, action order and WebView2 conditions. Reconstruct the expected installed Studio digest from the portable binary and verify all three extracted payloads. Eleven in-memory negative cases passed.
- [x] Run the [Windows installer job at e571742](https://github.com/JekoDev/UCS/actions/runs/49466579966/job/152276393321). Silent installation, shortcut targets, payload digests, installed compiler generation, forced repair and uninstall passed on a fresh GitHub-hosted Windows runner. The project, synthetic settings and recovery file retained their hashes. The runner may have WebView2 and network access. No package artifacts were uploaded.

- [x] Observe an external Python edit and restoration while Studio retains a live unsaved UC draft. Verify that generation is disabled during the confirmed conflict.

- [x] Verify snapshot generation, restart, comparison, per-file acceptance, apply and reviewed undo after a second restart for a Python output with concurrent UC edits in a Windows WebView. Reapply, finish the import and verify ordinary generation.

- [x] Build local unsigned Windows x64 MSI and ZIP artifacts. Check extracted Studio and compiler payloads, verify the embedded Microsoft runtime signature and test the unpacked CLI. See [packaging instructions](apps/uc-studio/README.md#windows-x64-alpha-packages).
- [x] Check the original MSI tables for controls reported missing by WiX DARK1059. All 131 event records resolved to controls. The Windows packaging script checks the button bindings directly.
- [ ] Verify MSI installation without network access, WebView2 setup, portable startup and compiler discovery on clean Windows systems. Inspect dialog layout, conditions and navigation during actual installation.
- [x] Verify a [synthetic Windows major upgrade](https://github.com/JekoDev/UCS/actions/runs/49471082285/job/152291345197) from 0.0.99 to 0.1.0, downgrade rejection and removal. The updated compiler checked the project created by the lower-version installation. Hashes of both projects, generated files, settings and recovery fixtures remained unchanged.
- [ ] Test migration from an actual earlier release when one exists. Both MSI versions in the synthetic check use the same source. Define signing and update verification.
- [x] Measure twelve consecutive Generate and Alt+F12 cycles per Windows preview run and capture UI state on timeout. See [measurements](TEST_PLAN.md).
- [x] Verify repeated quit requests while Generate is active with valid and invalid edits. Verify exit and cancellation with blocked recovery cleanup in Windows WebView2.
- [x] Verify Ctrl+Q during a Toolchains scan and test cancellation of running version and validation subprocesses separately.
- [x] Verify end-to-end Windows exit with a running test checker, confirm process termination and check temporary validation directory cleanup. The manual workflow runs WebView2 checks separately from package validation. The [first hosted editor job](https://github.com/JekoDev/UCS/actions/runs/49466579966/job/152276393713) detected a stale pending state after source navigation. The [corrected run at 6fc43f2](https://github.com/JekoDev/UCS/actions/runs/49468954116) passed the immediate graph assertion, recovery, checker shutdown and exit tests. Its installer job also passed. No artifacts were retained.
- [ ] Investigate historical Generate and Alt+F12 timeouts under load and one missing UC text assertion after the twelve cycles. Test long editing sessions and exit during other operations.
- [x] Verify that the previous session, recovery snapshot and history survive simulated storage exhaustion while staging. Check session replacement against a real Windows file lock.
- [ ] Verify accessibility, large workspaces, actual volume exhaustion and interrupted multi-file writes. Document platform limits.

## Remaining product scope for 1.0

The original product definition includes framework adapters and full-stack projects, broader native round trips, debugging beyond the Python pilot, editable diagrams, interchangeable AI providers, plugin and language SDKs, installation and security review. These are incomplete. Track their individual acceptance evidence in the [implementation plan](IMPLEMENTATION_PLAN.md), [roadmap](ROADMAP.md) and [test plan](TEST_PLAN.md). Passing the source-alpha checklist alone does not establish 1.0 readiness.
