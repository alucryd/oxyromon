# identify

Inspect one file before importing it. No DAT is required. The file stays in place and the command adds nothing to your library.

```sh
oxyromon identify "mystery.bin"
oxyromon identify --files "Game.ore"
```

The report gives the format, byte count, CRC32, MD5 and SHA-1. It marks guesses based only on the extension. It lists every matching system, game and ROM in your imported DATs, including games you still need. The size and every checksum present in the DAT must agree.

**The hashes and DAT matches cover the file as it sits on disk.** A ZIP can show zero matches even if the ROM inside is in your DAT. Headers stay on, compressed images stay compressed and a thin ORE's store is excluded. Use [import-roms](import-roms.md) to match and import the contents.

Depending on the format, you can also see a cartridge title and revision, title IDs, compression and logical size, or a list of files with their sizes. The first ten entries appear by default. Use `--files` for the whole list.

- ZIP and 7z list archive members. ISO 9660 images, DS and readable 3DS cartridges and Vita cards list filesystem entries. A CIA lists its contents by ID.
- ORE reports the original media, platform, codec and recorded hashes. It reads the embedded file index when available, or lists the files in a folder ORE.
- Switch packages list their entries, or the secure partition for an XCI. [Imported keys](import-keys.md) can add title information. NUP reports the packages it holds.

A warning about unreadable details leaves the whole-file results available. Listing files reads metadata and does not verify each entry. To check your library, use [check-roms](check-roms.md).

For an imported ROM, open its info dialog and choose **Identify stored file**. The server reads the entire file, which can take a while for a disc. The [MCP](../mcp.md) tool `identify` takes a `rom_id` from `get_game` and an optional `files` boolean.

```text
{{#include help/identify.txt}}
```
