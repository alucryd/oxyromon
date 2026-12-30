# create-dats

Builds a DAT file from a directory, which oxyROMon or any other tool can then import.

| | Your files |
| --- | --- |
| **Reads** | Every file in the directory you give |
| **Moves** | Nothing |
| **Replaces** | A DAT of the same name and version |
| **Deletes** | Nothing |

```sh
oxyromon create-dats /path/to/homebrew --output /path/to/dats
```

A system you first import from one of these DATs is [custom](import-roms.md#custom-systems): `import-roms` then adds later dumps to it itself, without another DAT.

Name and description default to the directory's name, and the version to the current date and time, No-Intro style.
Each file becomes a game named after the file without its extension, with all three checksums, computed in one read.
A file whose name is not valid UTF-8 is skipped with a warning, the DAT having no way to describe it.
A directory whose name is not valid UTF-8 is skipped the same way, its name being the one the DAT would give the system.
A game whose name an earlier one took, two files of one stem say, is named after its file name, extension included, numbered if that is taken too, with a warning: importing two games of one name would keep only one.

Files are hashed as they are and subdirectories are ignored, with these exceptions.
A WUX is listed as the WUD it holds, decompressed as it is hashed, so the DAT matches the disc in either format.
A Wii U title's folder, found by its TMD, becomes one game whose ROMs are its files, as No-Intro lists updates and DLC.
A Switch NSZ is listed as the NSP it holds, as `import-roms` hashes it.
A NUP is named after the game it bundles, as [NUP](#nup) describes.
A PS Vita game card's PSV or VCI dump is listed as [PS Vita](../vita.md#creating-a-dat) describes.
Otherwise, use original, uncompressed files if you plan to import the DAT and then convert or export its ROMs.

## Switch

A Switch NSP, NSZ or XCI is named after the title it holds, read with your Switch [keys](../keys.md), which helps when No-Intro's Switch DAT is out of reach.
An XCI is named after the game on its card, even when the card carries an update too.
A game is `<Name> [<title ID>]`, its name in American English, else British English, else the first language it has, written `Title - Subtitle` where the game writes `Title: Subtitle`, followed by the region tag of its file's name, as in `(USA, Europe)`, which sorting reads.
A file name without one takes the regions whose boards rated the game, as its NACP lists them: `(World)` when rated in Japan, the USA and Europe, otherwise the markets that rated it, `USA` for the ESRB, `Europe` for PEGI, PEGI Portugal, the USK or the BBFC, `Japan` for CERO, `Korea` and `Taiwan`, or else `Australia`, `Brazil` or `Russia`.
This is a guess: a game sold on separate regional cards under one title ID still reads as `(World)`, and a game its NACP leaves unrated in a market it was sold in does not name that market.
A game supporting several languages then takes a language tag, as in `(En,Ja,Fr)`, which the 1G1R language ranking reads.
An update or a DLC whose file name has no region tag takes its game's region, whichever way the game got it, and a DLC, which has no NACP, its game's languages too.
An update adds `(Update) (v<version>)` and a DLC `(DLC)`, taking the name of its game.
Each game's serial is its title ID and its version the title's version number.
Updates and DLC go in DATs of their own, `<System> (Updates)` and `<System> (DLC)`, as No-Intro lists them for other systems, each imported as a system of its own: 1G1R keeps every update and DLC, as it keeps the base game in its own system.
[Nintendo Switch](../switch.md) walks through creating, importing and sorting them.

A Switch DAT made before oxyromon 0.27 lists its updates and DLC with its games, under their file names.
Importing the new base DAT over it moves those files to the system's `Trash`; import the `(Updates)` and `(DLC)` DATs, then import the `Trash` directory into them with `import-roms -f -s "<System> (Updates)" -s "<System> (DLC)" <Trash directory>`, `-f` being needed as oxyROMon still knows these files.

Without keys, after one warning, games are named after their files, as is an NSP or NSZ holding more than one title, or an XCI holding more than one game, or a second file of a title and version already listed.

## NUP

A NUP, a container of a decrypted Switch or Switch 2 game with its updates and DLC, is one game whose ROM is the file itself, as it is.
It is named `<Name> [<title ID>] (v<version>)`: the title name it records, the base game's title ID, also its serial, and the display version of its newest update that records one, else the game's, also its version.
Its description lists the updates and DLC it bundles, and it goes in the system's DAT, which needs no keys.
A NUP without a title name, or a second NUP of a game and version already listed, is named after its file.
[Nintendo Switch](../switch.md#nup) says more.

```text
{{#include help/create-dats.txt}}
```
