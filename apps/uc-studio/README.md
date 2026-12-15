# UC Studio

Choose **Run UC… → Debug UC** for [source-level debugging](../../DEBUGGING.md#direct-uc-debugger) with any configured profile. Use **Watch** to inspect expressions such as `items[length(items) - 1].label` at each stop. In German, use **UC starten… → UC debuggen**.

Choose [Run UC…](../../docs/direct-run.md#run-an-open-project-in-studio) to run the open project's main function or a test without a target runtime. Unsaved UC edits are optional.

Mit **UC starten…** führst du das geöffnete Projekt oder einen einzelnen Test direkt aus. Ungespeicherte UC-Änderungen kannst du ausdrücklich einbeziehen.

**Local chat** is optional. Configure a trusted loopback server and check the exact JSON before sending. **Project context** lets you share selected compiler metadata. Use **Attach UC file…** to include a saved file or an open editor snapshot. Use **Edit selection** to review and apply one replacement. See [setup, privacy and limitations](../../docs/local-chat.md).

**Lokaler Chat** ist standardmäßig aus. Wähle unter **Lokales Modell…** einen vertrauenswürdigen Server. Prüfe vor dem Senden Ziel und Inhalt. Unter **Projektkontext** kannst du ausgewählte Metadaten freigeben. Mit **UC-Datei anhängen…** wählst du den gespeicherten Stand oder den offenen Editorstand. Mit **Auswahl bearbeiten** kannst du einen Vorschlag vergleichen und übernehmen. Auch lokale Server können Daten weiterleiten.

[Set up Studio](../../IDE_SPEC.md#first-run) guides new users through language, theme, local tool detection, the default project directory and a Hello World example. Use the command palette to revisit setup.

Öffne **Studio einrichten…** in der Befehlspalette, um den Projektordner und das Standardziel auszuwählen. **Beispiel prüfen…** öffnet die Projektvorschau. Erst **Projekt erstellen** schreibt Dateien.

Choose **Deutsch** or **English** in the top bar. The [interface language](../../IDE_SPEC.md#interface-language) is saved locally. German is available for the shell, project wizard, common dialogs and command palette. Some detailed workflows remain in English.

**Deutsch** lässt sich in der oberen Leiste ohne Neustart aktivieren. In der Befehlspalette funktionieren dann auch englische Suchbegriffe.

Open **Appearance** from the top bar or command palette to preview themes, choose a local editor font and set text size. Apply saves the local profile. With an editor focused use Ctrl/Cmd with +, − or 0 to increase, decrease or reset text size. Outside the editor the same keys zoom the whole interface. Use **Appearance → Interface zoom** or the **Reset interface zoom** command from any workspace. Compact windows show Files, Editor, Plan and Tools one at a time. See [Appearance](../../IDE_SPEC.md#appearance).

[Linter extensions](../../docs/plugin-development.md) can be tested, installed, disabled and removed locally. Open **Linter extensions…** to check saved sources and select a warning to navigate.

## Import Python or TypeScript in Studio

1. Open **New project → Import Python or TypeScript…** and select an existing folder. Use a stable copy of your project.
2. Choose a trusted Python installation on PATH outside that folder. Select **Analyze project** to start the interpreter with the compiler's isolated scanner. Studio uses Python for analysis of both languages without running your application.
3. Review the inventory and the UC draft side by side. Select a file to see imports, classes, methods, route hints or the reason it was skipped. Select a requirements file, `pyproject.toml` or `package.json` for [declared packages and review notes](../../docs/migration-guide.md#declared-dependencies). TOML review requires Python 3.11 or newer. In mixed projects, npm declarations and workspace name matches help locate frontend dependencies. Pure TypeScript record modules can produce [UC models](../../docs/migration-guide.md#typescript-models). Select an importing model file to inspect [type aliases and declaration locations](../../docs/migration-guide.md#relative-type-imports). Select the function draft for [typed TypeScript functions and const arrows](../../docs/migration-guide.md#typescript-functions) including [local constants and early returns](../../docs/migration-guide.md#local-constants-and-early-returns). Review the assumptions shown beside each file. JavaScript stays native. Converted [TypeScript calls](../../docs/migration-guide.md#calls-between-typescript-functions) show import aliases and disambiguated private names. Converted calls show the original call line and the destination file, name and line. See [supported imports](../../docs/migration-guide.md#calls-between-python-functions). **Copy JSON report** copies the full report including project-relative paths and route names to the clipboard.
4. Select the checked draft. Models alone go to `src/models.uc`. A draft with functions goes to `src/imported.uc`. When both are available, Studio starts with models only.
5. Choose a target, a new project name and a parent folder outside the original. **Create project from draft** opens the selected source. To call an exported function, put `import "src/imported.uc";` above the starter main in `src/main.uc`. See the [function example](../../docs/migration-guide.md#import-typed-functions).

The wizard uses the reviewed snapshot. If the original files change, analyze again to refresh it. The original code stays in place. Unsupported functions, package configuration and HTTP handlers require separate migration. A failed write can leave a new project folder at the destination. Inspect it before retrying with a different name.


## Create a local product catalog

1. Choose **New project**, then **Flask · SQLite product catalog** or **FastAPI · SQLite product catalog**. Both use a single Python output module. You can choose a custom UC source folder.
2. Select a parent folder and a new project name. Create the project and inspect the Product model and routes in the editor.
3. Open CATALOG.md in the project folder for the build, SQLite exports and local startup commands. The generic README describes the bare API. The catalog requires catalog_host.py.
4. Use synthetic data. The local demo uses a single shared token. Creating the project installs no dependencies and creates no database.

## Explore data models

Open **Architecture → Data models** after validation. Try the catalog starter and search for `ProductPage.items`. The arrow points to Product. Its label `0..*` means the field holds an array. A single model value has the label `1`. Primitive fields appear without arrows.

Click a header, field or referenced model to open its declaration. Keyboard users can focus a row and press Enter or Space. Search matches model names, qualified fields, types and source paths. Large models continue on the next page. SVG and PNG export the filtered page. This view describes UC values and does not infer database keys or ownership.

### Add a model or field

In **Architecture → Data models**, choose **Add model / field…**. This works even when no models exist yet. Choose a UC source, enter a new model name and its first field, or select an existing model to append a field. For a relationship, pick a declared model as the field type. Select **Array of values** for a list.

For example, add Order with an items field of type Product and select the array option. Review the UC declaration, then choose **Validate and insert**. Studio checks the candidate for every configured target before placing it in the editor. Each insertion is one undo step. The usual Auto Generate setting applies. Turn it off first to review drafts before saving.

When adding a field to an existing model, review the list of UC constructor calls across all project targets. Select **Update existing constructor calls** and enter a JSON value to append at each call. For a String field, enter "guest" including quotes. For arrays, use [] or a list of typed values. For model references, provide an object with exactly the declared fields. Quote large 64-bit integers to keep every digit.

Validation errors leave the draft unchanged. Undo and redo from the declaration tab also update the related buffers while they remain open and unchanged. If a related buffer changed or closed, Studio stops the whole step and names the conflicting file. Review any remaining diagnostics before saving. Existing databases and native API clients require separate updates.

## Trace an API request

Choose **Architecture → API routes** in a validated, single-module Python project. In a catalog project, search for `POST /api/products/update`. The request body is ProductEdit, the handler is update_product and the response message contains Product. Select the input or output card to jump to its model declaration. Select the handler or endpoint to jump to the UC function. A card for a primitive type opens its handler.

Filter by HTTP method and path, handler, file, parameter or type. **Reads DB** finds read-only UC database access, including the catalog page POST. **May write DB** finds direct and indirect writes. These labels include statically reachable helper calls, even inside conditional branches. They describe UC code only. The view cannot see native middleware, authentication, implicit framework routes or runtime traffic.

## Inspect SQLite storage

Choose **Architecture → SQLite schema** to preview the tables the compiler would create. This uses the selected target and validated drafts. The CLI export separately validates the saved project across all configured targets. Neither operation opens a database.

Search for `Product.tags` in the catalog. The array lives in a separate table. PK1 and PK2 show the order of the columns in its compound primary key. FK points to the referenced table and key. ON DELETE CASCADE means deleting the owner removes its array rows. Selecting a generated column opens the UC field that created it. The generated model key opens the model declaration. Hover over long labels for the full check expression. SVG and PNG export the filtered page.

## External output changes

With a valid saved plan, Studio checks planned and obsolete outputs, their manifests and the project reverse checkpoint every 1.5 seconds and on focus. Each pass samples up to 96 paths, so large projects need several passes. Dialogs and busy operations defer polling. A metadata change triggers a read-only compiler plan. Confirmed conflicts disable generation and cancel pending Auto Generate. Restoring an output refreshes its status without replacing tabs, drafts or live preview text. Import always requires manual review.

Studio checks file type, size, creation time, last write time and, where available, Windows change time or Unix `ctime`. This can catch equal-length replacements even if the editor restores the original last write time. A filesystem with unavailable or coarse change times can still hide such edits. Generation still verifies ownership before writing. If the file layout changes or checks become unavailable, save your drafts and use **Preview generation** to reload the saved plan. Open UC tabs have a separate review flow.

## External UC edits

Studio checks up to 16 open project source tabs per pass every 1.5 seconds and on focus. On first observation and after a metadata change it reads the file and compares the text with the last saved version. An amber **!** marks changed or unavailable files. Confirmed source differences pause pending Auto Generate. Switching projects, closing a tab or saving during a check invalidates outdated results.

Choose **Review disk change** to compare the current editor with disk. With a clean tab, **Reload from disk** replaces the editor text and refreshes the saved plan. With a draft, **Review merge…** opens the three-way merge. Review the result and save separately. Closing the comparison preserves your current text. Another disk change during review requires a new comparison. If a file is missing or unreadable, restore access and use **Retry**, or use **Save copy** to choose a new `.uc` file (10 MiB maximum). Existing files are never replaced. Saving a copy leaves the original tab open. Cancel the close prompt to keep working or explicitly discard to close it. The checks only cover open project files and share the metadata limitations above.

## Find tests

Open **Tests** in the bottom panel or choose **Show Tests** in the command palette. Studio checks the selected target with unsaved edits. Filter by function name or path, select a row to jump to its declaration or choose **Preview** to inspect a standalone test program. Refresh reads the current project again. Discovery and preview do not execute code or record pass/fail results.

After **Preview**, choose a trusted executable and select **Run test…**. Confirm the test, target and executable path. Studio regenerates the standalone program and requires an exact match to the preview. It runs one test from a temporary directory, including unsaved edits. The result shows elapsed time, output and failure details. Choose **Stop** to interrupt it. Refreshing the list, editing the source or leaving Tests cancels the run and clears its result. The test has 10 seconds to run. Rust compilation has a separate 30 second limit. Only the first 32 KiB of each output stream appears. Run trusted code only. Tests have your account permissions.

For a batch, filter the list or clear the search to include every test for the selected target. Choose a tool and confirm **Run visible**. Studio checks the source text against the discovery snapshot before running the selection in order. Each test gets a separate process and temporary folder. A failed assertion or timeout does not skip the next test. **Stop** interrupts the current test and leaves later tests unfinished. Click a result beside a function to inspect output. The batch retains up to 524,288 UTF-16 code units of output in memory across all cases. Changing the filter during a run only changes which rows you see.

With Python selected, open **Tests**, choose a trusted Python executable and select **Debug main…**. To debug a test, preview it first and choose **Debug test…**. Confirm the executable and entry point. The session includes unsaved drafts. It starts at the first executable statement. Click a line number in the snapshot to set or remove a breakpoint. Enter an optional comparison such as `index == 1` before adding the breakpoint. Use the call stack to inspect locals, Watch to follow a named variable and the source selector to view generated Python. Stop ends the adapter. Closing the dialog ends the session and discards its breakpoints.

For a failed assertion, choose **Go to assertion** above the test output. In a batch, select the failed result first. Studio can locate assertions in helpers in other source files. Opening a source preserves results when the project, target and drafts are unchanged. A missing runtime location or mismatched source prevents the jump. History contains summaries only.

Open **Tests → History** or **Show Test History** to inspect past runs for the current project. Select a timestamp to see outcomes and durations. The draft label marks runs with unsaved edits. The history is separate from the current source and retains up to 30 runs, the first 200 case names per run and totals for the full selection. Names longer than 120 characters are shortened. Older runs expire when the stored JSON exceeds 131,072 UTF-16 code units. Use **Clear project history…** to remove these records for this workspace.

## Import edits from generated code

In a project with a source root and one output per target, use the **Generation plan** to import [supported edits](../../REVERSE_COMPILATION_SPEC.md#source-root-projects) from a generated file on disk.

1. Generate normally if you only intend to edit the native output. To make independent UC and native edits, choose **Generate with snapshot…** before editing. This one build saves a plaintext copy of every included source in a private `.ucbaseline` file. Auto Generate does not create these snapshots.
2. Edit the Python, JavaScript or Rust file externally. Save any UC buffers and finish recovery before reviewing. Choose **Review edits** under the corresponding output.
3. Choose **Compare** for each file to see saved UC and proposed UC side by side. Close the comparison, check the file if you accept it, then use **Apply to UC** after all files have been accepted. Close the review to cancel. A changed proposal requires a fresh review.
4. To discard the import, choose **Review undo…** in the generation plan, even after reopening the project. Compare the saved source with **Before import**, accept every file and choose **Undo import**. Preserve the snapshot and `.uc-reverse.ucundo` through undo. If the project, sources, output or sidecar have changed, the compiler may refuse the restoration.
5. To keep the import instead, choose **Review finish…**. Compare **On disk** with **Generated from UC**, accept the output path and choose **Finish import**. This refreshes the output manifest and consumes the undo checkpoint. Only the reviewed output can be rewritten, and only if the generated bytes differ. Use normal generation to refresh other targets.

Apply leaves the generated file in conflict until you finish. Decide whether to finish or undo before making further changes. Both actions reject stale checkpoints. Only one project checkpoint can be pending. See the [checkpoint rules](../../REVERSE_COMPILATION_SPEC.md#source-root-projects).

Press **Ctrl/Cmd+Q** during Generate to quit after the operation finishes. If edits remain unsaved, Studio asks what to do. When recovery data cannot be updated, **Stay in UC Studio** lets you review the Console and retry. **Quit anyway** exits with existing recovery data, so previously discarded drafts may be offered again on restart. A failed source save keeps the window open.

Studio writes the open-tab session, recovery snapshots and source history to temporary files in their respective directories. It replaces each previous file only after the new data has been written and synced. If storage fills up, the previous session may reopen without your latest tab changes. Check the Console for save warnings.

Choose **UC** above a generated tab to return to the last UC source you had active, including its unsaved text and selection. If that tab has closed, Studio tries the output’s source, another open source, then the first project file. To locate a specific generated statement in UC, use **Shift+F12** instead.

If a source has moved, become unreadable or left the project, choose **View draft** in the recovery dialog to inspect its local snapshot. **Save copy** exports the draft to a new `.uc` file and keeps recovery data. **Copy text** copies the draft. If clipboard access fails, use Ctrl/Cmd+C on the selected text. Restoring other files keeps unavailable drafts for a future launch. When only unavailable drafts remain, choose **Keep for later** or **Discard recovery data**.

After an interrupted save, Studio offers drafts that still differ from the files on disk. **Restore into editor** keeps them unsaved. Auto Generate stays paused until you explicitly save, generate or discard all restored edits. A warning in the Console indicates if Studio could not make a fresh recovery copy.

When several sources have edits, Studio checks all of them against disk before saving any. If another editor changed a file, review that file in the merge dialog. Applying the merge leaves your changes in Studio. Save or generate again to write them. If a write fails, Studio attempts to restore earlier files and reports any that need manual review.

If a UC edit prevents generation, an amber message tells you when the preview still shows the last valid code. Choose **Go to error** in the split or generated tab to jump to the UC source. Correct the error and the preview refreshes automatically.

Live validation retains one revision of file-local syntax in memory. It checks full source text including unsaved edits, recalculates source positions and repeats target-specific validation. Opening or creating a workspace resets the cache. Retention stops at 1,024 entries, 4 MiB of source and path bytes or 65,536 combined tokens and diagnostics. These limits apply to cache admission. Larger projects continue to compile.

**Generate** and **Auto Generate** show how many outputs the compiler created, updated, removed or left unchanged. “Manifest only” means that the sidecar was refreshed while the generated file stayed untouched. The Console lists up to 20 changed output paths. The CLI provides the full list with `uc project build --report`.

Open **Architecture** in the bottom dock. **File generation** groups project inputs by output in single-file projects and links UC owners to generated files in function-split projects. **Dependencies** shows recorded imports between generated files. **Function calls** shows direct UC calls for the selected target, including recursion. Select a function to jump to its declaration. **UC imports** shows declared source imports even if no function is called. **Workflow** shows possible statement transitions for the chosen UC function. Match step numbers between the two columns to follow a path. Click a step to open its source. These views include unsaved edits. Use the workspace target picker, filter by path or function, drag the background to pan, zoom, or choose **Expand**. Click a node to open its file. SVG and PNG export the current filtered page (up to 48 links).

Switching between open UC files and generated previews keeps each source tab’s selections, folded blocks, scroll position and undo/redo history in memory. Restarting Studio or replacing the buffer outside the editor clears that history. Saving or generating keeps it.

Press **F8** or **Shift+F8** to move to the next or previous source problem across project files. Both commands wrap around and select the affected target. Within the current file, jumping keeps your undo history. The same actions are available from Commands.

Put the cursor inside a UC statement and press **Alt+F12** or choose **Show generated statement** from Commands. Studio locates the innermost statement in the selected target, including unsaved edits. Live split shows the result beside your source. If another file is pinned or the split is off, the generated file opens in a tab. Use Shift+F12 in the preview to return to UC. Navigation itself does not save or generate files on disk.

If **Validate generated code** reports an error on a mapped line, choose **Open UC statement** to jump to the UC declaration or statement that produced it. The original checker message stays in the dialog. Errors in generated runtime helpers may have no source link. Validate again after edits.

For a Windows integration check, run `npm run test:preview:windows` here. It builds a separate hidden WebView2 app in `target/preview-native`, uses a disposable project and checks live edits and generated Python on disk. The final two launches use a temporary Rust helper in place of Python to test shutdown during active checks. Only those test processes receive the modified PATH. The normal Studio session is left alone. Run the npm command again for a new fixture on each run.

Edit a UC string and choose **Live split** to see generated code beside the source. The split preview refreshes after a typing pause of 90 to 400 ms, adapting to validation time. During sustained typing the split limits the debounce to 420 ms. Rendering depends on compiler and UI load. With the split closed, diagnostics wait 400 ms. Opening the split or switching to the output tab starts a pending refresh immediately. **Generate** checks unsaved project sources before saving. Errors leave the edits in the editor and open Problems. Use **Save** to store an unfinished draft. After validation, Studio saves and checks the output plan for conflicts before writing generated code.

Use **Cancel check** during a version query or **Cancel validation** during a native code check. Rescanning or closing **Toolchains** requests cancellation of both types of checks. **Ctrl/Cmd+Q** also works inside Toolchains. Studio waits for outstanding checks before destroying the window. An ongoing compiler step may finish before the cancellation takes effect.

In an open project choose **Toolchains**, select a trusted interpreter or compiler and click **Validate generated code**. Studio includes unsaved UC buffers. Python and JavaScript check individual files. Rust checks the generated crate without linking it. The result applies to that snapshot and does not check hand-edited output files. Rerun after changing sources.

Open **Toolchains** from the top bar or command palette. Review the path before using **Check version**, which executes the selected program. Studio marks the active target and lists setup hints for missing or outdated tools. A version check does not install software or run your project. After changing PATH, restart Studio to inherit the new environment.

Write `///` above a UC function to document it. Hover over the function name, select its completion or press Ctrl/Cmd+Shift+Space inside the call to read the description. See [the assertion example](../../examples/assertions.uc).

After validation the active target determines UC symbol colors. Functions are blue, built-ins purple, parameters amber and immutable variables green. Declarations use heavier type and assignments have a dotted underline. Editing clears semantic marks until validation finishes. This works independently of the inferred type labels.

If another editor changes an open UC file, saving pauses for review. Studio combines independent lines and asks which version to use for competing changes. Edit the combined result, choose **Apply to editor**, then save again. Cancel leaves both versions intact. Earlier files in a multi-file save may already have been saved. A missing or unreadable file stops the save.

Choose **Diff** beside a live change to compare generated code side by side. Use **Previous change** and **Next change** to navigate. The left pane shows the saved plan, which may differ from an externally edited generated file.

For UC, press **Ctrl/Cmd+Shift+P** and choose **Compare with saved source**. **Restore change** replaces the numbered change in the current editor and closes the comparison. Undo with Ctrl/Cmd+Z. Auto Generate waits while the comparison is open and resumes on close if enabled.

The **Generation plan** panel compares unsaved generated code with the saved plan. Select an added or changed path to open its live preview. An absent path is missing from this preview and stays on disk. Save to refresh ownership and conflict information.

Press **Shift+Alt+F** or choose **Format document** to format the active UC source. Undo the whole change with Ctrl/Cmd+Z. Formatting follows the same preview, save and optional Auto Generate settings as typing.

Press **Ctrl/Cmd+period** on a UC line with missing punctuation or choose **Quick fix** from the command palette. Review the highlighted insertion and select it to edit the buffer. Escape cancels. Undo removes just that insertion. The usual Auto Generate setting still applies.

After validation, UC source displays inferred types next to unannotated variables and loop bindings. Choose **Hide type hints** or **Show type hints** in the command palette. Hints follow the selected target and never become part of the saved text.

Use F12 or Ctrl/Cmd-click on a generated `_uc_local_` name to jump to the UC parameter, variable or loop binding. The destination is the declaration, including when a nested block reuses an outer variable name.

In an output tab or Live split, Ctrl/Cmd-click a generated name such as `_uc_fn_10cdc8d4ac57cb30_main` to open its UC declaration. F12 on a generated name does the same. Elsewhere on a mapped line, including inside a string, F12 opens the UC statement that produced it.

Use **Shift+F12** or **Ctrl/Cmd+Shift-click** on a generated function call to visit its UC call site. The **Open UC statement** command also works from the output tab. Python, JavaScript and Rust previews support these jumps with unsaved edits. Runtime helper definitions and synthetic lines can have no corresponding UC statement. In UC source tabs Shift+F12 continues to find references.

In function-split projects, **Auto** in Live split follows the function at the UC cursor. Choose a specific output to keep it visible while editing other functions. Choose **Auto** again to resume following. Each target remembers its own selection while the project stays open.

**Preview generation** checks the current edits across all open UC files without saving them. If Live split is visible, the result stays beside your source. Otherwise the command opens the selected target. A pending Auto Generate action can still save and write files independently when enabled.

Open a UC source file and click **Live split** beside the language tabs. Choose a target in the top bar and, for split output, a file in the preview header. The read-only pane follows the first changed line. Click **×** to close it. Studio remembers the setting locally.

Edit a UC string and switch to the target tab. After a short typing pause, **Live preview · unsaved** shows the generated code. Compiler errors pause updates. **Generate** validates edits, saves changes, checks conflicts, writes the outputs and refreshes open previews. Auto Generate is optional.

Click or drag on the minimap to jump to a line. With the map focused, use Up and Down for single lines, Page Up and Page Down for 20 lines, or Home and End for the first and last lines. The command palette offers **Hide minimap** and **Show minimap**. Large files use a sampled overview.

Click the file path to return to the start, or click a function or control statement beside it to jump there. On a new UC line, press Ctrl+Space and choose a UC snippet. Try `fn main` at file level or `if else` inside a function. Tab and Shift+Tab move between fields. The `fn function` template edits the parameter and its return expression together.

In UC source, pause inside a function call to see its signature. The current parameter appears in bold. Ctrl/Cmd+Shift+Space requests the hint immediately and Escape hides it. If an imported name is ambiguous, no hint appears.

UC Studio is the first local desktop shell for the Unified Code compiler. It currently opens or creates a `uc.project`, edits UC source, shows compiler diagnostics, previews generated files without writing, and generates files after compiler and output-conflict checks.

## Editor shortcuts

Select **Recent** in the top bar or **Recent projects** in Commands. Filter by folder, name or target and press Enter to open the first matching project other than the current one. Pin up to five projects to keep them at the top. Studio keeps up to 20 entries locally. Choosing a project from this list restores available source and preview tabs and asks about unsaved edits before switching. **Remove** and **Clear unpinned** only change the list. The separate startup session, recovery data and files on disk are unaffected.

Press **Ctrl/Cmd+Shift+T** or choose **Reopen closed tab** in Commands. Studio remembers up to ten clean tabs for the current workspace. A source must still match its saved text to recover its selection, folds and undo history. Studio limits how much closed source text it keeps, so large files may reopen without history. A generated tab shows the current preview. This command cannot recover discarded edits.

To undo or redo a project rename, use the tab where you pressed **F2**. Keep the affected tabs open. If you edit a caller independently, undo that edit in its tab first, then retry the rename undo. Studio names the conflicting file and leaves the whole step pending. Reopen any clean closed tabs before retrying. If the file changed or its history expired, review your edits and use a new rename to reverse the change.

Undoing all changes or typing the saved content again clears **Unsaved**. If no other source has edits, Studio shows the saved preview and cancels pending automatic generation. Redo marks the file as edited again. Applying a merge or recovering a draft still requires review.

Press **Ctrl/Cmd+Q** in the editor or select **Quit UC Studio** from the command palette. Choose **Stay in UC Studio** to keep editing, **Save and quit** to save changed UC files, or **Discard and quit** to keep the versions on disk. Save and quit leaves generated code at the last build. Use **Generate** first if you need updated target files.

Generated Python, JavaScript (including split CommonJS files) and Rust previews use their own syntax highlighting and folding. Search, navigation and selection remain available. Edit the UC source to change generated code.

Use **Find** or Ctrl/Cmd+F to search the current tab. Enter and Shift+Enter move between matches. Use F3 and Shift+F3 from the editor, or Escape to close the panel. Enable **Match case**, **Whole word** or **Regex** as needed. Ctrl+H opens replacement in editable UC sources. A regex such as `item([0-9]+)` with replacement `value_$1` turns `item42` into `value_42`. Replace all affects only the active buffer and can be undone in one step. Save the file to persist edits.

Ctrl/Cmd+D selects the next occurrence. Ctrl/Cmd+Alt+G opens **Go to line**. Ctrl/Cmd+Shift+F searches included project files.

Use the gutter next to a UC block, multiline array or block comment to collapse it. The command palette offers **Toggle fold**, **Fold all** and **Unfold all**. Ctrl+Shift+[ and Ctrl+Shift+] fold and unfold the current region on Windows and Linux. On macOS use Cmd+Alt+[ and Cmd+Alt+].

Ctrl+Alt+Up or Down adds another cursor on Windows and Linux. Use Cmd+Alt+Up or Down on macOS. UC blocks and array literals indent by four spaces per level.

## Development

Requirements: Node.js 22.12 or newer, Rust 1.85 or newer, and the platform prerequisites listed in the [Tauri setup guide](https://v2.tauri.app/start/prerequisites/). On Windows, this includes Microsoft C++ Build Tools and WebView2; Linux requires the WebKitGTK development packages; macOS requires Xcode command-line tools.

From this directory:

```sh
npm ci
npm run tauri:dev
```

Run the frontend parser/highlighting regression tests with `npm test`. The UC grammar in `src/uc.grammar` is compiled automatically before tests, development, and production builds.

Run `node benchmarks/live-bookkeeping.js` from this directory to compare the previous and current cost of processing one live reply. The script uses a single diagnostic, an open source tab and a visible split. It measures grouping diagnostics, preparing display records and synchronizing output tabs. It excludes compilation, transfer, plan comparison and rendering. Use `npm run test:preview:windows` for the hidden WebView2 integration checks on Windows.

The Tauri dev hook builds the UC compiler for development and release-resource use, then starts Vite. Build the desktop executable without an installer with:

```sh
npm run tauri:build:app
```

The executable is written under `src-tauri/target/release`. Create platform installers with:

```sh
npm run tauri:build
```

### Windows x64 alpha packages

On Windows, run `./tests/hosted-install.ps1 -PackageDir target/packages/0.1.0` from this directory for a read-only check. It verifies checksums, MSI properties and actions, ZIP entries and the notice draft. Run `./tests/msi-layout.ps1 -Msi "target/packages/0.1.0/UC Studio_0.1.0_x64_en-US.msi"` to exercise the rejection cases. The manual Windows workflow builds, installs, repairs and removes the package on a disposable GitHub-hosted Windows runner separate from the editor tests. Installation mode is reserved for that job. The runner also builds a synthetic 0.0.99 MSI from the same source, upgrades it to the candidate and checks that Windows Installer refuses a downgrade. The fixture stays in the runner's temporary folder and is excluded from uploads. Leave `retain_packages` unchecked for validation. Enabling it makes the unsigned package pair available as a workflow artifact for seven days in the public repository and requires distribution approval. The workflow never creates a GitHub Release.

Both packages include the project's MIT license and a draft dependency inventory in `THIRD_PARTY_NOTICES.txt` next to Studio. Packaging runs the offline inventory check from `scripts/notices.mjs` against the installed Cargo and npm packages and compares the embedded copies with the repository file. Before refreshing the inventory, see [release readiness](../../RELEASE_READINESS.md) for supplemental records and outstanding review.

After packaging, run `./tests/portable.ps1` in PowerShell with Python 3.12 on PATH or pass `-Python` with its executable path. The Windows workflow checks the zipped compiler against the local release build before using it to discover tests, emit passing and failing Python cases and check Rust assertion location support. The test leaves its small sample project under `target/portable-check-*` for inspection.

On Windows x64 with PowerShell 7.1 or later, Node, Rust and the desktop build prerequisites, run `npm ci` and `npm run package:windows` here. Tauri needs network access to obtain WiX and the Microsoft offline WebView2 runtime. The script expects Tauri's WiX 3.14 tools in the local app data cache. It builds unsigned artifacts for local testing, extracts the MSI without installing it and checks the payloads before writing to `target/packages/0.1.0/`. A repeat build replaces that version's local package copies.

- **MSI** includes the x64 offline WebView2 runtime. Downgrades are disabled. Silent installation, repair and removal passed on a [disposable Windows runner](https://github.com/JekoDev/UCS/actions/runs/49466579966/job/152276393321). The [synthetic upgrade test](https://github.com/JekoDev/UCS/actions/runs/49471082285/job/152291345197) passed. Interactive installation, offline runtime setup and upgrades from real earlier releases need separate tests.
- **Portable ZIP** requires an existing WebView2 runtime. Extract the entire folder and run `uc-studio.exe`. Leave `compiler/uc.exe` beside it in its subdirectory. Settings, logs and recovery still use Windows app data. The ZIP does not isolate user data.
- **SHA256SUMS.txt** lists both artifact digests. Check downloaded copies with `Get-FileHash`. These checksums do not authenticate the publisher.

For a frontend-only production bundle, run `npm run build`. The app pins its JavaScript dependencies in `package-lock.json`; the Tauri crate pins direct Rust dependencies and commits its `Cargo.lock`.

GitHub Actions runs the compiler tests and release build, the Studio frontend production build and syntax check, and the Tauri backend tests on Windows, Linux, and macOS using the declared minimum toolchains. The first hosted matrix result is still pending. On Linux, CI installs the [Tauri v2 development prerequisites](https://v2.tauri.app/start/prerequisites/) before building.

## Project behavior

The native import wizard also recognizes [guarded dynamic indices](../../docs/migration-guide.md#variable-indices-and-offsets-from-the-end). Select the TypeScript file to review the reason for any skipped function.

During TypeScript migration, review [array length checks](../../docs/migration-guide.md#checked-array-access) in the source preview. A literal index needs a length check on the same variable or field path before the read.

Select a TypeScript file that imports [UC wire models](../../docs/typescript-models.md#import-a-typescript-consumer) to see the original UC model name beside the alias. Choose **Models + functions** to review supported consumers and any generated decimal conversion helper.

To recover model definitions, open the native import wizard on a folder containing a [versioned UC model export](../../docs/typescript-models.md#bring-models-back-into-uc). Select the `.d.ts` entry to review supported declarations or the reason the file stays native. Import creates a separate project.

Choose **TypeScript models…** in the generation plan to preview all saved UC models as a declaration file. Review internal models before sharing. Studio compares an existing file and only creates a new filename. See [field mappings](../../docs/typescript-models.md).

New Project lets you keep generation manual or save valid edits and regenerate after 0.5, 1, 2 or 3 seconds of inactivity. Live preview works in both modes. The toolbar can change this preference later on this device. Select **Initialize a local Git repository** to start with untracked files. Studio creates no commit or remote.

- Open or create a local UC project and edit its `.uc` source with CodeMirror.
- Choose the default target and optional additional Python, JavaScript, or Rust targets when creating a project. UC-PROJECT 5 keeps each backend's generated files in its own output directory.
- The explorer and generation plan come from the real project manifest and compiler output.
- Unsaved source edits receive debounced project-wide diagnostics from the shared `uc-core` compiler, with inline source highlights, target labels, keyboard-accessible Problems-panel entries, and click-to-source navigation. Multi-target projects are checked against every configured backend. The CLI `uc project sources --json` command supplies included paths, default and configured targets, and split mode without compiling source or writing files; excluded files stay outside the project compilation unit.
- The separate `uc mcp [uc.project]` CLI server exposes ten read-only tools to MCP hosts over stdio: `compiler.validate`, `file.inspect`, `function.create`, `function.delete`, `function.update`, `project.inspect`, `project.symbols`, `symbol.inspect`, `symbol.rename`, and `symbol.search`. Rename and function-addition, update, and removal proposals return compiler-validated edits without applying them. The server fixes project scope at startup and is not an AI panel or a write-capable Studio API. See the repository's [agent integration guide](../../AGENT_INTEGRATION_GUIDE.md).
- Preview calls `uc project plan --json --include-generated`; it does not write generated files or execute project code.
- Generate calls the fixed UC compiler executable with a fixed argument list. The Rust backend rechecks the plan and refuses source errors or output conflicts before invoking generation.
- Auto Generate is an opt-in, per-project setting. Studio keeps live diagnostics responsive and generates only after the selected 0.5, 1, 2, or 3 second quiet period and successful validation of all included sources and configured targets using unsaved buffers. Errors, ownership conflicts, and obsolete outputs that would be removed pause generation. Valid changes are saved before the compiler rechecks output ownership and generates files. Generated outputs whose bytes are unchanged are not replaced; when only source metadata changes, the output sidecar alone is refreshed.
- The Console is a structured panel with Studio, Workspace, Compiler, Build, and Generation channels; severity/channel filters; search; timestamped grouping; Auto Scroll; Copy; JSON Export; Clear; secret-pattern redaction; and clickable project UC paths with line/column positions. Entries are appended to `logs/uc-studio.jsonl` in the application configuration directory as JSON Lines; the current file is capped at 2 MiB and three rotated backups are retained. The backend redacts common secret patterns again before writing, and the latest 2,000 entries are restored at startup. Clear affects only the visible in-memory console; stored history remains on disk and loads again after restart. Crash-recovery reports and runtime/debug/test/agent/plugin/synchronization/reverse-output channels are not implemented yet.
- Source reads and writes are limited to normalized project-relative `.uc` paths; symlinked source files and workspace escapes are rejected. The editor caps an individual source file at 10 MiB.
- In recursive-source-root projects, the Explorer can create an empty `.uc` file at a project-relative path and create missing parent folders. Paths outside the source root, excluded paths, symlink directories, and existing-file replacement are rejected.
- In UC-PROJECT 1/2 single-source projects, **Rename file** moves the source within the project and updates only the `source=` manifest field. In recursive-source-root projects, it can also rename or move a source under the source root; the UC parser updates only matching import declarations and preserves other source text. Both modes reject unsafe paths and refresh the plan, while import syntax errors block recursive renames.
- In recursive-source-root projects, select an included source and use **Delete file** to remove it. Studio first saves dirty buffers and asks for confirmation while showing both the project-relative path and full disk path. The backend stages the file until the project plan refresh succeeds, rejects path escapes/symlinks and excluded files, and refuses deletion if another included source imports it or has syntax errors. Generated output status is refreshed afterward.
- Source files and generated previews appear in expandable folder trees. The active file is marked in the Explorer, and opening a file reveals its parent folders.
- Ctrl/Cmd+P opens a quick search across source files and generated previews; Up/Down changes the selection and Enter opens the selected item.
- Ctrl/Cmd+Shift+F searches included UC source files. Unsaved open buffers take precedence over disk contents. The default literal search ignores ASCII case and matches non-ASCII text exactly. **Match case** uses exact case. **Whole word** excludes matches next to an alphanumeric character or underscore. **Regex** searches one line at a time with Rust regex syntax and Unicode case folding unless case matching is enabled. For example, `Leaf[0-9]+` matches `Leaf42`. Regex results are non-overlapping. Empty matches are skipped. Lookaround and backreferences are unavailable.

  Search reports partial results after 500 matches or 128 MiB of included text. Regex search also stops at a line over 64 KiB, a match over 4 KiB or a three-second budget checked between lines and candidates. Changing the query or options clears the old results.
- Ctrl/Cmd+Shift+P opens a command palette with search and keyboard selection. It lists only actions available in the current project/editor state.
- File tabs close from their × affordance or with Delete while focused. Left/Right moves between tabs, and Home/End selects the first or last tab. Dirty sources show a path-specific Save, Discard, or Cancel prompt; closing the active tab selects an adjacent open tab.
- Opening another workspace or creating a project while sources are dirty lists the changed paths and requires Save, Discard, or Cancel. Failed project opens leave the current tabs intact.
- Closing UC Studio with dirty sources presents the same path-specific Save, Discard, or Stay prompt. A window-close request is deferred while an operation is in progress.
- CodeMirror becomes read-only while save, preview, generation, project open/create, or other busy operations are in flight, preventing edits from racing a save or workspace transition.
- UC Studio stores the last workspace path and up to 128 open source/preview tab references in its application configuration directory. Dirty buffers for included sources and the open text of confirmed missing files previously read while included are snapshotted in plaintext separately after a 750 ms quiet period and immediately before source saves, with limits of 128 files, 10 MiB per file, and 32 MiB per workspace. On startup, Studio offers an explicit restore or discard choice; restored text remains unsaved, and changed on-disk files are identified before restoration. It does not send project data to a service or load remote fonts or scripts.

The editor connects the local `uc lsp` process for import-aware project function completion, local-variable/keyword completion, function definition navigation (F12 or Ctrl/Cmd-click), hover, project-wide function references (Shift+F12), and compiler-checked function rename (F2). UC Studio supplies all included project sources, open editor buffers, and the selected target context to the LSP. The target picker defaults to the manifest's `target`; live diagnostics and proposed rename edits are checked against every configured backend. Function rename leaves each changed source buffer unsaved until the user saves it. Local-variable actions remain within one source file, and excluded files stay outside the project index. The Windows release app has rendered its embedded Welcome screen. Full project interaction and app-data persistence remain unverified because this sandbox denies writes to the app configuration directory; installer packaging has not completed in this environment. macOS/Linux builds and packaging remain unverified, and the app is not a release-ready IDE.

The Windows x64 executable, MSI and portable ZIP built locally. The WebView2 integration harness checks editing and persistence using a separate test build. NSIS packaging, offline installation and first launch on a clean end-user system remain open.

The Git dock supports local repository initialization, status, per-file staged/unstaged diffs, explicit Stage/Unstage, reviewed local commits, local branch create/switch and safe deletion, clean-worktree fast-forward merges, blame, annotated tags, and bounded stash actions. Git mutations require a reviewed local path or state snapshot and use fixed local Git arguments; remote branches and remote actions such as fetch or push are not available. The project root must be the Git repository root. Full interactive validation of these workflows remains open.

The external agent API is currently a separate CLI process, not an embedded UC Studio panel. It inspects the selected project, reads included UC sources, returns compiler diagnostics and typed symbols, supports symbol lookup by stable ID, and proposes compiler-validated semantic renames without writing source files.

The root workspace suite passes 188 tests, including cross-target array iteration and nested loop control, Float, Unicode scalar string-length, and string-indexing runtime cases, loop-binder LSP and agent renames, loop-aware function-split dependencies, reverse Float literal mapping, and deterministic formatting checks over 256 binary64 bit patterns (non-finite patterns are skipped), MCP discovery, and all ten tool calls. Rename coverage includes function, parameter, and local symbols, multiple sources, function-split layouts, multiple targets, nested scopes, no-op requests, edit bounds, invalid/conflicting proposals, and filesystem non-mutation. Function-addition coverage includes single-function parsing, all-target and function-split validation, conflict rejection, and filesystem non-mutation. Function-removal coverage includes exported declarations, multi-target function-split validation, referenced-function and entry-point rejection, and filesystem non-mutation. Function-update coverage includes all-target replacement, signature-conflict rejection, and filesystem non-mutation. The 56-test default UC Studio Tauri suite passes, including project-wizard multi-target/function-split/source-root scaffold creation, invalid-option rejection, and local source-history persistence, workspace/path validation, size rejection and retention. The frontend npm test, production bundle, and JavaScript syntax checks pass locally. Tauri coverage also includes Git status parsing, JSONL secret redaction, bounded rotation, and recent-history readback. `rustfmt` is not installed in the current Rust toolchain profile, so formatting could not be checked with Cargo.
