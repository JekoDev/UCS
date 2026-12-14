# UC / UC Studio Architecture

Status: architecture baseline, updated 3 December 2026  
Scope: architecture for an implementable compiler and its staged evolution. Section 10 records implementation status; this document does not imply that the planned IDE, semantic reverse mapping, or plugin components exist.

## 1. Product and engineering principles

UC is a typed source language and project description whose compiler can generate native, independently usable project files. The compiler must state the limits of each target. “Universal” is a long-term direction, not a promise that every UC construct maps to every target.

The architecture prioritizes:

1. Defined shared semantics over broad syntax coverage.
2. Compiler diagnostics over silent approximation.
3. Ordinary target files and toolchains over a mandatory UC runtime.
4. Stable source identity and preserved syntax over lossy round trips.
5. A small, testable target set over a superficial list of extensions.
6. Local, deterministic operation by default; optional IDE and AI services do not sit on the compilation path.

The research conclusions in RESEARCH.md inform this design. In particular, LLVM IR is not the canonical source model; source maps do not implement reverse compilation; editor parsing and compiler validation are separate concerns; and round-trip editing must be bounded and tested per target.

## 2. First deliverable and explicit non-goals

The first executable milestone is a command-line compiler that parses and checks a deliberately small UC subset, emits deterministic Python, JavaScript, or Rust source, and refuses unsupported generation. Python was implemented first; JavaScript and Rust followed after local runtime checks were available. This is the executable foundation for a broader product, not a universal language release.

Initial scope:

- A Rust workspace with a reusable compiler library and a CLI.
- A handwritten lexer and recursive-descent / Pratt parser for the first grammar.
- A typed high-level representation that keeps source spans and symbol identity.
- Three built-in target emitters: Python 3, JavaScript `BigInt`, and Rust `i64` for the specified subset.
- Clear diagnostics and deterministic output.
- An executable sample project and conformance fixtures.
- Safe output planning and write behavior.

The following are explicitly out of scope until later gates: a broad target matrix, general reverse compilation, user-extensible in-process plugins, general framework generation, class inheritance, generics, async/concurrency, database and UI abstractions, module namespaces, import aliases, transitive re-exports, and framework-based project splitting, GUI/desktop IDE, AI provider integrations, debugger, marketplace, package manager, and a claim of lossless edits to arbitrary native code.

These boundaries follow the research recommendation to establish semantics and test each backend before adding adapters, IDE infrastructure, or reverse mappings. Native edits in an untracked generated file are not treated as UC changes.

## 3. Component architecture

Keep the first executable modular, without turning every module into a separately versioned service:

    uc/
      crates/uc-core/       lexer, parser, AST, typed HIR, diagnostics, target emitters
      crates/uc-project/    read-only project manifests, source discovery and target paths
      crates/uc-cli/        CLI, project creation, output ownership, and stdio LSP
      examples/             UC source examples
      *.md                  specifications, research, decisions, and status
      docs/                 API guide and tutorials

Current implementation keeps all three target emitters inside `uc-core`; a separate target crate can be introduced if later growth requires it. Public plugin APIs are premature.

### 3.1 Compiler pipeline

1. **Load** explicit source inputs and compiler options. Resolve paths under the project root.
2. **Lex** UTF-8 source into tokens with byte offsets and line/column spans.
3. **Parse** into an AST. Report recoverable syntax errors, but do not generate output from a tree with errors.
4. **Resolve** declarations and names, detect duplicates and invalid entry points.
5. **Type-check** expressions and function calls. Produce typed nodes; no target-specific coercions.
6. **Build semantic HIR** with resolved symbols, source spans, declared effects/capabilities, and stable IDs. Retain source-level constructs required for diagnostics and later transformations.
7. **Validate target capabilities**. Any unsupported construct is an error unless it is explicitly marked as a native, target-only construct in a later language version.
8. **Lower** typed HIR to a target-specific representation.
9. **Plan files** before writing. Validate normalized relative paths, duplicate destinations, collisions, and ownership state.
10. **Generate** normalized UTF-8 files with stable ordering and no timestamps.
11. **Commit writes** atomically after conflict checks; produce a manifest with content digests and compiler/target versions.
12. **Validate native syntax** only when the corresponding toolchain is installed and the user requested validation. Compilation must not silently execute generated output.

