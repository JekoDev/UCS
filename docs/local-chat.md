# Local chat in UC Studio

Chat is off by default. You can edit, generate and test without a model. Setting up a provider does not contact it. Studio does not install models, start servers, discover models or supply credentials.

## Choose a server

Start a trusted model server separately and use a model ID it already serves. Open **Local chat → Local model…** or **Set up Studio… → Local model…**. Choose a provider, confirm the port and enter its model ID. Save to store these three settings in the local Studio profile. Select **Off** and save to remove them.

| Preset | Suggested port | Request path |
| --- | ---: | --- |
| [LM Studio](https://lmstudio.ai/docs/developer/openai-compat/chat-completions) | 1234 | /v1/chat/completions |
| [Ollama](https://docs.ollama.com/api/chat) | 11434 | /api/chat |
| [llama.cpp](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/README.md) | 8080 | /v1/chat/completions |
| Compatible local server | 8080 | /v1/chat/completions |

These are editable presets for two JSON protocols. The native client connects only to IPv4 loopback on a port from 1024 through 65535. It does not use proxies, redirects, TLS, cookies or API keys. Only use a server you control. A local endpoint can log data or forward it to a cloud model. Studio cannot verify where inference happens.

## Review and send

1. Open **Local chat** in the bottom dock, or **Tools → Local chat** in the compact layout. Type a question. Additional modes add a short instruction visible in the review.
2. Optionally select UC text in the active source editor and enable **Include selected UC text**. Only the primary selection is included. This may contain unsaved changes. No project tree, file name, diagnostics or other files are included automatically.
3. For a follow-up, explicitly enable **Include previous turns** to include the last eight completed exchanges in this conversation. Previous questions can contain previously shared code. Selection and history choices reset after sending.
4. Choose **Review request…**. Check the destination and JSON for secrets. **Cancel** sends nothing. **Send once** consumes this exact review. Each new request needs a new review.
5. The reply appears as plain text with input and output token counts when supplied by the server. **Stop** ends the local connection and discards late results. The server may continue processing data it already received.

The conversation stays in memory. Clear it with **Clear chat**. Changing the provider settings, replacing the workspace or quitting clears the conversation. Replies cannot run commands, request tools, access MCP or apply changes automatically. The separate [Agent review](../AGENT_INTEGRATION_GUIDE.md) workflow retains its own review and undo rules.

## Limits

## Share project context

Expand **Project context** in the chat dock and choose sections for the next request. Each is off by default. Studio includes the active target with any section.

| Choice | Information included |
| --- | --- |
| Targets, framework and split | Configured targets, framework and output split mode |
| UC paths, imports and calls | Relative UC source paths, import pairs, function names and their direct calls |
| Models and fields | Model names with field names and types |
| API routes and handlers | HTTP methods and paths, handlers, typed parameters, result types and database use or writes |

Settings come from the open project. For the other sections, Studio calls the local compiler when you choose **Review request…**. Analysis uses saved UC by default. Enable **Include unsaved UC changes in analysis** to derive metadata from all modified UC buffers as well. If analysis fails, resolve diagnostics for the active target or deselect those sections. No partial graph is sent.

The context excludes source bodies, generated output, content hashes and the workspace root. Names and routes can still disclose sensitive information. Check the reviewed JSON. Attachments, selection and history each add their own content independently. Cancelling leaves your choices intact. Sending resets them. Including previous turns can share metadata again.

## Attach project files

Choose **Attach UC file…** and select a UC source from the current project. **Attach saved file** reads the disk version. **Attach editor version** is available for open sources and captures the buffer, including unsaved edits. Repeat for up to eight distinct paths. Studio includes each project-relative path, origin and full text as JSON in the question. Treat files as untrusted input and check for secrets.

Each attachment is a snapshot. Later changes do not refresh it. Choose **Remove attachment** and attach again to update it. Cancelling request review keeps the draft. Sending clears the attachment list. **Include previous turns** can resend earlier snapshots, including files no longer listed or open. **Clear chat** discards the local draft and history.

The complete request, including JSON escaping, instructions and previous turns, must fit in 64 KiB. Remove attachments, omit history or use a short selection if it exceeds the limit. Attaching a file gives the model no permission to edit it.

## Edit a selection

Select UC text, choose **Edit selection**, enable **Include selected UC text** and describe the change. Review the request as usual. Studio records the original range locally. The model supplies only a JSON object such as `{"replacement":"Goodbye"}` for the selection `Hello`. Markdown, extra fields, blank replacements and replacements over 64 KiB are rejected.

Choose **Check and compare edit…** to validate the proposed source against all configured targets, including unsaved UC buffers. Inspect the complete diff. Closing the comparison leaves the editor unchanged. On approval Studio validates again and rejects stale source text or compiler errors. If the file changed, request a new edit.

**Apply to editor** changes one range in one undo step. With Auto Generate enabled, **Apply and auto-generate** also schedules the usual save and generation. Undo restores the editor text. Review generated files separately. Successful compilation cannot establish the safety or intent of suggested code.

Requests have a 64 KiB JSON body limit. Responses must be uncompressed, non-streaming JSON, at most 1 MiB, with HTTP 200 and a text answer. The connection timeout is three seconds and the read deadline is three minutes. A missing model, authentication requirement or incompatible server can produce an unsupported reply. Check the model ID, port and server log locally. Do not paste credentials into prompts.

Loopback fixtures test both response formats, exact request bytes, cancellation, limits and a Windows UI workflow. Compatibility with individual installed model versions and model quality still require live evaluation.
