# 0.1.0

## Features

- Added reading NUP 1.0 containers of decrypted Switch and Switch 2 dumps: the superblock, the table of contents checked against its SHA-256 before anything in it is read, and every offset and size bounded against the file and the others, refusing other major versions, unknown codecs, package kinds and flags, a second base package, an extent shared by two codecs, trees deeper than 64 directories, and sizes past any dump: a table of contents over 256 MiB, a meta block over 64 MiB, files adding up to more than 1 TiB
- Added listing a container's packages, base game, updates and DLC, with their title ID, version, kind, standalone flag and the metadata of their meta block: title name, localized titles, display version, publisher and build ID
- Added reading the meta blocks the reference packer wrote with every type one too low, as they meant
- Added verifying every file of a container against its SHA-256, raw or Zstandard, each extent decoded once
- Added extracting a package's tree, refusing names that aren't plain file names on every system: separators, drives, `..` and what Windows trims to it, and Windows device names, and names longer than any file system takes, names being kept once however many records point at them
- Added reading by position, so one open container serves several threads
- Added a progress callback to the library API, reporting input bytes consumed
- Added writing to `<output>.part`, renamed into place once complete, so a failed run leaves nothing behind
- Added the `nuprs` CLI, which extracts each container's packages to a folder named after it, laid out as the reference packer reads a dump, staged whole before it replaces the folder, never staging over another input's output, and refusing a folder holding an input however the path reaches it, or with `--verify` checks it, in oxyROMon's look; it sits behind the default `cli` feature
