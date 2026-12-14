# Debug UC with the local Python adapter

The adapter speaks Debug Adapter Protocol (DAP) over stdin and stdout. It runs locally in a separate Python process.

## In UC Studio

With Python selected, open **Tests**, choose a trusted Python executable and select **Debug main…**. To debug a test, preview it first and choose **Debug test…**. Confirm the executable and entry point. The session includes unsaved drafts. It starts at the first executable statement. Click a line number in the snapshot to set or remove a breakpoint. Enter an optional comparison such as `index == 1` before adding the breakpoint. Use the call stack to inspect locals, Watch to follow a named variable and the source selector to view generated Python. Stop ends the adapter. Closing the dialog ends the session and discards its breakpoints.

The highlighted token identifies the current statement, even when two statements share a line. Select another stack frame to inspect its local values and the same watch in that frame. The generated Python view is read-only. Use Ctrl+Q to end the debug session and open the usual save or discard prompt for unsaved work. Choosing to stay keeps the edits, but the debug process has already ended.

Studio checks the exact set of source texts against the discovery snapshot. It generates Python and the statement map from those inputs, then sends them to an embedded copy of the adapter through a private pipe. The transfer limit is 16 MiB for the initial JSON frame and 1 MiB per DAP request. Standard output is capped at 256 Ki characters or 2,048 writes. The Python process runs with the current account permissions and no execution time limit. Studio terminates the child on Stop, workspace change or window destruction.

## Start an external client session

Use a trusted checkout, a trusted UC compiler built from the same revision, Python 3.12 and a local DAP client. Build the compiler with `cargo build --locked --release -p uc`. Configure the client to start the following process from the repository root on Windows.

```text
python -I -S scripts/uc_dap.py --compiler target/release/uc.exe examples/hello.uc
```

On other platforms use the corresponding Python and compiler paths. Replace the final argument with a path to `uc.project` for a project. Add `--test name` to launch a particular checked test. The project must include Python. A split project is checked with its configured split rules and runs in one generated Python module. No generated project outputs are loaded or overwritten.

In a DAP client with a custom executable adapter, use this launch configuration shape. Replace the type with the identifier assigned to that adapter by the client.

```json
{"type":"uc-python","request":"launch","name":"UC Python","stopOnEntry":true}
```

The input and compiler are fixed by the process arguments. Launch fields cannot choose an executable, program, working directory or environment. The adapter compiles once at startup. Compilation errors go to stderr and end the process before the handshake. The client sends initialize and launch, waits for initialized, sets breakpoints and sends configurationDone. Only configurationDone starts execution. Use disconnect to close the adapter after terminated. Launch a new process after editing the sources.

## Inspect execution

- Set breakpoints on executable statements. A line breakpoint selects its first mapped executable statement. A column selects the first statement starting at or after it on the same line. Function headers and blank lines are unverified. Columns count UTF-16 code units.
- Use Step Into, Step Over, Step Out, Continue, Pause and Terminate. Stepping visits mapped Python line events. Optimized-away lines and runtime helpers may have no stop. Pause waits for a mapped statement and termination is cooperative at Python trace events.
- Use Stack Trace and Locals. Evaluate and hover accept a local name only. Values use bounded Python representations. Shadowed names carry a symbol suffix and Python can retain bindings beyond the UC block.
- A conditional breakpoint accepts one name, a comparison and a JSON scalar literal, for example `count >= 3` or `label == "done"`. Both sides must have the same type. Boolean and string comparisons support only equality and inequality. Missing or ambiguous names do not match. Expressions, calls, hit counts and logpoints are unsupported.
- Enable the `all` exception filter to stop at the innermost mapped UC statement for a Python error, including failed assertions. Program output arrives in DAP output events. Loaded Sources includes the original UC snapshots and a read-only generated Python view. Use sourceReference to read the exact session text after disk changes.

The debuggee runs inside the local adapter process with the current user's permissions. Use only trusted programs. There is no sandbox, time limit, remote listener or attach mode. Use the client's process stop if a native operation blocks. The compiler never starts the adapter.

## Snapshot format and checks

The Studio client module in `apps/uc-studio/src/debug-client.js` communicates through a supplied message transport. Run `node apps/uc-studio/benchmarks/debug-session.js python target/release/uc.exe` from the repository root to exercise the client against the real adapter. The test stops on the second loop iteration in `examples/hello.uc`, steps into `greet`, reads the local name and verifies both output lines and adapter shutdown. This transport belongs to the test harness. The desktop transport uses the Tauri command channel and the embedded adapter.

`uc debug-map <uc.project|file.uc> [--target python|javascript|rust] [--test NAME]` writes version 1 JSON to stdout. It contains the target, ordered sources with path and text, a standalone program and marks. Each mark is a pair of zero-based UTF-8 byte offsets into the program and the original source texts joined with a single LF. Treat this JSON as private source code. JavaScript and Rust have snapshot export only.

Run `python -I -S scripts/test_uc_dap.py target/release/uc.exe -v` after building the compiler to check the protocol with real programs.
