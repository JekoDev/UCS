# Compiler pipeline specification

Status: partial implementation. `uc-core` lexes, parses, checks semantics, and generates Python, JavaScript, or Rust for the UC v0.1 baseline and working v0.2 Float through v0.9 assertion subsets. The CLI handles direct single-source commands and versioned project loading; project compilation can merge a deterministic recursive set of source files into one checked program.

## Implemented pipeline

1. Read one UTF-8 `.uc` file for `check`/`build`, or resolve a project manifest and its confined source paths for project commands.
2. For `UC-PROJECT 3/4/5` source roots, recursively enumerate `.uc` sources in normalized path order and reject symlinks under the source root. For versions 4 and 5, apply exact configured source exclusions after discovery.
3. Lex each included source and parse its leading imports, target directives, and functions into an AST; project sources share one top-level function namespace per target. UC-PROJECT 5 repeats checking and generation for each configured target.
4. Validate project-relative import paths against the included source collection, filter out functions restricted to other targets, then resolve function and local names. Same-file calls are allowed; cross-file calls require a direct import of the defining file and an exported target function. Check scopes, mutability, types, return paths, and the required `main` entry point.
5. Build a typed representation carrying spans and deterministic symbol IDs. Multi-source diagnostics map back to their original file and local line/column.
6. Emit Python 3, JavaScript, or Rust for the defined v0.1 baseline plus v0.2 Float, v0.3 arrays, v0.4 Unicode string length, v0.5 Unicode string indexing, v0.6 array iteration, v0.7 innermost-loop control, v0.8 string iteration, and v0.9 assertions; project function split emits target-specific modules, dependencies, and an ownership inventory.
7. Build the complete output plan, inspect ownership sidecars, and write outputs only after every configured target passes checking and ownership preflight. The CLI does not execute generated code.

The library returns diagnostics and omits generated output whenever errors exist. The multi-source library API accepts explicit source paths/text, independently of CLI filesystem discovery.

## Not implemented yet

Concrete syntax trees and comment-preserving edits, import aliases and module namespaces, transitive re-exports, glob/directory source exclusions, incremental caches, optimization, target validation commands, bidirectional source maps, framework lowering, directives beyond `@file`, `@folder`, `@target` and `@test`, additional split modes, plugin passes, reverse transformations, and crash-atomic multi-file commits. LSP support exists as a separate CLI component, but cross-document project indexing and the broader editor features remain incomplete.

Future compiler stages must remain separate enough that target capability checks run before file writes, generation is deterministic, and the same semantic core serves CLI and IDE clients. See [ARCHITECTURE.md](ARCHITECTURE.md).
