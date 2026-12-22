# Format Crates — Rules for `crates/`

These add to the root `AGENTS.md`, whose Rust conventions apply but where this
file says otherwise.

`crates/` holds `chd-rs`, `cia-rs`, `gdi-rs`, `nsz-rs`, `rvz-rs`, `wbfs-rs`,
`xdelta-rs`, `xps-rs` and `xso-rs`, each a port of the tool oxyromon used to
run (chdman, ctrtool, gdidrop, nsz, Dolphin, wit, xdelta3, Flips, maxcso),
published on its own and keeping its upstream's license — MIT for `cia-rs`, whose upstream shipped none. `wux-rs`
follows wudd and Cemu instead, under wudd's GPL-3.0+, and ships no key. `ird-rs`
rebuilds Redump's PS3 ISOs from a JB folder and its IRD and extracts them back,
oxyROMon's own, under GPL-3.0+, and ships no key either. `nup-rs`
reads NUP containers of decrypted Switch and Switch 2 dumps, from the NUP
specification, under its MIT. `psv-rs`
reads PS Vita game card dumps (PSVgameSD, VCI, BlackFin), takes a PSV or VCI
header off and puts it back, and extracts a card's files, oxyROMon's own,
under GPL-3.0+, petra (GPL-3.0-only) its reference but never its source. `ore-rs`
is oxyROMon's own format, ORE 1.0, specified in `crates/ore-rs/SPEC.md`,
published as `oxyromon-rom-enclosure`, `ore-rs` being taken on crates.io,
its library still `ore_rs` (`cargo test -p oxyromon-rom-enclosure`),
its design notes in `formats/design/` (a private repository checked out
there, ignored by this one), under GPL-3.0+ but
for its reader, what it builds without its default `write` feature, MIT OR
Apache-2.0 file by file (SPDX headers), so smelt can be linked anywhere:
keep GPL code, and code ported from GPL projects, out of those files;
used by oxyromon for GameCube, Wii, Wii U, PlayStation 2 and PSP discs, Wii U
eShop titles, CDs, GD-ROMs, cartridge ROMs and PS Vita game cards,
an ORE a disc. Every crate follows these, and a new one must too:

- **Library first, CLI behind a default `cli` feature.** oxyromon depends on a
  crate by `path` and `version` with `default-features = false`.
- **Synchronous, file to file.** Entry points take the input path, the output
  path, their settings, and `progress: &mut dyn FnMut(u64)`, called with the
  input bytes consumed since the last call; the calls add up to the input size.
- **Output goes to `<output>.part`** and is renamed into place once complete,
  so an existing output is only replaced by a complete one, and a failed run
  leaves nothing behind.
