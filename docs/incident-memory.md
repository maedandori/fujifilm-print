# Fujifilm-print — Sổ lịch sử lỗi / 障害・再発防止記録

Persistent engineering memory. Read this file before changing production code. This is not the runtime log: the installed agent writes print-agent-rust.log locally. Record verified facts separately from hypotheses; never copy production tokens, private configuration, machine IDs or print records here. Dates use JST.

| ID | Issue | Status |
|---|---|---|
| FP-001 | GitHub Actions storage quota / release blocked | Prevention merged in #3; post-merge release verification pending |
| FP-002 | PowerShell 5.1 UTF-8 script parsing | Existing mitigation; verify on Windows |
| FP-003 | Duplicate printing after partial execution or lost status | Safety invariant; real-printer verification pending |
| FP-004 | WebSocket connected but repeated HTTP polling | v2 migration in progress |
| FP-005 | Private release token / Rust and C# update packages | Configuration and compatibility verification pending |

## FP-001 — Artifact quota (2026-12-04)
- Report: Actions storage reached quota across private repositories. Old workflow uploaded two EXEs via upload-artifact.
- Confirmed change: PR #3, merge 44a9a33eba197019eb6053fee3589ed28ef72db7; PR Windows CI run 47221351957 passed.
- Prevention: build and validate both EXEs, publish ZIP and SHA256 directly to Releases from the same job. Preserve rust-v tags, fp version labels, existing update asset names, config.ini, agent-id.txt and old Releases. Never upload/download Actions artifacts. No billing change.
- Post-merge release and installed updater verification remain pending.

## FP-002 — Windows PowerShell 5.1 encoding
- Existing engine regenerates embedded Excel export script with UTF-8 BOM. Installer/export scripts must pass Windows PowerShell 5.1 parser in CI.
- Preserve hidden child windows, Excel COM behavior and unique PDF file paths. Do not overwrite PDFs still in use.
- Real Excel 2013 and printer verification remains necessary; CI parser success is not proof of printing.

## FP-003 — Duplicate printing
- Risk: a later PDF chunk or status POST can fail after earlier pages were submitted. A retry can physically print duplicates.
- Invariants: claim jobs through the existing authoritative Worker/D1 endpoint; process one job at a time; WebSocket messages are wake hints, not authorization or job payloads. Do not automatically replay a claimed job or reprint on lost acknowledgement. Stop/restart only between jobs. Do not share agent-id.txt between concurrently running C# and Rust agents.
- Keep PDF and printer behavior, maximum page count, config and Sumatra SHA256 verification unchanged. Do not test against production printers without explicit approval.

## FP-004 — WebSocket migration (2026-12-04)
- Confirmed in main: socket wakes the agent on messages, but engine still polls jobs every PollSeconds, sends HTTP heartbeat every 60 seconds, checks config/PDF commands every 15 seconds and update command every 30 seconds.
- Related: Machine-Control PR #127, merge 51eb5536dc109cc4f8b0a986d82cffddb6460c90. Worker v2 requires explicit X-Print-Protocol: 2 and acknowledges validated heartbeat. Legacy notifications remain compatible; production deploy verification pending.
- Prevent regression: only reduce HTTP polling after protocol v2 AND successful heartbeat acknowledgement; restore old HTTP cadence on failure, missing acknowledgement or disconnect. Use bounded/coalesced wake signals, reconnect backoff, immediate reconciliation on reconnect, periodic safety scans, and a single serial job consumer.
- Old draft PR #1 is reference only, not safe to merge wholesale: it also changes Settings/tray restart behavior and enables readiness on negotiation alone. Keep migration scoped to socket/engine.
- Preserve Rust platform identity in heartbeat. Never mark v2 production-ready from a code commit alone; require CI and real Windows network/fallback checks. Keep HTTP claims, results and package downloads. Measure HTTP, WebSocket and D1 usage separately.

## FP-005 — Release token and update package separation
- User reported missing GITHUB_PRINT_RELEASE_TOKEN warning in Machine-Control. Secret name was subsequently confirmed present, but access permissions/runtime behavior were not verified. Do not claim token works merely because it exists.
- Rust and C# have different release assets. Never install a C# update into Rust or use a user-supplied executable URL. Preserve SHA256 verification and safe staging after job completion.
- Rust-specific Admin update command remains separate work; existing auto-update path and update labels must be retained. Do not expose any GitHub token in logs or clients.

## New incident template
- ID/date JST, affected version, symptom, severity/status.
- Reproduction and evidence; confirmed cause versus hypothesis.
- Fix/PR/commit, compatibility and rollback.
- Regression test, CI/build/release evidence, installed-device verification.
- Prevention rule and remaining work. Append updates; never erase failed attempts or mark fixed without evidence.

### FP-004 implementation update
- Rust v2 socket and core on the dedicated branch: opt-in handshake, first acknowledgement gate, 60s heartbeat, 15s acknowledgement deadline, bounded coalesced wake hints, 5–60s reconnect backoff. Healthy v2 safety scans: jobs 120s, admin commands 300s. HTTP fallback retains configured PollSeconds and prior heartbeat/admin intervals. PDF tool status continues over HTTP every 60s. Unit tests cover acknowledgement gating and wake coalescing; Windows CI and end-to-end production verification pending. No new protocol for Rust remote update yet.

