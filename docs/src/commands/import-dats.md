# import-dats

Imports Logiqx DAT files from No-Intro, Redump or MAME, including Parent-Clone DATs.

| | Your files |
| --- | --- |
| **Reads** | The DAT |
| **Moves** | Files of renamed games, and to `Trash` those the new DAT dropped |
| **Replaces** | A cue sheet whose tracks were renamed |
| **Deletes** | Only directories left empty |

```sh
oxyromon import-dats --update no-intro-daily-pack.zip
```

ZIP files such as No-Intro's daily packs are read directly, including DATs in nested directories.
With `-u`, only systems already in the database are updated, which keeps a collection in sync with those packs.

An update keeps a system's custom name and extension unless new ones are given.
`-f` sets each to what is given, so one left out reverts to the DAT's.
When an update moves ROM files, to a renamed game or to `Trash`, the directories they leave empty are deleted, except the ROM, system and `Trash` directories.
When games or ROMs trade names, or take a name another one leaves, a file whose new place is not free yet waits in `Trash` until the others have moved, and then goes there.
When several games of the new DAT list a file, such as the same GDI sheet, it goes to the game its own one became: the one that lists the most of the ROMs that game had, or, when nothing else tells them apart, the one with the closest name. A copy that no game is left for goes to `Trash`, as does an archive whose files are extracted.
A file whose new place is still held by another one, a MAME `<disk>` [CHD](../arcade.md#importing-roms) included, replaces nothing: it stays in `Trash`, and both files are kept. Once its place is free, `import-roms -f` on `Trash` imports it again.
When it renames a game's tracks along with their cue sheet, as Redump renames a game, the cue sheet, renamed or not, is rewritten to name them as they are now, and kept when the DAT lists the result; otherwise it goes to `Trash`.

Some systems need a header definition next to their DAT file.
oxyROMon falls back to its own when it is missing.

When a system's DAT is incomplete, `--into` adds the games of a supplement DAT of your own to that system as custom games.
The system's name, version and header are left alone, and official DAT updates keep the custom games, files included.
One goes only when an update starts listing a game with the same ROM set: the official game then takes the custom one's place, and its files are matched to it.
An update that lists a custom game under its own name makes it an official game.
A custom game cannot take the name of a game the official DAT has.
A supplement that lists one of your custom games under a new name, same ROMs by hash and size whatever their names, renames it: the old game goes, its files are matched to the new one, ready for `sort-roms` to rename, and its patches follow.
An import that would skip the new game, a parent it names missing say, is refused, and the old game stays.

MAME, HBMAME and FBNeo DATs are covered in [Arcade](../arcade.md#importing-dats).

```text
{{#include help/import-dats.txt}}
```
