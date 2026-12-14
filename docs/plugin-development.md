# Plugin development

There is no plugin loader or stable plugin SDK in the current prototype. Do not write executable plugins against internal Rust modules.

Before a plugin SDK is introduced, at least two built-in targets or adapters must establish a stable contract. The design must specify version compatibility, permission declarations, process isolation, dependency tracking, lifecycle, error reporting, audit data, and revocation. A manifest alone is not a security sandbox.

Potential future plugin categories are listed in [PLUGIN_SDK_SPEC.md](../PLUGIN_SDK_SPEC.md). Contributions that add a reviewed built-in target should follow [CONTRIBUTING.md](../CONTRIBUTING.md) and update capability tests.
