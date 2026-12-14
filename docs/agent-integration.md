# Agent integration

The local MCP server exposes ten read-only project, source, validation, and symbol tools through `uc mcp [uc.project]`. The agent can return compiler-validated rename and function addition/update/removal proposals; these MCP tools do not write files.

## Apply a proposal

Save a tool result's `structuredContent` object as JSON, then preview and review it:

```powershell
uc agent preview proposal.json
```

Preview checks current bytes and all configured targets, shows the changed paths and escaped old/new text, and does not write files. Then apply with exact project-relative paths:

```powershell
uc agent apply proposal.json --accept src/main.uc
```

Repeat `--accept` for every changed included `.uc` source. The set must exactly match all changed paths. Use `--project path/to/uc.project` if the manifest is not `uc.project` in the current directory. The CLI accepts only `uc.agent.rename/1` and the three `uc.agent.function-{create,delete,update}/1` schemas. It verifies the old text at each proposed byte offset, rejects overlapping or stale edits, and compiles the candidate for every configured target before writing. Source updates and the project-root `.uc-agent-audit.jsonl` record use one rollback-backed transaction. Generated files are untouched and generated code is never executed.

The audit log is limited to 16 MiB. It records the timestamp, proposal schema, changed paths, edit counts, and FNV-1a content checksums; the checksums identify versions but do not make the log tamper-proof. Review it with `uc agent audit` or `uc agent audit --json`. Apply also creates a one-step project-root `.uc-agent-undo.json` checkpoint. Undo the latest agent apply with the exact same paths, for example `uc agent undo --accept src/main.uc`. It refuses if any changed source has since changed or if the restored project fails target validation. A later agent apply replaces the checkpoint. See [the interface specification](../AGENT_INTERFACE_SPEC.md) and [the integration guide](../AGENT_INTEGRATION_GUIDE.md) for protocol details and security limits.
