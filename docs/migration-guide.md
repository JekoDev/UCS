# Migration guide

Status: no native project importer exists. UC v0.1 only compiles one `.uc` file; it cannot import Python, PHP, TypeScript, or an existing framework project.

When import work begins, use a copy or a version-control checkpoint. Analyze project structure and dependencies without executing build scripts. Produce a conversion report that separates representable logic, target-only code, unsupported syntax, and unresolved dependencies. Do not modify the original project during analysis. Any reverse edit must be validated and previewed before writing.

See [REVERSE_COMPILATION_SPEC.md](../REVERSE_COMPILATION_SPEC.md) for the future bounded-import design.
