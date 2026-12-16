#!/usr/bin/env bash
# Build with the Windows MSVC Rust toolchain via WSL interop.
# No release, installation, production config, or printer access.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
if ! command -v powershell.exe >/dev/null || ! command -v wslpath >/dev/null; then
  echo "::error::Windows PowerShell interop is required on the WSL2 runner"
  exit 1
fi
win_temp=$(powershell.exe -NoProfile -NonInteractive -Command '[IO.Path]::GetTempPath()' | tr -d '\r\n')
temp_root=$(wslpath -u "$win_temp")
stage=$(mktemp -d "$temp_root/fujifilm-agent-ci.XXXXXXXX")
cleanup() {
  if [[ -n "$stage" && -d "$stage" && "$(basename "$stage")" == fujifilm-agent-ci.* ]]; then
    rm -rf -- "$stage"
  fi
}
trap cleanup EXIT
# Only committed files, never config.ini, credentials or production EXEs.
git archive HEAD | tar -x -C "$stage"
win_stage=$(wslpath -w "$stage")
export FUJIFILM_WIN_STAGE="$win_stage"
export FUJIFILM_BUILD_VERSION="${FUJIFILM_BUILD_VERSION:-0.1.0}"
export WSLENV="${WSLENV:+$WSLENV:}FUJIFILM_WIN_STAGE:FUJIFILM_BUILD_VERSION"
powershell.exe -NoProfile -NonInteractive -Command '
  $ErrorActionPreference="Stop"
  Set-Location -LiteralPath $env:FUJIFILM_WIN_STAGE
  $cargo=Get-Command cargo.exe -ErrorAction SilentlyContinue
  if ($null -eq $cargo) {
    $candidate=Join-Path $env:USERPROFILE ".cargo\bin\cargo.exe"
    if (-not (Test-Path -LiteralPath $candidate -PathType Leaf)) {
      throw "Windows Rust/MSVC toolchain missing: install on the runner Windows account"
    }
    $cargo=Get-Item -LiteralPath $candidate
  }
  $cargoPath=$cargo.Source
  if (-not $cargoPath) {$cargoPath=$cargo.FullName}
  $env:Path=(Split-Path -Parent $cargoPath)+";"+$env:Path
  # Ensure an inherited Linux Rust target directory cannot affect this build.
  $env:CARGO_TARGET_DIR=Join-Path (Get-Location).Path "target-native"
  & $cargoPath test --target x86_64-pc-windows-msvc --bin print-tray-rust --features agent-icon
  if ($LASTEXITCODE -ne 0) {throw "Windows Agent tests failed: $LASTEXITCODE"}
  & $cargoPath build --release --target x86_64-pc-windows-msvc --bin print-tray-rust --features agent-icon
  if ($LASTEXITCODE -ne 0) {throw "Windows Agent build failed: $LASTEXITCODE"}
'
source_exe="$stage/target-native/x86_64-pc-windows-msvc/release/print-tray-rust.exe"
[[ -s "$source_exe" ]] || { echo "::error::Agent EXE missing"; exit 1; }
out_dir="${RUNNER_TEMP:-/tmp}/fujifilm-agent-${GITHUB_RUN_ID:-local}-${GITHUB_RUN_ATTEMPT:-1}"
mkdir -p "$out_dir"
cp -- "$source_exe" "$out_dir/Print-Agent.exe"
# Check PE executable header and x86-64 architecture, then record checksum.
python3 - "$out_dir/Print-Agent.exe" <<'PY'
import struct,sys
with open(sys.argv[1],"rb") as f:
    h=f.read(64)
    assert len(h)==64 and h[:2]==b"MZ", "Not a Windows executable"
    f.seek(struct.unpack_from("<I",h,60)[0])
    assert f.read(6)==b"PE\0\0\x64\x86", "Not an x64 PE executable"
PY
sha256sum "$out_dir/Print-Agent.exe"
echo "Candidate (runner-local, not published): $out_dir/Print-Agent.exe"
