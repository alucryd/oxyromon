<p align="center">
  <img src="https://github.com/alucryd/oxyromon/raw/master/resources/logo.svg" alt="logo" width="40%">
</p>

# oxyROMon

oxyROMon is a cross-platform, opinionated ROM organizer written in Rust.
It checks ROM files against known-good Logiqx DAT files, imports them into a tidy directory tree, and sorts them by region, in one-game-one-ROM (1G1R) mode, or both.

It is designed with archiving in mind, so it only keeps original and lossless formats.
It can still export to popular lossy formats, leaving your lossless files untouched.
Console and computer systems use No-Intro or Redump DATs, and arcade systems (work in progress) use MAME or FBNeo DATs.

Every format is handled in-process, so oxyROMon needs no external tool.

oxyROMon comes in three flavors, all driving the same code and the same database:

- **A command-line tool**, the core of the project.
- **A [web UI](web-ui.md)**, served by `oxyromon server`, also available as a desktop app.
- **A [Model Context Protocol (MCP) server](mcp.md)**, so an AI assistant can explore and maintain your library.

<p align="center">
  <img src="https://github.com/alucryd/oxyromon/raw/master/resources/cli.png" alt="the command-line interface" width="100%">
</p>

New here? [Install it](installation.md), then follow the [quick start](quick-start.md).
[How it works](how-it-works.md) shows what becomes of a file, from the dump to the sorted library.

oxyROMon is free software, under the GPL-3.0 or later, developed on [GitHub](https://github.com/alucryd/oxyromon), where issues and pull requests are welcome.
