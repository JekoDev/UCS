# External agent interface

The [local chat dock](docs/local-chat.md) is a separate client with a reviewed single-selection edit mode. It cannot call the MCP server or execute agent proposals. The read-only MCP and reviewed proposal contracts below are unchanged.

Status: **partial prototype**. UC exposes ten read-only tools through a local MCP server and a separate CLI command for applying saved proposals. It is not the complete agent API described by the project PRD.

## Launch and transport

Start the server with `uc mcp [uc.project]`. The host launches one subprocess over MCP stdio; stdin and stdout carry newline-delimited UTF-8 JSON-RPC messages, and stdout contains protocol messages only. The optional manifest path is selected when the process starts. Tool arguments cannot change the active project. Without a path, the server resolves `uc.project` from its launch directory.

The implementation supports modern MCP `2026-07-28` requests and the legacy initialization versions `2025-11-25`, `2025-06-18`, `2025-03-26`, and `2024-11-05`. It uses the existing `serde_json` dependency and adds no protocol SDK dependency. See the [MCP stdio transport](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/stdio), [versioning rules](https://modelcontextprotocol.io/specification/2026-07-28/basic/versioning), and [tools protocol](https://modelcontextprotocol.io/specification/2026-07-28/server/tools).

## Current tools

Tools are returned in deterministic name order and have structured JSON input schemas. Tool results include versioned `schemaVersion` fields and structured content.

| Tool | Input | Behavior |
|---|---|---|
| `compiler.validate` | Empty object | Compile all included project sources for every configured target and return target-qualified diagnostics. Does not write output files or execute generated code. |
| `file.inspect` | `{ "path": "src/main.uc" }` | Read one normalized, included `.uc` source from the selected project. Excluded files, non-UC files, and paths outside the source set are rejected. |
| `function.create` | `{ "path": "src/main.uc", "source": "fn helper() {}" }` | Propose appending one complete top-level function to an existing included `.uc` source. The snippet cannot contain imports; the insertion is returned only when the changed project validates for every configured target, including function-split planning. It never writes files. |
| `function.delete` | `{ "functionId": "123456" }` | Propose removing a typed function by stable decimal ID. Returns source-local deletions only when the changed project validates for every configured target. It never writes files. |
| `function.update` | `{ "functionId": "123456", "source": "fn helper() {}" }` | Propose replacing a typed function declaration by stable ID. The replacement must preserve its name and export visibility; edits are returned only when the changed project validates for every configured target. |
| `project.inspect` | Empty object | Return the resolved project format, target(s), split mode, output root, included source paths, exclusions, and project root. |
| `project.symbols` | Empty object | Return type-checked functions, parameters, and local variables with types, stable symbol IDs, and source-local locations for each configured target. Targets with type errors include diagnostics and no symbols. Use `compiler.validate` for full project validation, including split-output paths. |
| `symbol.inspect` | `{ "symbolId": "123456", "target": "python" }` | Resolve a stable decimal symbol ID to its typed symbol record. An optional target selects one configured target; otherwise results are grouped by all configured targets. |
| `symbol.rename` | `{ "symbolId": "123456", "newName": "lookup" }` | Propose a semantic rename by stable ID. Returns source-local edits only when the changed project validates for every configured target; it never writes files. |
| `symbol.search` | `{ "query": "product", "kind": "function", "path": "src/catalog.uc", "target": "python" }` | Search symbol names with a case-insensitive substring. Optional kind, included-source path, and configured-target filters narrow results. |

Output schemas:

- `project.inspect`: `uc.agent.project/1`
- `file.inspect`: `uc.agent.source/1`
- `compiler.validate`: `uc.agent.validation/1`
- `function.create`: `uc.agent.function-create/1` (`diagnosticCount` and `diagnosticsTruncated` accompany the bounded `diagnostics` array)
- `function.delete`: `uc.agent.function-delete/1` (`diagnosticCount` and `diagnosticsTruncated` accompany the bounded `diagnostics` array)
- `function.update`: `uc.agent.function-update/1` (`diagnosticCount` and `diagnosticsTruncated` accompany the bounded `diagnostics` array)
- `project.symbols`: `uc.agent.symbols/1`
- `symbol.inspect`: `uc.agent.symbol-inspect/1`
- `symbol.rename`: `uc.agent.rename/1`
- `symbol.search`: `uc.agent.search/1`

Function symbols include `apiPath` (a string or null). Check it before proposing edits. Renaming a parameter can break clients. A function update preserves preceding directives. Deletion includes the attached directives so that the next function cannot inherit a route. A comment within the deletion header can prevent a safe proposal.

## Apply a saved proposal

MCP remains read-only. To apply one of its compiler-validated edit proposals, save the tool's `structuredContent` object as JSON and invoke:

```text
uc agent apply proposal.json --accept src/main.uc [--accept src/other.uc ...] [--project uc.project]
```

Before applying, run <code>uc agent preview proposal.json [--project uc.project]</code>. Preview checks the same old-text byte ranges, overlap rules, included-source scope, and every configured target as apply, then prints each changed file and escaped old/new text. It writes no files. Add <code>--json</code> for the validated <code>uc.agent.preview/1</code> object. Review that output, then run apply with exact acceptance paths.

UC Studio provides an **Agent review** dock for this same local proposal flow. Choose a saved JSON proposal, inspect its per-file old/new edits, and accept every changed source path before the explicit Apply action. Studio repeats preview immediately before applying and requires the result to match the review shown in the dock; the CLI then checks the exact accepted path set and revalidates every target. The dock can refresh the local audit and undo the next eligible apply in the sequential history. Open source buffers are reloaded after apply or undo. This panel has no provider connection, chat, or autonomous agent.

Use `uc agent audit [--project uc.project] [--json]` to read the project's `.uc-agent-audit.jsonl` history. The command validates each JSONL record against the audit schema and never writes files.

The project manifest defaults to `uc.project` in the current directory. Each `--accept` value must be one normalized, project-relative path using `/`; the complete set must exactly match every changed included `.uc` file. Supported schemas are `uc.agent.rename/1`, `uc.agent.function-create/1`, `uc.agent.function-delete/1`, and `uc.agent.function-update/1`. The command rejects invalid, empty, unsupported, stale, overlapping, malformed, or out-of-project proposals. It verifies every old-text range against current source bytes, rechecks all configured targets (including function-split planning), and writes nothing if any check fails. Source changes, the `.uc-agent-audit.jsonl` record, and the bounded `.uc-agent-undo.json` history (up to 20 applies) are staged together and published with rollback on failure. Run `uc agent undo --accept <path>` for every path changed by the next eligible apply; undo refuses if those source files changed afterward or the restored project fails target validation. Each undo removes only the newest history entry so earlier applies remain undoable in sequence. New applies are rejected when the history is full. Existing one-step checkpoint files are read as one-entry histories. `uc agent audit --json` exposes `undoAvailable`, `undoDepth`, and `nextUndoFiles`. The audit log is capped at 16 MiB and must be archived before it grows beyond that limit. Records include time, proposal schema, changed paths, edit counts, and FNV-1a checksums; these checksums are for change identification, not tamper evidence. Generated files are not changed and generated code is never executed.

Limits: MCP input lines are capped at 4 MiB and responses at 8 MiB. Project inspection reports at most 2,000 source paths and marks truncation. Source reads are limited to 1 MiB per file. Validation and symbol tools are limited to 2,000 source files and 8 MiB of included UC source text; each returns at most 2,000 diagnostics per target, and symbol tools return at most 2,000 symbols per target. A rename proposal is capped at 2,000 edits. Function creation accepts at most 64 KiB of UC source and appends only to an existing included source file. Function deletion and update are each capped at 2,000 edits and 1 MiB of proposed change text. Search queries and proposed names are limited to 256 Unicode characters; function-create paths are limited to 1,024 characters.

## Security boundary

- Starting the MCP process is the user's authorization to expose that selected project to the configured host. The server itself uses only local files and compiler code; it has no REST listener, network client, shell tool, generated-code execution, build, test, Git mutation, or file-writing tool.
- The project resolver defines the scope. It rejects symlinked manifests and unsafe source traversal, resolves included sources under the project root, and excludes manifest-listed paths. `file.inspect` rechecks the normalized path against that included source set.
- `compiler.validate` uses the same UC compiler and source resolver as CLI project commands. It does not invoke target toolchains.
- `symbol.rename` computes edits in memory and checks the changed source against every configured target, including function-split output planning. The result is a proposal only; no source or generated file is changed.
- `function.create` parses exactly one top-level function without imports, builds a candidate source collection in memory, and checks every configured target, including function-split output planning. It returns one insertion edit only when validation succeeds; no source or generated file is changed.
- `function.delete` maps stable function IDs to source declarations, removes all matching target implementations in a candidate source collection, and validates every configured target before returning deletions. Referenced functions, the required entry point, or deletions that leave invalid directives produce no changes.
- `function.update` replaces a typed declaration in a candidate source collection. The snippet must preserve the stable function name and export visibility; every configured target is checked before edits are returned.
- Project source is untrusted input. The MCP host must show the available tools and let the user deny calls. A host may pass returned text to a model or service; configure sharing in that host. The UC MCP process does not send source text to a provider.
- MCP stdio has no per-tool authorization UI in the CLI, so every MCP tool remains read-only. Applying or undoing a saved proposal is a separate local action: the user must provide exact <code>--accept</code> paths matching the changed source files. The command validates current byte ranges and the full project again, records the action in the audit log, and retains up to 20 guarded undo entries. <code>uc agent audit</code> exposes that log and the next undo state read-only. Studio adds a review dock for the same flow, with no model or network access. Configurable permission levels remain unimplemented.

## Not implemented

The agent API has no REST/HTTP or IPC transport, provider interface, conversation state, general semantic modify operations, arbitrary file editing, generation, tests, UML, debug, or build tool. <code>function.create</code> only proposes one appended function in an existing included source; <code>function.update</code> replaces one typed function while preserving its name/export contract; <code>function.delete</code> only proposes removal of typed function declarations. MCP tools do not write files; the separate preview/apply/undo flow is limited to accepted included UC source paths, an audit log, and a bounded 20-entry checkpoint history. The current API is model-provider independent, but the complete external agent interface and configurable permission levels are not implemented.
