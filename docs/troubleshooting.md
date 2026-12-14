# Troubleshooting

- **`unknown command` or usage error:** run `cargo run -p uc -- --help`.
- **`cannot read` / invalid UTF-8:** check that the input path exists and is UTF-8 encoded.
- **UC diagnostic:** fix the reported syntax, name, type, or entry-point issue; the compiler will not write a partial target file.
- **Output already exists:** inspect the target file. Use `--force` only to replace that exact file intentionally.
- **Output directory does not exist:** create it first; the initial CLI does not create project directories.
- **Python runtime tests skipped:** install Python 3 and rerun `cargo test --workspace` before claiming runtime conformance on that machine.
- **`cargo fmt` unavailable:** install the Rust `rustfmt` component for the active toolchain; the current development machine did not include it.

UC Studio and project manifests are available as experimental prototypes. UC supports Python, JavaScript, and Rust generation; UC-PROJECT 5 can build multiple configured targets in one command. Reverse synchronization remains a narrow, opt-in Python/JavaScript pilot and does not support general native edits.
