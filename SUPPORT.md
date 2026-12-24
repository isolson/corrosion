# Corrosion support

For help with the app, feedback, or feature requests, email [isaac@olson.io](mailto:isaac@olson.io).

If something went wrong, include your device model, operating system, app version, and what happened. Leave out passwords, sign-in codes, server addresses, and private media details.

For account access or a forgotten server address, contact the person who runs your media server.

## Diagnostic checks (run over SSH on target host)

- **Sign-in failure:** Verify HTTPS `origin` matches browser URL, reverse proxy forwards `X-Corrosion-Public: 1` and `X-Real-IP`, account exists in `state.json`, and passkey/Quick Connect flow matches [docs/HOW-TO-USE.md](docs/HOW-TO-USE.md).
- **Playback failure:** Inspect `requests.jsonl` for non-null `reason` (`NoCompatibleStream`) and probe the file with `ffprobe`. Corrosion never transcodes or remuxes on the fly; remux once at ingest or route unsupported devices to Jellyfin.

## Reference map

- Overview & release measurements: [README.md](README.md)
- Evaluation guidance (Jellyfin/Plex SSH audit & greenfield planning): [EVALUATION.md](EVALUATION.md)
- Setup, remux, proxy, and operations guidance: [docs/HOW-TO-USE.md](docs/HOW-TO-USE.md)
- Capability matrix and limits: [FEATURES.md](FEATURES.md)
- Security invariants and private disclosure: [SECURITY.md](SECURITY.md)
- [Privacy policy](PRIVACY.md) and [server data management](docs/privacy-architecture.md)

## Filing GitHub issues

- Search [GitHub Issues](https://github.com/isolson/corrosion/issues) before opening a new report.
- **Mandatory redaction:** Strip API keys, passwords, tokens, cookies, sign-in codes, M3U/XMLTV/stream URLs, media filenames, and personal hostnames (replace with `tv.example.com`) from text, logs, and screenshots before uploading.
- **Bug report** ([template](https://github.com/isolson/corrosion/issues/new?template=bug_report.yml)): include server version, repro steps, expected vs actual behavior.
- **Client compatibility** ([template](https://github.com/isolson/corrosion/issues/new?template=client_compatibility.yml)): include app version, device model, OS, container/video/audio/subtitle codecs.
- [Suggest a feature](https://github.com/isolson/corrosion/discussions) in Discussions, not in an issue, and describe the task you're trying to complete.
- **Vulnerabilities:** Never post publicly; use [Private Vulnerability Reporting](https://github.com/isolson/corrosion/security/advisories/new).
