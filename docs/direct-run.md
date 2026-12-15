# Run UC directly

From a [local setup](setup.md), substitute the actual path of the compiler for `uc` if it is outside PATH.

```sh
uc run examples/hello.uc
uc run examples/models.uc
uc run examples/loop_control.uc --steps 5000
uc run demo/uc.project
uc run demo/uc.project --target rust
```

The first command prints `Hello, LeafyPaw` twice. The project examples require a project at that path. Select a target configured in its manifest. For a minimal multi-target project in a new directory, run `uc project init demo --targets python,javascript,rust`.

## Run an open project in Studio

1. Select the target profile and choose **Run UC…** in the project toolbar or command palette. Opening the dialog checks the project and lists its tests. It does not execute UC.
2. Check the project path and profile. Saved files are used by default. **Include all unsaved UC edits** also uses modified UC buffers and displays their relative paths. This option starts off each time you open the dialog.
3. Choose `main` or one `@test` and click **Run UC**. Studio rechecks the reviewed sources before execution. If they changed, use **Review again**.
   For breakpoints and stepping, choose [Debug UC](../DEBUGGING.md#direct-uc-debugger) instead.
4. Inspect the output and elapsed time. For a runtime failure, **Go to error** checks the source content before moving the cursor. If a saved run failed while that file had unsaved edits, the jump can be refused.
5. **Stop**, Escape or closing the dialog cancels execution. After stopping, use **Review again** to start a new session.

Studio uses the same interpreter as the CLI. Runs are limited to 10 seconds of evaluation, 10 million steps and 64 KiB of program output. Results are displayed after evaluation. The dialog does not save edits or generate files. Existing Auto Generate settings remain independent. Native toolchain tests in the Tests panel still execute generated code.

## How execution works

The parser, project resolver and type checker run first. The interpreter evaluates the checked functions in memory. It never writes target files, build plans, manifests or checkpoints. It does not invoke Python, Node.js or rustc. An installed UC executable suffices for direct execution. Existing build commands still generate target source without running it.

The selected target controls `@target` filtering and validation. A standalone file defaults to the Python profile, a project to its configured primary target. A profile does not start that language runtime. Use a project for imports or function-split directives. The CLI reads saved sources.

The entry point is `main`. To run one test instead, save this as `sample.uc` and use `uc run sample.uc --test addition`.

```uc
fn main() { print("normal entry"); }
@test fn addition() {
    assert(1 + 2 == 3, "sum");
    print("ok");
}
```

The test prints only `ok`. List project tests with `uc test demo/uc.project --list`. Execution does not start an HTTP server. A selected program containing any database operation is rejected before execution. Use the existing web adapter for database-backed projects.

## Failures and limits

- Exit 0 means successful execution. Exit 1 indicates compiler diagnostics or a runtime failure. Exit 2 indicates a command, input or launch error, including an unknown test or unconfigured target.
- Runtime errors give the source path, one-based line and column. Output printed before a trap remains visible. Invalid programs do not start.
- The default budget is 10,000,000 evaluation steps. Use `--steps N` with a positive integer to change it. Steps count interpreter work such as calls, statements, expressions, iterations and comparisons. They are not elapsed time.
- Evaluation depth is limited to 256. A 128 MiB cumulative budget charges selected allocations and output, including argument slots, array copies, string literals and concatenations. This is not a process memory cap or a sandbox. Run only trusted projects.
