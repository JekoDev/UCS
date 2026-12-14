# Contributing

This project is an early prototype. Its public license and contribution terms have not been selected; do not publish redistributed packages until LeafyPaw records that decision.

For local changes:

1. Read [LANGUAGE_SPEC.md](LANGUAGE_SPEC.md) and [ARCHITECTURE.md](ARCHITECTURE.md) before changing syntax or semantics.
2. Keep unsupported language constructs as diagnostics; do not add target-specific guesses to common semantics.
3. Add positive and negative fixtures for grammar/type changes, and behavior tests for runtime changes.
4. Run `cargo test --locked --workspace` and report Python-runtime tests as unverified when Python is unavailable.
5. Update [TARGET_CAPABILITIES.md](TARGET_CAPABILITIES.md), [PROGRESS.md](PROGRESS.md), and the relevant spec when behavior changes.
6. Avoid adding dependencies without recording their purpose and license for later audit.

Do not add decorative UI or mark a feature supported before its acceptance evidence passes. GitHub issue forms and a pull request template are available under `.github`. A release workflow is intentionally not set up until the license, security contact, supported release scope, and packaging gates are decided.