The first implementation can combine stages internally, but their inputs and outputs should remain distinct enough for unit and golden tests. Caching, watch mode, and incremental compilation come only after a correct dependency graph exists.

### 3.2 Source model and identifiers

The source model has three separate representations:

- **AST:** convenient nodes for syntax and semantic checks.
- **Semantic HIR:** typed and resolved UC meaning, with source spans and symbol references.
- **Target representation:** constructs and conventions required by one language or framework.

Do not use a target AST or LLVM IR as the canonical UC model. Preserve original source text and token/trivia information alongside the AST if later syntax-preserving edits require it. A normalized AST alone cannot preserve comments and formatting.

In the prototype, function IDs hash function names; local IDs hash function name, traversal scope path, and local name. They are deterministic for the same source, but are not stable identities across arbitrary structural edits or renames. Before reverse synchronization, add persisted identity records to a project manifest. IDs must never be treated as security credentials.

### 3.3 Diagnostics and compiler API

Diagnostics have stable machine-readable codes, severity, primary span, optional related spans, and a short actionable message. The CLI provides human-readable output and a JSON diagnostics mode for IDEs and agents. Diagnostics are data returned by compiler APIs, not strings parsed from terminal output.

The reusable compiler library exposes parse/check/generate operations for single and multi-source inputs; project planning and output inspection currently live in the CLI. The LSP calls the same compiler APIs rather than reimplementing language semantics. The CLI remains usable without an IDE, network, account, or AI provider.

## 4. Project, generation, and safety model

The current single-file command accepts an input path, target (`python`, `javascript`, or `rust`), and output path. Each output gets a `.ucmanifest` sidecar with compiler/target metadata and source/output digests. Direct single-file Python and JavaScript builds use schema 2 to retain exact UC and generated-code baselines. `uc reverse preview` supports in-place generated string, integer, or boolean edits to print literals and direct local initializers, mapped to function/local symbol IDs. Initializers currently include literals, local references, grouping, unary/binary operators, and calls to uniquely resolved UC functions with recursively mapped arguments. A narrow expression-tree merge can combine disjoint UC/native changes when call identity and expression shape remain compatible; overlapping edits return structured conflicts. `apply --accept` writes only the merged UC proposal and creates a `.ucundo` checkpoint, while `undo` refuses if UC, generated output, or manifest bytes have since changed. General native syntax parsing and general-purpose semantic merging remain unsupported. Other outputs use schema 1. `uc project init/build` supports UC-PROJECT 1 for one source/output, UC-PROJECT 2 for one-source function splitting, UC-PROJECT 3 for a confined recursive source root, UC-PROJECT 4 for that source root with exact source exclusions, and UC-PROJECT 5 for multiple targets in one project. Project sources support direct project-relative file imports and exported functions; this controls compile-time visibility while preserving a flat function namespace per target. `@target` filters functions before semantic checking and code generation. UC-PROJECT 5 compiles each configured target independently and places outputs under `<output>/<target>/`; one aggregate plan reports target-qualified outputs and diagnostics, and build preflights every target before starting writes. The splitter is experimental across Python, JavaScript, and Rust. In function-split mode, `@folder` selects an output directory for subsequent functions and `@file` overrides one function's exact output path; both remain within output-path safety checks. Broader source directives may later add narrower configuration but cannot override security policy or target capability limits. Project builds currently support `--force` and `--json`. Report every disagreement instead of applying hidden precedence.

Generation is a plan-then-write transaction:

