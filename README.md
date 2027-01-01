# ![oxyROMon](resources/banner.svg)

**Verify your ROMs, organize them by region and export copies for play.**

[Install](#installation) · [Quick start](https://alucryd.github.io/oxyromon/quick-start.html) · [Web UI and desktop](https://alucryd.github.io/oxyromon/web-ui.html) · [Supported formats](https://alucryd.github.io/oxyromon/formats.html)

oxyROMon matches files by size and checksum against a Logiqx DAT, a catalog of known dumps.
Even a file called `dump_01.gb` can find its way home.

```text
inbox/dump_01.gb  →  Emulation/Nintendo - Game Boy/Signal Lake (USA).gb
inbox/unknown.gb  →  stays in the inbox
```

The example uses a fictional game. **The CLI moves matching files** into your library by default.
Try it on copies if you want to keep the originals in place.

## Quick start

Get a DAT from [No-Intro](https://datomatic.no-intro.org/) for cartridges or [Redump](https://redump.info/) for discs.
Adjust the paths to your files, and put a **copy** of one game in the inbox. On Linux or macOS:

```sh
mkdir -p "$HOME/Emulation" &&
oxyromon config --set ROM_DIRECTORY "$HOME/Emulation" &&
oxyromon import-dats "Nintendo - Game Boy (20260101-000000).dat" &&
oxyromon import-roms "$HOME/inbox"
```

The [quick start](https://alucryd.github.io/oxyromon/quick-start.html#command-line) has the PowerShell commands and what each step should print. Already have a library? Leave out the first two lines to keep its directory.

Inspect a file before importing it with [`oxyromon identify "Game.gb"`](https://alucryd.github.io/oxyromon/commands/identify.html).

Choose [region preferences and one game per title (1G1R)](https://alucryd.github.io/oxyromon/sorting.html), then run `oxyromon sort-roms` to review the moves before accepting them.

## Browse your library

[![The oxyROMon library with Signal Lake selected, its ROM and the ZIP on disk](docs/src/images/library.png)](https://alucryd.github.io/oxyromon/web-ui.html)

The CLI, web UI, desktop app and [MCP server](https://alucryd.github.io/oxyromon/mcp.html) share one database.
Use `oxyromon server` to open the library at [localhost:8000](http://127.0.0.1:8000) with a server build.

oxyROMon is written in Rust and handles formats in-process.
Keep originals or lossless conversions in the library and [export](https://alucryd.github.io/oxyromon/commands/export-roms.html) copies for your hardware.
It also supports computer collections and has experimental support for MAME and FBNeo arcade sets.

## Installation

- **Binaries** for Linux, macOS and Windows are on the [release page](https://github.com/alucryd/oxyromon/releases), along with the desktop app.
- **Homebrew** (macOS, Linux): `brew install alucryd/tap/oxyromon`.
- **Scoop** (Windows): `scoop bucket add alucryd https://github.com/alucryd/homebrew-tap`, then `scoop install oxyromon`.
- **winget** (Windows): `winget install alucryd.oxyromon`.
- **Arch Linux** has a package in the [official repositories](https://archlinux.org/packages/extra/x86_64/oxyromon/).
- **Docker** images are on [Docker Hub](https://hub.docker.com/r/alucryd/oxyromon), Alpine-based, with `oxyromon` as their entrypoint, `/data` holding the database and `/roms` the library.
- **crates.io**: `cargo install oxyromon` builds the command-line tool, and `cargo install chd-rs`, for instance, a format crate's.

## Documentation

The [user documentation](https://alucryd.github.io/oxyromon/) covers configuration, sorting and 1G1R, every format, the web UI, the MCP server, and every command.

## How it compares

<!-- ANCHOR: comparison -->
|                                  | oxyROMon                                | [Igir](https://igir.io)        | [RomM](https://romm.app)    | [RomVault](https://www.romvault.com) | [clrmamepro](https://mamedev.emulab.it/clrmamepro/) |
| -------------------------------- | --------------------------------------- | ------------------------------ | --------------------------- | ------------------------------------ | --------------------------------------------------- |
| Interface                        | CLI, web UI, desktop app, MCP server    | CLI                            | Web app                     | GUI, CLI                             | GUI, CLI                                            |
| Platforms                        | Linux, macOS, Windows, Docker           | Release binaries or Node.js    | Docker, self-hosted         | Windows, CLI on Linux                | Windows, Linux through Wine                         |
| Checks files against DATs        | ✔                                       | ✔                              |                             | ✔                                    | ✔                                                   |
| 1G1R and region preferences      | ✔, with Retool's clone lists            | ✔                              |                             | With a filtered DAT                  | With a filtered DAT                                 |
| Creates for library storage      | ZIP, 7Z, CHD, RVZ, CSO, ZSO, NSZ, WUX, ORE | ZIP (TorrentZip or RVZSTD)  |                             | ZIP, TorrentZip, 7Z, CHD             | ZIP, 7Z                                             |
| Wii U discs and titles, PS3 from IRDs | ✔                                  |                                |                             |                                      |                                                     |
| Patches                          | Kept for RetroArch's softpatching, or applied on export | [Applied](https://igir.io/roms/patching/), including IPS, BPS and UPS            | Applied in the browser      |                                      |                                                     |
| Box art and browser play         |                                       |                                | ✔                           |                                      |                                                     |
| Users and sign-in                |                                         |                                | ✔, OIDC                     |                                      |                                                     |
| License                          | GPL-3.0+                                | [GPL-3.0+](https://github.com/emmercm/igir/blob/v5.8.1/package.json) | AGPL-3.0                    | Free                                 | Freeware, closed source                             |

**Already have compressed games?** [Igir reads](https://igir.io/input/reading-archives/) CHD v3–5, CSO, ZSO, DAX, GCZ, RVZ and WIA, among others.
It [creates ZIPs](https://igir.io/output/writing-archives/) using TorrentZip by default or RVZSTD for Zstandard compression.
RVZSTD is a ZIP option, distinct from the RVZ disc format.
[oxyROMon’s format table](https://alucryd.github.io/oxyromon/formats.html) separates import, conversion and export.

[Igir v5.8.1](https://github.com/emmercm/igir/tree/v5.8.1) reviewed in December 2026. Other projects reviewed in November 2026. Blank cells are unconfirmed. Corrections welcome.
<!-- ANCHOR_END: comparison -->

## Contributing

[AGENTS.md](AGENTS.md) holds the project's conventions, and [Building from source](https://alucryd.github.io/oxyromon/building.html) how to build every part.

![CI](https://github.com/alucryd/oxyromon/workflows/CI/badge.svg)
[![codecov](https://codecov.io/gh/alucryd/oxyromon/branch/master/graph/badge.svg)](https://codecov.io/gh/alucryd/oxyromon)
[![crates.io](https://img.shields.io/crates/v/oxyromon.svg)](https://crates.io/crates/oxyromon)
[![docs](https://img.shields.io/badge/docs-alucryd.github.io-blue)](https://alucryd.github.io/oxyromon/)
[![ko-fi](https://ko-fi.com/img/githubbutton_sm.svg)](https://ko-fi.com/alucryd)
