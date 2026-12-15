# UC / UC Studio: Technology Research

## Project search engine

The local registry manifest for regex 1.13.2 lists Rust 1.65 and MIT OR Apache-2.0. Studio uses Rust 1.85 and already ships the crate through its locked desktop dependency graph. Its RegexBuilder supports compilation and cache limits. Native matching keeps source scanning out of the WebView. The desktop notice inventory already lists this version.

**Research snapshot:** 4 December 2026  
**Scope:** compiler and IR design, parsers, reverse transformation, IDE protocols, desktop/editor stack, and reuse/licensing. This is a feasibility and architecture input, not a claim that UC or any target is implemented.

Local toolchain check for the first implementation: Rust, Python 3.11, Node.js, and Deno were available; a `tsc` command was not. This makes JavaScript a cheaper second-runtime validation step than TypeScript in this workspace. It is an implementation-order decision, not a claim that JavaScript is more universal or a replacement for TypeScript support.

### Target runtime baselines

**Decision for the current prototype:** declare CPython 3.12, Node.js 24, and `rustc` 1.85.0 as the minimum target versions. The Python developer guide lists 3.12 in security support through October 2028; the Node.js Release Working Group schedule lists 24.x as supported through April 2028; Rust 1.85.0 stabilized the 2024 edition required by the UC workspace. CI is configured to install these floors and compile/run the generated Python, JavaScript, and Rust fixtures on Windows, Linux, and macOS. The baseline matrix has not yet run after this change, and the local environment only has Python 3.11 and Rust 1.99, so exact-floor verification is pending CI.

