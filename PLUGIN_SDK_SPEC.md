# Plugin SDK

Status: planned only. The current compiler has no plugin loader or extension API.

Potential future extension points include target emitters, reverse parsers, framework adapters, formatters, build adapters, IDE panels, and AI tools. Establish contracts only after multiple built-in targets/adapters demonstrate which interfaces are stable.

Each future plugin needs a manifest, version compatibility, declared capabilities/dependencies, permissions, entry points, documentation, tests, and a removal/revocation process. An in-process manifest does not sandbox code. Do not load community plugins until process isolation, filesystem/network permissions, supply-chain review, and trust UX are designed.
