# Plugin SDK

The experimental API 1 supports declarative linter packages. A package is one UTF-8 JSON object up to 65,536 bytes. [Create a package](docs/plugin-development.md) or inspect the [generator template](crates/uc-cli/src/team-lint.ucplugin.json).

## Contract

All fields are required. The compiler rejects unknown fields. Use unique JSON keys. Studio installs the parsed object returned by the compiler.

- `api` must be 1. `id` and each distinct rule `code` match `[a-z][a-z0-9-]{0,47}`. Avoid Windows device names for file generation.
- `version` consists of three unsigned 32-bit decimal integers separated by dots without leading zeroes, up to 32 bytes total.
- `description` and `documentation` are nonempty single-line text up to 200 and 1024 bytes respectively. Text fields disallow control characters except in fixture source.
- `capabilities` is exactly `["lint"]`. Both `dependencies` and `permissions` must be empty arrays.
- `entryPoints` contains only `lint`, an ordered array of 1–16 rules. Each has a code, a message up to 240 bytes, a kind and one argument.
- `tests` contains 2–8 objects. Each has a standalone UC `source` up to 4096 bytes checked on the Python graph and an `expect` array of exact `code:symbol` strings in rule then graph order. Include a clean example and exercise every rule. A test may have up to 200 findings.

| Kind | Argument | Warning condition |
| --- | --- | --- |
| function-prefix | prefix | Function name starts with this text |
| model-prefix | prefix | Model name starts with this text |
| max-fields | limit | Model has more fields than allowed |
| max-callees | limit | Function calls more distinct UC functions than allowed |

Prefix comparison is case sensitive and literal (1–64 bytes). Limits are integers from 0 to 10000 inclusive. Repeated calls count once. Direct recursion counts as one callee.

## Execution

Both test and lint validate the entire package before use. Lint reads the saved project using normal project resolution and checks its typed graph for every selected target. A shared declaration can yield a warning per target. This checks graph semantics only. Run normal build and framework validation separately.

The JSON result contains id, total, truncated and the first 200 findings across all targets. Each finding includes code, message, target, symbol, project-relative source and one-based line and column. Graph errors abort without a partial JSON report. Exit codes are 0 for success, 1 for project diagnostics or denied warnings, and 2 for invalid input, failing self-tests or setup errors.

No package can specify executable callbacks, shell commands, network requests or filesystem access. No automatic discovery or execution occurs. The compiler parses fixture text as untrusted input. Resource limits do not provide OS isolation. Executable plugins and extension points for emitters, reverse parsers, framework adapters, formatters, build adapters, IDE panels and AI tools remain planned and require isolation, trust review and revocation design.