Sources: [Python supported versions](https://devguide.python.org/versions/), [Node.js release schedule](https://github.com/nodejs/Release), [Rust 1.85.0 and Rust 2024](https://blog.rust-lang.org/2025/02/20/Rust-1.85.0.html). Revisit the floors before their upstream support ends or if generated syntax raises a compatibility requirement.

## Starting point

The workspace had no existing UC source tree or project instructions to audit; only the `outputs/` and `work/` folders were present. The recommendations below therefore establish a first technical baseline. Links point to project documentation, specifications, original papers, or upstream repositories.

## Findings and recommendations

### A universal language needs tiers and target-specific boundaries

Haxe is the closest established proof point: it is a statically typed source language with a multi-target compiler, standard library, target-specific access, and an explicit support tier for each backend. Its documented backends include JavaScript, PHP, Python, C++, C#, Java/JVM, Lua and others; its manual also makes clear that some target-specific syntax cannot be type-checked by the common compiler. Nim demonstrates a different, narrower strategy: its backends chiefly emit C-family code or JavaScript. These projects support UC's goal, but also show why target coverage should be a measured capability matrix, not a list of file extensions. [Haxe language and compiler targets](https://haxe.org/manual/introduction-what-is-haxe.html), [Haxe target tiers](https://haxe.org/documentation/introduction/compiler-targets.html), [Haxe target-specific syntax](https://haxe.org/manual/target-syntax.html), [Nim backend guide](https://nim-lang.org/docs/backends.html).

**Recommendation:** begin with a small, well-specified UC subset and only a few real backends. Give each backend explicit capability flags and conformance evidence. Use adapters for framework and native APIs; diagnose unsupported semantics rather than silently approximating them. Target-language generation should be idiomatic and buildable through the target's actual toolchain.

### Keep the semantic IR separate from both syntax trees and low-level codegen IR

MLIR is designed around extensible dialects, multi-level representations and transformations between abstractions. LLVM IR offers a mature typed SSA representation, optimizer/pass infrastructure and machine-code backends. They are valuable compiler infrastructure, but their scope is not a lossless, high-level model of PHP/TypeScript/UI/database project structure. Treating LLVM IR as UC's one universal representation would discard source concepts and still would not solve framework project generation or reverse editing. [MLIR language reference](https://mlir.llvm.org/docs/LangRef/), [MLIR dialect definition and runtime extension](https://mlir.llvm.org/docs/DefiningDialects/), [LLVM overview and backends](https://www.llvm.org/Features.html), [LLVM license](https://llvm.org/docs/DeveloperPolicy.html).

**Recommendation:** maintain distinct layers:

1. UC concrete syntax with source spans, comments and formatting trivia.
2. UC AST and a typed semantic model with stable project/symbol IDs.
3. A high-level, target-independent UC IR for constructs that share defined semantics.
4. Target/framework-specific lowering layers that can represent capabilities and native constructs.
5. Optional low-level IR such as LLVM IR only for targets where low-level native compilation is useful.

Do not lower away high-level nodes needed for diagnostics, refactoring, project layout, UML, or reverse mapping. MLIR may be appropriate later for a specialized optimization/compiler subsystem; adopting it now would add significant implementation and maintenance surface before the language semantics are stable.

### Parsing: editor recovery and compiler truth are different jobs

Tree-sitter is an incremental parser generator and runtime designed for editor-time concrete syntax trees, edits, and useful parse results even when a file is temporarily malformed. Its parser can reuse a prior tree after edits. ANTLR is a mature parser generator with a permissive BSD license and broad target/runtime ecosystem. Neither one supplies UC's type system, project semantics, or proven bidirectional transformations by itself. [Tree-sitter overview](https://tree-sitter.github.io/tree-sitter/), [incremental edit and tree reuse](https://tree-sitter.github.io/tree-sitter/using-parsers/3-advanced-parsing.html), [ANTLR v4 license](https://www.antlr.org/license.html).

**Recommendation:** use a parser that integrates with the editor already selected for the product. Keep semantic validation in the compiler pipeline. For the first CLI compiler, choose the simplest parser implementation that is easy to test and evolve; avoid maintaining two subtly divergent authoritative grammars. If both an editor parser and compiler parser exist, drive them from shared fixtures and test their accepted syntax against one corpus. Preserve a CST/token layer rather than relying only on a normalized AST if comment/format preservation matters.

**UC Studio parser decision (10 December 2026):** Studio uses Lezer with CodeMirror 6. The grammar is generated from `apps/uc-studio/src/uc.grammar`; frontend tests parse the v0.1 compiler fixture and every current example, check malformed-input recovery and a CodeMirror edit, and verify syntax styles. Lezer supports incremental parsing and error recovery in the CodeMirror editor pipeline, so this avoids adding a separate Tree-sitter runtime to the current desktop app. The Rust compiler remains authoritative for accepted semantics. Tree-sitter remains a candidate if UC adds a non-CodeMirror editor integration. [Lezer system guide](https://lezer.codemirror.net/docs/guide/), [Lezer parser generator](https://www.npmjs.com/package/%40lezer/generator).

### Forward maps are not reverse compilation

ECMA-426 standardizes source maps for mapping generated locations back to original source and supporting source-level debugging. It is not a semantic diff format and does not specify how arbitrary native edits should be reconstructed as a different language. OpenRewrite's Lossless Semantic Trees provide a useful production precedent for retaining type attribution and formatting trivia during source transformations; its recipes are structured edits, not proof that arbitrary code can be mapped to a universal language. [ECMA-426](https://tc39.es/ecma426/), [OpenRewrite LST](https://docs.openrewrite.org/concepts-and-explanations/lossless-semantic-trees), [OpenRewrite recipes](https://docs.openrewrite.org/concepts-and-explanations/recipes).

Bidirectional lenses provide the right conceptual model for constrained view updates: a forward transform creates an abstract view, and a reverse/update transform uses the edited view together with the original concrete tree to produce a corresponding updated source. The lens literature emphasizes laws and well-behaved mappings, not magical invertibility. [Foster et al., “Combinators for Bi-Directional Tree Transformations” (2007)](https://www.cis.upenn.edu/~bcpierce/papers/lenses-toplas-final.pdf).

**Recommendation:** stage reverse support per symbol and per target. Record original source, generated baseline, syntax/trivia, source map, compiler version and stable symbol IDs. Reverse only transformations with explicit supported mappings; preserve unknown syntax as native/opaque regions and report conflicts. Use a three-way comparison (baseline, current native, current UC) and show ambiguous edits for user resolution. Source maps help navigation, but semantic synchronization needs a separate mapping/change model and round-trip laws. Define tests for preservation and behavior, not only text equality.

### Reuse editor protocols rather than inventing IDE RPC

LSP standardizes JSON-RPC between editors and language servers for completion, diagnostics, navigation and related language features; its current published spec is 3.18. DAP standardizes the editor-to-debugger protocol and uses negotiated capabilities, so clients can discover what an adapter supports. [LSP overview/specification](https://microsoft.github.io/language-server-protocol/), [DAP specification](https://microsoft.github.io/debug-adapter-protocol/), [DAP overview](https://microsoft.github.io/debug-adapter-protocol/overview).

**Recommendation:** expose UC compiler services through an LSP server early, then integrate existing target language servers where available. Add DAP adapters only when a concrete target can map generated execution locations back to UC. Keep UC's semantic agent operations as a separate, versioned local API (CLI/JSON-RPC/MCP as appropriate); LSP and DAP are not general project/agent APIs.

**MCP protocol research (5 December 2026):** the current MCP revision is `2026-07-28`; it uses stateless requests with protocol version and client capabilities in per-request `_meta`, `server/discover`, and newline-delimited JSON-RPC over stdio. Older clients use the `initialize` handshake. UC's first local agent slice implements both lifecycle families over stdio and uses the existing `serde_json` dependency rather than adding an SDK; it exposes only read-only tools. The protocol sources are the [official stdio binding](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/stdio), [versioning rules](https://modelcontextprotocol.io/specification/2026-07-28/basic/versioning), [discovery method](https://modelcontextprotocol.io/specification/2026-07-28/server/discover), and [tools protocol](https://modelcontextprotocol.io/specification/2026-07-28/server/tools).

**Implementation update:** the CLI has a stdio LSP slice for initialize/shutdown, full and incremental UTF-16 open/change/close synchronization, diagnostics from the same `uc-core` compiler used by the CLI, top-level and local symbol navigation, hover, references, safe rename, and scope-aware completion. Incremental changes apply in order and invalid sequences do not partially modify a document. UC Studio provides a local desktop shell with debounced, project-wide diagnostics for unsaved buffers; its editor does not yet use the LSP for navigation or completion. The LSP specification describes editor/server communication over JSON-RPC; the implementation uses `serde_json` rather than a hand-written JSON parser. [LSP specification](https://microsoft.github.io/language-server-protocol/), [serde_json documentation](https://docs.rs/serde_json/).

### Desktop and editor components have different tradeoffs

Tauri combines a Rust backend with the operating system's WebView and is licensed MIT or Apache-2.0. That can reduce packaged runtime size, but platform WebView dependencies and version differences must be accounted for. Electron embeds Chromium and Node.js and provides a more uniform rendering/runtime baseline, with larger packaged applications. [Tauri architecture and license](https://v2.tauri.app/concept/architecture/), [Electron architecture](https://github.com/electron/electron/blob/main/docs/tutorial/introduction.md), [Electron license](https://github.com/electron/electron/blob/main/README.md).

Monaco is the VS Code editor core for browser embedding and is MIT-licensed, but it does not host the VS Code extension system. CodeMirror 6 is also MIT-licensed, modular, and exposes a functional editor state/update model; that flexibility means assembling and maintaining the desired editor features. [Monaco repository and FAQ](https://github.com/microsoft/monaco-editor), [CodeMirror architecture guide](https://codemirror.net/docs/guide/), [CodeMirror license](https://codemirror.net/).

**Recommendation:** evaluate Tauri plus CodeMirror for a resource-conscious first desktop shell, with Monaco as an alternative if its fuller VS Code-like editing experience materially shortens implementation. Test the chosen editor and Tauri WebViews on Windows, macOS and Linux before committing to deep platform assumptions. Choose Electron if runtime uniformity and its ecosystem outweigh bundle/runtime size. The editor component is not itself a full IDE, and neither Monaco nor Electron provides VS Code's proprietary extension marketplace as a drop-in feature.

**UC Studio spike decision (4 December 2026):** UC-ADR-008 selects Tauri 2 + CodeMirror 6 + Vite for the first functional prototype. The current official Tauri prerequisites require platform-specific build dependencies; the WebView also varies by operating system. CodeMirror's modular state/extension design fits a source-first editor, while Monaco/Electron remains the fallback if the required editor behavior or WebView consistency is not achievable. This is a stack decision only: no startup, memory, editor-latency, accessibility, or packaged-build measurements have been collected yet. The evidence and comparison matrix are in [UC_STUDIO_PLATFORM_SPIKE.md](UC_STUDIO_PLATFORM_SPIKE.md). [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/), [Tauri architecture](https://v2.tauri.app/concept/architecture/), [Tauri WebView versions](https://v2.tauri.app/reference/webview-versions/), [CodeMirror system guide](https://codemirror.net/docs/guide/), [Monaco README](https://github.com/microsoft/monaco-editor), [Electron overview](https://www.electronjs.org/docs/latest).

**UC Studio implementation update (4 December 2026):** the first desktop-shell slice now exists in `apps/uc-studio`. It delegates project planning and generation to the fixed `uc` executable, and uses the existing JSON project-plan API for generated-content previews and conflicts. The frontend bundle builds, the Tauri crate and its test code type-check, and the Windows app executable was produced. MSI and NSIS installer creation failed when the isolated environment denied execution of their downloaded packaging tools. The app has not been visually launch-tested. The Windows configuration selects Tauri's offline WebView2 installer, which increases installer size but permits offline setup when WebView2 is missing. This does not close the cross-platform runtime, accessibility, performance, or licensing review.

## Reuse and licensing snapshot

| Component | Evidence/useful role | Upstream license noted in source | UC implication |
|---|---|---|---|
| Lezer | Incremental editor parsing, recovery, and CodeMirror syntax highlighting | MIT ([parser generator](https://www.npmjs.com/package/%40lezer/generator)) | Selected for UC Studio's CodeMirror parser; grammar fixtures are checked against the Rust compiler examples. |
| Tree-sitter | Incremental editor parsing and concrete syntax trees | MIT ([upstream repo](https://github.com/tree-sitter/tree-sitter)) | Candidate for non-CodeMirror tooling; verify each separately licensed grammar before bundling. |
| ANTLR 4 | Parser generation | BSD ([license](https://www.antlr.org/license.html)) | Viable parser generator, but not a semantic compiler or a reverse-edit system. |
| LLVM / MLIR | Optimizers, low-level/codegen and extensible multi-level IR | Apache 2.0 with LLVM exceptions ([policy](https://llvm.org/docs/DeveloperPolicy.html)) | Consider for native machine-code paths or specialized IR lowering; not the canonical UC source model. |
| LSP / DAP | Editor-language and editor-debugger protocols | Protocol specifications | Adopt protocol compatibility; each server/adapter implementation has its own license. |
| serde_json 1.0.154 | JSON-RPC framing payload parsing/serialization for the LSP server | MIT OR Apache-2.0 ([crate docs and metadata](https://docs.rs/serde_json/1.0.154/serde_json/)) | Direct CLI dependency; transitive runtime dependencies are listed below. |
| Monaco / CodeMirror | Embedded editor components | MIT ([Monaco](https://github.com/microsoft/monaco-editor), [CodeMirror](https://codemirror.net/)) | Select based on feature needs, packaging, and accessibility/platform evaluation. |
| Tauri / Electron | Desktop application foundations | Tauri MIT/Apache-2.0; Electron MIT ([Tauri](https://v2.tauri.app/concept/architecture/), [Electron](https://github.com/electron/electron/blob/main/README.md)) | Track transitive/runtime dependencies and platform prerequisites in a software bill of materials. |

### UC Studio direct dependencies

These versions are pinned in `apps/uc-studio/package-lock.json` and `apps/uc-studio/src-tauri/Cargo.lock`. Licenses are taken from the package or crate metadata; re-audit exact locked artifacts before distribution.

| Dependency | Pinned version | License | Role | Metadata |
|---|---:|---|---|---|
| `tauri` | 2.11.6 | MIT OR Apache-2.0 | Rust desktop shell, WebView window, and command IPC | [crates.io](https://crates.io/crates/tauri/2.11.6) |
| `tauri-build` | 2.6.3 | MIT OR Apache-2.0 | Tauri configuration and resource build integration | [crates.io](https://crates.io/crates/tauri-build/2.6.3) |
| `tauri-plugin-dialog` | 2.7.3 | MIT OR Apache-2.0 | Native project-folder picker | [crates.io](https://crates.io/crates/tauri-plugin-dialog/2.7.3) |
| `serde` / `serde_json` | 1.0.229 / 1.0.154 | MIT OR Apache-2.0 | Serialize command results and parse compiler project-plan JSON | [serde](https://crates.io/crates/serde/1.0.229), [serde_json](https://crates.io/crates/serde_json/1.0.154) |
| `@tauri-apps/api` | 2.11.1 | MIT OR Apache-2.0 | Frontend invoke bridge to the Rust commands | [npm](https://www.npmjs.com/package/@tauri-apps/api/v/2.11.1) |
| `@tauri-apps/plugin-dialog` | 2.7.3 | MIT OR Apache-2.0 | Frontend bindings for the native folder picker | [npm](https://www.npmjs.com/package/@tauri-apps/plugin-dialog/v/2.7.3) |
| `@tauri-apps/cli` | 2.11.5 | MIT OR Apache-2.0 | Development runner and platform bundler | [npm](https://www.npmjs.com/package/@tauri-apps/cli/v/2.11.5) |
| CodeMirror 6 packages | `view` 6.44.2; `state` 6.7.6; `language` 6.13.1; `commands` 6.11.2; `autocomplete` 6.20.4 | MIT | Editor view/state, UC syntax mode, history, key bindings, and completions | [CodeMirror](https://codemirror.net/) |
| `@codemirror/search` | 6.5.11 | MIT | In-file search, regular expressions, replacement transactions, occurrence selection and line navigation | Installed package LICENSE and package-lock.json |
| CodeMirror merge | `@codemirror/merge` 6.13.0 | MIT | On-demand side-by-side comparison for UC sources and generated outputs. Source changes can be reverted in the editor. | Studio package-lock.json |
| CodeMirror native languages | `@codemirror/lang-python` 6.2.1, `@codemirror/lang-javascript` 6.2.4, `@codemirror/lang-rust` 6.0.2 | MIT | Read-only preview highlighting and folding, loaded per target | Studio package-lock.json |
| Native parser dependencies | `@lezer/python` 1.1.22, `@lezer/javascript` 1.5.8, `@lezer/rust` 1.0.3 | MIT | Incremental syntax trees for the three generated languages | Studio package-lock.json |
| `@codemirror/lint` | 6.9.8 | MIT | Transitive dependency of the JavaScript language package. Studio does not activate a native linter. | Studio package-lock.json |
| `@lezer/lr` | 1.4.13 | MIT | Runtime for the generated incremental UC grammar | [npm](https://www.npmjs.com/package/@lezer/lr/v/1.4.13) |
| `@lezer/highlight` | 1.2.5 | MIT | Map UC grammar nodes to CodeMirror syntax-highlight tags | [npm](https://www.npmjs.com/package/@lezer/highlight/v/1.2.5) |
| `@lezer/generator` | 1.8.1 | MIT | Development-time generation from `src/uc.grammar` | [npm](https://www.npmjs.com/package/%40lezer/generator/v/1.8.1) |
| `vite` | 8.4.1 | MIT | Local frontend dev server and production bundler | [npm](https://www.npmjs.com/package/vite/v/8.4.1) |

This is not a final license recommendation for UC. Before distribution, audit exact versions, transitive dependencies, target-language grammar repositories, templates, icons/fonts, bundled runtimes, and generated-code notices. LeafyPaw subsequently selected the [MIT License](LICENSE) for its own code.

### Current Rust runtime dependency snapshot

`cargo tree -p uc` reports the following active runtime dependency chain as of this snapshot. License expressions are taken from the locked crates' package metadata; audit the exact locked artifacts again before redistribution.

| Crate | Locked version | License expression | Role |
|---|---:|---|---|
| serde_json | 1.0.154 | MIT OR Apache-2.0 | LSP JSON parsing and serialization |
| serde_core | 1.0.229 | MIT OR Apache-2.0 | serde_json data model support |
| itoa | 1.0.18 | MIT OR Apache-2.0 | JSON number formatting |
| memchr | 2.8.3 | Unlicense OR MIT | JSON parser byte scanning |
| zmij | 1.0.23 | MIT | JSON number formatting |

`Cargo.lock` also records optional and target-specific packages; the active runtime tree above is not a final redistribution bill of materials.

## Open risks to resolve in architecture/specification

- **Semantic portability:** integer overflow, floating point, Unicode normalization, exceptions, async behavior, object identity, and resource lifetimes differ across runtimes. Each shared operation needs a UC-defined contract and target implementation test.
- **Cross-target standard library:** feature parity can become a hidden runtime or compatibility burden. Decide which library APIs are portable and how native interop escapes are versioned.
- **Framework abstraction:** a common project model will not make React, Laravel, SwiftUI, and SQL migrations behaviorally equivalent. Compatibility reports and target-specific extensions are required.
- **Reverse-edit ambiguity:** formatting, macro systems, metaprogramming, reflection, dynamic code, and target-only APIs can make a native change nonrepresentable in UC. Never silently drop or reinterpret those changes.
- **Stable source identity:** line/column maps are insufficient after reordering or splitting. Symbol IDs, generated file manifests, and stale-baseline detection need explicit versioning.
- **Incremental correctness:** caching must key off compiler/version/configuration/target dependencies so stale artifacts cannot survive semantic changes.
- **Plugin trust:** extensible generators, parsers, and framework adapters execute code and can access files/processes. Permission and isolation design should precede a community plugin marketplace.
- **Licensing and ecosystem health:** grammar packages and generated templates may have independent licenses and maintenance status. Pin, audit and inventory dependencies rather than inferring a license for an entire ecosystem.

## Architecture decision summary

Build UC as a typed, deterministic source-to-project compiler with explicit target capability contracts. Keep source-preserving syntax, semantic IR, target lowering, file planning, and editor protocols as separate modules. Use established infrastructure where it solves a real layer (Tree-sitter, LSP/DAP, source-map format, native compilers), while keeping UC's portable semantics and reverse-mapping rules under UC's control. Treat bidirectional synchronization as a constrained, evidence-backed feature that expands target-by-target, not a universal inverse of code generation.
