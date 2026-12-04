# Fujifilm-print development instructions

- Read [docs/incident-memory.md](docs/incident-memory.md) before changing code. For each incident or near miss record the symptom, evidence, fix, regression tests, CI and real-device verification. Keep prior failures and unverified hypotheses visible.
- Coordinate the Worker protocol with maedandori/machine-control. Only reduce HTTP polling when the v2 heartbeat has been acknowledged; preserve HTTP fallback and older Worker compatibility.
- Treat WebSocket messages as wake hints. Only the single core loop claims jobs through the existing HTTP endpoint. Never retry physical printing after an ambiguous submission or lost acknowledgement. Check stop/restart between jobs.
- Preserve the two-EXE release, existing Rust ZIP/checksum names, config.ini, agent-id.txt, templates, and existing releases. Never upload or download GitHub Actions artifacts. Build and publish directly to GitHub Releases in the same job. Do not change billing or expose private tokens.
- Work on a dedicated branch, review the diff, pass Windows CI and PowerShell 5.1 parser checks before merging. Do not claim real printing or installed updater verification from CI alone. No production printing for tests.
- Do not mix Rust and C# update packages, bypass checksum checks or use arbitrary executable URLs. Retain compatibility and rollback options.