- Normalize each generated path and reject absolute paths, parent traversal, device paths, invalid platform names, and duplicate destinations.
- Resolve and verify the output root before writing. Refuse paths outside the authorized output root.
- Reject symlink traversal in output paths by default.
- Write to temporary sibling files and commit only after collision checks. Existing unmanaged files are refused by default; a managed file is refused if its current digest differs from its sidecar. `--force` names one exact target path. Publish uses a same-directory rename on Windows and a no-replace hard link elsewhere, with backup/restore for ordinary replacements; the output/sidecar pair is not crash-atomic. A concurrently hostile local process can still race the Windows destination check.
- Never overwrite an existing file that is not listed as UC-managed.
- On later generations, compare the current digest with the prior manifest digest. If a managed file was manually modified, report a conflict and leave it untouched.
- A force option, if added, must name the affected files and be explicit. Cleaning may delete only unchanged files listed as managed and must show the plan first.
- Do not run build scripts or generated programs during generation.

The current generated sidecar records schema version, compiler version, target, an unspecified target toolchain version, source/output basenames, and source/output FNV-1a 64-bit digests. The hash is for accidental-change detection, not security. The sidecar does not yet record symbol ownership, dependencies, or multiple outputs, and the output/sidecar pair is not crash-atomic. A future project manifest must not contain secrets or absolute machine-specific paths.

## 5. Target and framework model

Each target declares its supported UC capabilities and validation level. Target support is a capability contract, not a marketing label. At minimum track parsing, semantic validation, forward generation, native build, reverse import, round-trip editing, debugging, framework support, and conformance coverage.

The Python target translates only the common, checked subset defined in LANGUAGE_SPEC.md. It emits ordinary Python modules with no mandatory UC runtime. The JavaScript target uses `BigInt` with explicit checked-range helpers; JavaScript `Number` is not used for UC `Int`. The Rust target uses checked `i64` operations and owned `String` values. If a UC operation cannot be represented faithfully, generation must fail. Any helper emitted to preserve a UC semantic rule is generated implementation detail and must be documented and tested.

Next target candidate: TypeScript, after a compiler baseline and native syntax validation are selected. SQL, HTML, and CSS are project artifacts with distinct declarative models; they are not automatically backends for arbitrary imperative UC functions.

Framework adapters are separate from language targets. A language target answers “how does this UC construct map to this language?” A framework adapter answers “how is a project organized and wired for this framework?” Never infer that selecting a language implies support for every framework in it.

## 6. Bidirectional transformation and reverse import

Reverse compilation is not part of the first release. Its design is a staged, opt-in subsystem.

For each supported mapping, store:

- UC source and semantic baseline used for generation.
- Native baseline digest and syntax-preserving parse data.
- Mapping version, target/compiler version, symbol IDs, and source-location mappings.
- Per-symbol support status and opaque/native regions.

An edit is applied as a three-way comparison among the last generated baseline, current native file, and current UC model. Reverse operations are limited to constructs with specified mappings. The result is a semantic UC edit proposal, validated by the compiler and shown as a diff before other targets are regenerated. Unknown syntax is retained as opaque native content where safe, otherwise the operation stops with a clear conflict.

Round-trip laws and tests must be defined for each construct:

- No-op preservation: generate and immediately reconcile without deleting comments or unsupported syntax.
- Semantic update: a supported native edit maps to the intended UC meaning.
- Forward consistency: regenerating from the accepted UC change produces equivalent behavior for the supported test set.

Source maps (ECMA-426 where applicable) support navigation and debugging. They do not replace the semantic baseline, AST diff, or conflict model. See RESEARCH.md and its lens/source-preservation references.

## 7. IDE and agent architecture

The CLI/library boundary is the foundation for future UC Studio. The next editor-facing milestone is an LSP server for diagnostics, completion, symbols, and navigation, using the same semantic core. Adopt DAP only after a concrete runtime and source-location mapping can support truthful debugging; advertise only negotiated capabilities.

The research identifies Tauri plus CodeMirror as a resource-conscious candidate and Monaco/Electron as viable alternatives with different packaging and editor tradeoffs. Select the desktop/editor pair only after a Windows, Linux, and macOS spike, including accessibility, WebView behavior, packaging, and editor feature needs. No decision to use an editor component implies access to the VS Code extension marketplace.

Agent/project operations use a separate, versioned local API (CLI first; JSON-RPC/MCP may follow). LSP is not the general agent API. Tools use typed schemas and narrow operations. Start read-only; edits return a diff; file writes, builds, shell execution, network, and deletion require separate permissions. Do not send project context to external AI providers by default.

