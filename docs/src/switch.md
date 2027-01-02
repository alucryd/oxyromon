# Nintendo Switch

When No-Intro's Switch DATs are out of reach, oxyROMon builds DATs from your own dumps instead: game cards dumped as XCIs, and eShop titles, updates and DLC as NSPs or NSZs.
[`create-dats`](commands/create-dats.md) reads each file with your Switch keys and names it after the title it holds, so the DATs it writes sort like any No-Intro DAT.

## Keys

Naming needs your console's `prod.keys`, and the `title.keys` beside it if you have one, as Lockpick_RCM dumps them.
Import them once:

```sh
oxyromon import-keys prod.keys title.keys
```

Without them, `create-dats` warns once and names every file after itself; see [Keys](keys.md#switch).

## Creating the DATs

Put your dumps in one folder named after the system, the XCIs and the NSPs of their updates side by side, and run `create-dats` on it:

```sh
oxyromon create-dats "Nintendo - Switch"
```

It reads only the files directly in the folder, not its subfolders.
The folder's name is the system's and the DAT files'; `-n` names the system otherwise, and `-o` writes the DATs elsewhere than beside the folder.

Each file becomes a game named `<Name> [<title ID>]`:

- **The name** is the title's own, in American English, else British English, else the first language it has, with `Title: Subtitle` written `Title - Subtitle`.
- **The title ID** follows in brackets, and is also the game's serial. The title's version number is its version.
- **A region tag** follows the title ID, since the title itself has none and sorting needs one: the file name's, such as `(USA, Europe)`, else the regions whose boards rated the game, as [Importing the dumps](#importing-the-dumps) explains.
- **A language tag**, such as `(En,Ja,Fr)`, follows for a game supporting several languages, which the 1G1R language ranking reads.
- **Recent updates**, which compress their names and may add Polish (`Pl`) and Thai (`Th`), are read the same way.
- **An update** adds `(Update) (v<version>)`, its version as the game displays it, or its version number, and takes its game's name. **A DLC** adds `(DLC)`.
- **An XCI** is named after the game on its card, even when the card also carries an update.

A file is named after itself instead when it cannot be read, when an NSP holds more than one title or an XCI more than one game, or when another file already holds the same title and version.

## The DAT split

A folder holding games, updates and DLC gives up to three DATs, each named after the system and the version, which is the current date and time unless `-v` sets one:

| DAT                                           | Holds                                                          |
| --------------------------------------------- | -------------------------------------------------------------- |
| `Nintendo - Switch (<version>).dat`           | Games, from XCIs or NSPs, and any file not named after a title |
| `Nintendo - Switch (Updates) (<version>).dat` | Updates                                                        |
| `Nintendo - Switch (DLC) (<version>).dat`     | DLC                                                            |

The DATs for updates and DLC are written only when there are any.

Updates and DLC are not clones of their game, as No-Intro also lists them in DATs of their own for other systems.
As clones, [1G1R](sorting.md) would elect the game and leave its updates out.
Each DAT imports as a system of its own, so 1G1R elects one release per game in the first, and keeps every update and DLC in the others.

They still land together: with `GROUP_SUBSYSTEMS` on, its default, the three systems share one directory, `Nintendo - Switch`, as every variant of a system does (see [Directory layout](directory-layout.md)).
An update then sits beside its game, in the system directory or in `1G1R`.

## Importing the dumps

```sh
oxyromon import-dats "Nintendo - Switch (<version>).dat" "Nintendo - Switch (Updates) (<version>).dat"
oxyromon import-roms "Nintendo - Switch"
oxyromon sort-roms --system "Nintendo - Switch%"
```

`import-roms` moves each file into its system's directory, so run it on a copy if the folder must stay as it is.
`-s` takes SQL wildcards: `"Nintendo - Switch%"` selects the three systems.

A game whose file name has no region tag takes the regions whose boards rated it, as the game's control data lists them: `(World)` when rated in Japan, the USA and Europe, otherwise the markets that rated it, such as `(USA, Europe)`.
This is a guess, which a game sold on separate regional cards under one title ID gets wrong, as it reads as `(World)`: a region tag in the file name fixes it, as one always wins.
A game no board rated sorts as `ZZ`, the unknown region; add `ZZ` to `REGIONS_ALL` to keep it.
[create-dats](commands/create-dats.md#switch) lists which board stands for which region.

## Adding new dumps

The systems you imported from these DATs are [custom](commands/import-roms.md#custom-systems), so a new dump is one command away, a game, an update or a DLC alike:

```sh
oxyromon import-roms --system "Nintendo - Switch" /path/to/update.nsp
```

It is named as above, after its game in the library for an update or a DLC, and goes in the system for its kind, which is created if it is the first.
Systems you imported before oxyROMon 0.27 need marking once:

```sh
oxyromon config --system "Nintendo - Switch%" --set CUSTOM_SYSTEM true
```

### With DATs

You can still list new dumps in DATs, to share or edit them, say.
Once sorted, your dumps are spread over subfolders, `1G1R` among them, which `create-dats` does not read.
Put new dumps in a folder of the same name somewhere else, create DATs from it, and import each into its existing system with `--into`, which adds its games to those the system has:

```sh
oxyromon create-dats "New/Nintendo - Switch"
oxyromon import-dats --into "Nintendo - Switch" "New/Nintendo - Switch (<version>).dat"
oxyromon import-dats --into "Nintendo - Switch (Updates)" "New/Nintendo - Switch (Updates) (<version>).dat"
oxyromon import-roms "New/Nintendo - Switch"
```

A DAT for a system you have not imported yet, your first DLC say, imports without `--into`.

To rename games, after a fix to how `create-dats` names them, create the DATs again from the dumps and import them as you first did.
Games you added with `--into`, or that `import-roms` added, take the new DAT with `--into`: a game with the same files under a new name replaces the old one, and `sort-roms` renames the files.
Games of the first import are the system's own, which `--into` never replaces: import their new DAT without `--into`, as an update, and it must list all of them, as a game it leaves out is deleted.

## Formats

An NSP converts to [NSZ](formats.md) and back, losslessly, and an NSZ is listed and imported as the NSP it holds.
An XCI is kept as it is: oxyROMon does not compress XCIs to XCZ.

An XCI or NSP converts to [ORE](ore.md) and back byte for byte.
With [Switch keys](keys.md#switch), the writer stores readable NCA headers
and CTR sections decrypted. Unreadable headers and opaque sections stay
as supplied.

**Keep these OREs private.** Even a thin ORE can contain the console-wide
`header_key` from `prod.keys` and the title keys needed to reconstruct the
dump. You don't need a separate key file to read it. Readers that predate
the `xts` area kind cannot open an ORE containing decrypted headers.

The writer can omit a PFS0 or RomFS hash table after checking every
digest against the decrypted data. Rebuilding the table on read requires
a reader that supports `sha256-ctr`. Upper RomFS hash levels and tables
with any mismatches stay in the ORE.

The `stream` profile keeps the table when it covers more than 32 MiB
and each digest covers a block of at least 16 KiB. The table comes
before its data, so keeping it lets an emulator read the section in
order without decoding the data twice. This costs about 0.2% of the
uncompressed data at 16 KiB per block. The `archive` profile still
checks these tables and omits them when they match.

Each decrypted section keeps one continuous encryption counter. The writer cuts [chunks](ore.md#stores) at the exact byte where each ExeFS or RomFS file starts and ends. An update's RomFS, a patch over its game's, is kept whole.
In numbers, see [How small](ore.md#how-small): a test library's 100 Switch OREs, 71 games and 29 updates, take 373.5 GB of 589.0 GB in one store, 9.2% less than standalone; standalone, a game's ORE is 31.9% smaller than its XCI or NSP, a card's unused space included, and an update's 13.4% smaller than its NSP.

## NUP

[NUP](https://github.com/a55uka/nup/blob/HEAD/SPEC.md) is a container for decrypted Switch and Switch 2 dumps: one file holds a game's program and RomFS, its updates and its DLC, each file with its SHA-256.
Nothing in it is encrypted, so it needs no keys.

`create-dats` lists a NUP as one game, the file itself as its ROM, named `<Name> [<title ID>] (v<version>)` after the game it bundles:

- **The name** is the title name the container records, with `Title: Subtitle` written `Title - Subtitle`.
- **The title ID** is the base game's, and is also the game's serial.
- **The version** is the display version of its newest update that records one, else the game's own, and is also the game's version.
- **The description** lists the updates and DLC it bundles, as `+ Update v1.2.0 + DLC [<title ID>]`.

A NUP without a title name is named after its file, as is a second NUP of a game and version already listed.
It goes in the system's DAT, even when it bundles updates and DLC: it is one file.

No official DAT lists a NUP, as it is a decrypted repack, and repacking a dump gives another file, its hash depending on the Zstandard version that compressed it.
A DAT made from NUPs matches those exact files.
`check-roms` also checks every file inside a NUP against its SHA-256, so it catches a NUP that was already corrupt when its DAT was made.

oxyROMon reads NUP 1.0 with nup-rs, which also installs as `nuprs`, extracting a NUP's packages to folders, or with `--verify` checking it.
