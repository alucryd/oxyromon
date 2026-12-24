# Building from source

The command-line tool has no special requirement beyond a C toolchain, which Zstandard needs:

```sh
cargo build --release
```

The web UI is a [Leptos](https://leptos.dev) app compiled to WebAssembly and embedded into the binary.
It needs the [Trunk](https://trunkrs.dev) bundler and the WebAssembly target:

```sh
rustup target add wasm32-unknown-unknown
cargo install --locked trunk
cargo build --release --features server
```

Set `SKIP_TRUNK=true` to reuse web assets you already built.

## Desktop app

The desktop app lives in `desktop/`.
It wraps the web UI in a [Tauri](https://tauri.app) window and starts a bundled `oxyromon server` behind it, so it shares the command-line tool's database and settings.
It needs everything the web UI needs, the Tauri CLI, and your platform's webview development packages.
On Linux, those are `webkit2gtk-4.1`, `gtk3`, `librsvg` and `libayatana-appindicator`.

```sh
cargo install --locked tauri-cli --version "^2"
cd desktop
cargo tauri build  # or `cargo tauri dev` while working on it
```

## Format crates

The repository also holds oxyROMon's format crates, under `crates/`.
Each is a library and a standalone command-line tool:

```sh
cargo build --release -p chd-rs -p gdi-rs -p nsz-rs -p ird-rs -p rvz-rs -p wbfs-rs -p wux-rs -p xdelta-rs -p xps-rs -p xso-rs
```

## Refresh the documentation's diagrams

The diagrams in this documentation are drawn by [Archify](https://github.com/tt-a1i/archify) from the JSON files in `docs/diagrams/`, and from the architecture overview below.
After editing one, run `./docs/diagrams.py` and commit the images it writes to `docs/src/diagrams/`.
It needs Python 3.9+, Node.js, Chromium and Archify.

## Refresh the architecture report

Run `./archify.py` from the repository root after pulling or committing an update.
Open `.archify/oxyromon/architecture.html` and select a component to explore its findings or **Atlas** to inspect dependencies.
Turn off **Code Analysis** to view the architecture on its own.

The script needs Python 3.9+, Git, Node.js, Rust, Chromium and Archify.
It looks for Archify at `~/.agents/skills/archify/bin/archify.mjs`.
Set `ARCHIFY_CLI` to the script's full path if installed elsewhere.

The diagnosis uses a clean local copy of `HEAD` with the server feature enabled.
The frontend and desktop have separate Cargo workspaces and reports in `.archify/oxyromon/analysis/`.
Keep generated reports private because they contain source excerpts.

Edit the diagram and analysis settings in `.archify/oxyromon/sources/`.
The script follows unchanged source passages when line numbers shift.
If a cited passage changes, it stops before replacing the main page.
Review the affected diagram, update its references and repository revision together, then rerun the script.
The script refreshes the diagnosis and renders the reviewed layout. New components and connections need to be added to the diagram by hand.

## Features

| Feature          | Description                                                  | Default |
| ---------------- | ------------------------------------------------------------ | ------- |
| `mcp`            | The MCP server over stdio                                    |         |
| `server`         | The web server and UI, which also serves MCP over HTTP      |         |
| `use-rustls`     | TLS through rustls                                           | ✔       |
| `use-native-tls` | TLS through the system's OpenSSL                             |         |

To use OpenSSL instead of rustls:

```sh
cargo build --release --no-default-features --features use-native-tls
```
