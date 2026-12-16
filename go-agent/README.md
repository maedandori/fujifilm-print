# Go print planner — dry run only

Experimental isolated module. Does not claim production jobs, contact Machine-Control, run Excel, print, or update the Rust agent. No replacement of the current two-EXE package.

The planner preserves eight labels per sheet, the startNumber setting, partial sheets, and continuous sheet numbering across chunks and copies.

From this directory:

    GOTOOLCHAIN=local GOPROXY=off go test -v ./...
    CGO_ENABLED=0 GOOS=windows GOARCH=amd64 go build -trimpath -ldflags="-s -w" -o Print-Planner-Go.exe .
    go run . -job ../sample-job.json

Use a supported Go compiler for any eventual production build. The module's minimum language version is not a security support promise. Local Linux test with Go 1.23.2: four tests passed, Windows amd64 cross-build succeeded, 2,050,560 bytes, 9.909 s elapsed (one run; not comparable to full Rust build).

Next milestones: exact API and validation parity, embedded approved PowerShell/PDF pipeline, job claim/ack and WebSocket recovery, config compatibility, Windows tray, update safety, actual Windows/PDF/print verification. Do not merge or publish as a production agent.
