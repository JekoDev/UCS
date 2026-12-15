# Set up UC on your machine

Use the [copyable agent request](../README.md#lass-deinen-agenten-uc-einrichten) or follow these steps yourself. The helper builds from the checkout. It leaves PATH, global packages, Git configuration and model settings alone.

## 1. Identify the host

Check OS, CPU architecture, shell, free space and existing tools. Use a native shell on the system where the app should run. Record the OS and architecture with PowerShell’s `[System.Runtime.InteropServices.RuntimeInformation]::OSDescription` and `[System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture` or with `uname -sm` on Unix. Check `rustc -Vv`, `cargo --version` and, for Studio, `node --version` and `npm --version`. A WSL build produces Linux binaries. Run Windows setup from Windows for a Windows app.

- **CLI** needs Rust and Cargo 1.85+ with a native linker. The setup helper uses standard Python 3 (tested with 3.12). The built executable can run UC without Python.
- **Studio** also needs Node.js 24 with npm and [Tauri desktop prerequisites](https://v2.tauri.app/start/prerequisites/). Match packages to the host. Use the user's approved package manager and obtain permission for privileged or machine-wide changes.
- **Windows** uses the MSVC Rust toolchain, Visual Studio Build Tools with Desktop development with C++ and Windows SDK, and WebView2 for Studio. Reopen the shell if newly installed tools are missing.
- **macOS** uses Xcode Command Line Tools. Check with `xcode-select -p`. Use a native Rust host for Apple Silicon or Intel.
- **Linux** needs a C toolchain. For Studio on Ubuntu see the [CI package list](../.github/workflows/ci.yml) including WebKitGTK 4.1 development files. For other distributions match those libraries to the distribution's packages.
- **Other hosts** may try the CLI with native Rust tooling. Report missing target or desktop support explicitly. Do not claim a working GUI from a CLI check.

## 2. Build in a fresh checkout

Clone `https://github.com/JekoDev/UCS.git` into an unused directory or extract the source ZIP. Review the build scripts before running them. Open the root containing Cargo.toml. Cargo and npm may download dependencies and execute build scripts. Keep the default Cargo output directory for Studio because its desktop resources use the workspace release path.

| Task | Windows PowerShell | macOS / Linux |
| --- | --- | --- |
| CLI only | `py -3 scripts/setup-uc.py` | `python3 scripts/setup-uc.py` |
| CLI and Studio | `py -3 scripts/setup-uc.py --studio` | `python3 scripts/setup-uc.py --studio` |
| Run an example | `.\target\release\uc.exe run examples\hello.uc` | `./target/release/uc run examples/hello.uc` |

If the Python launcher is missing, use the installed Python 3 executable. Without Python, run `cargo build --locked --release -p uc` and check the release executable manually. No global installation is needed.

The helper builds the locked CLI and uses Cargo's reported executable path. It checks the version, checks a temporary copy of the bundled example and verifies two lines of `Hello, LeafyPaw` with no generated files. Use the printed absolute path if the output directory differs. Quote paths containing spaces. In PowerShell, invoke a quoted executable with `&`.

## 3. Start Studio

The optional Studio step runs `npm ci`, frontend tests and a native build without an installer. It stops before replacing an existing node_modules directory. For an existing working installation, run `npm test` and `npm run tauri:build:app -- --ci` from apps/uc-studio with compatible dependencies. Report the native build path printed by Tauri. Keep the checkout and compiler together.

For interactive development run `npm run tauri:dev` in apps/uc-studio. This starts the local development server and opens Studio. Use `npm.cmd` on Windows if PowerShell blocks npm.ps1. On headless systems report build status separately from launch verification.

Report the host, checkout revision if available, tool versions, verified executable path, exact launch commands and any failures. A compiler build alone does not establish that the desktop app works. No signing, package publishing or model setup is part of this flow.
