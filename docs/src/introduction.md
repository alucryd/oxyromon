# oxyROMon

Verify your ROMs against known dumps, choose which releases to keep and make copies for play.
The command line, [web UI and desktop app](web-ui.md) and [MCP server](mcp.md) all work with the same library.

<nav class="start-links" aria-label="Choose a guide">
<a href="quick-start.html"><strong>Organize my first system</strong>Import a DAT and match files, even if their names are wrong.</a>
<a href="commands/check-roms.html"><strong>Check my library</strong>Verify registered files and find out what moves to Trash.</a>
<a href="commands/export-roms.html"><strong>Export for a device</strong>Write copies to another folder or an SD card.</a>
</nav>

## Where does my file go?

A DAT lists the games and file checksums for a system.
oxyROMon matches a dump by its contents and uses the name in the DAT.
Your library keeps original or lossless files. You can [convert](formats.md) them to save space or export a different format without changing the library.

[![A DAT supplies the catalog. Matching dumps enter the library, then sorting chooses the system folder, 1G1R or Trash.](diagrams/library.svg)](diagrams/library.svg)

[Install oxyROMon](installation.md) or explore [how matching and sorting work](how-it-works.md).
The project is [free software on GitHub](https://github.com/alucryd/oxyromon) under the GPL-3.0 or later.
