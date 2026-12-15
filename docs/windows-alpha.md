# UC Studio 0.1.0 Windows x64 alpha · draft notes

The source is available under the [MIT license](../LICENSE). These notes describe the current test candidate. Distribution of the unsigned Windows packages is pending review.

## Try a project

1. Extract the entire portable ZIP to a writable folder on a Windows x64 machine with WebView2. Keep `compiler/uc.exe` in its subfolder. The MSI alternative includes the offline WebView2 runtime and installs machine-wide.
2. Launch `uc-studio.exe`, choose **New Project** and select an empty destination for a sample project. Leave generation manual for the first run.
3. Edit the text inside `print("Hello from UC")`. Check the live preview, then select **Generate** to write the files. Switch between configured targets to compare Python, JavaScript and Rust.
4. Save, close and reopen the project. Verify that your UC source and the expected generated files are still present.

A Python interpreter, Node.js or a Rust toolchain is required to run the corresponding output. The compiler does not execute generated code. For a CLI-only check, open PowerShell in the extracted folder and use a new project name.

```powershell
.\compiler\uc.exe project init sample --target python --source-root src
.\compiler\uc.exe project build sample/uc.project
Get-Content .\sample\build\main.py
```

## What to explore

- Use the [catalog tutorial](../examples/catalog/README.md) to try local Flask or FastAPI routes and SQLite storage.
- Share [TypeScript model declarations](typescript-models.md) with a frontend. The [migration wizard](migration-guide.md) can recover versioned declarations and a subset of typed functions into a separate project.
- Review generated edits before applying a supported [reverse import](../README.md#reverse-edits-in-a-source-root-project). Keep a backup of important work.

## Verification

The [Windows candidate run](https://github.com/JekoDev/UCS/actions/runs/49468954116) on commit `6fc43f2` passed silent installation, compiler generation, repair and removal on a disposable runner. A separate WebView2 test build exercised live previews, saving, recovery and exit. The [source CI matrix](https://github.com/JekoDev/UCS/actions/runs/49468937273) passed on Windows, Ubuntu and macOS. A [separate Windows test](https://github.com/JekoDev/UCS/actions/runs/49471082285/job/152291345197) upgraded a synthetic 0.0.99 installation to 0.1.0, rejected a downgrade and preserved test data through removal. Both packages used the same application source. These runs do not certify a signed release or an offline upgrade.

## Limits to consider before testing

- This candidate is unsigned. Use a disposable test environment. A matching SHA-256 digest checks file integrity but cannot establish publisher identity.
- The portable app stores settings, logs and recovery data in Windows app data. Moving or removing the extracted folder leaves that data in place.
- Migration and reverse import cover selected constructs. Review any skipped files, unresolved calls and conflicts. The Python debugger is experimental.
- Test the web starters locally with synthetic data. They have no built-in authentication.
- Offline installation, upgrades from an earlier version and automatic updates have no release guarantee. See the [verification checklist](../RELEASE_READINESS.md) for current evidence.

For a reproducible issue, include the commit or build identifier, Windows version, selected target and a minimal example. Remove personal data and secrets. Keep potentially sensitive security details out of public issues.
