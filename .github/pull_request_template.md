## Summary

<!-- What changed and which user need does it address? -->

## Change type

- [ ] Language syntax or semantics
- [ ] Compiler, CLI, or generated target behavior
- [ ] UC Studio
- [ ] Documentation or repository maintenance

## Compatibility and scope

- [ ] Updated the language or product specification when behavior changed
- [ ] Updated target capability claims and progress notes
- [ ] Documented unsupported or target-specific behavior
- [ ] No unrelated feature was added

## Verification

- [ ] `cargo test --locked --workspace`
- [ ] Generated Python, JavaScript, or Rust behavior checked for affected targets
- [ ] `npm ci` and `npm run build` (if UC Studio frontend changed)
- [ ] UC Studio Tauri tests (if backend changed)
- [ ] Manually checked the affected user workflow (if the change is UI-facing)

## Security and release notes

- [ ] No new dependency, or its purpose and license are recorded
- [ ] No project data is sent to a service and no generated code is run implicitly
- [ ] Changelog updated when the change is user-visible

## Screenshots or additional context

<!-- Add screenshots for visible changes. Remove secrets and private project data. -->
