# UC requirements baseline

Status: product requirements translated into staged engineering criteria. This file is not evidence that planned features exist.

## Product goals

- Let people describe supported program behavior in a readable, statically checked `.uc` language.
- Generate ordinary native project files without a mandatory UC runtime.
- Make target limits visible and reject mappings that cannot preserve defined UC semantics.
- Work locally without an account, cloud service, or AI provider.
- Keep compiler, target, framework, IDE, and agent boundaries modular.
- Preserve native edits only where a documented reverse mapping can be demonstrated; report conflicts instead of silently discarding edits.
- Keep AI assistance optional and permissioned.

## Current v0.1 acceptance scope

- One UTF-8 executable UC program with exactly one `main()` entry point. Direct `check`/`build` commands accept one file; the experimental project loader can merge multiple files in a shared top-level namespace.
- In UC-PROJECT 3/4/5 source collections, direct cross-file calls require a project-relative `import` and an `export fn` declaration. `@target` selects backend-specific functions; mutually exclusive implementations may reuse names.
- UC-PROJECT 4 and 5 can exclude exact project-relative `.uc` files beneath `sourceRoot`; excluded inputs do not participate in parsing or generation, and plans identify them.
- UC-PROJECT 5 builds every configured target into its own output directory and checks diagnostics and output ownership for all targets before writing.
- A small language containing functions, typed parameters, `Int`, `Bool`, `String`, `Unit`, locals, assignments, calls, `if`, `while`, returns, and the defined operators.
- Stable source diagnostics for lexical, syntax, name, type, entry-point, and capability errors.
- Standalone Python, JavaScript, and Rust source generation with checked signed 64-bit arithmetic.
- Deterministic output, explicit overwrite consent, and output path checks.
- Test evidence for accepted syntax, rejected syntax, target behavior, and CLI output protection.

## Implemented working extensions

- v0.2 adds finite binary64 `Float` values with explicit same-type arithmetic and cross-target formatting/trap behavior.
- v0.3 adds one-dimensional immutable `Array<T>` values for `Int`, `Float`, `Bool`, or `String`, including homogeneous literals, zero-based bounds-checked indexing, contextual typing for empty literals, and `length(array)` across Python, JavaScript, and Rust.
- v0.4 extends `length` to `String`, counting Unicode scalar values consistently across Python, JavaScript, and Rust; combining sequences count each scalar rather than each grapheme.
- v0.5 allows zero-based `String[index]` and returns one Unicode scalar as a `String`, with matching bounds traps across Python, JavaScript, and Rust.
- v0.6 allows `for name in array { ... }` with one-time iterable evaluation, ordered traversal, an immutable element-typed loop binding scoped to the body, and matching behavior across Python, JavaScript, and Rust.
- v0.7 allows `break;` and `continue;` inside loops, targeting only the innermost active loop and producing diagnostics when used outside a loop.
- v0.8 extends iteration to strings in Unicode scalar order, including supplementary characters and separate combining marks. All three targets must agree in single and split modes.
- v0.9 adds always-enabled assertions with an optional String message and a required Bool condition.
- These extensions are tested prototypes; they do not complete the broader language or product requirements listed below.

## Product-level requirements deferred beyond v0.1

Advanced multi-source semantics (module namespaces, import aliases, and re-exports), directives beyond `@file`, `@folder`, and `@target`, glob/directory source exclusions, additional split modes and targets, frameworks, reverse import, full LSP feature coverage/DAP, desktop UC Studio, AI, broader agent protocols and integrations beyond the initial local MCP tools, plugins, installers, and public release are tracked in [IMPLEMENTATION_PLAN.md](IMPLEMENTATION_PLAN.md). Each needs its own measurable acceptance gate. Recursive project source roots, exact source exclusions, direct file imports/exports, target-specific functions, UC-PROJECT 5 multi-target generation, `@folder`/`@file` output paths, and Python/JavaScript/Rust function splitters are experimental partial slices; compiler support, project manifests, per-output sidecars, and the diagnostics-first LSP remain prototype features.

## Non-goals for the first prototype

UC v0.1 is not a universal language release, a general transpiler, a bidirectional native-code editor, or an IDE. It does not claim support for constructs outside [LANGUAGE_SPEC.md](LANGUAGE_SPEC.md).
