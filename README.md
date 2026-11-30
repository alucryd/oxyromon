![CI](https://github.com/alucryd/oxyromon/workflows/CI/badge.svg)
[![codecov](https://codecov.io/gh/alucryd/oxyromon/branch/master/graph/badge.svg)](https://codecov.io/gh/alucryd/oxyromon)
[![crates.io](https://img.shields.io/crates/v/oxyromon.svg)](https://crates.io/crates/oxyromon)
[![docs](https://img.shields.io/badge/docs-alucryd.github.io-blue)](https://alucryd.github.io/oxyromon/)
[![ko-fi](https://ko-fi.com/img/githubbutton_sm.svg)](https://ko-fi.com/alucryd)

<p align="center">
  <img src="https://github.com/alucryd/oxyromon/raw/master/resources/logo.svg" alt="logo" width="40%">
</p>

<h1 align="center">oxyROMon</h1>

<h2 align="center">Rusty ROM OrgaNizer</h2>

oxyROMon is a cross-platform, opinionated ROM organizer written in Rust.
It checks ROM files against known-good Logiqx DAT files, imports them into a tidy directory tree, and sorts them by region, in one-game-one-ROM (1G1R) mode, or both.

It is designed with archiving in mind, so it only keeps original and lossless formats.
It can still export to popular lossy formats, leaving your lossless files untouched.
Console and computer systems use No-Intro or Redump DATs, and arcade systems (work in progress) use MAME or FBNeo DATs.

Every format is handled in-process, so oxyROMon needs no external tool.

oxyROMon comes in three flavors, all driving the same code and the same database:

- **A command-line tool**, the core of the project.
- **A web UI**, served by `oxyromon server`, also available as a desktop app.
- **A Model Context Protocol (MCP) server**, so an AI assistant can explore and maintain your library.

<p align="center">
  <img src="https://github.com/alucryd/oxyromon/raw/master/resources/cli.png" alt="the command-line interface" width="100%">
</p>

## Quick start

A system is created from a Logiqx DAT file:

- Cartridge-based consoles and older computers: [Dat-o-Matic](https://datomatic.no-intro.org/) (No-Intro).
- Disc-based consoles: [Redump](https://redump.info/), or let `download-dats` fetch them for you.
- MAME: [Progetto-Snaps](https://www.progettosnaps.net/index.php).
- FBNeo: harder to find, [libretro](https://git.libretro.com/libretro/FBNeo/-/tree/master/dats) has some.

Then the usual loop is:

```sh
oxyromon config -s ROM_DIRECTORY /path/to/Emulation  # where your library lives
oxyromon config -s REGIONS_ALL US,EU,JP              # regions to keep
oxyromon config -s REGIONS_ONE US,EU                 # 1G1R regions, by preference
oxyromon import-dats "Nintendo - Game Boy (20260101-000000).dat"
oxyromon import-roms ~/Downloads/roms
oxyromon sort-roms --system "Game Boy"
```

ROM files that match the database are moved into their system's directory, the rest are left alone.
`sort-roms` then distributes them according to your settings, and needs at least one region in `REGIONS_ALL` or `REGIONS_ONE`.

The [quick start](https://alucryd.github.io/oxyromon/quick-start.html) walks through it, and from there, `convert-roms` switches formats, `check-roms` verifies integrity, and `purge-roms` empties the `Trash` directories and forgets files you deleted by hand.

## Installation

- **Binaries** for Linux, macOS and Windows are on the [release page](https://github.com/alucryd/oxyromon/releases), along with the desktop app and the format crates' command-line tools.
- **Homebrew** (macOS, Linux): `brew install alucryd/tap/oxyromon`.
- **Scoop** (Windows): `scoop bucket add alucryd https://github.com/alucryd/homebrew-tap`, then `scoop install oxyromon`.
- **winget** (Windows): `winget install alucryd.oxyromon`.
- **Arch Linux** has a package in the [official repositories](https://archlinux.org/packages/extra/x86_64/oxyromon/).
- **Docker** images are on [Docker Hub](https://hub.docker.com/r/alucryd/oxyromon), Alpine-based, with `oxyromon` as their entrypoint, `/data` holding the database and `/roms` the library.
- **crates.io**: `cargo install oxyromon` builds the command-line tool.

## Documentation

The [user documentation](https://alucryd.github.io/oxyromon/) covers configuration, sorting and 1G1R, every format, the web UI, the MCP server, and every command.

## How it compares

<!-- ANCHOR: comparison -->
|                                  | oxyROMon                                | [igir](https://igir.io)        | [RomM](https://romm.app)    | [RomVault](https://www.romvault.com) | [clrmamepro](https://mamedev.emulab.it/clrmamepro/) |
| -------------------------------- | --------------------------------------- | ------------------------------ | --------------------------- | ------------------------------------ | --------------------------------------------------- |
| Interface                        | CLI, web UI, desktop app, MCP server    | CLI                            | Web app                     | GUI, CLI                             | GUI, CLI                                            |
| Platforms                        | Linux, macOS, Windows, Docker           | Wherever Node.js runs          | Docker, self-hosted         | Windows, CLI on Linux                | Windows, Linux through Wine                         |
| Checks files against DATs        | ✔                                       | ✔                              |                             | ✔                                    | ✔                                                   |
| 1G1R and region preferences      | ✔, with Retool's clone lists            | ✔                              |                             | With a filtered DAT                  | With a filtered DAT                                 |
| Writes                           | ZIP, 7Z, CHD, RVZ, CSO, ZSO, NSZ, WUX, ORE | ZIP, TorrentZip            |                             | ZIP, TorrentZip, 7Z, CHD             | ZIP, 7Z                                             |
| Wii U discs and titles, PS3 from IRDs | ✔                                  |                                |                             |                                      |                                                     |
| Patches                          | Kept for RetroArch's softpatching       | Applied, 14 formats            | Applied in the browser      |                                      |                                                     |
| Metadata, box art, play in browser |                                       |                                | ✔                           |                                      |                                                     |
| Users and sign-in                |                                         |                                | ✔, OIDC                     |                                      |                                                     |
| License                          | GPL-3.0+                                | GPL-3.0                        | AGPL-3.0                    | Free                                 | Freeware, closed source                             |

Each column is from that project's documentation as of November 2026; corrections are welcome.
<!-- ANCHOR_END: comparison -->

oxyROMon and RomM do different jobs: point RomM at a library oxyROMon sorted, whose multi-disc folders it reads as one game, and you get both the checked library and the box art.

## TODO

- Add more actions to the web UI
- Find a way to automatically download No-Intro DAT files
- Support merged sets for arcade systems
- Write tests for arcade systems and for NSZ with a compressible NCA
- Add a metadata scraper in the RetroArch format

## Contributing

[AGENTS.md](AGENTS.md) holds the project's conventions, and [Building from source](https://alucryd.github.io/oxyromon/building.html) how to build every part.
