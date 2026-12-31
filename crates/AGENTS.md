# Format Crates — Rules for `crates/`

These add to the root `AGENTS.md`, whose Rust conventions apply but where this
file says otherwise. Each crate's origin and license are in its `Cargo.toml`
and README.

## Licensing

- A port keeps its upstream's license.
- No crate ships a key: `wux-rs` and `ird-rs` take the user's.
- `psv-rs` has petra (GPL-3.0-only) as its reference, never its source.
- **`ore-rs`'s reader**, what it builds without its default `write` feature, is
  MIT OR Apache-2.0 file by file (SPDX headers), so smelt can be linked
  anywhere. Keep GPL code, and code ported from GPL projects, out of those
  files, and out of the embedded files they use.

## Every Format Crate

- **Library first, CLI behind a default `cli` feature.** oxyromon depends on a
  crate by `path` and `version` with `default-features = false`.
- **Synchronous, file to file.** Entry points take the input path, the output
  path, their settings, and `progress: &mut dyn FnMut(u64)`, called with the
  input bytes consumed since the last call; the calls add up to the input size.
- **Output goes to `<output>.part`** and is renamed into place once complete,
  so a failed run leaves nothing behind and an existing output intact.
- **What a file says is untrusted.** Bound a size, count or offset read from
  one before allocating, adding or indexing with it: a corrupt input is an
  `Error`, never a panic.
- **Errors** are a `thiserror` enum `Error` with a `Result<T>` alias. Variants
  shared with other crates (`Io`, `BadMagic`, `Unsupported`, `Corrupt`,
  `WrongSource`) keep the same wording.
- **CLIs** share one shape, `<cli> [OPTIONS] <INPUT>...`, and one shell,
  `src/bin/<cli>/ui.rs`: change every copy together, and add a new crate's to
  `tests/crates.rs`. An input whose output would land on another input, or on
  an earlier input's output, fails. A flag means the same in every tool that
  has it; short forms are lowercase, for common options only.
- **Tests** check against the reference implementation, by known-answer
  vectors or by running the upstream tool, and skip rather than fail when it is
  missing. Slow ones are `#[ignore]`d. Unit tests stay inline in their module;
  integration tests in `tests/` are grouped by topic.
- **Manifests** inherit from `[workspace.package]` and
  `[workspace.dependencies]`.
- **Releases** are per crate: its own version, a `CHANGELOG.md` in oxyromon's
  format, and tags named `<crate>-<version>`. Publish a crate before an
  oxyromon release that needs its new version.
- **Standalone.** A format crate depends on no other crate of this repository,
  but for `path`-only dev-dependencies, which publishing drops. What several
  share goes in an embedded crate, below.

## ORE, Smelt and Alloy

- **`ore-rs`** is oxyROMon's own format, specified in `crates/ore-rs/SPEC.md`.
  Its package is `oxyromon-rom-enclosure`
  (`cargo test -p oxyromon-rom-enclosure`). Its design notes are in
  `formats/design/`, a private repository checked out there: never commit it
  here.
- **`smelt-rs`**, ORE's reader behind a C ABI, depends on ore-rs without
  `write`, and is a workspace of its own so that no build unifies the GPL
  writer into libsmelt. After an ABI change, regenerate `include/smelt.h` with
  `SMELT_BLESS=1 cargo test --test headers`, run in `crates/smelt-rs`.
- **`alloy-rs`** (package `oxyromon-alloy`) builds games from other games'
  files by a recipe. **A released builder, `src/<platform>/v<N>.rs`, is
  frozen**: a change to what one writes is a new version beside it, since
  recipes pin a version and the hash of what it gives. Only its `convert`
  feature may depend on other crates here.

## Embedded Crates

What is specific to a system rather than a format lives in a small unpublished
crate (`cd`, `gcwii`, `ps3`, `switch`, `vita`, `wiiu`), copied into each host so
that what the host publishes stands alone. `tests/crates.rs` lists the hosts
and checks the copies.

- **Edit `crates/<embedded>`, then copy its `src` over every host's**
  `src/<embedded>`. A `#[path]` reaching outside the crate builds here but not
  once packaged, and a symlink checks out on Windows as a text file.
- **One error type.** The embedded crate's `error::Error` is each host's
  `Error`, re-exported. Two hosts' errors are then distinct types with the same
  variants: convert between them in oxyromon.
- **Dependencies** are declared again in each host.
- **Releases.** A change to an embedded crate is a change to every host: each
  gets a `CHANGELOG.md` entry and a release.
- Synthetic discs and titles the tests share live in `crates/test-support`.
