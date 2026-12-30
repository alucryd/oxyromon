# Troubleshooting

## "No matching system found"

`--system` takes a system's whole name: `--system "Game Boy"` doesn't select `Nintendo - Game Boy`, while `--system "%Game Boy"` does.
The error lists the names close to yours, and `oxyromon info` all of them. See [Naming a system](commands/index.md#naming-a-system).

## "No match" when importing

The file's contents are in none of the DATs you imported.

| Likely reason | How to tell | What to do |
| --- | --- | --- |
| The system's DAT is missing or old | `oxyromon info` lists the systems you have | [Import](commands/import-dats.md) a newer DAT, then the file again |
| The dump has a header the DAT leaves out | It is for the NES, the Famicom Disk System, the Atari 7800 or the Atari Lynx | Name the system with `--system` |
| It comes from another source than the DAT | A Redump disc and a No-Intro DAT, or a PSN package and a disc DAT | Import the DAT of its source |
| It was modified | It was trimmed, patched or converted by a tool that changes its contents | Find an unmodified dump |
| It is incomplete | A CUE/BIN game lacks a track | Add every track |

The last line of the import counts the files with and without a match, and the web UI's notification bell lists them.

## An imported game seems to be missing

Read the import's last line first: it says whether the file was added, already present or without a match.

| What you see | Likely reason | What to do |
| --- | --- | --- |
| "No match" | No DAT lists the file | See ["No match" when importing](#no-match-when-importing) |
| "Already in database", but no file in the system's directory | It is in `1G1R` or `Trash` | Open the game in the web UI, which shows where its file is |
| The game was complete and isn't any more | A check moved its damaged file to `Trash` | [Replace the damaged file](maintenance.md#replacing-a-damaged-file) |
| Added, but the game is incomplete | It needs more files | Import the rest: `sort-roms --wanted` lists them |
| Added, but the web UI doesn't show it | A filter hides it, or another system is selected | Choose **Reset** above the games |
| Every file reads as missing | The disk isn't mounted, or `ROM_DIRECTORY` changed | See [Every file is missing](#every-file-is-missing) |

## Every file is missing

The disk that holds your library is probably not mounted. Mount it: the setting and the database are as you left them.
[`info`](commands/info.md) prints the directory each system's files are in, and a check that changes nothing confirms they are back:

```sh
oxyromon info
oxyromon check-roms --all --report-only
```

If the library moved instead, [set its new directory](maintenance.md#moving-a-library).

## "Already in database"

The file is part of your library.
`import-roms --force` reads it again, which you only need after replacing it by hand.

## "Lists can't be set directly"

Settings such as `REGIONS_ONE` hold several values: add them one at a time, as [Configuration](configuration.md#lists) shows.

## Sorting sent too much to Trash

With `REGIONS_ONE` set and `REGIONS_ALL` empty, only the 1G1R winners are kept: every other complete game goes to `Trash`.
Add the regions you want to `REGIONS_ALL`, or the catch-all `ZZ`, and run `sort-roms` again: it takes games back out of `Trash`, as long as you haven't purged it.

`sort-roms` lists every move and asks before making any, unless you pass `--yes`.

## 1G1R picked another release than expected

**Review sort…** in the web UI shows, for each title, the setting that decided.

| What you see | Likely reason | What to do |
| --- | --- | --- |
| A less preferred region won | You don't own the preferred release, and the election only considers games you own | Import it, or turn on `REGIONS_ONE_STRICT` to show it as wanted |
| Every release won | The DAT doesn't say which releases belong together | Turn on [`INFER_CLONES`](sorting.md#without-parent-clone-data) |
| Another revision won | `PREFER_VERSIONS` favors `new` by default | Set it to `old` or `none` |
| A release in the wrong language won | `ELECTION_ORDER` ranks by region alone by default | Add `language` to [`ELECTION_ORDER`](sorting.md#election-order) and set `LANGUAGES_ONE` |
| Your favorite is in `Trash` | A discard rule applies before the election | Check `DISCARD_RELEASES`, `DISCARD_FLAGS` and `DISCARD_CATEGORIES` |
| One system differs from the others | It has settings of its own | `oxyromon config --system "<name>" --list` prints them |

[The 1G1R election](sorting.md#the-1g1r-election) describes every criterion.

## "is not a two-letter region code"

Regions are [two-letter codes](https://www.tosecdev.org/tosec-naming-convention) in capitals, added one at a time.
When `sort-roms` says so, an earlier version let a bad entry into your settings, often several codes joined by commas.
Remove it exactly as it is printed:

```sh
oxyromon config --remove REGIONS_ALL US,EU,JP
```

## Files were moved or deleted by hand

| What you did | What to do |
| --- | --- |
| Deleted files | `oxyromon purge-roms --missing` forgets them, and their games become wanted again |
| Moved or renamed them inside the library | Forget them the same way, then import them from where they are |
| Moved the whole library | [Set the new directory](maintenance.md#moving-a-library). Don't forget anything |

Mount every disk your library is on first.

## A command was interrupted

Run it again. [After an interruption](maintenance.md#after-an-interruption) says what can be left behind.

## A conversion needs a key

oxyROMon ships no console key.
[Keys](keys.md) lists which conversions need one and where to get it from your own console.

## "Database is locked"

Another oxyROMon process, the server or a second command, held the database for more than 30 seconds.
Let it finish, then run the command again.

## Not enough space for a conversion

Discs are unpacked in `TMP_DIRECTORY`, often a small or memory-backed directory.
Point it at a disk with room, at least 8 GB for DVDs:

```sh
oxyromon config --set TMP_DIRECTORY /path/with/space
```

## Reporting a bug

Run the command again with `OXYROMON_LOG_LEVEL=debug`, and open an [issue](https://github.com/alucryd/oxyromon/issues) with its output and that of `oxyromon info`.
Remove any path or file name you would rather not share.
