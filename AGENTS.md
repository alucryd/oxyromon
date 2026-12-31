# AGENTS.md — Rules for Working on oxyromon

oxyromon is a Rust CLI ROM organizer: it validates ROM files against Logiqx DAT
files, imports, sorts and converts them. The CLI, the GraphQL API behind the
web UI (`server` feature) and the MCP server (`mcp`) all drive the same
subcommand modules and the same SQLite database.

Read a folder's own guide before working in it: `crates/AGENTS.md`,
`frontend/AGENTS.md`, `desktop/AGENTS.md`. The code and its tests are the
source of truth for how things work; `docs/` is for users.

## Invariants

- **Romfile paths are relative** to their system's ROM directory. Strip the
  prefix when storing, join it when reading.
- **stdout belongs to the MCP protocol.** Log with `log::*`, or print through
  the `print_*` helpers in `progress.rs`, which write to stderr.
- **Commit before deleting.** The files a conversion replaces are deleted only
  once the database transaction is committed, and kept when the new file fails
  its check.
- **One module per subcommand, one interface.** `subcommand()` declares the
  clap `Command` and does no I/O; `main()` does the work. GraphQL
  (`mutation.rs`) and MCP (`src/mcp/`) reach it by synthesizing argv, so a
  capability added anywhere else is invisible to two of the three surfaces.
- **Synthesized argv must pass the clap parser exactly**, including the case of
  `PossibleValuesParser` values, and the MCP tool descriptions and parameter
  docs must list only values the parser accepts.
- **A transaction that writes after something slow**, such as a file move,
  uses `begin_immediate_transaction`: a deferred one whose read snapshot a
  concurrent commit went past cannot upgrade to a write, and the busy timeout
  cannot wait that out.
- **Cross-filesystem moves** go through `util::rename_file`, which falls back
  to copy and delete.
- **Temp directories** come from `create_tmp_directory()`, which honours
  `TMP_DIRECTORY`, unless the scratch files must sit beside their destination.
- **Nothing in the web UI may load from a CDN at runtime**: the server and the
  desktop app must work offline. `frontend/scripts/fetch-webawesome.sh` vendors
  Web Awesome and its icons.

## Rust Conventions

- **Errors:** `anyhow` with `.context(...)`, except in the format crates.
- **No `unwrap()` on what comes from outside**: a file, the network, a user's
  input. It is fine on what the code itself guarantees.
- **Queries** go in `database.rs` as functions taking `&mut SqliteConnection`,
  with the checked `sqlx::query!` macros unless the SQL is built at runtime.
- **Blocking work** (the format crates) runs through `progress::run_blocking`.
- **Progress bars** come from `get_progress_bar()`, which registers them with
  the global `MultiProgress`.

## Commands

`frontend/`, `desktop/` and `crates/smelt-rs/` are workspaces of their own: a
command at the root does not reach them. Smelt's keeps the GPL writer out of it.

```sh
cargo test --workspace --features oxyromon/server            # everything in the root workspace
cargo clippy --workspace --all-targets --features oxyromon/server
cargo clippy --no-default-features --features use-rustls,mcp --all-targets # the stdio-only MCP build
cargo test --manifest-path crates/smelt-rs/Cargo.toml
(cd frontend && cargo clippy --target wasm32-unknown-unknown --all-targets)
(cd desktop && cargo clippy --all-targets)   # after desktop/scripts/stage-sidecar.sh
cargo fmt --all && (cd frontend && cargo fmt) && (cd desktop && cargo fmt) && (cd crates/smelt-rs && cargo fmt)

SKIP_TRUNK=true cargo build --features server # reuse the web UI already built
cargo sqlx prepare -- --all-targets --features server  # after any query change; --all-targets keeps test-only queries
```

Always test with `--features server`: it raises the connection pool from 1 to 5.

The format crates' interop tests skip themselves when their reference tool is
missing, as in the main CI. The **Interop** workflow runs those of chd-rs,
nup-rs and xdelta-rs.

## Tests

- Each scenario is its own file, `src/<module>/tests/test_<scenario>.rs`,
  declared in `tests/mod.rs`, where shared helpers live. A file may hold
  several `#[test]`s when they are edge cases of one unit.
- New tests use `test_support::TestEnv`, not the older hand-built setup.
- **The suite runs multi-threaded, with no global lock.** A test must share
  nothing with another: no fixed file names in `tests/`, no process-wide
  environment, and a loopback port no other test uses.
- Subcommand tests run the real pipeline: import a DAT from `tests/`, import
  ROMs, run the subcommand, then assert the database and the filesystem.

## Easy to Miss

- **New subcommand:** expose it to GraphQL and MCP by synthesizing its argv.
- **New ROM format:** besides its module, `mimetype.rs`, `import_roms.rs`,
  `convert_roms.rs`, `check_roms.rs` and `info.rs` need it.
- **New setting:** add the key to its category in `config.rs`, to `NULLABLES`
  if it can be unset, to `SORTED_LISTS` if its order matters, and seed its
  default in a migration.
- **New GraphQL query or mutation:** its query string goes in
  `frontend/src/api.rs` and its type in `frontend/src/model.rs`.

## Documentation

Every new feature or notable change must update:

- **`docs/src/`**: describe a feature once, on the page where it belongs, and
  link to it. After changing a command's arguments, run
  `UPDATE_DOCS=1 cargo test --features server test_docs_help`.
- **`CHANGELOG.md`**: an entry under the current version's `## Features`,
  `## Changes`, `## Improvements` or `## Fixes`.
- **`README.md`**: only when the change is worth a line on the front page.
