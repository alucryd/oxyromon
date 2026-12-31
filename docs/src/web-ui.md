# Web UI and desktop app

[`oxyromon server`](commands/server.md) serves the web UI at `http://127.0.0.1:8000` by default, and the [desktop app](installation.md#desktop-app) shows the same UI in its own window.
The server prints the address to open when it starts. Press Ctrl+C to stop it.
If another program uses the port, pick another one with `oxyromon server --port 8001`.

From there you can browse systems, games and ROM files, see each system's completion, download a ROM file, edit global and per-system settings, purge a system, import DAT files, uploaded or fetched from Redump, and import ROM files.

## Find a game

Start with [a DAT and one ROM](quick-start.md#web-ui-or-desktop). Until a system has a file, its Games panel says how many games the DAT lists, that you own none, and where files will be stored.

Select a system, then choose **Incomplete** under **Games** to see the games missing some ROMs, or **All** to see every game again. Search by name below. The Games header shows how many entries match, and **Reset** clears the filters.

After a 1G1R [sort](sorting.md), tick **1G1R only** to see just the releases it picked: the counts on the buttons follow.

The list leaves out the games your sorting preferences ignore. To check that they don't discard too many, choose the number of **ignored** games beside the search: it lists those games, or the ones the search finds, and choosing one opens it.

With eight systems or more, the **Systems** list has the same filters by completion and name. They change nothing but the list: the system you selected stays open, and the actions on all systems still apply to all of them.

### With the keyboard

Tab stops once at each list, on its current row, then:

| Key                             | Does                                                          |
| ------------------------------- | ------------------------------------------------------------- |
| Up, Down, Page Up, Page Down    | Goes through the rows. In the games, selects them as it goes  |
| Home, End                       | Goes to the first or the last row                             |
| Enter or Space                  | Opens the system or the game                                  |
| Right, or Shift+F10 or Menu     | Goes to the row's menu, or opens it                           |
| Left                            | Returns from the menu to the row                              |

### On a small screen

On a tablet or in a narrow window, the page shows two lists at a time: the systems and the games, then, once you open a game, the games and its files. On a phone it shows one: the systems, the games, then the files. **Back** returns to the list you came from, as you left it: same filters, same place, same game.

The web UI comes back to the last system and game you selected. The page's address names them too, such as `#/Nintendo%20-%20Game%20Boy/Signal%20Lake%20(USA)`, so you can bookmark a game or send its link to somebody who can open the same server. It never holds a path. When the system or the game is gone, the page says so and selects nothing in its place.

![Signal Lake selected in the Game Boy library. One expected ROM is stored in a ZIP.](images/library.png)

**Expected ROMs** lists what the DAT says the game is made of. **Files on disk** shows what is stored, and one file can hold several ROMs, as a ZIP does.
Select a file to see its whole path on the server and the ROMs of the selected game it holds. **Copy path** copies that path, and **Download stored file** saves a copy on your own device. Browsers only copy over HTTPS or on the server's own computer: elsewhere, select the path yourself.
Open the information button next to a ROM to check its hashes.

![Glass Harbor is incomplete. Its audio file is missing and the main ROM is present.](images/missing.png)

The orange highlight marks your selection. A solid circle means complete, a half circle incomplete, an open circle wanted and a dash ignored.

On wide screens, the toolbar shows the latest notification while you browse.
Open the bell to read the full message and previous results from this session.
A ROM import says "Imported" only when it added a ROM, by the name its DAT gives the game, and **Show game** then selects it. Otherwise it says why nothing was added: no match, already in the library, several matches or a failure. **Details** lists each file, and those inside an archive.

## Import ROMs

Choose **Import → ROMs…**, or **Import ROMs** beside a game's files, which sets **Match against** to the system you are looking at.
Pick one system there or **Search all systems**. Either way, a file is only added when its size and hash are in a DAT, whatever it is called, unless the system you pick is [custom](commands/import-roms.md#custom-systems): the files it does not know are then added as new games, which the result tells apart.
A headered NES, Famicom Disk System, Atari 7800 or Atari Lynx dump only matches when you pick its system, and so does a file several systems list, if you choose **Skip ambiguous files**. **Pick the closest name** decides from the file's name instead.

Drop several files at once, such as the CUE and BINs of a disc: each is uploaded and matched in turn, and the game stays incomplete until its last file is in the library.
A file that fails to upload stays in the list with **Retry**. When an upload succeeds and nothing matches, the notification says so, and you can choose another system and upload the file again.

An archive that holds one whole game stays packed, and any other is extracted. When the system has a [`PREFER_FORMAT`](configuration.md), the files are then converted to it, as with [`import-roms`](commands/import-roms.md#what-happens-to-each-file).

A reverse proxy in front of oxyROMon may cut large uploads off, though oxyROMon itself sets no limit. **From a URL** avoids that, as the server fetches the file itself.

## Import a patch

Open the system's menu and choose **Import patch**. Select the game and ROM, add the patch file, then choose **Import**.
If the game or ROM list fails to load, choose **Retry**. The dialog keeps your patch file while it reloads the list.

## Clean up files

Open **Purge ROM files** from the menu of all systems.
**Forget files that are gone from disk** cleans up the database. Like the other choices, it also deletes the Wii U update partitions no game uses any more.
The choices under **Permanently delete** can't be undone. They include files outside `Trash`, and with the untracked choice, files that aren't ROMs.
[`purge-roms`](commands/purge-roms.md) describes each one. The choices are cleared each time you open the dialog.

**Review cleanup** then lists every file and record that would go, by reason and ROM directory, with its full path and size, and changes nothing. An [ORE store](ore.md#stores) that goes with its last game is listed too. Search it by path, and tick the box for the untracked files if there are any.
The button that confirms says how many files it deletes. When any file was added, moved or changed since the list was made, nothing is purged and you review it again. When some files can't be deleted, the others still go, and those that remain are named. The dialog stays open until the purge ends, and says why when it fails; you can close it meanwhile, and a notification tells how the purge ended.

## Sorting

**Review sort…** shows where a system's files would go, and why, before anything moves: see [Reviewing a sort](sorting.md#reviewing-a-sort).

## Verifying files

**Verify files…**, in a system's menu or for all systems, says what the check reads and what it moves or repairs before it starts.
**Report only** changes nothing.
When it ends, the notification counts the files that passed, and lists the others by what became of them, with what to do next: see [`check-roms`](commands/check-roms.md#reading-the-summary).

## Converting and exporting

Three actions give you files in another place or format. Only the first changes your library:

| Action                      | Where                              | What it does                                                                 |
| --------------------------- | ---------------------------------- | ---------------------------------------------------------------------------- |
| **Convert library files…**  | A system's menu                    | Replaces its files with ones in the format you choose, in the same folder     |
| **Export a copy…**          | A system's or a game's menu        | Gives you the [`export-roms`](commands/export-roms.md) command that writes copies to a folder you name |
| **Download stored file**    | A file opened in **Files on disk** | Downloads the stored file just as it is                                       |

Before converting, the dialog names the system and its current formats, and counts for each format the games it can convert, those already in it and those it skips.
A converted file is checked before its originals are deleted, as described in [What happens to the original](commands/convert-roms.md#what-happens-to-the-original).
The notification then counts the games converted, skipped and failed, with the reasons, and the space saved.

The web UI doesn't run an export itself: copy the command, quoted for your terminal, and run it on the computer oxyROMon runs on.

## Library totals

Select **Library** to collapse the totals to one line, or to expand them. They start collapsed on a short screen, and stay as you last left them. On a phone they are under the list of systems.
Select the number of complete, incomplete, wanted or ignored games to see how many each system has, then a system to list them. The ignored games open in a dialog, as the list leaves them out.
The Library card sums up the whole collection in three columns: how many systems, games, ROMs, ROM files and patches it holds; how many games are complete, incomplete, wanted and ignored, with a progress bar; and its sizes, each as the DATs declare it → as it weighs on disk, what conversion saved, and, once an [ORE store](ore.md) exists, its dedup savings and its parity cost.
A system's own figures are in its info dialog, opened from its row's menu.

Weighing [ORE](ore.md) files means reading their headers and their store's index, so the first time the server weighs the library after it starts can take a while on a large one.
It then keeps what it read until an ORE or its store changes, and later refreshes are quick.

## Settings

The gear opens the global settings, and **Settings** in a system's menu that system's.
Preferences are saved as you change them, but files only move when you apply a sort: **Review sort…** opens [its review](sorting.md#reviewing-a-sort).

They start with [what to do with the releases of a title](sorting.md#choosing-a-goal). Each setting is further down, under it.

In a system's settings, each one says whether it is **Same as the global settings** or **Set for this system**. **Use the global value** drops the system's own.

**Custom System**, in a system's settings, makes it [custom](commands/import-roms.md#custom-systems), which the list of systems then says beside its name.

A system's settings include its [ORE store](ore.md#stores)'s: whether it is on, its batch and its parity, and ORE's profile and compression algorithm.

A free-form list such as discarded flags or categories is edited as tags: type a value and press Enter to add it, or remove a tag with its ×.
A value may contain commas: only Enter ends it.

The UI loads nothing from the internet, so it works offline.

The page keeps itself up to date: a change shows a few seconds after it is made, whether from the web UI, MCP or the command line, and a long job such as an import refreshes it at least every 30 seconds.

## Background jobs

During an import, sort or conversion, the notification bell shows how many jobs are running or queued.
Open it to see the file or system involved and each job’s number.
Two imports of the same file have different numbers.
You can keep browsing, clear the notification history or open another window without stopping the work.

Every window gets the server’s current job list when it connects or reconnects.
The history in each window only includes messages it received while connected.
For a ZIP containing several DATs, look for the final summary to see how many were imported, skipped or failed.
An update-only upload that skipped every DAT still gets a summary.

## GraphQL API

The web UI is a client of the GraphQL API the server serves at `/graphql`, which your own scripts can use too:

```sh
curl http://127.0.0.1:8000/graphql \
  --header 'Content-Type: application/json' \
  --data '{"query": "{ systems { id name gamesComplete gamesTotal } }"}'
```

Its schema can be introspected with any GraphQL client.
It follows the web UI's needs, so it can change from one release to the next.
Mutations such as `sortRoms` start a job and answer at once: `/events` streams what becomes of it, as server-sent events.

For scripts, `active_jobs` is a complete JSON array on connection and whenever the active list changes.
Replace your previous list with it. An entry has a numeric `id`, a `kind` such as `import_dat`, a display `label` and a boolean `running` (false while queued).
The ID is valid for this server process. Each job emits one `job_finished` event with the same `id`, `kind` and `label`, a `status` of `completed`, `skipped` or `failed`, and a `message`.
The original action events carry `job_id`. An event with `job_result: true` describes the same outcome as `job_finished`.
An `import_dat_complete` event can describe just one DAT in a ZIP.

The server also serves the [MCP server](mcp.md) at `/mcp`.

## Security

The server has no authentication.
It can also import ROM files from a URL, which the server itself downloads, so it reaches anything the server can reach.
Keep it on the default loopback address unless you trust your network: with `--address 0.0.0.0`, anyone who can reach the computer can change or delete your library.
The server warns when it listens beyond loopback.
