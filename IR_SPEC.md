# UC typed intermediate representation

Status: the prototype contains a typed AST-like HIR in `crates/uc-core/src/semantic.rs`. This document describes that representation, not a stable plugin API.

## Current model

- `TypedProgram` contains source-ordered `TypedFunction` values.
- Functions carry a deterministic `SymbolId`, name, typed parameters, return type, body, and source span.
- Local declarations and references carry a deterministic ID. Assignments resolve to the declaration ID.
- `TypedExpression` records its inferred type and span. Calls retain their function name; operators are explicit enum variants. Array literals contain typed elements, and array indexing contains typed array and index expressions.
- `Type::Error` is an internal recovery type and cannot be written in UC source.

The prototype IDs are deterministic for the same source declaration/scope traversal. They are not yet persistent identities across edits or renames. A versioned project manifest and identity migration are required before reverse synchronization.

## Future requirements

Keep high-level UC constructs until target capability checks and lowering have run. Do not use Python AST, LLVM IR, or a framework model as the canonical UC representation. Add effects, target requirements, module ownership, and stable persisted identities only when a concrete feature needs them. Preserve original source text and trivia separately if formatting-preserving edits are introduced.
