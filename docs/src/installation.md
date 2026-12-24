# Installation

| Platform        | Install with                                                                                   |
| --------------- | ---------------------------------------------------------------------------------------------- |
| macOS, Linux    | `brew install alucryd/tap/oxyromon`                                                             |
| Windows         | `winget install alucryd.oxyromon`                                                               |
| Windows         | `scoop bucket add alucryd https://github.com/alucryd/homebrew-tap`, then `scoop install oxyromon` |
| Arch Linux      | `pacman -S oxyromon`, from the [official repositories](https://archlinux.org/packages/extra/x86_64/oxyromon/) |
| Docker          | [`alucryd/oxyromon`](https://hub.docker.com/r/alucryd/oxyromon)                                 |
| Rust toolchain  | `cargo install oxyromon`, the command-line tool only                                           |

Binaries for Linux, macOS and Windows are also on the [release page](https://github.com/alucryd/oxyromon/releases), along with the desktop app.
Each archive holds a single executable: put it anywhere on your `PATH`.

The format crates' command-line tools install from crates.io, as `cargo install chd-rs`, and ORE's as `cargo install oxyromon-rom-enclosure`.

## Desktop app

The desktop app shows the [web UI](web-ui.md) in its own window, and shares the command-line tool's database and settings.
The release page has it for Linux, as a `.deb`, a `.rpm` and an AppImage.

## Docker

The images are Alpine-based, with `oxyromon` as their entrypoint, `/data` holding the database and `/roms` the library.
Pass the command as you would to `oxyromon`:

```sh
docker run --rm -v oxyromon:/data -v /path/to/Emulation:/roms alucryd/oxyromon info
```

To serve the [web UI](web-ui.md), listen on every address inside the container, and publish the port on the host's loopback only, as the server has no authentication:

```sh
docker run -d -v oxyromon:/data -v /path/to/Emulation:/roms -p 127.0.0.1:8000:8000 alucryd/oxyromon server --address 0.0.0.0
```

## Building it yourself

See [Building from source](building.md) for the web UI, the desktop app and the optional features.
