# Write a UC linter

Run these commands beside a saved uc.project with the UC compiler on PATH.

```sh
uc plugin init team-lint
uc plugin test team-lint.ucplugin.json
uc plugin lint team-lint.ucplugin.json
```

The generator creates a new file without overwriting an existing one. The example flags functions beginning with tmp. Change the prefix to draft and rename tmpWork to draftWork in both the positive fixture and its expected warning. Test again. A mismatch fails before the compiler reads the project.

To fail a CI job on warnings, run `uc plugin lint team-lint.ucplugin.json uc.project --deny-warnings`. Both test and lint accept a single dash in place of the package path to read standard input. Test prints the validated manifest. See the [API contract](../PLUGIN_SDK_SPEC.md) for all rule kinds and output fields.

## Studio

Open a project and choose **Linter extensions…** from the command palette or project plan. Open the JSON file or paste it. Select **Test extension**, review the description and documentation, then **Install**. Save your sources and select **Check saved project**. Select a warning to open its source location.

Studio stores up to eight packages in the local profile across projects. Disable a package to stop manual checks. To replace one, remove it, confirm removal, then test and install the new version. Keep the original file for sharing and backup. Removing the profile copy leaves that file intact. No check runs automatically on open, save or build.
