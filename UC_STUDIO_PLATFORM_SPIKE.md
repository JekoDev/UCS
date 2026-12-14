# UC Studio platform spike

**Date:** 4 December 2026  
**Status:** architecture choice for a functional prototype; runtime benchmark and cross-platform validation are still open.

## Decision under evaluation

Build the first UC Studio shell with Tauri 2, CodeMirror 6, Vite, and small ES modules. Keep compiler and filesystem work in Rust commands that call the existing project CLI through a fixed executable path and argument list. Do not expose a general shell command to the UI. The UI uses compiler diagnostics and project-plan output as its source of truth.

This choice fits the PRD's local-first and resource-conscious goals and reuses the Rust compiler. Tauri renders through the operating system webview and does not bundle a browser runtime. The tradeoff is that development has native prerequisites on each platform and the webview differs by OS: WebView2 on Windows, WKWebView on macOS, and WebKitGTK on Linux. Those are release and test requirements, not an assumption of identical rendering. [Tauri architecture](https://v2.tauri.app/concept/architecture/), [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/), [Tauri webview versions](https://v2.tauri.app/reference/webview-versions/).

CodeMirror 6 uses a modular editor state and extension model. It leaves UC Studio responsible for assembling the language behavior, key bindings, diagnostics, completion, search, and accessibility details the product needs. [CodeMirror system guide](https://codemirror.net/docs/guide/).

## Comparison

| Area | Tauri 2 + CodeMirror 6 | Electron + Monaco |
|---|---|---|
| Runtime | Rust app with system webview; smaller app payload, but webview versions vary by OS | Chromium and Node.js ship with the application; more consistent rendering baseline and larger payload |
| Compiler integration | Rust backend invokes the fixed `uc` CLI executable with argument arrays | Requires a Node/native bridge or a separate compiler process |
| Editor | Modular; UC Studio assembles the needed editor features | VS Code editor core with a broader built-in editing surface; it does not host the VS Code extension system |
| Platform work | Install and validate native prerequisites and each OS webview; Windows offline runtime installation adds about 127 MB | Cross-platform packaging and platform signing; renderer is bundled |
| Resource direction | Preferred for the PRD's resource-conscious goal | Candidate if WebView differences block required editor behavior |
| Evidence still needed | Startup, idle/editor memory, keyboard/screen-reader checks, and packaging on Windows, macOS, Linux | Same measurements for a runnable comparison |

Electron's official overview confirms it embeds Chromium and Node.js for Windows, macOS, and Linux. Monaco's README describes it as VS Code's browser editor core and explicitly says VS Code extensions do not run in Monaco. [Electron overview](https://www.electronjs.org/docs/latest), [Monaco README and FAQ](https://github.com/microsoft/monaco-editor).

## Prototype boundary

The initial shell implements project open/create, a project explorer, UC and generated-file tabs sourced from the real project plan, one CodeMirror editor, compiler diagnostics, a no-write generation preview, build logs, and persisted recent-workspace/tab state. On restart it restores tabs that remain in the project plan; it stores dirty paths for a warning, but does not store unsaved buffer text. It does not show controls for docking, AI, Git, debugging, UML editing, or a terminal. Opening a project does not execute its scripts. Generation invokes only the UC compiler, after compiler errors and output conflicts have been checked.

Unsaved buffers now receive debounced project-wide diagnostics through shared `uc-core` APIs, with inline editor marks and Problems-panel entries. `uc project sources --json` supplies the exact selected input set, target, and split mode without compiling or writing. The Studio does not implement a second type checker or file planner. The local `uc lsp` process indexes included project sources and open editor buffers for cross-file function definition, hover, references, and compiler-checked rename; local-variable operations remain within one source file. Function rename leaves grouped edits unsaved in their source buffers. File operations are rooted at an explicitly opened workspace and reject source path traversal and symlink escapes.

## Implementation evidence (4 December 2026)

The frontend production bundle builds with pinned Vite dependencies. The latest UC workspace suite passes 105 tests, and the Tauri backend suite passes 20 tests, including persisted session-state validation, single-source manifest rename rollback, recursive source rename/import rollback and syntax-error refusal, reference-guarded source deletion and rollback, project-wide LSP synchronization, and new-source path validation. MSI packaging failed when the environment could not launch WiX `light.exe`; NSIS packaging failed with access denied after downloading NSIS. The app has not been visually launch-tested. The Windows configuration now selects Tauri's offline WebView2 installer; [Tauri estimates](https://v2.tauri.app/distribute/windows-installer/#offline-installer) an approximately 127 MB installer-size increase, and that mode has not yet been packaged here. macOS/Linux builds, accessibility checks, startup, memory, editor latency, and cross-platform behavior remain unmeasured. Building the earlier executable succeeded even though `cl.exe` and `msbuild.exe` were not discoverable; their absence was not the blocker in that run. A type-check or executable build is not evidence of runtime performance or cross-platform acceptance.

## Measurement plan and current status

| Check | Windows | macOS | Linux |
|---|---|---|---|
| Development build and packaged launch | Release launch rendered Welcome; project workflow/app-data and installer unverified | Not measured | Not measured |
| Cold startup, 5-run median | Not measured | Not measured | Not measured |
| Idle and 10k-line editor memory | Not measured | Not measured | Not measured |
| Open, edit, diagnostics latency | Not measured | Not measured | Not measured |
| Keyboard-only and screen-reader pass | Not measured | Not measured | Not measured |
| Webview/editor visual and input differences | Not measured | Not measured | Not measured |

This document records a stack decision for the prototype, not a completed benchmark. Keep the choice provisional until a small app is measured on all three platforms. Reconsider Monaco/Electron if CodeMirror requires excessive custom work or a required editor feature behaves inconsistently across system webviews. Do not make runtime-size or memory claims without measurements from packaged builds.

## 10 December 2026 follow-up

The release-mode Windows UC Studio binary opened and rendered its embedded Welcome screen. This confirms UI startup only; a full project workflow and app-data persistence were not verified. The sandbox denied a write to the app configuration directory with OS error 5, and the Vite loopback run was denied by the Windows socket policy. Installer packaging tools also could not execute in this environment.
