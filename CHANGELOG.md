# 0.27.0

## Features

- Switch alloy recipes edit RomFS and ExeFS files in NSPs and XCIs using the keys stored by `import-keys` (#506)
- Wii U alloy recipes edit the files of a disc's game partition using the keys stored by `import-keys` (#506)
- Alloy recipes can edit files on PS2 DVDs and PSP UMDs and stream the resulting ISO into an ORE store (#506)
- Vita alloy recipes can rebuild game cards and edit plain files within their existing exFAT allocations. PFS titles are preserved unchanged (#506)
- Wii alloy recipes edit files in the DATA partition of a disc using the common keys stored by `import-keys` (#506)
- Alloy recipes can edit GameCube discs with `gcm` 1 and stream the result straight into an ORE store (#506)
- `import-roms` adds a file no DAT lists to a custom system, as a new game named as `create-dats` names it: `import-roms --system "Nintendo - Switch" update.nsp` is all a new dump takes. A Switch update or DLC goes in the `(Updates)` or `(DLC)` system, created if missing. Systems imported from a `create-dats` DAT are custom from now on, and `config --system <NAME> --set CUSTOM_SYSTEM true`, the web UI or MCP marks any other but an arcade one (#725)
- The web UI comes back to the last system and game selected, and its address links to them by name. **Files on disk** shows a file's whole path on the server and the ROMs of the game it holds, with **Copy path** and **Download stored file**. The desktop app now remembers these, the theme and the panels' sizes between two starts (#683)
- The web UI fits small screens: a tablet shows two lists at a time and a phone one, from the systems to the games to a game's files, and **Back** returns to the last one with its filters and its place. The library totals collapse to one line on a short screen, and each count of complete, incomplete, wanted or ignored games opens the list of the systems they are in (#682)
- The settings start with what to do with a title's releases: **Keep all releases**, **Pick one and keep alternatives** or **Move unwanted releases to Trash**, shown on a title of your library, each release with where it goes and why, before you apply it. They warn when a DAT doesn't group releases and `INFER_CLONES` is off, and a system's settings tell its own values from the global ones, with a way back to those: `config --system <NAME> --inherit <KEY>` on the command line, `inherit` in MCP's `set_setting` (#680)
- The web UI shows what a sort would do before it does it: **Review sort…** lists the files going to 1G1R, the system folder and Trash, or coming back from it, with their paths and the setting that decided. Only the reviewed sort is applied: when files or settings changed since, nothing moves (#677)
- `check-roms --report-only` lists corrupt, missing and unreadable files and damaged ORE stores without moving, repairing or recording anything, and `--strict` exits with an error unless every file is verified. The CLI, the web UI and MCP all end with the files that passed, failed, moved to Trash, were repaired or were skipped, with their paths and what to do next. The web UI says what a check does before it starts (#678)
- The web UI tells converting the library from exporting a copy: **Convert library files…** names the system, its current formats, how many games each format converts or skips, and what happens to the originals, and ends with the games converted, skipped and failed and the space saved, as MCP does. **Export a copy…** gives the `export-roms` command for a system or a game, quoted for your terminal. `convert-roms` also ends with these counts (#679)
- The web UI shows what **Purge ROM files** would do before it does it: every file and record by folder and reason, with its full path and size, the Wii U update partitions that go with them included. Only what was reviewed goes: when a file was added, moved or changed since, nothing is purged (#671)
- The web UI and desktop app show queued and running jobs across windows and reconnects. Each DAT upload reports one final summary, including all-skipped uploads (#664)
- The web UI's ROM info modal shows what the ORE holding a ROM records about itself: its writer, profile, codec, store, file index, how its areas are stored, the writer's steps and the hashes it recorded. It also says when rebuilding it today would change it: a store, profile or codec setting changed since, keys imported that would decrypt it, or a file index a newer writer may add. MCP clients get the same from `get_ore_details`
- `import-keys` takes a console's `seeddb.bin`, and 3DS eShop titles encrypted with a seed are stored decrypted in ORE, as are NCCHs under an application's fixed key and NCCH version 1 (#290)
- Emulators can request a decrypted view of 3DS cards and eShop titles stored decrypted in ORE. Original exports and identity hashes stay unchanged (#290)
- When the imported keys decrypt a 3DS card's game partition and its NCCH hashes check out, ORE exposes its plaintext ExeFS and RomFS files by path. ORE regenerates verified RomFS level 2 hashes on read, saving about 0.8% of a card. These cards need a reader supporting `sha256-ctr` on 3DS (#543, #545, #546)
- Encrypted 3DS cards convert to ORE stored decrypted, with Azahar's `aes_keys.txt` imported: each partition's ExeFS and RomFS decrypted under its own key, every hash checked first, and cut at its files as a decrypted card is, so a store shares its files with the decrypted card's; without keys, or when a hash fails, a partition is kept as it is, and the ORE gives back the encrypted card byte for byte (#543)
- `export-roms -f CIA` packs a 3DS eShop title's CDN folder, loose, archived or in an ORE, into a CIA, given its ticket, and copies one imported as a CIA; a CIA's CDN folder keeps its ticket as the CDN serves it, its certificates appended, which packing needs, and a title without its ticket is packed with a generic, unsigned one, as GodMode9's "pirate legit" CIAs are, from the title key in your console's `encTitleKeys.bin` and the XS certificate in its `certs.db`, both taken by `import-keys` (#290)
- 3DS eShop titles convert to ORE, from their CDN folder or a CIA, which is unpacked into its CDN folder first, and come back as the CDN folder, its ticket kept as `cetk`; with Azahar's `aes_keys.txt` imported, each content is stored decrypted, its NCCH's ExHeader, ExeFS and RomFS under their own keys, every hash checked first: a test library's contents took 48% of their size where they took 100%, and an update 0-4% of a store holding the one before (#290)
- An alloy whose system keeps its ORE store, whose base is an ORE and which is a 3DS or DS card or a cartridge ROM is built straight into the store as a thin ORE, its image never written out: a 3DS undub writes about 9 MiB rather than 1 GiB, and adds only the chunks its inputs lack (#502)
- Switch OREs can rebuild verified PFS0 and RomFS hash tables on read. Files using this feature require a reader that supports `sha256-ctr` (#520)
- Switch OREs with decrypted NCA headers expose files even without an index. They carry the console-wide header key and require a reader supporting XTS (#519)
- ORE can index files inside DS, plaintext 3DS, Vita and Switch images for emulators to read by path. Existing readers can still restore the original image (#522)
- A Switch XCI or NSP converts to an ORE cut along its decrypted file systems, each ExeFS and RomFS file starting chunks of its own, so it is stored as the game's files, for alloys and file-level mods to build on; its size is the same within 0.1% (#497)
- A DS card converts to an ORE cut at its files, each file and overlay starting chunks of its own, so a store shares them between a game's versions and the alloys built from it: four undubs add 20% less to a store of their bases, and a test library's store of 90 cards is 1.0% smaller, for standalone OREs 0.7% larger
- `import-patches` automatically keeps a verified FLUX delta (`.flux`) beside each BPS, IPS or xdelta3 patch it can apply. `alloyrs` converts those patches and builds recipes that patch a whole image or individual files (#504)
- `import-patches` imports alloy recipes with their files, loose or together in a ZIP. The web UI accepts the ZIP, `sort-roms` and `purge-roms` keep the files with their recipe, and `check-roms` verifies the pinned output (#511)
- DS alloy recipes build with the `ntr` 1 builder: system files, overlays and NitroFS files are taken, replaced, added or deleted, the FNT, FAT and header rebuilt, every file kept where the base card has it; a recipe without ops gives back each of the 86 retail cards it was tried on byte for byte, DSi-enhanced ones only unchanged (#506)
- 3DS alloy recipes can take or delete ExeFS files, including `exefs/.code`, alongside RomFS edits. The builder keeps the base card's code compression flag (#503)
- `import-patches` imports alloy recipes, a `.toml` from the [oxyromon-alloys](https://github.com/alucryd/oxyromon-alloys) repository, on the ROM of their first input, found by SHA-1 with every other input, and builds the game each makes as a custom game of that system, checked against the recipe's pinned output, reading OREs in place; `export-roms --patch` leaves recipes out, and `purge-roms` warns when an input it removes leaves a recipe unbuildable (#502)
- Alloys, games made from other games' files by a recipe, start with the `alloy-rs` crate and its `alloyrs` CLI, unpublished for now: a TOML recipe names its inputs by SHA-1 and takes, replaces, adds or deletes files of the base's tree, a folder laid over the base's as LayeredFS lays it, and the 3DS builder builds a decrypted card's RomFS again, its hashes with it; a recipe without ops gives back each of the 38 retail cards it was tried on byte for byte
- `refresh_rate` ranks in the 1G1R election on systems the annotations mark with a video standard: annotated `60` and `50/60` PAL60 releases come first, then those whose regions infer a rate (60 Hz for US, JP, KR, TW and BR, 50 Hz for Europe and AU), then the unknown ones, and annotated `50` releases last, so a PAL user finally elects the 60 Hz release that ships their language (#429)
- `import-metadata` imports the annotation files of the [oxyromon-metadata](https://github.com/alucryd/oxyromon-metadata) repository, the per-release languages and refresh rates DAT names don't carry: keyed by ROM SHA1 they survive DAT renames, and in the 1G1R election the annotated languages win over the name's tags, and the name's tags over unknown (#428)
- `import-dats --into <SYSTEM>` adds the games of a supplement DAT to an existing system as custom games, which its official DAT updates keep, so the games that fill a gap in an incomplete DAT survive them; an update listing a custom game's ROM set again replaces it with the official game, and MCP's `import_dats` takes `into`
- `import-roms --in-place` (and MCP `import_roms` with `in_place`) adopts existing merged arcade ZIP sets (including Zstandard-compressed ZIPs) directly inside the system's or global `ROM_DIRECTORY` without extracting them, switching `Split` systems to `Merged` automatically so `sort-roms` and `rebuild-roms` can manage them normally (#437)
- PS Vita game cards convert to and from ORE, as BlackFin, PSVgameSD or VCI dumps or images alone, each file of the card cut apart so that a store shares it; a dump with a header is matched by the image it holds, as the PSVgameSD DAT lists it, and comes back under its own extension
- Switch game cards and NSPs convert to and from ORE, byte for byte, their NCAs decrypted with your imported Switch keys and their keys carried, or kept as they are without them (#445)
- PS Vita game cards import against No-Intro's PSVgameSD DAT from a PSVgameSD or VCI dump, matched by the image behind its header and kept whole, as a `.psv` or `.vci` under its game's name; a BlackFin dump imports against the BlackFin DAT as it is, as before
- `ARCADE_CLONE_STUBS` has `sort-roms` write an empty ZIP for each clone of a merged arcade set, beside its parent's, so that RetroArch lists the clones as well: MAME, HBMAME and FBNeo cores load them from their parent's ZIP
- The web UI follows changes to the collection from anywhere, the command line and MCP over stdio included, a few seconds after they settle and at least every 30 seconds during a long job
- The ORE cores workflow also builds the libretro cores' `.info` files with `ore` added, which RetroArch needs to offer a core an ORE
- The ORE cores workflow builds the cores for Windows x86_64 as well; `ore_cores_windows.sh` cross-builds the MinGW ones locally
- `convert-roms` and `export-roms` accept `--game-exact <NAME>` to select complete games by exact case-sensitive title without SQL `LIKE` wildcard matching (`%` and `_`), repeatable without prompting and mutually exclusive with `--game`
- `convert-roms` converts Dreamcast GDI sets, loose or in a 7Z or ZIP, to CHD, their `.gdi` sheet staying loose, and back to their tracks with `ORIGINAL` or to an archive with `7Z` and `ZIP`
- `export-roms` exports a Dreamcast GDI set kept loose or in a 7Z or ZIP to CHD, and to `GDI` and `ORIGINAL` in a folder named after its game, where two sets that both have a `disc.gdi` stopped the run or replaced each other's files. `GDI` takes archived sets and those with `.iso` tracks too, and no longer copies files that the sheet does not list, such as `IP.BIN`. `GDI` and `CHD` skip a set with a warning when its sheet is damaged or does not fit its tracks, and `ORIGINAL` copies it as it is
- `export-roms --patch` applies the patches imported with `import-patches` when exporting to `ORIGINAL`, `ZIP` or `7Z`, discs included, in import order under the ROM's own name; a BPS made for the headerless ROM applies with the DAT-declared header off, a ROM whose patch fails is left out, with the rest of its game's archive, rather than exported unpatched, and a patch may write at most four times its ROM's size plus 256 MiB, so a malicious one cannot fill the disk (#451)
- `export-roms --strip-header` strips a system's DAT-declared header when exporting to `ORIGINAL`, `ZIP` or `7Z`, verifying each ROM against the DAT's unheadered size and hashes while leaving already-headerless ROMs and your library untouched
- NUP containers of decrypted Switch and Switch 2 dumps are read by nup-rs: `create-dats` lists each as one game, `<Name> [<title ID>] (v<version>)` after the game it bundles, the display version of its newest update that records one as the version, the title ID as the serial, and the updates and DLC it holds in the description, and `check-roms` also checks each file inside against its SHA-256 (#425)
- `create-dats` names a Switch NSP, NSZ or XCI after the title it holds, an XCI after the game on its card, read with your Switch keys: `<Name> [<title ID>]`, plus its file name's region tag and `(Update) (v<version>)` or `(DLC)`, updates and DLC in DATs of their own, `<System> (Updates)` and `<System> (DLC)`, its title ID the serial and its version number the version, and lists an NSZ as the NSP it holds; a file name without a region tag takes the regions whose boards rated the game, and a game of several languages a language tag, both from its NACP, its titles Deflate-compressed in recent updates, Polish and Thai among its languages, and its updates and DLC follow it (#424)
- `export-roms -f NONPDRM` exports a PS Vita PSVgameSD or VCI dump, loose or in its ORE, as a NoNpDrm folder named after its title ID: the game's folder as the card holds it, with a `work.bin` license made as Vita3K makes it from the card's own, the card keys in the dump's header and the imported `vita_bind_key` (#485)
- `export-roms -f PSV` exports a PS Vita VCI dump, loose or in its ORE, as the PSVgameSD dump of the same card, byte for byte as PSVgameSD writes it, its header made from the VCI header's card keys
- A PS Vita game card's PSVgameSD or VCI dump converts to ORE with its game's files decrypted, given the PS Vita keys `import-keys` now takes as `vita_*` lines, its game's key and each file's mask carried so that it reads and exports byte for byte with no key, and a game decrypted whole or not at all; a test library's VCI dump takes 71.0% of its size where it took 77.0% (#485)
- The Vita3K libretro core plays PS Vita game card OREs from its `feat/ore` branch, installed or run without installing, which the ORE cores workflow builds: smelt lists the card's files, its game decrypted when the ORE stores it so
- `create-dats` lists a PS Vita game card's PSV or VCI dump as the image it holds, an IMG, as No-Intro's PSVgameSD DAT does and `import-roms` hashes it, and a BlackFin dump whole, each named after its game's title, read without keys from its `param.sfo`, which the card leaves plain, else after its file, with its file name's region tag or the one its title ID's prefix stands for, and its title ID as its serial; a DAT named `Sony - PlayStation Vita (VCI)` converts its dumps to and from ORE, as the PSVgameSD one does

## Improvements

- Listing files in a large ORE directory is faster, including on existing images (#761)
- In the web UI, each file of **Files on disk** has one control on its row, the arrow that opens it: **Download stored file** is inside (#723). Hints that said what the controls already say are gone, such as those on downloads and uploads (#724)
- The ORE `stream` profile keeps small hash tables ahead of large Switch sections so sequential reads can decode the data once (#763)
- In the web UI and desktop app, choose **Incomplete** to see just those games in one click. The Games panel counts each completion state, and a check keeps only the games a 1G1R sort picked. The games your sorting preferences ignore are no longer in the list: a button beside the search opens them in a dialog (#681, #721)
- The **Systems** card of the web UI has the filters of the **Games** card, by completion and by name, in a library of eight systems or more (#722)
- The guides keep checks, backups and permanent cleanup apart, with a list to go through before emptying `Trash`. They cover what to back up, recovering from an interruption, and restoring a sorted release, a damaged file or a removed system, and each command page starts with what it reads, moves, replaces and deletes (#685)
- The web UI is easier to use from the keyboard and with a screen reader: Tab stops once at each list instead of at every row and menu, Page Up, Page Down and the menu key work, and each button names its row, as in "Game actions for Signal Lake". The focus stays in place when its row scrolls away or is updated, and returns to it after a dialog, with a ring that also shows on the selected row (#684)
- The welcome screen of the web UI says which DAT cartridges, discs and arcade games need, and offers practice files to try an import offline. A system without files shows that its list is a catalog, and where the first ROM goes, and a DAT that was skipped says what to do next (#673)
- The web UI's ROM import shows which system files are matched against, and lets you pick one, as headered dumps need. It takes several files at once, keeps those that failed to upload for another try, and says what happens to archives and to files that match several games (#674)
- `import-roms` ends with a summary of what it did, the same in the CLI, the web UI and MCP: the games imported, whether they are complete, and the files added, already present, without a match, needing a choice or failed, with the files inside an archive counted apart. The web UI no longer says "Imported" for an upload that added nothing: it offers **Show game** after a match, **Check DAT and system** without one, and lists each file in the bell. A file nothing matches is reported once, where it was once per checksum (#670)
- `oxyromon` alone shows where the library is and what to do next, where it printed nothing. `--help` groups the commands by task, `info` starts with what you own against what the DATs list and with each system's name, completion and directory, and a system name that selects nothing gets the close ones listed (#675)
- The quick start and the README create the library directory first, show what each step prints and end with one verified game. `config --set` names a directory that does not exist, suggests creating it and says that the setting was not changed (#672)
- `server` prints the address to open in a browser and how to stop it, in logs as well, and warns when it listens beyond loopback, as it has no sign-in (#686)
- The web UI and desktop app guide the first DAT import, show filtered game counts and missing ROMs, and let you collapse the library totals.
- A refreshed controller logo, illustrated README and quick start follow one game from import to export. The comparison distinguishes the formats Igir reads from the ZIPs it creates.
- Smelt uses less memory when listing files in large OREs by keeping one copy of each path across clones (#762)
- Matching a file by MD5 no longer reads every ROM of the database when SQLite's statistics are out of date
- `./archify.py` refreshes the local architecture diagram and its interactive diagnosis from the current commit
- ORE read-ahead bounds the records it scans for the next compression group. Reading thousands of small files in order no longer scans the rest of a dense group for each file (#525)
- Writing a 3DS card as an ORE reads it once: its RomFS level 2 hashes are checked as it is encoded, about 0.9 GiB less read on a 1 GiB card (#507)
- ORE uses less metadata for DS, 3DS, Vita and Switch games with many files. A store can reuse unchanged Switch files even when their position within an encryption block changes (#521)
- A 3DS card converts to an ORE cut along its file systems, each file starting chunks of its own, and its RomFS hashes recomputed on read rather than stored: 0.8-1.2% smaller a card, and a test library's store of 44 cards 31.2 GB where it was 31.7 GB, its dedup 13.6 GB where it was 13.2 GB (#496)
- `import-dats --into` renames a custom game: a game of the supplement with the same ROM set as one of the system's custom games, by hash and size whatever the game's and ROMs' names, takes its place, its files are matched to it and its patches follow, and an import that would skip the new game, a parent it names missing say, is refused
- The web and desktop UIs' settings edit ORE's: `ORE_STORE`, `ORE_STORE_BATCH`, `ORE_STORE_PARITY`, `ORE_PROFILE` and `ORE_COMPRESSION_ALGORITHM`, through new `setOreStoreBatch`, `setOreStoreParity`, `setOreProfile` and `setOreCompressionAlgorithm` GraphQL mutations
- Archive work reports what it costs: creating a ZIP or 7z, extracting an entry, hashing one or a whole archive in memory, renaming, deleting and copying entries all count bytes on a bar sized from the input or the archive's directory, where the helpers ran under a spinner or no bar at all (#461)
- Moving OREs into a store reports its commits: each batch's sealing and parity get a bar of the bytes the batch has yet to write, as `convert-roms` already did, and a store recount shows a count bar of the OREs it walks, where the sync sat at 100% and the recount on a zero-length bar (#461)
- Compressing to ORE moves its progress bar steadily rather than in bursts, and finishes sooner: each group compresses in the background while the next is read (#298)
- ROMs in ZIP archives, Zstandard included, are hashed in memory in a single pass rather than extracted to temporary files, when importing them, checking them without a header, and telling apart same-named ROMs of a merged set in `check-roms`, `export-roms` and `rebuild-roms` (#436)
- DAT imports keep Redump's serials and version for each game, and `import-irds` matches an IRD to its game by serial, then version, rather than by title alone, so releases sharing a title no longer need picking by hand
- The documentation has pages on how oxyROMon works, keeping a library up to date, troubleshooting and the architecture, with diagrams, and examples for the main commands. Its `--system` examples now carry the `%` they need, and lists are set with `config --add`

## Changes

- GraphQL's `purgeRoms` requires `reviewed`, the fingerprint of the `purgePlan` it applies (#671)
- `purge-roms` goes on when a file can't be deleted, then fails and names the files that remain, where it stopped at the first one (#671)
- The loose files of a Dreamcast GDI set are in a folder named after their game, whatever `GAME_SUBFOLDERS` says, so that two games or discs can each have their `disc.gdi` and `track01.bin`: `import-roms` and `convert-roms` put them there, and `sort-roms` moves those already in a library
- `purge-roms` prompts default to No, and its help, guide, MCP tool and web dialog say which options permanently delete files: `--orphan` does, outside `Trash` as well, and `--foreign` deletes files that aren't ROMs. MCP's `purge_roms` needs `confirm: true` whatever it purges (#668)
- `download-dats --nointro` without `--update` fails and names the update check and the manual import, where it printed `Not supported` and succeeded. So does `--nointro` with `--force` or `--save`, which did nothing. The help says that No-Intro DATs are only checked for updates (#676)
- `convert-roms -f ORIGINAL` skips a DVD, hard disk, LaserDisc or single-track CD CHD with a warning when the file it would write already exists, where it replaced that file
- The web UI's statistics card is a compact Library card showing the whole library rather than the selection, in three columns of rows: systems, games, ROMs, files and patches; the games' completion, a progress bar over complete, incomplete, wanted and ignored; and the sizes, each as declared → on disk, what conversion saved, and the stores' dedup savings and parity cost once one exists; a system's own figures are in its info modal. The server keeps each ORE's sizes between refreshes until the ORE or its store's index changes, so a refresh with nothing changed reads no ORE
- The web UI uses Web Awesome 3.16.0, and its free-form list settings take tags in a `wa-tag-input`
- `ELECTION_ORDER` replaces `LANGUAGE_FIRST` with the ordered criteria of the 1G1R election, `region`, `language` and `refresh_rate`, and `LANGUAGES` and `PREFERRED_LANGUAGES` are renamed to `LANGUAGES_ALL` and `LANGUAGES_ONE` to match `REGIONS_ALL` and `REGIONS_ONE`: `LANGUAGES_ALL` now filters every election, but demotes rather than drops a group's last releases, so a game whose only releases speak unwanted languages still makes 1G1R; a saved `LANGUAGE_FIRST` migrates to `language|region`, or to `region`, its default (#427)
- `convert-roms` integrity-checks every converted file by default and reverts the conversion when the check fails, so a lossless original is never deleted on a bad output; `--check` is replaced by `--no-check` to skip it, and MCP's `convert_roms` and the `convertRoms` mutation take `noCheck` (#398)
- The check after `convert-roms` compares a ROM in a ZIP archive with every hash its DAT lists, CRC32, MD5 and SHA1, rather than one, so a ROM whose CRC32 matches but whose MD5 or SHA1 does not now fails it, and its conversion to ZIP is reverted; a ROM of a system whose DAT declares a header is still extracted and checked by one hash (#436)
- `sort-roms` and `purge-roms` commit each move and each delete the moment it lands, in a transaction of its own, so a full disk, a permission error or an interruption partway through no longer rolls the database back over the files it has already moved or deleted; `sort-roms` releases the write lock before its confirmation prompt and the moves, and declining the prompt now keeps the sorting states it had planned and the completion they bring (#471)
- `convert-roms` commits a conversion before it deletes the files it replaced, so a failed deletion or an interruption leaves a stray file behind rather than a row pointing at a deleted one; a recompressed file, or an ORE taking the name of the file it replaces, replaces it in one rename. `import-roms` commits each file of a Wii U title the moment it is moved, as `sort-roms` does, and updates its game's completion when a later file fails (#471)
- `convert-roms` and `export-roms` skip a game held in several CHDs with a warning, such as an arcade game of two disks in `export-roms`, where they stopped the run or took its first CHD for the whole game
- `convert-roms` to 7Z, ZIP and ORE, and `export-roms` to `ORIGINAL`, GDI, ISO, 7Z and ZIP, skip a game with other loose ROMs beside its CHD, such as an `.sbi` file, with a warning that names one, where they left those ROMs out, reverted the conversion or stopped the run; a GDI set is the exception, which `convert-roms` packs whole in a 7Z or ZIP
- `convert-roms -f ORIGINAL`, `convert-roms -f CHD --recompress` and `export-roms -f CHD` take the CHD of a game that also has other loose ROMs, such as an `.sbi` file, and leave those as they are, where they stopped the run; the last two skip the CHD of a Dreamcast GDI set with a warning

## Fixes

- `import-patches` no longer holds up the server's other work while it puts the files of a large alloy recipe in place (#667)
- `convert-roms`, to any format but `7Z` and `ZIP`, keeps an archive that holds every file another game of the system lacks, as when two games list the same files, and tells which game to import it for. It deleted it with the game converted (#662)
- A crafted request to the server's `/mcp` address no longer stops the server: `serde_json` is updated past three advisories (#726)
- `convert-roms`, and `import-roms` with a `PREFER_FORMAT`, skip a game with a warning when a file that is not its own is where the new one goes, except to `7Z` and `ZIP`, as when the CUE sheets of two discs have the same name, or a loose track has the name of one restored to `ORIGINAL`. They replaced the other game's CHD, ORE, CSO, ZSO, RVZ, NSZ, WUX or original file, then stopped at `Failed to store`, and `check-roms` moved the file to `Trash`
- Resizing the web UI's window between its wide and narrow layouts no longer raises errors (#682)
- The web UI declares its text as English whatever the browser's language, so that screen readers read it as such. Sizes and numbers still follow that language (#684)
- Choosing an action in a menu of the web UI with Enter or Space runs it (#684)
- The menu button of the web UI's **Systems** header lines up with those of the rows below it, and the **Games** header is as tall as the others (#720)
- `ZZ` in `REGIONS_ALL` keeps every release when `REGIONS_ONE` is empty too, as documented: they went to `Trash` (#680)
- A system whose name has a `_` or a `%` is selected alone when its whole name is given, in every command and in the web UI: these stood for any text, so that another system could be selected with it (#674)
- `purge-roms --missing` keeps the files of a `ROM_DIRECTORY` that is missing or empty, as when its disk is not mounted, where it forgot the whole library, and `check-roms` skips its systems. The `ROM_DIRECTORY` setting stays too, where any command replaced it with the default (#701)
- `purge-roms --missing` keeps the files behind a folder that is a symlink leading nowhere, as when its disk is not mounted, a `Trash` or a system's folder included, and warns, where it forgot them all
- `check-roms` takes a file it moves to `Trash` away from its game, which is incomplete until a good copy is imported. The game kept the damaged file: `import-roms` skipped a good copy, or deleted it with `--delete`, and `sort-roms` moved the damaged file back (#698, #699, #700)
- `check-roms` checks a 3DS title's CIA by the contents and the TMD that its DAT lists. It compared the whole file with one of them, so every such CIA failed and went to `Trash`, where `purge-roms --trash` deleted it
- `check-roms` checks a PS Vita PSV or VCI dump that its DAT lists whole, header included, by the whole dump, loose or in its ORE. It compared the image behind the header, so a sound dump imported with `--as-is` went to `Trash`, and `convert-roms` did not convert it to ORE
- `import-roms` finds a PS Vita PSV or VCI dump that its DAT lists whole, header included, loose or in its ORE. It matched the image behind the header only, so it found no such ORE, and a loose dump only with `--as-is`: `--trash` moved a sound one to `Trash` and `--delete` deleted it, and a DAT update that renamed its game sent it to `Trash`
- `check-roms` goes on past a missing or unreadable file of any format, where it stopped at the first one that was not a CHD, and records each move to Trash as it makes it: an interrupted check left moved files under their old paths in the database (#678)
- `import-roms` matches a folder with one `.gdi` sheet as one Dreamcast game: a track, a sheet or an `IP.BIN` that several games list goes to the folder's game, where it was asked about, skipped with `-u skip` or given to another game with `-u first`. When the library has the sheet already, the files its game has stay in the folder, even with `-t` or `-d`
- `import-roms` stops before it reads a file when there is no DAT to match against, where `--delete` deleted every file it was given. With `--system` matching several systems, `--trash` and `--delete` wait for all of them, where the first took what only the second lacked, and importing a single file no longer fails once the first system took it (#669)
- `export-roms` replaces a hard link or a symlink in the output directory when it copies a file as it is, such as a loose ROM, or a CHD to `CHD`: it wrote through the link, which emptied the library file being exported, or overwrote another. An earlier export is kept when such a copy fails
- `server` explains why it can't listen, with the address, the system's reason and another port to try when the port is taken, where it panicked (#686)
- If a game or ROM list fails to load during patch import, the web UI and desktop app let you retry without selecting the patch file again
- Filtering a long game list after scrolling down can no longer put the visible range past the end of the filtered list and freeze the web UI
- A damaged CHD whose hunks refer to one another in a loop is reported as corrupt, where reading it crashed oxyromon, and so is one that refers to a place past its parent's end, which could read as another part of the parent; one whose header counts more hunks, or a larger map, than its file can hold is refused before memory is taken for them, up to 4 GiB
- `import-roms` matches MAME `<disk>` CD CHDs by CHD SHA-1 without extracting to CUE/BIN, places arcade DVD CHDs in `<game>/` subfolders as it does hard disks and LaserDiscs, and keeps the dots in a DVD, hard disk or LaserDisc `<disk>` name, which it cut at the last one: `cap-33s-2.v1` became `cap-33s-2.chd`; a CHD whose `<disk>` is not imported yet goes to that disk before its image is matched, so a Redump CHD a software list also lists as a disk goes to the software list unless `-s` narrows the search to the Redump system; a CHD whose `<disk>` is imported already still goes to another system whose game its image is, a Redump CD a software list also lists, matched by its tracks for a CD and by the data SHA-1 its header records for any other type, and is a duplicate only when none is, or when it is a CD delta whose parent's CHD is not beside it, so that its tracks cannot be read: moved to `Trash` with `-t`, deleted with `-d`, left where it is otherwise; the CHD of a game imported already, a `<disk>`'s or any other, is that game's file and no duplicate of it, and is left where it is, whether it is imported again with `-f`, through a symlink, in a symlinked folder or in a system's own `ROM_DIRECTORY`: a `<disk>` not imported yet that lists it, or another system's game, takes it only through a symlink to it in its own place, and the output names the disk such a symlink is registered for when it is not the one chosen
- `import-roms` places the `<disk>` CHD of a system that is not arcade where `sort-roms` puts it, named after its game, or, for a game of several disks, in its game's folder under the disk's name, as arcade does, so neither two games whose disks share a name, such as `cdrom`, nor two disks of one game overwrite each other; a disk CHD whose place another file holds, or a symlink, even one to that CHD, is left where it is, and only a broken symlink is replaced; `import-dats`, moving a disk CHD after a renamed game to a place another file holds, replaces nothing either, and moves the CHD to `Trash`
- `sort-roms` files each `<disk>` CHD of a game of several, in a system that is not arcade, in its game's folder under the disk's name, `<game>/<disk>.chd`, instead of stopping because two of them would both be moved to `<game>.chd`; the only disk imported of such a game, which it had named after the game, moves into the folder too
- `check-roms` includes MAME `<disk>` CHDs and verifies them in place against their CHD SHA-1 instead of skipping them, a clone's delta CHD through its parent's CHD, in the same folder or its parent's; a delta CHD whose parent's CHD is not in the collection, is missing, cannot be read or fails its own check, cannot be verified, and is skipped with a warning rather than failed, the summary counting it
- `check-roms` fails a CHD that does not open as one, cut short or with a damaged header or map, and moves it to `Trash`, instead of stopping the whole check on it
- `check-roms` fails the CHD of a CD that holds more or fewer tracks than its game, and moves it to `Trash`, instead of passing it when the tracks it compared were right, and `convert-roms -f CHD --recompress` checks every track of the new CHD rather than the first
- `check-roms` checks the CHD of a Dreamcast GDI set by its tracks extracted as GDI, then as CUE/BIN if those do not match, instead of moving a good one to `Trash` for its `.raw` or `.iso` tracks. The tracks must be in the order of the `.gdi` sheet, unless it is archived or damaged; a damaged sheet goes to `Trash` alone
- `check-roms` skips a CHD whose file is not there, deleted or behind a symlink that leads nowhere, with a warning, neither checked nor moved, instead of stopping the whole check on it: `purge-roms -m` forgets it, unless a folder above it is such a symlink
- `check-roms` skips a CHD whose file the operating system will not open, for want of a permission or through a symlink that loops, with a warning that gives the error, instead of stopping the whole check on it
- `check-roms` keeps a CHD linked to several disks, as `import-roms` left one that it saved two disks of one name to, as the disk it holds, and lets go of the others, which then read as missing, their games no longer complete in whichever system lists them; one linked to a game's image too, a Redump game's that a software list also lists as a disk, stays as long as it holds that image
- A missing MAME `<disk>` no longer gets an empty file created for it, as an empty ROM does: the commands that compute completion again, `import-roms`, `sort-roms` and `check-roms` among them, did so, and could then stop on a `UNIQUE constraint failed` error, `check-roms` with files already moved to `Trash` that the database still listed in their old place; the empty files an earlier version created stay until `purge-roms -o` deletes them
- `export-roms` and `import-patches` read a split clone's CHD whose parent's CHD is in its parent's folder
- `export-roms` to `ZIP` and `7Z` packs a game's archive apart and then replaces the one in the output directory, where it added to that one: a second export stopped with "Duplicate filename" or put every ROM in the 7Z again, and through a hard link or a symlink a ZIP of the library got the files. Now a link there is replaced and what it leads to is left alone, an earlier export is kept when the packing fails, and the export stops rather than pack a game over an archive of the library itself
- `export-roms` stops when the output directory is a folder of the library, one that holds its files or one above them, up to `ROM_DIRECTORY`. It overwrote a library file that had the name of an exported one, such as another system's, and `check-roms` then moved that file to `Trash`
- `import-roms` leaves the files the library uses where they are: `-f` with `-t` or `-d` trashed or deleted the files of a library imported again, its games still complete, and `-f` alone moved a file two games share to the second one's name; `-t` and `-d` alone took the files of a system whose folder is a symlink, and the `.update-partitions` a legacy lossless WUA needs; without any flag, an imported file that had become empty was deleted, an altered Wii U ticket moved to the store of tickets, and a symlink to a library file could be moved over that file, as `sort-roms` could do too
- `import-roms` no longer replaces another file at the place of the one it imports: two games of a system, or two systems sharing a directory, can list a file of the same name, and the second one imported replaced the first one's, both games then complete, as it did a file the database does not know; both files now stay where they are, with a warning; `import-dats`, moving a file after its renamed game, puts it in `Trash` rather than over another one, and `import-patches` fails rather than put an alloy's image over one
- `import-dats` moves files whose games or ROMs trade names, or take a name another one leaves, to their new places, and keeps a cue sheet that an update rewrites under the name it had. The files whose new place was not free yet were left in `Trash`, their games incomplete; `import-roms -f` could import them again, but not a cue sheet to rewrite
- `import-dats` keeps the files of a renamed game that other games list too, such as a GDI sheet or a silent track: it said "Multiple matches, skipping", put them in `Trash`, and left the game incomplete. They now go to the game their own became, told by the ROMs it had; when nothing tells several games apart, a file goes to the one with the closest name. An archive whose files are extracted always goes to `Trash`: one extracted whole stayed at its place, unknown to the database
- `sort-roms` no longer replaces another file at the place it moves one to: it destroyed a file the database knows and stopped on a `UNIQUE constraint failed` error, and replaced one the database does not know without a word; the file to move, with its patches, now stays where it is, with a warning, and the rest is sorted, while a file that is itself about to move makes way first
- `sort-roms` gives each game its own copy of a file that games share and want in different directories, as when `GAME_SUBFOLDERS` puts each in a folder or 1G1R keeps only one of them: it moved the file for one game and stopped, and the next run moved it back for the other, or it took a kept game's file to `Trash` along with an ignored one's; a game whose own file was replaced by another game's of the same name is now listed as missing it
- `sort-roms` uses a file with the same bytes that the database already has at the new place, and the games then share it: two copies that went to one place, as after `GAME_SUBFOLDERS` is set back to `never`, stopped the run with the systems after it unsorted, or one stayed in `Trash`; two copies in each other's place, as a changed 1G1R region leaves them, exchange their games, where `purge-roms --trash` deleted the elected game's; two systems in one folder share such a file too, where sorting one of them could take it from the other's game; a copy no game uses stays until `purge-roms` deletes it; of two different files for one place, one now moves and the other stays, with a warning, and two patches that would get one name stay with their ROM or archive; an archive never goes to `Trash` for an ignored game while one you keep uses it
- `sort-roms` takes a kept game's patches out of `Trash` when another file has the place of their ROM or of its copy, and puts them beside the file the ROM uses: they stayed there, and `purge-roms --trash` deleted them
- `sort-roms` takes a kept game's patches out of `Trash`, with their FLUX deltas, when their ROM is already at its place, as when their place was taken before or a run stopped with an error: it said "Already sorted", and `purge-roms --trash` deleted the patches
- `convert-roms` no longer fails with "database is locked" when another process, or the server, writes to the database during a conversion, whatever the formats, and no longer keeps that process waiting while it converts (#565, #566)
- `convert-roms` keeps an archive that several games share, such as a merged arcade set's parent ZIP, until each of them is converted: the first game converted to `ORIGINAL` deleted it, and one converted to another format or recompressed replaced it, with the other games' ROMs still in it. `ORIGINAL` now extracts each game's ROMs to a folder of the game's name, a clone's that the ZIP keeps under `<clone>/` included, and deletes the archive after the last game; until then `check-roms`, in a system without a header whose DAT lists CRCs, no longer fails it for a file that an extracted game still has; the other formats and `--recompress` skip such games with a warning. `ORIGINAL` skips a game of any archive, with a warning, when a file already exists where one of its own would go, which it replaced, another game's included. It names an arcade game's folder after the game even when its ZIP has the name of another one, and `ZIP` skips an extracted arcade game when the ZIP of its name already has a file of the same name, instead of ending the run with "Duplicate filename"
- `convert-roms` to 7Z or ZIP, and `import-roms` with `PREFER_FORMAT` set to one, keeps a loose file that several games share, such as a track of two CDs, until none of them uses it: it deleted the file with the first of these games, the others lost it, and a run that came to one of them stopped on the missing file. A game that another run converted or moved before its turn is skipped, and one with damaged files no longer stops the run, nor leaves an archive of its other files in the way of the next one. A game whose archive already has a file of the same name as one of its loose files, such as an archive that an earlier version left that way, is skipped with a warning, where `ZIP` ended the run and `7Z` stored the file twice
- `convert-roms` to CHD or ORE, and `import-roms` with `PREFER_FORMAT` set to one, keeps a loose file that another game still uses, such as a track or the CUE sheet of two CDs, until none does, as `7Z` and `ZIP` do: it deleted the file with the first of these games, and the others lost it
- `convert-roms -f ORIGINAL` skips an archive that is no longer there, or that another run has converted or moved, before its turn or while it is extracted, and goes on with the other games: it stopped on the missing file or the changed row. It no longer replaces a file that comes to the place of a ROM during the conversion, such as one that `sort-roms` moves there, and two runs no longer write to the same files
- `convert-roms -f ORIGINAL` deletes the files it extracted from an archive when the conversion fails: the next run would skip the game because of them. It fails with an error, not a panic, when another process holds the write lock for too long
- `export-roms` skips a CD CHD that holds more or fewer tracks than the ROMs linked to it when exporting to `ORIGINAL`, `GDI`, `7Z` and `ZIP`, as `convert-roms` does: when the DAT lists a disc of several tracks as one `.bin`, the first track was exported under the whole disc's name
- `export-roms --format ISO` no longer panics on a CHD without a cue sheet, which ended the run: a game kept as an ISO in a CHD exports as that ISO, and a hard disk, a LaserDisc or a CD whose DAT lists no cue sheet is skipped
- `export-roms --format ISO` replaces a hard link or a symlink in the output directory when it writes the ISO of a CUE/BIN, of a CD's CHD or out of a 7Z or ZIP archive: it wrote through the link, over the file it leads to, which could be one of the library's. An earlier export is kept when such an export fails
- `convert-roms` to ORE removes a title's ticket from its folder, and the folder with it, once the ORE holds it: a 3DS title back from ORE to its CDN folder and then to ORE again left the folder behind with its `cetk`, which No-Intro's DATs don't list
- `convert-roms`, and `import-roms` with a `PREFER_FORMAT`, no longer put a 7Z or ZIP archive of loose files, or an ORE of several ROMs, in `Trash` because the first of the game's files is there while others are not: `purge-roms --trash` then deleted the good files with it. Archiving an arcade game with only some of its files in `Trash` no longer deletes what other games have there
- `sort-roms` moves an imported 3DS CIA once, named after its game as `import-roms` names it, instead of trying to move it once per content and TMD into a title folder and failing
- `convert-roms` to ZIP, and `import-roms` with `PREFER_FORMAT` set to it, deletes an arcade game's own files, then its folder only if no other file is in it: it deleted the whole folder of the game's first file, with the CHD of its disk, files the database doesn't know, or, for a game whose files were in `Trash` or directly in the system's folder, the other games' files there
- `import-roms` no longer panics on a CIA whose files are all imported already, which it now trashes or deletes as a duplicate when asked, nor on a CIA no DAT lists; a content already imported is reported once rather than once per hash algorithm
- `import-roms` leaves a CD's CHD the library reaches through a symlink of another name where it is, even once it was recompressed outside oxyROMon: another system listing its tracks took it, and `-t` or `-d` trashed or deleted it, leaving the symlink leading nowhere (#568)
- `import-roms` with `-t` or `-d` keeps an archive that holds, beside files already imported, others that were skipped or that a game still lacks, and imports the latter: it trashed or deleted the archive at the first file already imported, then failed on the others. When `-s` matches several systems, each still decides alone
- `import-roms` with `-t` or `-d` keeps a CD's CHD or a CIA when one of its files was skipped, such as a track matching several games, even if another matches nothing. It also keeps a CD's CHD or ORE, or a CIA, some of whose files are already imported and the others missing: it took it for invalid when the DAT does not list every hash. One with a file nothing matches, and none skipped, still goes. Here too, each system decides alone
- `import-roms` imports the CHD of a Dreamcast GDI set whose tracks come out different as CUE/BIN, for a game that lists a `.gdi`: it left such a CHD as a `CRC mismatch`, or trashed or deleted it with `-t` or `-d`. Even with these, a GD-ROM's CHD that matches no game now stays when one of its tracks is a ROM the library lacks, or when its GDI tracks cannot be read
- Fixed a spurious `Not a TMD` warning and incorrect completion after importing a 3DS CIA when the DAT lists multiple versions of the title. A missing content keeps the title partial until imported separately, even when the DAT renames it (#541)
- CIA conversion preserves each content's ID for decryption even when the DAT swaps filenames. ORE conversion now counts the ticket in progress and checks large NCCH hash ranges in bounded chunks (#540)
- Opening a PS Vita card bounds the memory used to read its exFAT directories and file table (#512)
- Fixed `sort-roms` refusing to move a patched ROM: it moved each patch under its ROM's extension, onto the ROM's own path, rather than its own
- Fixed `create-dats` listing two games of one name, of which importing kept only one: a game whose name an earlier one took, from another file of the same stem or a title read from a Switch file or a NUP, is named after its file name, extension included, numbered if need be
- Fixed colliding archive members (`<name>` against `<clone>/<name>`) in merged sets being disambiguated by CRC32 alone: `check-roms`, `export-roms` and `rebuild-roms` now resolve them by size, CRC32, MD5/SHA1 and game folder, archive extraction rejects member paths that escape the extraction directory, `export-roms` no longer copies a shared archive once per clone, and arcade archives holding unregistered members are now flagged with a warning instead of moved to trash
- Fixed `romfiles.path` enforcing global uniqueness across systems, which prevented two systems with separate per-system `ROM_DIRECTORY` paths from tracking files at the same relative path (such as `neogeo.zip`)
- Fixed `export-roms --format ORIGINAL` writing two games' ROMs of the same name onto one path, the second silently overwriting the first: the export now bails naming both sources and the shared path
- Fixed a command-line build without the `server` or `mcp` feature holding the database in exclusive locking for its whole run, which failed a server or second command sharing it with "database is locked": every build now locks per transaction and waits for the write lock up to 30 seconds instead of failing after five
- Fixed `import-roms` aborting on a plain file or a zip/7z whose name is not valid UTF-8, which killed the run
- Fixed the remaining commands aborting on a file name that is not valid UTF-8: messages show it lossily, trashing keeps its raw bytes with the hash appended, a name that cannot be stored in the database or written to a DAT skips with a warning, and `import-patches` refuses a patch it cannot name
- Fixed the web UI flashing white on every load with the dark theme, which is now applied before the first paint
- Fixed the web UI missing DAT and ROM imports made through MCP, and store compactions made through MCP or GraphQL: it now reports them and refreshes, as it does for its own actions
- Fixed the web UI staying out of date once its event stream reconnects, as after the computer sleeps or the server restarts: it now refreshes what is on screen
- Fixed the server dropping the connection when asked to download a ROM file it no longer tracks, as a page left open across a purge does: it now answers 404 Not Found (#473)
- Fixed DAT and IRD imports accepting system, game, ROM and disc-file names that climb out of the directory they belong in: a crafted DAT could write outside the managed tree, and such names, including the `.. ` and `.. .` that Windows reads as `..`, now fail the import before anything is written; upgrading deletes the systems, games and ROMs an older version imported with such names, or with `\` that now reads as `/`
- Fixed `sort-roms` moving the ORE of a Wii U update, DLC or eShop title, or of a PS3 JB folder, into a folder named after its game: it now stays at the system's root or in its 1G1R folder, as any ORE does
- Fixed DAT ROM names whose folders a Windows tool separated with `\`, as No-Intro's NoNpDrm DAT does, being taken for one file name and their files stored flat with a `\` in their name: they read with `/`, ROMs already imported are renamed, and `sort-roms` moves their files into their folders
- Fixed `INFER_CLONES` grouping every version of an update together, so 1G1R kept only the newest while the console installs each in turn: an update's version is now part of its title
- Fixed `rebuild-roms -m MERGED` leaving out a parent or clone whose files are loose, as a merged ZIP imports them, so a clone listing a sibling's ROM as its own, as HBMAME's hacks do, kept its own files in a folder of its own; and `sort-roms` writing a clone stub for a clone whose files, CHDs aside, are not all in its parent's archive (#410)
- Fixed `rebuild-roms` to `SPLIT` or `NON_MERGED` crashing on a game whose ZIP archive lacks one of the ROMs to remove from it: it stops with an error that names both
- Fixed `rebuild-roms` to `NON_MERGED` or `FULL_NON_MERGED` losing a loose clone's file when the clone takes its parent's ROM of the same name under another one, as `bounty2` and `contra1` do in FBNeo's DAT, the clone still reading as complete; with a zipped clone and a loose parent, it stopped with an error
- Fixed `purge-roms --orphan` taking the files in the Trash for orphans, so it deleted them even when emptying the Trash was declined: only `--trash` deletes them now
- Fixed `create-dats -o` failing on every run, its output directory read as the wrong type
- Fixed an NSZ decompressing to another NSP than the one compressed when its dumper did not pad its header to 0x20 as nxdumptool does: it was re-padded, so its hashes changed, `import-roms` and `check-roms` missed it, and converting such an NSP to NSZ failed its check; an NSZ imported before as the re-padded NSP is flagged by `check-roms`, and matches a DAT of the original NSPs, or one created again from the NSZs (#432)
- Fixed `rebuild-roms` looking for an arcade set's ZIPs only in the system directory, so that merging a set `sort-roms` had filed under `1G1R` started another parent ZIP there: it now finds a game's ZIP through its ROMs wherever it is, the trash aside (#437)
- Fixed `convert-roms`, and `import-roms`'s conversion to `PREFER_FORMAT`, reverting every conversion of a system whose DAT declares a header, such as the NES, between the original ROM, 7Z, ZIP and ORE: its integrity check hashed the ROM with its header, which the DAT's hashes leave out, so it always failed; it now leaves the header out, as `check-roms` does
- Fixed `convert-roms` to CHD and ORE deleting files of a CUE/BIN game that are not in the new file: with `--no-check`, the BINs its CUE sheet does not name, such as those of a second disc with a sheet of its own, and, from an archive to CHD, every CUE sheet but one, even with the check or under a `PREFER_FORMAT`; such a game is now skipped with a warning
- Fixed `import-dats` moving a CUE sheet that names its files in single quotes or without quotes to `Trash` when a DAT update renames its game: it is renamed with it, as one with double quotes is
- Fixed `create-dats` showing its checksum progress bar with no total or ETA: it now counts up to the file's size, or the decompressed disc's for a WUX (#452)
- Fixed `import-roms` and `check-roms` showing only a spinner while hashing a plain file: it now shows a progress bar with its rate and ETA (#454)
- Fixed the server streaming uploads, URL-import downloads and zipped DAT extractions into the system temp directory whatever `TMP_DIRECTORY` said: those writes now go to the configured directory, so a PS3 disc no longer fills RAM where `/tmp` is tmpfs, and a `TMP_DIRECTORY` that cannot be used, a plain file or a folder whose drive was unmounted, now fails the writes and keeps the setting instead of falling back to the system directory (#472)
- Fixed web UI actions dying in silence when their job panicked, leaving the page spinning until reload and, in release builds, taking the whole server with them: the panic is now caught and reported over SSE as the action's error carrying its message, and the release profile no longer aborts so the catch works in the shipped binary (#474)
- Fixed MCP's `set_setting` refusing `ELECTION_ORDER`, `REGIONS_ALL_ARCADE`, `REGIONS_ONE_ARCADE` and the CHD compression algorithms as unknown settings, and ignoring a new order of the entries a list already had
- Fixed `config` accepting anything as a region, such as `--add REGIONS_ALL US,EU`, after which every `sort-roms` panicked: it is refused, from the web UI and MCP too, and `sort-roms` names a bad region already stored
- Fixed `config` exiting successfully when it refused a change, such as `--set` on a list, an unknown setting or an invalid choice
- Fixed `sort-roms`, `check-roms`, `convert-roms`, `export-roms`, `purge-games` and `purge-systems` silently doing nothing when `--system` matched no system: like `import-roms`, they now fail and name it
- Fixed `convert-roms -f ORE`, and `import-roms`'s conversion to it, deleting a CUE sheet that is not in the ORE: one beside a DVD's CHD, with the integrity check too when the sheet's name sorts after the ISO's, and a CD's second one with `--no-check`; such a game is now skipped with a warning
- Fixed `import-roms` writing a CD's second CUE sheet over the first one in its ORE when the DAT lists both, which lost the first: the ORE keeps its sheet, and the second is imported beside it
- Fixed `import-dats` on a CD in an ORE with another CUE sheet loose beside it: an update renaming the game could panic with its files already moved, and one renaming the sheets could write the loose one over the one in the ORE
- Fixed `convert-roms` and `export-roms` taking a loose Dreamcast GDI set with `.iso` tracks for a single ISO: converting it to CHD, CSO, ZSO, RVZ or ORE, or exporting it to CSO, ZSO, RVZ, WBFS or ISO, could stop the run or write one of its files alone, which a conversion to CHD, CSO, ZSO or RVZ then replaced in the library; such a set is now skipped with a warning, as are, under a `PREFER_FORMAT`, tracks imported without their sheet
- Fixed `import-patches` building the delta of a patch for a track of a Dreamcast GDI set's CHD from another track, or from one cut elsewhere: it takes the track whose size and hash are the ROM's, and builds none, with a warning, when the CHD holds no such track
- Fixed `purge-roms --orphan`, `--trash` and `--foreign` deleting a file that another run imported, gave to a game, or put in the place of the one listed, while they waited for an answer: each file is looked up again before it is deleted, and kept if it was moved or is used by then; `--foreign` no longer stops when the file is gone
- Fixed `convert-roms` to `ORIGINAL`, 7Z and ZIP, and `export-roms` to 7Z and ZIP, crashing on a CD CHD whose DAT lists no CUE sheet: the game is now skipped with a warning
- Fixed `convert-roms -f ORIGINAL` leaving tracks that belong to no ROM, or a ROM without its file, when a CD's CHD holds more or fewer tracks than the ROMs linked to it, and, with `--no-check`, cutting a disc of several tracks that its DAT lists as one BIN to its first track: the game is now skipped with a warning
- Fixed `convert-roms` and `export-roms` crashing or stopping on a game whose 7Z or ZIP archive lacks one of its ROMs or has no entries, and `convert-roms -f ORE --no-check` replacing such an archive of a Wii U title with an ORE that lacks the file too: the game is now skipped with a warning
- Fixed `import-patches --force` replacing or deleting the previous patch, and the files an alloy recipe comes with, before the database was updated: an import that failed or was interrupted lost them
- Fixed `sort-roms` deleting a file that another run moves into a folder just as the sort, having emptied it, deletes it: a folder goes only while it is empty, and a symlink to one stays
- Fixed the purges stopping with "Not a directory" or "Device or resource busy" after they took a file out of a folder that is a symlink or a mount point: a symlink is always kept, and a mount point is kept while other files are in it or when it cannot be read

# 0.26.0

## Features

- Added ORE, oxyROMon's own format, from the new ore-rs crate: import, check, convert and export GameCube and Wii discs and CUE/BIN to and from ORE, RVZs included, set by `ORE_COMPRESSION_ALGORITHM` and `ORE_PROFILE`; the format is ORE 1.0, specified in `crates/ore-rs/SPEC.md`
- ORE takes Dreamcast GD-ROMs, PlayStation 2 DVDs, PSP UMDs, and Wii U discs and eShop titles, and converts from CHD
- ORE takes original Xbox discs, regenerating the filler of early ones from its seed
- ORE takes Xbox 360 discs
- ORE takes cartridge ROMs of 30 systems, 3DS card images, and floppy images: the Amiga's and Atari ST's IPFs, and FDS and 64DD disks
- A game of several ROMs, such as a floppy game's disks, is one ORE, as an archive holds them
- Added ORE stores, opt-in per system with `ORE_STORE`, deduplicating a system's OREs, with `ORE_STORE_PARITY` and `ORE_STORE_BATCH`; `check-roms` checks and repairs them, and the new `compact-roms` compacts them
- `ORE_COMPRESSION_ALGORITHM` defaults to `auto`: LZMA2 for cartridge ROMs, Zstandard for discs
- ORE codes PlayStation 2 audio as audio, so audio-heavy discs no longer lose to CHD
- `export-roms` exports OREs, and the new `ORE` export format writes standalone OREs
- `import-roms` imports OREs made elsewhere, Wii U titles and multi-ROM games included, and puts an imported cue sheet into its game's ORE
- `import-keys` imports 3DS keys from Azahar's `aes_keys.txt`
- With `GROUP_SUBSYSTEMS`, subsystems follow their base system's ORE settings, and a shared store is checked once a run
- `convert-roms --format ORE --recompress` writes a Wii U title's ORE again with the ticket kept for it since
- Added info modals for systems, games and ROMs to the web UI, with store statistics (#346)
- `check-roms` reports a store's chunk count, dedup savings and parity cost, also shown in the web UI and MCP
- Added `LANGUAGE_FIRST` and `PREFERRED_LANGUAGES`, ranking a game's languages above its region in 1G1R (#331)
- Added PS3 ISOs rebuilt from their JB folder and IRD, byte for byte, with `convert-roms --format ORIGINAL`, checked against the DAT, and extracted back to the JB folder with the new `JB` format, both from the new ird-rs crate; the disc key comes from the IRD
- `import-irds` keeps each IRD with its game, which an IRD imported before keeps once imported again
- `import-roms` imports a PS3 system update, `PS3UPDAT.PUP`, loose or in a JB folder, once a system under `PS3_UPDATE/<version>/`, for every JB folder whose IRD lists it
- `import-keys` imports PS3 disc keys from Redump's `.dkey` files, for ISOs with no IRD
- PS3 ISOs convert to and from ORE, decrypted with the disc key their IRD or a `.dkey` gives, and JB folders to ORE, through the ISO they rebuild
- PS3 PlayStation Network entries, a PKG and its RAP when the DAT lists one, convert to and from ORE: the package's data region is stored decrypted with the retail PKG key, a constant of the format the reader ships and never the object, encrypted back from wherever a read starts, and a package of an unknown revision is kept as served
- `import-irds` adds each IRD's disc key to `ps3_keys.txt`, beside the `.dkey` keys
- `purge-games --incomplete` moves the files of every game missing some of its files to the trash, and MCP's `list_games` filters on completion
- `purge-games --game` takes SQL LIKE patterns, as the other subcommands' `--game` does, instead of exact names

## Changes

- WUA is export-only (`export-roms --format WUA`), writing plain WUAs as Cemu does, without the `.update-partitions` store: `convert-roms` and `PREFER_FORMAT` drop `WUA`, lossless WUAs still convert to other formats, and `purge-roms` deletes leftover `.update-partitions` entries (#347)
- Released through Homebrew, Scoop and winget, published by a new release workflow
- The release archives hold the binary at their root, and the Windows ones are ZIPs instead of 7Zs
- The format crates' command-line tools are no longer in the release archives: install them with `cargo install`, as `cargo install chd-rs`
- The Docker image's entrypoint is `oxyromon`: pass the subcommand alone, as `docker run alucryd/oxyromon info`
- The Docker image holds the binary alone, built in a stage of its own, 37 MB where it was over 600 MB
- Added a user documentation site, published to GitHub Pages with each release, its command reference generated from `--help`
- Updated dependencies, and dropped `http-types` and the vulnerable `cookie` it pulled in: the web UI's assets take their content type from their extension

## Improvements

- `sort-roms` fails before moving anything when two files would move to the same path

## Fixes

- Fixed building without the `mcp` feature
- Fixed a PS3 ISO, imported for a game with an IRD, going into a folder of its own and counting as incomplete
- Fixed Wii U updates and DLC with contents of a size off the AES block failing to convert to WUA
- Fixed Wii U updates whose DAT lists an older version's ticket staying incomplete
- Fixed Wii U updates and DLC listing several versions turning partial in a 7z or a ZIP, or in a system with a ROM directory of its own, warning that their TMD could not be read
- Fixed DSi titles listing several versions in No-Intro's CDN DAT warning that their TMD could not be read: they count as complete with every ROM the DAT lists
- Fixed exporting a Wii U game to WUA leaving out its update and DLC when their system has a ROM directory of its own
- Fixed `import-dats` moving a cue sheet to `Trash` when an update renames its tracks
- Fixed `check-roms`, `convert-roms`, `sort-roms`, `rebuild-roms`, `export-roms`, the purges and ROM downloads not finding or storing ROM files under a system's own `ROM_DIRECTORY`, which only `import-roms` honoured; ROM files now record their system, `purge-roms --missing` keeps those of a system whose `ROM_DIRECTORY` is gone, as an unmounted disk is, and `check-roms` skips such a system rather than trashing its files
- Fixed `rebuild-roms` writing a set's files into another system's ZIP stored at the same path relative to its ROM directory, and pruning that ZIP's own
- Fixed `import-roms` skipping a new file as already in the database when another system's `ROM_DIRECTORY` holds a file at the same relative path
- Fixed converting a CHD before its clones, which left them unreadable
- Fixed progress bars stalling in `check-roms`
- Fixed `import-roms` leaving a game incomplete when its disc has the same track more than once
- Fixed `import-roms --unattended first` picking the least similar ROM
- Fixed builds with the `server` or `mcp` feature, such as the Docker image, applying oxyROMon's SQLite settings to only one of their database connections, which made `import-dats` panic with "Error while marking games as complete" in a container with a read-only root filesystem
- Fixed `check-roms`, `convert-roms` and `export-roms` processing a game twice when it matched non-adjacent `--game` patterns
# 0.25.0

## Features

- Added the `MERGED` strategy to `rebuild-roms`, storing each clone's files in its parent's ZIP, as ClrMamePro does
- Added the `purge-games` subcommand, moving individual games' files to `Trash`, with a Delete action in the web UI and a `purge_games` MCP tool
- Added `-s/--system` to `purge-systems`
- Added `-a/--arcade` to `import-dats`, with an Arcade switch in the web UI and an `arcade` MCP parameter, to import game-based DATs such as FBNeo's as arcade systems
- `import-dats` now reads MAME's and HBMAME's `-listxml` output directly
- Added the `mcp` subcommand: a Model Context Protocol server on stdio, with progress notifications, cancellation, resources and prompts; `--read-only` exposes only the non-mutating tools, and purges need `confirm: true`
- The web server also serves MCP over Streamable HTTP at `/mcp`, sharing its event stream with the web UI
- Added Wii U support from the new wux-rs crate: import, check, convert and export WUX, and export WUDs and WUXs to WUA and NUS folders; its CLI (`wuxrs`) ships in the release archives too
- Added the `import-keys` subcommand, storing Wii U keys from Cemu's `keys.txt` or a console's `otp.bin` in the data directory
- `import-keys` also imports Switch keys from `prod.keys` and `title.keys`, checking them first; `~/.switch/prod.keys` is still read when only `title.keys` were imported, or nothing
- WUA is lossless: a WUA oxyROMon writes rebuilds its disc byte for byte, so it can be imported, checked, converted back to WUX or ISO, and set as `PREFER_FORMAT`; update partitions are shared in a hidden `.update-partitions` folder
- Wii U updates and DLC import as games from No-Intro's CDN DAT, count as complete with their newest TMD, and are bundled into WUA exports
- Exporting a Wii U update or DLC rebuilds the H3 files No-Intro's DAT sometimes leaves out
- Importing a Wii U title keeps a ticket no DAT lists in a `wiiu_tickets` folder, and exports use it
- `create-dats` lists a WUX as the WUD it holds and a Wii U title's folder as one game
- Added the `GAME_SUBFOLDERS` setting (`never`, `multiple` or `always`), storing games in folders of their own, with multi-disc games sharing one folder with their playlist
- Added the `DISCARD_CATEGORIES` setting, discarding games by the categories their DAT gives them, such as Redump's Demos and Coverdiscs, with a Discard Categories field in the web UI
- Added the `INFER_CLONES` setting, grouping games by title for 1G1R when their DAT has no Parent-Clone data, as Redump's don't, with an Infer Clones switch in the web UI
- Added the `import-clone-lists` subcommand, importing Retool's clone lists, which `INFER_CLONES` reads to group titles named differently across regions and to elect one of a region's releases by its priority

## Changes

- `-s` now means `--system` in every command with that option but `config`: `check-roms --size` has no short form any more, and `import-irds` and `purge-irds` gain `-s`
- RVZ support now comes from the new rvz-rs crate, a port of Dolphin's RVZ code, instead of `dolphin-tool`; its CLI (`rvzrs`) ships in the release archives too
- `RVZ_BLOCK_SIZE` is rounded up to a power of two, the only sizes up to 2 MiB that RVZ allows
- WBFS support now comes from the new wbfs-rs crate, a port of wit, instead of `wit`, and exports from RVZ without decoding an ISO; its CLI (`wbfsrs`) ships in the release archives too
- The `nod` feature is gone
- Compressing a Wii ISO to RVZ or WBFS needs the Wii common key, which `import-keys` takes from a Wii's or a Wii U's `otp.bin` or BootMii's `keys.bin`
- Removed the `RVZ_SCRUB` setting
- 7z and ZIP support now always comes from the sevenz-rust2 and zip crates: 7-Zip is no longer needed, and the `sevenz` feature is gone
- BPS and IPS support now comes from the new xps-rs crate, a port of Flips, instead of `flips`; its CLI (`xpsrs`) ships in the release archives too
- XDELTA support now comes from the new xdelta-rs crate, a port of xdelta3, instead of `xdelta3`; its CLI (`xdeltars`) ships in the release archives too
- CHD support now comes from the new chd-rs crate, a port of chdman, instead of `chdman`, for CDs, DVDs, hard disks and LaserDiscs; its CLI (`chdrs`) ships in the release archives too
- CIA support now comes from the new cia-rs crate, a port of ctrtool, instead of `ctrtool`; its CLI (`ciars`) ships in the release archives too
- oxyROMon no longer needs any external tool installed
- The Docker image is now Alpine only, on `latest` and the version tags; the Arch Linux image and `-alpine` tags are gone
- Editing a 7z now copies the untouched entries as they are instead of re-encoding them
- `purge-roms`, and updates by `import-dats`, `download-dats` and `import-irds`, now delete the directories they leave empty
- `download-dats` keeps going when a Redump system fails, and fails the run at the end naming each one
- `download-dats` now fetches Redump DATs from redump.info, with its new systems; existing systems move over and take Redump's new names
- Merged the web UI's Upload and Download menus into one Import menu
- `import-roms` now says when it extracts files from an archive holding several games and leaves the archive in the source directory (#237)

## Fixes

- Fixed `rebuild-roms -f` skipping clones in sets already `NON_MERGED` or `FULL_NON_MERGED`
- Fixed `rebuild-roms` computing completion with the strategy it rebuilt from
- Fixed `rebuild-roms` leaving a parent's files in a clone's directory when another of the clone's files was missing
- Fixed `rebuild-roms` naming a clone's loose copies after its parent's ROMs instead of its own, which `check-roms` then failed
- Fixed `rebuild-roms` exiting silently when there are no arcade systems
- Fixed `import-dats` slowing down on DATs with ROMs shared by many machines, such as HBMAME's
- Fixed commands printing nothing but fatal errors when stderr is not a terminal
- Fixed web UI and MCP actions colliding when run at the same time; they now run one at a time, and a waiting MCP tool can be cancelled
- Fixed hard disk CHDs failing with "Not a valid rdsk" unless they began with an Amiga Rigid Disk Block
- Fixed the web UI's system deletion dialog saying files are left on disk; they move to `Trash`
- Fixed `create-dats` reading each file once per checksum, and sometimes writing a truncated DAT
- Fixed `import-roms` sometimes hashing a CIA's TMD before its certificates were written
- Fixed `purge-systems`, `check-roms` and `import-dats` panicking when two games own a file of the same name in `Trash`
- Fixed `import-roms` panicking when "None" is picked at the ROM prompt
- Fixed `export-roms -f ORIGINAL` putting an arcade game's files next to their directory instead of in it
- Fixed converting a Wii U title's folder to 7Z or ZIP leaving its extensionless contents out, and writing the archive inside the folder
- Fixed `purge-roms -t` skipping the ROM directory's own `Trash`
- Fixed `import-dats` and `download-dats` dropping a system's custom name and extension on update
- Fixed 7z extraction and rewrites holding whole entries in memory
- Fixed ZIP copies panicking on an unreadable entry and reporting success on a failed write
- Fixed a 7z and a ZIP of the same name sharing a scratch file
- The desktop app's Debian package no longer depends on `p7zip`
- Fixed `download-dats` panicking when redump.org or No-Intro is unreachable
- Fixed the MCP `download_dats` tool reporting every system as downloaded
- Fixed `import-roms -s` matching every system when the name matches none
- Fixed `purge-systems` leaving behind the directories it emptied
- Fixed `rebuild-roms` and `check-roms` panicking on loose files without an extension
- Fixed `check-roms`, `convert-roms` and `export-roms` saying "No matching games found" for incomplete games
- Fixed `sort-roms` ignoring `LANGUAGES` unless `DISCARD_RELEASES` or `DISCARD_FLAGS` was set
- Fixed the CHD hard disk and LaserDisc settings refusing to be unset, and `config -a` reordering hard disk codecs
- Fixed malformed or homebrew CIAs crashing the import instead of being reported
- Fixed a `server` build after one with `SKIP_TRUNK=true` skipping trunk too

# 0.24.0

## Features

- Added ROM sorting to the web UI, for a single system or all of them at once
- Added an integrity check to the web UI, for a single system or all of them at once
- Added a purge dialog to the web UI, for missing, orphan, trashed, and foreign ROM files
- Added ROM format conversion to the web UI, for a single system
- Added a multiple-matches option (first match or skip) to the web UI's import dialog
- Added patch file import to the web UI, for a single ROM
- Added PlayStation 3 IRD import and purge to the web UI
- Added M3U playlist generation to the web UI, for every system at once
- Added the `PREFER_FORMAT` per-system setting: ROMs imported into a system are automatically converted to its preferred format, `import-roms --as-is` skips the conversion
- `convert-roms` now accepts `--save` to persist the destination format as the processed systems' `PREFER_FORMAT`
- Added a Prefer Format dropdown to the web UI's per-system settings dialog

## Changes

- NSP/NSZ support now comes from the [nsz-rs](https://crates.io/crates/nsz-rs) crate instead of the external `nsz` tool, with a progress bar during (de)compression
- `prod.keys` is now only needed to compress NSPs containing NCAs, and `info` says when it is missing
- Moved the nsz-rs and xso-rs crates into this repository under `crates/`; their CLIs (`nszrs`, `xsors`) ship in the release archives
- GDI conversion now comes from the new gdi-rs crate, a port of gdidrop, with a progress bar; its CLI (`gdirs`) ships in the release archives too
- CSO/ZSO support now comes from the xso-rs crate instead of the external `maxcso` tool, with a progress bar
- CUE/BIN to ISO conversion is now built in, ported from bchunk, which is no longer needed; a BIN too short for the track its CUE describes is an error rather than a short ISO
- Games with one bin per track now export to ISO, keeping the first track
- CSO conversions now use 8 KiB blocks, 16 KiB past 2 GiB, for files around 4% smaller
- ZSO conversions stay at 2 KiB blocks, the only size Open PS2 Loader reads
- `sort-roms` now accepts `--system` to sort named systems without an interactive prompt
- `check-roms` now accepts `--system` to check named systems without an interactive prompt
- `import-patches` now accepts `--rom <ID>` to select the target ROM by id, skipping the prompts
- `import-irds` and `purge-irds` now accept `--system <NAME>` to run unattended; `import-irds` then matches each IRD to the one game of the same title, and refuses it when there is none or several

## Improvements

- The web UI's system and game delete dialogs name what is about to go and list, one line each, what happens to its catalog entries and files, and that nothing leaves the disk before the Trash is emptied
- Only show the IRD import and purge actions in the web UI's system menu for PlayStation 3 systems
- Added a leading glyph to the web UI's system, game, and ROM rows, so the completion state is legible without colour
- Grouped the purge dialog's options by risk, with a warning style on the file-deleting ones
- Applied the orange brand colour to the web UI and set the page title to oxyROMon
- Refined web UI copy and accessibility: a labelled games filter, clearer import and settings wording, and a page description
- Narrowed the web UI's default pane split, giving the games list more room
- Grouped the web UI's actions by what they act on: Upload (ROMs, DATs) and Download (DATs) menus in the navbar, a menu in the Systems panel's header for what runs on every system (check, sort, playlists, purge), and each system's own menu as before; a menu gives way to a spinner until its action has finished on the server, so actions cannot be stacked
- Added a light-mode variant of the logo, so it stays legible on the white navbar and About dialog
- Added a per-system completion count to the web UI's system list (e.g. "482/500")
- Let every file picker in the web UI take a dropped file, the IRD and patch dialogs' included
- Made the web UI's games list a WAI-ARIA listbox, navigable with the arrow, Home, End, Enter, and Space keys

## Fixes

- Fixed `import-patches` panicking on every CLI invocation, the patch file list was read from an undeclared argument name
- Fixed `xdelta3` patching swapping the output and patch arguments, overwriting the patch instead of producing the patched ROM
- Fixed the web UI's sort, check, convert, and purge-system actions panicking on an unknown `system_id`
- Fixed the web UI's dialogs closing as soon as a value was picked from a dropdown inside them
- Fixed the web UI not showing what an import changed: ROM and DAT imports now refresh the selected system's games and ROMs as well as the systems list, rows whose data changed are redrawn, and actions such as sort no longer lose the selected game when they refresh
- Fixed web UI background actions hanging forever when a database connection could not be acquired; they now emit an SSE error
- Fixed the web UI's settings and action mutations panicking when a database connection could not be acquired
- Fixed overlapping system name patterns (e.g. `PlayStation` and `PlayStation 3`) causing the same system to be sorted, checked, or converted twice
- Fixed the web UI's statistics cards being cut off at the right edge at some window widths
- Fixed GDI exports into the CUE/BIN's own directory overwriting its data tracks
- Fixed GDI conversion of a CUE with several tracks in one bin, which wrote the whole bin for every track
- Fixed GDI conversion placing a track at sector 45000 on comments that merely contain `HIGH-DENSITY AREA`, unlike gdidrop

# 0.23.0

## Features

- Added opt-in Zstandard compression for 7z and ZIP archives
- Added ROM upload and URL download to the web UI

## Changes

- Updated `shiratsu-naming` to 1.1.0 (token variants are now struct variants)

## Improvements

- Merged the duplicate skip and dim progress styles into one
- Removed the single-caller `print_dependency` helper from `util`
- Reused the existing `to_hex` helper in header rule matching
- Removed the `async-once-cell` dependency in favor of `std::sync::LazyLock`
- Replaced the small phf setting maps in `config` with match statements
- Collapsed the three identical variant validators into one generic validator
- Collapsed the three identical DataLoader loaders into one generic loader
- Merged the identical trashed and orphan ROM file purge paths
- Deduplicated the prompt helpers in `prompt`
- Routed all setting writers through a single upsert helper in `config`
- Shrunk the tool availability checks in `convert-roms` and `export-roms`
- Parameterized the four system size resolvers into one query
- Routed all `get_version` implementations through a shared helper in `util`
- Replaced the spinner begin/end boilerplate with `start_action` and `stop_action`
- Broadcast server events through a shared `sse_send` helper
- Deduplicated the convert and export pipelines with shared game-selection and rom-loading helpers

## Fixes

- Regenerated `.sqlx/` offline query data to include `#[cfg(test)]`-gated queries
- Restricted the web UI's URL download to http/https, with a connect timeout and a 100 GiB size cap
- Made the `server` feature buildable from the published crate, shipping an empty web UI when none was built

# 0.22.0

## Features

- Added per-system settings, with automatic fallback to the global value
- Added `-n/--system` flag to `config` to scope operations to a specific system (supports `%` globs)
- Added per-system settings to the web UI, from a dropdown on each system entry
- Added romfile download support to the web UI
- Added an About modal to the web UI, showing version, dependencies and statistics
- Added DAT import to the web UI
- Added Redump DAT download and update to the web UI
- Added ROM import to the web UI, by upload or by a URL the server downloads
- Added notification history to the web UI
- Added `-u/--update` flag to `import-dats` to only import DATs for systems already in the database
- Improved ZIP support in `import-dats` to find `.dat` files in subdirectories (supports daily dat-o-matic packs)
- Added an optional native desktop app built with Tauri, sharing the CLI's database and settings
- Added an optional `nod` feature to handle RVZ and WBFS natively instead of shelling out to `dolphin-tool` and `wit`
- Added opt-in Zstandard compression for 7z and ZIP, with `SEVENZIP_COMPRESSION_ALGORITHM` and `ZIP_COMPRESSION_ALGORITHM`; LZMA2 and Deflate remain the defaults
- Added `SEVENZIP_ZSTD_COMPRESSION_LEVEL` and `ZIP_ZSTD_COMPRESSION_LEVEL`, since Zstandard runs 1-22 rather than 1-9
- Added an optional `sevenz` feature to read archives and write ZIP natively instead of spawning 7-Zip
- Added real progress bars to RVZ and WBFS conversions with the `nod` feature

## Changes

- Rewrote the web UI in Rust using Leptos, replacing the Svelte/Flowbite frontend
- Rebuilt the web UI on Web Awesome components
- Dropped Tailwind CSS, the UI is now styled by Web Awesome and a small stylesheet
- Made the web UI's three columns resizable, positions are remembered across visits
- Restored the per-field descriptions in the settings dialog
- Replaced the `SKIP_PNPM` build environment variable with `SKIP_TRUNK`
- Replaced the `cdfs` git dependency with a native ISO 9660 reader vendored from `opticaldiscs`

## Improvements

- Sizes and notification times in the web UI now follow the reader's locale
- Notifications in the web UI now stack instead of replacing one another
- Checking an RVZ no longer extracts it to a temporary ISO with the `nod` feature
- Optimized dependencies in the dev profile, debug builds and the test suite are much faster
- Overhauled web UI colors for improved readability in both light and dark themes
- Fixed statistics table header color in light mode to match the systems and games table headers
- Overhauled CLI output for a cleaner, more consistent terminal experience
- Progress bars and log messages no longer overlap or corrupt each other
- Standardized messaging across all commands with clear icons and color coding
- Improved `check-roms` output with per-system pass/fail summary
- Revamped statistics card in the web UI with a tiled layout
- Revamped settings modal in the web UI with a two-column layout for easier navigation
- Cleaned up the entire codebase to be clippy-clean (~900 warnings)
- Modernized idioms: `std::sync::LazyLock` over `lazy_static`, no more `extern crate`
- Simplified the `main()` subcommand dispatch using `matches.subcommand()` destructuring
- Removed dead code, test-only helpers are now gated behind `#[cfg(test)]`
- Migrated error handling from `simple-error` to `anyhow`, errors now carry a full context chain
- Extracted the hashing and comparison helpers out of `CommonRomfile`
- Deduplicated the partition-by-extension blocks in `convert-roms` and `export-roms` (~560 lines)
- Unified `convert-roms`/`export-roms` CSO and ZSO handling behind a shared decoding layer (~440 lines)
- Moved `convert-roms`/`export-roms` NSZ, RVZ and WBFS handling onto the shared decoding layer
- Simplified `convert-roms` CHD handling
- Simplified `convert-roms` back-to-original handling
- Extracted CUE/BIN and CHD parsing helpers into `transcode.rs`
- Added a `run_tool` helper that centralizes external tool invocation

## Fixes

- Fixed `RVZ_COMPRESSION_ALGORITHM` never having worked when set to bzip2, it was spelled `bzip`
- Fixed the notification list in the web UI not opening, it was clipped by the navbar
- Fixed the notification count badge sitting off the bell in the web UI
- Fixed the system actions menu in the web UI being clipped by its pane, and given proper alignment and hover
- Fixed the statistics card shifting up in the web UI whenever a modal opened
- Fixed the server not shutting down cleanly on Ctrl+C when SSE clients were connected
- Fixed `convert-roms -f rvz --recompress` leaving a stray intermediate `.iso`
- Fixed `convert-roms -f chd` failing on standalone RIFF (LaserDisc) images
- Fixed `convert-roms -f original` and `export-roms -f original` mispartitioning Switch files

# 0.21.0

## Features

- Added sorting options for arcade systems
- Added `-e/--extension` flag to `import-dats` for setting custom extensions on original ROMs in the system
- Added support for exporting Dreamcast Redump images to GDI format in `export-roms` (based on gdidrop, credits to feyris-tan)
- Added `-d/--delete` flag to `import-roms` for hard deletion of unmatched and duplicate ROMs (alternative to `--trash`)
- Added `-s/--save` flag to `download-dats` for optionally saving downloaded DAT files to a specified directory
- Added purge system buttons in the frontend
- Added automatic detection of CHD parents in `import-roms`, provided they are in the same directory
- Added a romfiles card to the frontend
- Added new `purge-irds` subcommand to unassociate games from IRD files
- Moved invalid/duplicate ROM files in subdirectories of the Trash directory in `import-roms`
- Appended the first computed checksum to the trashed ROM filenames in `import-roms`
- Added an SSE endpoint for sending events to the web UI

## Changes

- Retired the hash algorithm override in `import-roms`
- Repurposed the `-a` flag in `import-roms` to import files as-is (now supports non-original formats in DAT files)
- Improved ROM matching in unattended mode using similarity scoring
- Rewrote the frontend using Svelte/Flowbite
- Expanded on the `-u` flag of `import-roms`, now provides 2 options: `skip` (default) and `first`

## Fixes

- Fixed an infinite loop when importing DAT files containing invalid parent references
- Fixed playlist names for games having stuff after the disc number
- Fixed JB folder game completion
- Fixed simultaneously importing ROM files that are shared between 2 or more systems (e.g. Commodore Amiga and Atari ST)
- Fixed importing of empty files, they are now ignored in `import-roms` and automatically created when a partial game needs them for completion

# 0.20.2

## Features

- Added a new `wanted` game state in the web UI (replaces `incomplete`, which now means games with some but not all ROMs)
- Added a `-f` flag to `rebuild-roms` to force rebuilding with the same strategy

## Fixes

- Fixed a regression when importing multi-track CHDs containing tracks identical to other games
- Fixed parsing of archives containing files with `=` signs in their names
- Fixed several issues affecting MAME DAT imports
- Fixed regressions in `rebuild-roms`

# 0.20.1

## Changes

- Arcade CHDs are now left untouched in `convert-roms` and `rebuild-roms`

## Fixes

- Fixed an import issue with Progetto MAME DATs
- Fixed a regression preventing directory imports
- Fixed a crash in `sort-roms` when ROMs have no extension

# 0.20.0

## Features

- Added `-x` flag to `import-roms` to extract top-level archives before importing their contents
- Added new `import-patches` subcommand
- Added new `create-dats` subcommand
- Added support for CHD HD and LD formats
- Added support for `disk` tags in MAME CHD DATs
- Added support for DATs with no size information (such as MAME CHD DATs)
- Now allows ordering CHD compression algorithms
- Now allows importing multi-track CHDs without a CUE file (requires chdman 0.265+)
- Now supports importing MAME CHDs based on the CHD SHA1 contained in the DAT (not the actual data SHA1)

## Improvements

- Replaced `isoinfo` with the native `cdfs` crate for parsing IRD ISO headers
- Made the ROM directory portable by storing relative paths internally
- Enhanced CHD processing with the new `splitbin` feature in chdman 0.265+ (fixes Dreamcast CHD imports)
- Implemented mimetype inference using file magic where possible
- Database is now optimized upon exit
- CHD data SHA1 is now parsed and matched first where applicable when importing CHDs
- All hash algorithms are now iterated over when matching and checking ROMs in all subcommands
- MAME DATs are now auto-detected as arcade systems
- `GROUP_SUBSYSTEMS` setting now applies to custom system names as well

## Changes

- Removed the `-a` flag from the `import-dats` subcommand
- Removed the `HASH_ALGORITHM` setting

## Fixes

- Fixed special character handling in 7z

# 0.19.0

## Features

- Added `-n` flag to `import-dats` to override the system name
- Added `-r` flag to `convert-roms` to recompress files that already match the target format
- Added `-u` flag to `config` to unset nullable settings
- Added `-p` flag to `convert-roms` to prompt for an optional CHD parent when converting to CHD
- Added configuration options for chdman
- Added support for CHD parents (enable via `CHD_PARENTS` setting)
- Added option to scrub RVZ in `export-roms`

## Improvements

- Enhanced ROM matching algorithm in `import-roms` to reduce prompts when multiple matches are found
- CHD parent prompt is now sorted by distance
- IRD game matching prompt improved when IRD game name is all caps and Redump name is not
- Now uses `createcd/createdvd` and `extractcd/extractdvd` appropriately for CDs and DVDs
- Added support for both `7zz` and `7z` on all systems (in that order)

## Changes

- Changed `-s` in various subcommands to accept SQL wildcards
- Changed `-n` to `-g` (for game) in various subcommands and made it accept SQL wildcards
- Changed `-g` to `-o` (for one game one ROM) in various subcommands

## Fixes

- Fixed reimporting orphan archives containing multiple files or CHD ROMs in `import-dats` and `download-dats`
- Fixed converting archives to another archive format
- Fixed an issue where converting an archive back to original would only delete the archive

# 0.18.1

## Changes

- Bumped minimum required chdman version to 0.264 for Dreamcast support

## Fixes

- Fixed Dreamcast system being skipped even with the correct chdman version

# 0.18.0

## Features

- Added `info` subcommand to display basic system and dependency information
- Added support for ZSO format
- Added optional dependency on bchunk
- Added optional post-conversion check
- Added `-u` flag to `import-roms` to skip user prompts
- Added `-s` flag to `convert-roms` to select systems by name
- Added `-f` flag to `purge-roms` to track and delete foreign files in the ROM directory
- Added new `export-roms` subcommand
- Added support for WBFS in `export-roms`

## Improvements

- Replaced `async-std` with `tokio`
- Graceful exit in most places when missing an external program
- Uses `7zz` instead of `7z` on macOS
- Playlists are now only generated for complete sets of games
- Game filtering by name is now allowed in `check-roms`
- Introduced traits to make parts of the code reusable
- ZIP files are now accepted as input for `import-dats`
- Updated `-s` flag behavior in `import-roms` to match `convert-roms`

## Changes

- Files are no longer silently deleted in `check-roms`

## Fixes

- Fixed importing a couple more bogus DAT files

# 0.17.0

## Features

- Added support for importing CIA files (@leo60228)

## Improvements

- Temporary files are now cleaned immediately in `convert-roms`
- Non-Redump DATs are now included in grouped subsystems

## Changes

- Empty directories are no longer created

## Fixes

- Fixed paths displayed on Windows

# 0.16.0

## Features

- Added language whitelist setting
- Added support for NSZ format

## Improvements

- PSN content now uses original names
- Archives are now always named after the game name
- Most settings are now exposed in the web UI
- Ignored status now takes precedence over complete status in the web UI
- Enhanced flag matching to allow discarding specific flag combinations
- `purge-roms` now physically deletes orphan ROMs

# 0.15.0

## Features

- Added flag to force import of existing ROMs

## Improvements

- Archive names and directory names within archives are now used when importing arcade games
- File names within archives are also used when importing arcade games
- Reworked `import-roms` to only ask for a system when desired or necessary
- Reworked `rebuild-roms` for significantly improved performance
- Invalid ROMs are no longer automatically trashed (now behind a flag)
- Now uses native Rust implementations by default (openssl-sys → rustls, libz-sys → miniz_oxide)

## Fixes

- Fixed completion computation for arcade systems

# 0.14.1

## Fixes

- Fixed game filtering in the web UI with the new 1G1R system

# 0.14.0

## Features

- Added ability to sort ROMs in alphabetical subfolders
- Added catch-all region `ZZ` in `REGIONS_ALL` for `sort-roms` hybrid mode
- Added `GROUP_SUBSYSTEMS` toggle to merge variants of the same system in a single directory
- Added compression settings for 7Z, ZIP and RVZ formats
- Added new `generate-playlists` subcommand
- Added `REGIONS_ONE_STRICT` option to switch between strict and lenient 1G1R election
- Added `PREFER_FLAGS` setting to boost specific flags in the 1G1R election process
- Added `PREFER_PARENTS`, `PREFER_REGIONS` and `PREFER_VERSIONS` settings to influence 1G1R election

## Improvements

- Now supports MAME DAT files using non-standard `machine` tags instead of `game` tags
- Displays appropriate message when a ROM has already been imported

## Fixes

- Fixed pure 1G1R sorting with parent-clone groups that have no ROMs
- Fixed 1G1R sorting when revisions are clones

# 0.13.0

## Features

- Added ability to create solid 7z archives

## Improvements

- Greatly improved performance of `purge-systems`
- ROM original extension is now removed from archives (fixes RetroArch save naming inconsistencies)
- Games with unparseable names are now skipped in `import-dats`

## Fixes

- Fixed the `sort-roms` prompt to proceed
- Fixed successive import of invalid ROMs with the same name in `import-roms`

# 0.12.0

## Features

- Added `purge-systems` subcommand (WIP)

## Changes

- Changed `--missing` to `--wanted` in `sort-roms` to avoid confusion with the `purge-roms` flag

# 0.11.1

## Fixes

- Fixed `import-roms` CLI flags
- Fixed `import-roms` 7Z CRC parsing

# 0.11.0

## Features

- Added support for PS3 IRD files with new `import-irds` subcommand
- Added support for PS3 updates and DLCs
- Added ability to select checksum algorithm in `import-roms` (useful for JB folders with MD5-only)
- Added new `benchmark` subcommand to measure checksum algorithm performance (Linux only)
- Put CHD, CSO and RVZ support behind feature flags

## Improvements

- Now supports moving files across different filesystems

## Fixes

- Fixed parsing issue with DAT files containing duplicate `clrmamepro` fields

# 0.10.1

## Fixes

- Fixed RVZ conversion

# 0.10.0

## Features

- Added support for Atari 7800 header definition
- Added initial support for arcade systems
- Added new `rebuild-roms` subcommand for arcade ROM sets
- Added support for RVZ via dolphin-tool
- Embedded some No-Intro header definitions for use as fallbacks

## Improvements

- Greatly improved completion calculation in `sort-roms`
- First eligible clone is now treated as parent in 1G1R when parent is missing

## Fixes

- Fixed version sorting in 1G1R when parent is missing or unwanted

# 0.9.0

## Features

- Added optional GraphQL API and basic web UI (behind `server` feature)

## Improvements

- Database performance increased through use of transactions
- ROM files' actual size is now stored in database
- System and game completion status is now stored in database
- Game sorting information is now stored in database (all regions, one region, ignored)

# 0.8.1

## Improvements

- Now uses database connection pool

## Fixes

- Fixed importing archives with invalid files

# 0.8.0

## Features

- Added new `download-dats` subcommand
- Added support for importing ISO compressed as CHD
- Added support for converting between ISO and CHD formats
- Added support for direct conversion between supported formats (no need to revert to original first)
- Added option to print statistics after each conversion

## Improvements

- Now uses dialoguer for prompts

# 0.7.0

## Features

- Added `purge-roms` capability to delete orphan ROM files

## Improvements

- Now uses shiratsu_naming to parse No-Intro names
- Obsolete ROMs are now deleted when importing updated DATs and orphan ROM files are automatically reimported
- Failed imports are now moved to trash directories
- Discard settings have been simplified (refer to new documentation)
- Added unique constraint to settings::key column

## Changes

- Dropped releases (no longer needed)
- Removed ability to delete settings

## Fixes

- Fixed headered ROM handling

**WARNING** The internal region format is now TOSEC's, all DATs need to be reimported for this change to take effect.

# 0.6.0

## Improvements

- Replaced refinery with sqlx migrate

## Features

- Added `check-roms` subcommand

# 0.5.0

## Features

- Added ROM filtering by name in `convert-roms`

# 0.4.0

## Improvements

- Replaced diesel with sqlx and refinery
- Now uses async_std

## Features

- Added `config` subcommand with database-stored settings
- Added unit tests

# 0.3.0

## Features

- Added progress indicators and bars
- Added dependency on indicatif crate

# 0.2.2

## Fixes

- Fixed cleanup of files on unsuccessful matches

# 0.2.1

## Fixes

- Fixed documentation

# 0.2.0

## Features

- Added new `config` subcommand
- Added dependency on dirs crate

## Changes

- Deprecated environment variables in favor of database configuration

# 0.1.0

- Initial release