### FP-005 follow-up (2026-12-04 JST)
- Confirmed updater was using unauthenticated direct GitHub requests, which cannot retrieve private releases. Machine-Control PR #128 adds a dedicated Rust proxy; new client prefers it using its existing AgentToken. Validate version/size/SHA-256 before stopping Core, disable redirect forwarding of credentials, preserve two-EXE extraction and existing installer. Fall back to old public release lookup only for missing local API configuration or a 404 from an older Worker; no fallback on authorization or integrity failure. Added parser/URL unit tests. CI, Worker token scope and real Windows update verification pending. Existing installations may require a one-time manual upgrade if direct private downloads fail. Rust remote admin update command remains separate.

### FP-006 (2026-12-04 JST) — prepare update before draining print Core
- Previous updater drained Core before ZIP extraction and installer Settings preflight, so invalid archive or open Settings could interrupt printing service despite no installed update. Move full staging before installer launch; installer waits for updater exit and closed Settings before requesting a graceful between-job stop. Do not overwrite an operator stop flag; cleanup owns only its unique stop request. Recover the original tray after an installer failure following a confirmed Core drain. Windows CI and real-device verification pending. Remote command protocol, concurrent updater locking and power-loss recovery remain separate work; no production jobs or real updates triggered.
- FP-006 locking follow-up: preparation and installation have separate exclusive Windows file handles in the application directory; the updater retains preparation until the installer acquires its handle and acknowledges its unique staging folder, then commits the handoff. Installer waits for updater exit and committed handoff before draining. Lock files intentionally remain, handles release on process termination; no stale PID lock cleanup. Unit test covers preparation contention, installer contention and lock release. Existing pre-fix installed versions do not honor new locks; new remote command integration still pending. CI and real Windows verification pending.

### FP-007 — Rust Admin command client (2026-12-04 JST)
- Reuse existing UPDATE WebSocket wake and HTTP safety scan in Core; launch a separate remote updater with tray PID rather than block print loop. No C# command polling by Rust. Remote command fetch uses configured HTTPS Worker, existing agent identity/token and no redirects. Under existing preparation/install locks, validate exact requested version, checksum and two-file staging; claim only after preparation and require successful acknowledgement before installer launch. Remote commands never use public fallback. If an applying command is still outstanding when both local locks are idle and the running binary is older, explicitly report interrupted failure; otherwise wait for version heartbeat. Explicit Admin updates are distinct from automatic release checks. CI and installed device verification pending; existing installers must be upgraded before remote capability is available. No real production update commands sent.

### FP-008 (2026-12-04 JST) — bounded Print Agent operational log
- User reported the local Print Agent log nearing 1 MB. Confirmed production::log appended without rotation. Rotate print-agent-rust.log at 1 MiB, retain three exact numbered archives, bound individual UTF-8 entries. Exclusive Windows file handle protects concurrent writers across tray/Core processes and socket threads. If rotation fails (for example a viewer locks a log), do not append beyond the limit; report to stderr, retry naturally on the next log event. An existing oversized log is preserved in its first backup until normal rotation ages it out. No changes to printer jobs, heartbeat, network, config, or the separate updater log. Unit tests for retention, UTF-8 truncation, preserving existing logs and unrelated config; CI and installed Windows verification pending.
- Combined release follow-up: integrate log rotation and remote command client on one commit before publishing; rerun Windows CI. No intermediate release or production print/update commands.

### FP-009 (2026-12-10 JST) — PDF accumulation and updater log retention
- Operator requested cleanup for all agents, explicitly including Fujifilm Print PDFs. Confirmed exporter uses unique print-UUID-v4.pdf names in configured output directory and previously retained every PDF. Core now runs age-based cleanup between jobs at startup and every 24h; seven-day default, exact generated namespace plus PDF header, regular-file and reparse-point checks, Windows share-mode guard; skip locked or unrelated files. PDF-only mode is included per request. Keep configuration, templates, job state, identity, updater recovery backups and arbitrary files. Updater Rust and PowerShell share log rotation lock; seven-day archive expiry. Regression tests simulate clock advancement and locked PDFs without sending print jobs. Real Windows spooler and installed updater verification pending.

### FP-010 — Native PDF template/numbering and fail-closed migration (2026-12-26 JST)
- Audit: production Excel COM renderer has four dynamic cell arrays (8 labels per A4). It applies cells after cards. Existing Rust planner assigns one cut-stack sequence across chunks and copies, and marks only the highest label (完). Preserve these semantics, default Excel, same claim/report, shared submission and no retries/fallback after ambiguous printing.
- Native PDF is opt-in and hash-bound to the measured one-page blank original. A mismatching mapping, unknown cell, missing font glyph or unfit text must fail before printing; do not infer layout without the real template. Synthetic font/geometry tests are not visual or printer parity. Real original and comparison PDF requested; no production update, release or print authorized.

- First PR #14 Windows CI 51849786311 failed compilation E0599: lopdf 0.48.0 create/add object functions return ObjectId tuples, not Result. Fixed direct return types and bounded input object-ID headroom before output generation; rerun all existing tests. Do not change library versions merely to hide API incompatibility. Added optional existing licensed Windows Japanese-font test and synthetic timing output. Actual paid/Office-free environment and print not verified.
