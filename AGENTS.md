# Repository instructions

- Treat [LANGUAGE_SPEC.md](LANGUAGE_SPEC.md) as the current language contract. A new construct needs a written semantic rule, diagnostics, target behavior, and tests.
- Keep common UC semantics separate from Python or framework behavior. Reject unsupported mappings rather than silently approximating them.
- No generated file may be written after diagnostics report errors. Preserve existing files by default; destructive changes require an explicit path-specific user action.
- Do not add a dependency without documenting its role and license in the research/decision records.
- Run `cargo test --workspace` after code changes. Runtime conformance requires Python 3 and Node.js; report an unavailable target runtime as skipped, not passed.
- Update `TARGET_CAPABILITIES.md`, `PROGRESS.md`, and the relevant specifications when support changes.
- When the user shares an idea without explicitly adopting it for implementation, add it to `FeatureIdeas.md` using the template and leave it parked. Implement parked ideas only after the user accepts them.
- The compiler does not execute generated code. Do not add implicit build, shell, network, plugin, or AI behavior.
- Label partial implementations accurately and keep unimplemented IDE, reverse compilation, framework, and agent capabilities marked as planned or unsupported.