- **Errors** are a `thiserror` enum `Error` with a `Result<T>` alias. Shared
  variants keep shared wording: `Io` ("io error: …"), `BadMagic { expected,
  found }`, `Unsupported` ("unsupported format: …"), `Corrupt` ("corrupt data:
  …"), and for the patch crates `WrongSource` ("wrong source: …").
- **CLIs** share one shape and one look: `<cli> [OPTIONS] <INPUT>...`, each
  input converted in the direction its extension implies, `-o DIR` defaulting
  to next to each input, oxyROMon's progress bar, and a `✔`/`✖` line per input,
  exiting non-zero when any failed. An input whose output would land on another
  input, or on an earlier input's output, fails instead. That shell is
  `src/bin/<cli>/ui.rs`, identical in every crate, which `tests/crates.rs`
  checks: change them all together. They use clap's builder API. A flag means
  the same in every tool that has it (`-o DIR`, `-b SIZE` in bytes, and for the
  patch tools `-s FILE`, the source), and short forms are lowercase, for common
  options only.
- **Tests** check against the reference implementation, by known-answer
  vectors or by running the upstream tool, and skip rather than fail when it is
  missing. Slow ones are `#[ignore]`d. Unit tests stay inline, in a
  `#[cfg(test)] mod tests { … }` at the bottom of their module: the
  `src/<module>/tests/` layout above is oxyromon's own.
- **Manifests** take `edition`, `rust-version` and `repository` from
  `[workspace.package]` and shared dependencies from
  `[workspace.dependencies]`. They carry no `[profile]`: only the root's
  applies.
- **Releases** are per crate: its own version, a `CHANGELOG.md` in oxyromon's
  format, and tags named `<crate>-<version>`. Publish a crate before an
  oxyromon release that needs its new version. Their CLIs install with
  `cargo install <crate>`: `dist.sh` builds oxyromon alone.
- **What a file says is untrusted.** Bound a size, count or offset read from
  one before allocating, adding or indexing with it: a corrupt input is an
  `Error`, never a panic.
- **Standalone.** A format crate depends on no other crate of this
  repository. What several share goes in an embedded crate, below.

`smelt-rs` is the exception: ORE's reader library, ore-rs's `Reader` behind
a C ABI for emulators, so it depends on ore-rs, has no CLI, and builds a
static and a shared library besides its rlib. `include/smelt.h` is
cbindgen's from it, written again after any ABI change, which a test checks.
It is MIT OR Apache-2.0, and builds ore-rs without `write`; oxyromon asks
for `write`. It is a workspace of its own, excluded from the root's, as
`frontend/` and `desktop/` are, so that no workspace build unifies the
GPL writer into libsmelt: build, lint and test it with `--manifest-path
crates/smelt-rs/Cargo.toml`. It is unpublished, and its ABI unstable, until
ORE 1.0 is released.

`alloy-rs` builds alloys, games made from other games' files by a recipe
(undubs, translations), designed in `formats/design/15-alloys.md`, the recipes
themselves in the oxyromon-alloys repository. It follows the rules above, its
CLI `alloyrs`, but is unpublished, package `oxyromon-alloy`, library `alloy`,
`alloy` being taken on crates.io (`cargo test -p oxyromon-alloy`). Its
builders are versioned, `src/<platform>/v<N>.rs`, and a released version is
frozen: a change to what one writes is a new version beside it, since
recipes pin a version and the hash of what it gives. Like `smelt-rs`, it is
an exception to **Standalone**: its `convert` feature, which its default `cli`
feature enables, depends on `xdelta-rs` and `xps-rs` to trace xdelta3, BPS
and IPS patches into FLUX deltas. Without it, the library, what reads and
applies recipes and FLUX, depends on no crate of this repository, and
oxyromon builds it with `convert` for `import-patches`.

## Embedded Crates

What is specific to a system rather than a format, and shared by several
format crates, lives in a small crate of its own that is never published:
`gcwii`, the GameCube and Wii disc specifics shared by `rvz-rs`,
`wbfs-rs` and `ore-rs`, and `cd`, the CD-ROM sector model, EDC and ECC,
cue sheets and ISO 9660, embedded by `chd-rs` and `ore-rs`, BSD-3-Clause
so every host may embed it, and `wiiu`, the Wii U disc model, its crypto,
TMDs, tickets, keys, the WUD and WUX image and a disc's layout, embedded by
`wux-rs` and `ore-rs`, under its GPL-3.0+, which only ore-rs's writer
embeds, and `ps3`, the PS3 disc model, its regions, their encryption, the
disc key and the Joliet file system, embedded by `ird-rs` and `ore-rs`,
MIT OR Apache-2.0 so that ore-rs's reader may put a disc's encryption back,
and `switch`, the Switch's keys, NCAs, tickets and PFS0 and HFS0 containers,
embedded by `nsz-rs` and `ore-rs`, ported from nsz under its MIT,
and `vita`, the PS Vita game card's header, partitions, the regions unique to
each card and its exFAT file system, embedded by `psv-rs` and `ore-rs`, MIT
OR Apache-2.0 so that ore-rs's reader may embed it too.
Each format crate embeds it, so that the crate it publishes
holds a copy and stands alone:

- **Copied, not depended on.** `crates/<host>/src/<embedded>` is a copy of
  `crates/<embedded>/src`, declared in the host's `lib.rs` as
  `#[allow(dead_code, unused_imports)] #[path = "<embedded>/lib.rs"] mod
  <embedded>;`. Edit `crates/<embedded>`, then copy it over every host's.
  A `#[path]` reaching outside the crate builds here but not once packaged,
  and a symlink checks out on Windows as a text file. `tests/crates.rs` checks
  every copy matches, listed in its `EMBEDDED`. What the tests share is not
  copied: the synthetic discs and titles live in `crates/test-support`,
  unpublished, one feature per family, used as a `path` dev-dependency.
- **`super::`, never `crate::`,** within the embedded crate: embedded, its root
  is the host's. `tests/crates.rs` checks this too.
- **One error type.** The embedded crate's `error::Error`, following the
  shared wording above, is each host's `Error`, re-exported. Two hosts' errors
  are then distinct types with the same variants: convert between them in
  oxyromon.
- **Dependencies.** The embedded crate's are declared again in each host. It
  takes `publish = false` and version `0.0.0`. A host's tests may use it, or
  another crate here, as a `path`-only dev-dependency, which publishing drops;
  such tests stay out of the package.
- **Releases.** A change to an embedded crate is a change to every host: each
  gets a `CHANGELOG.md` entry and a release.
