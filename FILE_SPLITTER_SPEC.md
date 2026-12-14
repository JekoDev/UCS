# Generated file planning and splitter

Status: partial Python, JavaScript, and Rust splitters are implemented. They accept one source or a `UC-PROJECT 3/4/5` recursive source root, emit a launcher and one module per selected top-level function, and record included input paths, owner symbols/source files, and dependency paths. UC-PROJECT 5 keeps each target's launcher, modules, and inventory under a separate target directory. `@target` selects which functions participate for each backend. `@folder` selects a default function output directory and `@file` can override one function with a normalized target-specific path; other split modes and directives remain unsupported.

## Implemented behavior

The project loader enumerates normalized `.uc` paths in deterministic order, rejects symlink traversal, and checks all files as one UC program. The current splitter assigns each function a generated module path and derives direct function-call dependencies from typed UC expressions. Python and JavaScript reject cross-function import cycles; Rust sibling modules can call each other without runtime import cycles. JavaScript uses CommonJS `.cjs` files to avoid ambiguity from surrounding package module settings.

The generated project inventory records source root, included input paths, generated paths, symbol owners, defining source files when applicable, and imports/dependencies. Each output sidecar records a digest of the ordered included project inputs and the generated output. The inventory is written after generated modules so a stopped build can be replanned. `@folder("relative/path")` sets the output directory for subsequent functions in its source file. `@file("relative/path.ext")` selects one function's exact generated path and overrides that folder. Paths receive traversal, reserved-name, target, collision, and package-layout checks; Python creates package initializers and JavaScript/Rust imports follow the assigned paths. Module namespaces, target/framework conventions, resources, tests, and other layouts are not implemented.

## Planned inputs and modes

The long-term splitter will account for explicit file names and folders, classes, functions, modules, namespaces, framework conventions, imports/exports, frontends/backends, database models, APIs, stylesheets, resources, tests, and configuration files. Planned modes include single file, automatic, one class per file, one module per file, feature-based, layer-based, framework default, custom rules, and explicit UC directives. The IDE should preview the complete file tree before generation.

## Safety contract

- Build the complete output plan before writing.
- Normalize and validate relative paths; reject absolute escape, traversal, invalid names, duplicate destinations, and symlink escapes.
- Record path ownership, source symbol, generator version, content digest, and dependencies in a generated-file manifest.
- Refuse to overwrite unmanaged files. Refuse to replace a managed file whose current digest differs from its last generated digest unless the user resolves the conflict.
- Delete only unchanged files still owned by the manifest, after displaying the plan.
- Do not run builds or generated files during planning or generation.

The function splitters remove an obsolete output only when it appears in the previous inventory and its per-file sidecar confirms unchanged contents. Edited obsolete files remain conflicts, even with `--force`. Multi-output generation is not crash-atomic as a group. Project directives and conflict precedence are deferred to a versioned language/project-format design.
