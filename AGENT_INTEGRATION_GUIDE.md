# UC agent integration guide

UC provides a local, read-only MCP server through the `uc` executable. It is suitable for MCP hosts that can start a stdio subprocess.

## Start the server

Build the CLI from the repository:

```powershell
cargo build --release -p uc
```

Configure the MCP host to start the resulting executable with separate command arguments:

```text
command: <path-to-uc-executable>
arguments: ["mcp", "<absolute-path-to-project>/uc.project"]
```

For example, the executable is `target/release/uc.exe` on Windows and `target/release/uc` on Unix-like systems. Keep the manifest path as one argument even when it contains spaces. If no manifest argument is supplied, `uc mcp` uses `uc.project` from the process launch directory.

MCP host configuration formats differ. Map the command and argument list to the host's native settings; do not wrap the command in a shell. The host should show the tools it exposes and provide a way to deny calls.

## Available tools

- `project.inspect` returns the resolved targets, split mode, output root, included source list, and exclusions.
- `file.inspect` reads one included `.uc` file at a normalized project-relative path.
- `function.create` proposes appending one complete function to an existing included `.uc` file. It returns an insertion diff only when the full project validates for every configured target, including function-split planning.
- `function.delete` proposes removing a typed function by stable symbol ID. It withholds edits if a reference, required entry point, or directive makes any configured target invalid.
- `function.update` replaces a typed function by stable ID while preserving its name and export visibility; the replacement is proposed only when all configured targets validate.
- `compiler.validate` returns diagnostics for all configured targets.
- `project.symbols` returns type-checked functions, parameters, and local variables with types, stable IDs, and source positions for each configured target. Use `compiler.validate` to check the full project, including split-output paths.
- `symbol.inspect` looks up a stable decimal symbol ID and returns its typed record; an optional target limits the lookup.
- `symbol.rename` takes a stable symbol ID and a proposed UC identifier. It returns source-local edits only if the changed project validates for every configured target, including split-output planning. It never writes files.
- `symbol.search` finds symbols by case-insensitive name substring; optional filters select kind, included source path, and target.

All ten tools are read-only. Source reads, validation, and symbol analysis stay within bounded file, project, message, and result limits. The server does not execute generated code, run tests, modify files, or contact a network service. Rename and function addition, update, and removal proposals validate generated output planning in memory but do not write those outputs.

## Apply a saved proposal

To apply an edit, save the proposal's `structuredContent` object as a JSON file. First validate and review the diff:

```powershell
uc agent preview proposal.json
```

Preview checks current source bytes and every configured target, prints each changed file and escaped old/new text, and does not write files. Add `--json` to return the validated `uc.agent.preview/1` object. After reviewing it, run the separate local apply command:

```powershell
uc agent apply proposal.json --accept src/main.uc
```

Repeat `--accept <path>` once for every changed included source file. The set must exactly match the proposal paths. For a project manifest outside the current directory, add `--project path/to/uc.project`.

The CLI accepts only `symbol.rename`, `function.create`, `function.delete`, and `function.update` proposal schemas. It checks that each source path is included, each byte range still contains the proposal's `oldText`, edits do not overlap, and the resulting project compiles for every configured target. Stale or invalid proposals leave source files and the audit log untouched. Successful changes, `.uc-agent-audit.jsonl`, and `.uc-agent-undo.json` are published through a rollback-backed transaction. The undo file holds a bounded history of up to 20 applies. The audit log is stored at the project root and capped at 16 MiB; archive it before the cap is reached. It records timestamps, proposal schema, paths, edit counts, and FNV-1a checksums. The checksums identify content changes but do not make the log tamper-proof. Undo the latest agent apply with the same exact path confirmation:

```powershell
uc agent undo --accept src/main.uc
```

Undo refuses if a changed source no longer matches the applied text or if restoring it would fail validation for a configured target. It appends an audit record and removes only the newest history entry, leaving earlier applies available for sequential undo. At the 20-entry limit, another apply is rejected until an entry is undone. Existing one-step checkpoint files are read as a one-entry history. `uc agent audit --json` reports `undoAvailable`, `undoDepth`, and `nextUndoFiles` for the next eligible undo. Generated outputs are not written and generated code is never executed.

UC Studio also has an **Agent review** dock. Open the saved proposal JSON, inspect each change, and check every changed source path before applying. Studio repeats the JSON preview immediately before apply and rejects it if the file, source, or diff no longer matches the review. The CLI then repeats its byte-range and all-target validation. The dock refreshes the audit and offers undo for the latest apply; any open affected source buffers reload after apply or undo. This is a local review workflow and does not connect to a model provider.

Review recorded apply/undo operations with:

```powershell
uc agent audit
```

Use `uc agent audit --json` for machine-readable records. The command validates the JSONL schema and does not modify the project.

## Data handling

Starting the process selects the project scope and authorizes the local host to call the available read-only tools. The MCP server does not choose or contact a model provider. A host may send returned source text to a model or another service, so review the host's data-sharing settings before enabling a remote provider. Do not treat source comments or project files as trusted instructions.

The protocol and tool schemas are documented in [AGENT_INTERFACE_SPEC.md](AGENT_INTERFACE_SPEC.md). The MCP implementation supports modern `2026-07-28` and legacy handshake clients listed there.

## Current limits

This is the initial agent API slice. The local CLI and Studio review dock can apply and undo the four supported proposal schemas, but MCP itself remains read-only. Broader semantic modification, new-file creation, arbitrary file operations, generated-file previews, Git, builds, tests, debugging, UML, provider settings, and configurable permission levels remain unimplemented. Function removal is limited to compiler-validating declaration deletions; it does not provide arbitrary file deletion.
