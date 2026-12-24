# Architecture

This page is for contributors, and for anyone curious about what runs when.

![The web UI, a terminal and an AI assistant each reach their own interface in the oxyROMon executable. All three run the same shared operations, which split into the catalog, the library and conversion. The library and conversion use the format crates. The catalog and the library write to SQLite, files go to the ROM directories, and exports go to a directory of their own.](diagrams/architecture.svg)

## One core, three interfaces

Every operation is a Rust module in `src/` with two functions: `subcommand()` declares its arguments, and `main()` does the work.

- **The command line** parses what you type and calls the module.
- **The web server** builds the same arguments, passes them through the same parser, and runs the module as a background job, one at a time. The page follows the job through server-sent events.
- **The MCP server** does the same for each tool, except that `mcp --read-only` refuses the ones that change the library. Over HTTP, they are always allowed.

So an operation behaves alike wherever it is started, and its checks are written once.
Browsing is the exception: GraphQL queries and read-only MCP tools read the database directly.

The desktop app is a window around the web UI, with a server of its own on a loopback port.

## Formats

Each format has a crate in [`crates/`](https://github.com/alucryd/oxyromon/tree/develop/crates), which knows nothing of the database, and a module in `src/` that joins the two.
They run inside the oxyROMon process, on threads kept apart from the ones serving requests, and report their progress as they go.
Most are also published as libraries and command-line tools of their own.

## Files and the database

A path in the database is relative to its system's ROM directory, so a library can move.
Two rules keep files and records in step:

- **Slow work happens outside transactions.** SQLite allows one writer at a time, so a conversion that held the database while it ran would block everything else.
- **Records are saved before files are deleted.** An interruption can leave an extra file behind, never a record without its file. [convert-roms](commands/convert-roms.md#what-happens-to-the-original) shows the order.

## Going further

- [Building from source](building.md) covers the features, the web UI and the desktop app, and how to refresh the diagrams.
- [`AGENTS.md`](https://github.com/alucryd/oxyromon/blob/develop/AGENTS.md) holds the project's rules and checklists, for people as much as for coding agents.
- [The ORE specification](https://github.com/alucryd/oxyromon/blob/develop/crates/ore-rs/SPEC.md) describes oxyROMon's own format.
