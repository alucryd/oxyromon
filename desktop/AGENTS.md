# Desktop Shell — Notes for `desktop/`

These add to the root `AGENTS.md`.

## Desktop Troubleshooting

The Tauri shell in `desktop/` spawns the bundled `oxyromon server` as a sidecar
and points its window at it; it adds no IPC and needs no change to `server.rs`.

- **Blank window on Linux:** try `WEBKIT_DISABLE_DMABUF_RENDERER=1`.
- **"failed to locate the bundled oxyromon binary":** run
  `sh desktop/scripts/stage-sidecar.sh` (from the repo root).
- **`failed to run linuxdeploy`:** build with `NO_STRIP=true`, as `desktop.sh`
  does.
- **Server fails to start:** its output is on the desktop app's stderr,
  prefixed with `[oxyromon]`.
