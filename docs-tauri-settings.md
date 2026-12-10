# Print Settings Tauri / 更新

Print Settings continues to ship as `Print-Settings.exe` next to
`Print-Agent.exe`, with the same `config.ini`, `agent-id.txt`, Excel template,
printer configuration and two-EXE update package. No database, endpoint,
print scheduling, updater URL, checksum algorithm or workstations are
changed by building this branch.

The Tauri window embeds local assets and uses Microsoft WebView2 on Windows.
If initialization returns an error, the same EXE falls back to the existing
native Settings. Start `Print-Settings.exe --native` to use the old UI
explicitly. The native screen remains available for printer settings and
shows update progress; its manual update is still available via the tray.

## Using the update button

1. Start Print Agent (tray) in the same directory. Launch Settings from the
   tray or directly and save any edits before checking for an update.
2. Select **Kiểm tra và cập nhật / 更新確認**, then confirm the check and download.
3. If a newer package is available, the installed Agent updater checks the
   SHA-256 and stages the existing immutable two-EXE package. Settings only
   offers **Đóng Settings để cài đặt / 閉じて更新** after a verified installer
   handoff. The installer waits for Settings to close before requesting the
   Core to stop after the active print. It cannot force that job to stop.
4. Reopen Settings after installation and check the `fp` version/status.
   For machines already on a legacy release, use the existing tray update
   (or the published verified package per local rollout procedure) for this
   first upgrade; the new button is available only after installing it.

## Verification and rollout

The Windows PR workflow builds both executables, launches the packaged
Settings in a no-update smoke mode and requires the actual WebView to call
the Rust bridge. The separate UI tests mock the bridge/network: initial
settings, old printer mode, dirty configuration, user cancellation, staging
and busy/current states. They do not send test jobs or modify live machines.

Keep the PR draft until exact-head Windows CI is green, then obtain rollout
approval: pushes to main use the normal pipeline, which publishes a higher
`fp` version as latest and may offer it to auto-update-enabled agents. No
factory PC was used for this PR test. Verify one designated Windows PC with
WebView2 first once authorized: confirm existing printer and template,
validate connection (no job), then verify update staging with an approved
test release. Do not enable a different updater.

## Rollback plan

- Stable source: `dd46e2ce9f55c4483e18ce135a4b6f21af94d571`. Current
  known legacy distribution: `rust-v0.5.103`; keep that release and its
  assets intact.
- Before release: close the draft or revert the one PR on a branch derived
  from current main. Test both legacy executables, PowerShell installer
  parsing and the exact ZIP/checksum. Leave config, agent IDs and templates
  untouched. For an immediate UI issue with an installed package, the
  `--native` startup option bypasses the Tauri window.
- After release: obtain approval, revert the PR from current main and run
  the standard pipeline to publish a **higher** corrective `fp` with the
  native Settings. The updater intentionally rejects a downgrade; do not
  change or delete already published versions. Verify the new tag is greater
  than the problematic one, its two-package contents and SHA-256, then verify
  the Settings version and Agent heartbeat on an approved canary before
  broader rollout. Reverting source alone does not change installed PCs.
