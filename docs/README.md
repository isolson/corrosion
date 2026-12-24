# Corrosion documentation

Start with the guide that matches what you need to do.

## Accomplish a task (How-to guides)

- [Deployment, audit, and migration guide](HOW-TO-USE.md) — audit a Jellyfin library or media codecs, remux files once at ingest, set up zero-open-port LAN HTTPS, and run beside Jellyfin.
- [Contribute a focused fix](../CONTRIBUTING.md) — outside contribution policy, PR format, module boundaries, and offline verification matrix.
- [Apple client build and test guide](../clients/apple/README.md) — build and test tvOS, iOS, iPadOS, and macOS (including Mac Couch Mode; see [App Store notes](../clients/apple/app-store.md)).
- [Android TV client build and test guide](../clients/android-tv/README.md) — build, unit-test, and sideload the Compose/Media3 APK.
- [Client end-to-end harness](../clients/e2e/README.md) — run real-server E2E suites and the headless Android TV emulator smoke test.
- [Web UI evaluation harness](../tests/ui-eval/README.md) — score `web/` against the Apple TV fidelity and Connect-hub rubrics.

## Look up details (Reference)

- [Configuration, CLI, routes, and limits reference](REFERENCE.md) — strict `server.json` and `genres.json` schemas (including `apple_app_ids` and `android_apps`), CLI commands, exact Web UI labels, operator HTTP routes, and verified runtime limits.
- [Features and limits](../FEATURES.md) — capability matrix, Cargo feature islands, and explicit non-goals.
- [Native clients specification](native-clients.md) — cross-platform sign-in, credential storage, catalog queries, playback, and Live TV behavior.
- [Web UI fidelity specification](apple-tv-ui-spec.md) — design tokens, screen contracts, motion physics, selector hooks, and evaluation rubric.

## Project policies and outcomes

- [Outcomes and acceptance criteria](../OUTCOMES.md) — product outcomes, hard constraints, and automated verification scope.
- [Security policy](../SECURITY.md) — private vulnerability reporting and server-enforced security guarantees.
- [Privacy policy](../PRIVACY.md) — self-hosted data handling, device sync/backups, and data removal steps.
- [Support](../SUPPORT.md) — issue templates, Discussions routing, and secret-redaction rules.
- [Agent rules](../AGENTS.md) — safety, required checks, and documentation rules for coding agents (`CLAUDE.md` links here).