## 8. Extension and security boundaries

There are no third-party executable plugins in the MVP. Target and framework adapters initially ship as reviewed built-ins. Before a plugin ecosystem, define manifests, version compatibility, permissions, isolation, trust prompts, dependency audits, and a revocation mechanism. An in-process plugin has the host's privileges and is not sandboxed merely because it has a manifest.

Untrusted project contents are data. Opening a project must not execute build hooks, native blocks, scripts, tasks, or plugins. Native execution and build processes are explicit user actions with a visible command and working directory. File operations are confined to the authorized workspace, and symlinks are treated explicitly. AI suggestions are untrusted edits and pass through the same diagnostics, diff preview, and permission checks as manual agent operations.

## 9. Research-driven decisions and unresolved choices

| Area | Baseline decision | Evidence / unresolved point |
|---|---|---|
| Canonical representation | UC semantic HIR, separate from target IR | MLIR/LLVM serve different layers; see RESEARCH.md. Revisit MLIR only for a concrete specialized lowering need. |
| First parser | Handwritten compiler parser; preserve spans/trivia | Research advises the simplest evolvable CLI parser. Add Tree-sitter for editor recovery after grammar fixtures stabilize; keep one conformance corpus. |
| Reverse editing | Deferred, per-symbol and three-way | Lenses are constrained update models, not universal inversion. Prove mapping laws per target. |
| Editor protocol | LSP first; DAP only with source mapping | Reuse standard protocols; keep semantic agent API separate. |
| Desktop stack | Tauri + CodeMirror is a candidate, not final | Validate cross-platform WebView, accessibility, packaging, and editor requirements before commitment. |
| Implementation language | Rust workspace for compiler and CLI | Memory safety, portable native executable, reusable library. Keep dependencies small and audit licenses; the compiler itself has no required UC runtime. |
| Initial backends | Python 3, JavaScript `BigInt`, and Rust `i64`, limited to LANGUAGE_SPEC.md | Python was first; JavaScript and Rust have local runtime tests. Minimum target versions and full cross-platform conformance remain open. |

Research links and licensing snapshot are preserved in RESEARCH.md. Exact dependency versions, transitive licenses, grammar licenses, fonts/icons, and generated templates must be audited before bundling or public distribution. LeafyPaw selected the [MIT License](LICENSE) for its own code.

## 10. Capability status at baseline

The compiler library, CLI, Python/JavaScript/Rust emitters, and initial local tests are implemented. The documents below record the remaining planned work.

| Capability | Baseline status |
|---|---|
| UC grammar, static checker, Python/JavaScript/Rust code generation, CLI, single-file output protection | Implemented prototype; conformance is partial |
| Per-output sidecars, UC-PROJECT 1/2/3/4/5, recursive source roots, exact source exclusions, direct file imports/exports, `@target`, Python/JavaScript/Rust function split, `@folder`/`@file` paths | Partial prototype; plan preview, target selection, exclusion behavior, import visibility/path diagnostics, folder/file path handling, provenance/dependency inventory, conflict behavior, and unchanged obsolete cleanup are covered by CLI tests; new multi-target tests are present but unrun, while broader directives, module namespaces, import aliases, re-exports, other layouts, and whole-build crash recovery remain |
| TypeScript generation | Planned after target-version and compiler baseline are selected |
| Reverse import / round-trip synchronization | In-place generated Python and JavaScript string, integer, and boolean print-literal or direct local-initializer edits can be proposed and explicitly applied, including uniquely resolved function calls; no general native parser or synchronization |
| LSP diagnostics, function symbols/definitions, basic completion | Partial prototype; stdio full and incremental sync plus top-level function features are tested |
| Local symbol navigation, richer completion/refactoring, and DAP | Planned; no implementation |
| Desktop UC Studio | Research candidates identified; no final stack choice or implementation |
| Frameworks | [Flask and FastAPI templates](FRAMEWORK_ADAPTER_SPEC.md) with reviewed, rollback-backed switching for unchanged native templates. No runtime framework abstraction yet. |
| AI providers, plugin ecosystem | Future work |
