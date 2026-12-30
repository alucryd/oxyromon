# Sorting and 1G1R

[`sort-roms`](commands/sort-roms.md) moves games between the system directory, `1G1R` and `Trash`, according to your settings.

- **Regions mode** keeps every game from the `REGIONS_ALL` regions in the system directory.
- **1G1R mode** keeps one game per Parent-Clone group in `1G1R`, elected by `REGIONS_ONE` order and the `PREFER_*` settings.
- **Hybrid mode** does both: the 1G1R election, plus every remaining game from the `REGIONS_ALL` regions.

![A game's releases go through the discard rules, then the election. The winner goes to 1G1R. The others go to the system directory when REGIONS_ALL lists one of their regions, and to Trash otherwise, as do discarded releases.](diagrams/sorting.svg)

Discarded games always go to `Trash`, except a file that a game you keep still needs, such as an archive both are in.
With `REGIONS_ALL` empty, 1G1R mode discards every release but the winners.
With both lists empty, every game the discard rules leave stays in the system directory.
Regions use TOSEC's [two-letter codes](https://www.tosecdev.org/tosec-naming-convention), and `ZZ`, the unknown region, works as a catch-all in `REGIONS_ALL`.

## Choosing a goal

The web UI's settings start with three goals, which set these two lists for you:

| Goal                                | `REGIONS_ONE`                 | `REGIONS_ALL` |
| ----------------------------------- | ----------------------------- | ------------- |
| **Keep all releases**               | Empty                         | Empty         |
| **Pick one and keep alternatives**  | Your regions, best first      | `ZZ`          |
| **Move unwanted releases to Trash** | Your regions, best first      | Empty         |

Choosing one changes nothing yet. It shows a title of your library, where each of its releases would go and why, and which lists it would replace: **Use these preferences** saves them, and **Keep the current ones** goes back.
Any other combination shows as **Custom rules**, and stays as it is until you replace it.

A warning names the systems whose DAT doesn't say which releases belong together: 1G1R then takes each release for a title of its own and picks them all, until you turn on [`INFER_CLONES`](#without-parent-clone-data).

## An example

You own four releases of one game, and prefer European releases to American ones:

```sh
oxyromon config --add REGIONS_ONE EU
oxyromon config --add REGIONS_ONE US
oxyromon config --add REGIONS_ALL JP
oxyromon config --add DISCARD_RELEASES Beta
```

| Release                | Goes to          | Why                                              |
| ---------------------- | ---------------- | ------------------------------------------------ |
| `Game (Europe)`        | `1G1R`           | The best-ranked region of `REGIONS_ONE`          |
| `Game (Japan)`         | System directory | Not elected, but `REGIONS_ALL` lists Japan       |
| `Game (USA)`           | `Trash`          | Not elected, and `REGIONS_ALL` doesn't list the USA |
| `Game (Europe) (Beta)` | `Trash`          | `DISCARD_RELEASES` lists it, whatever its region |

Without `Game (Europe)`, `Game (USA)` would have been elected.
This assumes the DAT groups the four releases, as a Parent-Clone DAT does.

## Reviewing a sort

In the web UI, **Review sort…** in a system's menu, or **Review sort of all systems…** in the one above the list, works out the sort without moving anything.
It counts the files going to `1G1R`, to the system folder and to `Trash`, those coming back from `Trash`, and those that stay. Each title shows its files' current and new paths, and the setting that decided.
A file that games share and want in different places is moved to one of them and copied to the others, and the review marks the copies. One they share and want in one place is listed once, with the reason of each.
The review also counts the games that become kept, wanted or ignored, those you don't have included and those whose file turns out to be another game's, and says when [clone stubs](arcade.md#clone-stubs) are written or removed.

**Edit preferences** opens the settings behind the decision; review again once you've changed them.
**Move files**, or **Apply** when only the games' states change, applies what you reviewed. If your files or settings changed in between, nothing moves and you review again.

Like an import or a check, a sort also creates the empty files that some games list.

On the command line, `sort-roms` lists the moves and asks before making them.

### Bringing a file back from Trash

Files in `Trash` stay on disk until [`purge-roms --trash`](commands/purge-roms.md) empties it.
Until then, change the setting that sent a file there and sort again: it returns to its place, shown as **Restored** in the review.
In the example above, adding `US` to `REGIONS_ALL` brings `Game (USA)` back.

## The 1G1R election

By default, the election only considers games you own.
`REGIONS_ONE_STRICT` makes it follow your preferences regardless, so a missing game shows as wanted instead of being replaced.
1G1R is useful even without a Parent-Clone DAT: it separates the games you play from, say, Japanese originals kept for translation patches.

### Without Parent-Clone data

Without Parent-Clone data, as in Redump's DATs, every game is a group of its own.
`INFER_CLONES` groups such a system's games by title instead, leaving out of a name its regions, languages, versions, release status, and the flags that only tell editions apart: budget lines and reissues, limited editions and bundles, serials, ring codes, and demos. An update keeps its version, each version being installed in turn.
A game's disc number and any other flag stay, so `Game (Europe) (Disc 2)` is grouped with `Game (USA) (Disc 2)`, and `Game (USA) (Bonus Disc)` has a group of its own.
These groups have no parent, so `PREFER_PARENTS` doesn't apply to them.

### Clone lists

A clone list imported with [`import-clone-lists`](commands/import-clone-lists.md) adds to these groups: the titles it names as one game share a group, whatever their names, a filter moving a region's release to another, and within a region its priorities elect a release before the `PREFER_*` settings do, a lower number first.
A title naming an edition, as `Game (Premium Box)`, takes precedence over one naming the game for that edition's releases.

### Election order

`ELECTION_ORDER` lists the criteria of the 1G1R election, best first; each one ranks in the order it is listed, and a criterion left out doesn't rank. The default `region` rules the election by region alone, as before:

```
ELECTION_ORDER = language|refresh_rate|region   # a French or Spanish user
ELECTION_ORDER = region                         # default
```

- `region` ranks by the `REGIONS_ONE` order and `language` by the `LANGUAGES_ONE` order.
- `refresh_rate` only ranks on systems whose annotations set `video_standard`: elsewhere, on handhelds for example, it is inert. It ranks annotated `60` and `50/60` releases best, then the releases whose regions infer a rate, then the unknown ones, and annotated `50` releases last: a Spanish user at `language|refresh_rate|region` gets Spanish 60 Hz before Spanish 50 Hz, and Spanish 50 Hz before English 60 Hz.
- The refresh rate a release's regions infer is only a fallback: 60 Hz for US, JP, KR, TW and BR releases, 50 Hz for the European ones and AU. Annotations correct it, in both directions: a `50/60` PAL release no name declares rises above the PAL releases taken for 50 Hz, and a release verified at 50 Hz sinks below one that simply doesn't say, as unknown outranks known-absent for the languages.
- Ranking languages only means something with languages to rank: `language` is inert while `LANGUAGES_ONE` is empty.
- A release shipping a preferred language beats one in a higher-ranked region, and a release whose languages the DAT doesn't tell stays below a preferred one, but above a release that ships only unwanted ones.
- A release annotated with `import-metadata` ranks by the languages it ships rather than the ones its name claims: see [Metadata](#metadata).
- The `LANGUAGES_ALL` filter always takes its part in every election, but demotes rather than drops a group's last releases: a game whose only releases speak unwanted languages is kept, so it still makes 1G1R.

## Metadata

A DAT name tells a release's languages only when the group wrote them, as `(En,Fr)`. A release whose name says nothing ranks as unknown, and a name that says something can still be wrong. The [oxyromon-metadata](https://github.com/alucryd/oxyromon-metadata) repository holds what the DATs don't: the languages a release ships, verified in the game, and its refresh rate on systems with a video standard.

Its files are imported with [`import-metadata`](commands/import-metadata.md), and keyed by ROM SHA1: DATs rename games, the dumps' hashes don't change, so an annotation still matches after a rename.
In the election the annotated languages win over the name's tags, and the name's tags over unknown: a release annotated as shipping French beats a European release whose name promises a French it doesn't ship.
A release annotated with no language, only a refresh rate say, still ranks by its name's tags.
The `LANGUAGES_ALL` filter still reads the names: an annotation ranks, it doesn't discard.

Refresh rates are stored with the annotations, and `video_standard` marks the systems where the rate matters: the [election order](#election-order) only ranks the rate on those, and infers it from the regions where no annotation says otherwise.

## Arcade systems

Arcade systems sort by set type instead: see [Arcade](arcade.md#sorting).

## Settings

| Setting                  | Description                                                                                  | Default |
| ------------------------ | -------------------------------------------------------------------------------------------- | ------- |
| `REGIONS_ALL`            | Regions for which to keep every game, unordered (eg: `US,EU,JP`)                              |         |
| `REGIONS_ONE`            | Regions for 1G1R, by order of preference (eg: `US,EU`)                                       |         |
| `REGIONS_ALL_SUBFOLDERS` | Subfolders for games: `none` or `alpha`                                                      | `none`  |
| `REGIONS_ONE_SUBFOLDERS` | Subfolders for 1G1R games: `none` or `alpha`                                                 | `none`  |
| `REGIONS_ONE_STRICT`     | Elect 1G1R games whether you own them or not                                                 | `false` |
| `REGIONS_ALL_ARCADE`     | Arcade set types for the main directory: `bios`, `parent`, `clone`                           |         |
| `REGIONS_ONE_ARCADE`     | Arcade set types for the 1G1R directory: `bios`, `parent`, `clone`                           |         |
| `ARCADE_CLONE_STUBS`     | Write an empty ZIP for each clone of a merged arcade set: see [Arcade](arcade.md#clone-stubs) | `false` |
| `INFER_CLONES`           | Group games by title for 1G1R when their DAT has no Parent-Clone data                        | `false` |
| `PREFER_PARENTS`         | Favor parents in the 1G1R election                                                           | `true`  |
| `PREFER_REGIONS`         | Favor games released in more (`broad`) or fewer (`narrow`) regions, or neither (`none`)       | `none`  |
| `PREFER_VERSIONS`        | Favor `new` or `old` revisions, or neither (`none`)                                          | `new`   |
| `PREFER_FLAGS`           | Flags to favor in the 1G1R election (eg: `Rumble Version`)                                   |         |
| `DISCARD_CATEGORIES`     | DAT categories to discard (eg: `Demos,Coverdiscs`)                                           |         |
| `DISCARD_FLAGS`          | Flags to discard (eg: `Virtual Console`)                                                     |         |
| `DISCARD_RELEASES`       | Releases to discard (eg: `Beta,Proto`)                                                       |         |
| `ELECTION_ORDER`         | The 1G1R election criteria, best first: `region`, `language`, `refresh_rate`             | `region` |
| `LANGUAGES_ALL`          | Languages to keep, for games that list theirs (eg: `En,Ja`)                              |         |
| `LANGUAGES_ONE`          | The language order for the election, most wanted first (eg: `Fr,En`)                     |         |
| `GROUP_SUBSYSTEMS`       | Put every variant of a system in the same directory                                          | `true`  |
| `GAME_SUBFOLDERS`        | Put games in folders named after them: `never`, `multiple` (those stored as several files) or `always` | `never` |

`sort-roms --regions` and `--1g1r` override `REGIONS_ALL` and `REGIONS_ONE` for one run.
