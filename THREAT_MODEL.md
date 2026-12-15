# Threat model

Status: initial prototype assessment, not a complete product security review.

| Threat | Current mitigation | Remaining risk / next work |
|---|---|---|
| Malformed `.uc` source | Lexer/parser diagnostics; no generated output on errors; tests cover malformed tokens and syntax | Fuzzing and resource limits are future work |
| Malformed LSP JSON or oversized messages | `serde_json` parsing, required Content-Length framing, 8 KiB header and 16 MiB body limits, and no shell/network/build actions | Protocol errors end the server process; fuzzing and broader protocol conformance are future work |
| Path traversal in output path | User selects one output file; canonical parent and symlink-component checks | Race-resistant directory handles and project-root authorization need platform work |
| UC source rename or manifest mismatch | Studio constrains source paths to the project/source root, rejects symlink components and existing destinations, stages related changes, and rolls them back after ordinary errors | Multi-file rename is not crash-atomic; recovery after process/power loss and hostile concurrent filesystem changes remain open |
| Accidental UC source deletion | UI confirmation names the project-relative and absolute paths; backend confines the operation to an included `.uc` under `sourceRoot`, rejects symlinks, blocks known import references, and stages the source until plan refresh succeeds | A confirmed deletion has no recycle-bin recovery after finalization; parser errors and concurrent local filesystem changes remain limitations |
| Unintended overwrite | Unmanaged output is refused; changed managed output is preserved unless exact output and sidecar are selected with `--force`; CLI tests cover both | Sidecar is local metadata, not tamper-proof; paired-file crash recovery and multi-output ownership are future work |
| Generated code execution | `build` never runs Python; execution requires a separate user command | Generated Python is executable and can loop or exhaust resources |
| Studio test execution | Explicit confirmation, exact program or batch source comparison, selected local tool, temporary directory, time limits and bounded output | Local account permissions, tool and linker trust, memory exhaustion and descendant processes remain risks |
| Command injection | CLI uses argument vectors and does not invoke a shell | No build/task runner exists yet |
| Malicious project hooks/plugins | Project manifest cannot run hooks; only explicit data-only lint packages are supported | Imports/build automation must use explicit approvals in future |
| AI prompt injection/data disclosure | [Local chat](docs/local-chat.md) requires a one-use preview, loopback only, context opt-in and plain text rendering. Selection edits require separate diff approval and compiler checks | The local server can log or forward requests. Users can inadvertently share secrets or act on unsafe advice |
| Dependency compromise | CLI dependency is locked; active runtime crate/license snapshot is recorded in RESEARCH.md | Audit all locked optional/target-specific crates and platform/toolchain packages before release |

Security assumptions must be revisited before a project importer, build runner, native blocks, plugins, external agent tools, updater, or cloud provider integration is added.
