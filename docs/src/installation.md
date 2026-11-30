# Installation

| Platform        | Install with                                                                                   |
| --------------- | ---------------------------------------------------------------------------------------------- |
| macOS, Linux    | `brew install alucryd/oxyromon/oxyromon`                                                        |
| Windows         | `winget install alucryd.oxyromon`                                                               |
| Windows         | `scoop bucket add oxyromon https://github.com/alucryd/homebrew-oxyromon`, then `scoop install oxyromon` |
| Arch Linux      | `pacman -S oxyromon`, from the [official repositories](https://archlinux.org/packages/extra/x86_64/oxyromon/) |
| Docker          | [`alucryd/oxyromon`](https://hub.docker.com/r/alucryd/oxyromon)                                 |
| Rust toolchain  | `cargo install oxyromon`, the command-line tool only                                           |

Binaries for Linux, macOS and Windows are also on the [release page](https://github.com/alucryd/oxyromon/releases), along with the desktop app and the format crates' command-line tools.
Each archive holds a single executable: put it anywhere on your `PATH`.

## Desktop app

The desktop app shows the [web UI](web-ui.md) in its own window, and shares the command-line tool's database and settings.
The release page has it for Linux, as a `.deb`, a `.rpm` and an AppImage.

## Docker

The images are Alpine-based, with `/data` holding the database and `/roms` the library:

```sh
docker run --rm -v oxyromon:/data -v /path/to/Emulation:/roms alucryd/oxyromon oxyromon info
```

## Building it yourself

See [Building from source](building.md) for the web UI, the desktop app and the optional features.
