//! Agreement with the reference implementation, the Python `nup` tool: it
//! verifies this crate's fixtures, and this crate reads what it packs.
//!
//! Skipped unless `nup` is reachable through `$NUP` or `$PATH`.

use std::path::{Path, PathBuf};
use std::process::Command;

use nup_rs::{Kind, Nup};
use test_support::nup;

fn reference() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("NUP") {
        return Some(PathBuf::from(path));
    }
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|dir| dir.join(if cfg!(windows) { "nup.exe" } else { "nup" }))
        .find(|path| path.is_file())
}

fn run(nup: &Path, args: &[&std::ffi::OsStr]) {
    let output = Command::new(nup).args(args).output().unwrap();
    assert!(
        output.status.success(),
        "nup {args:?}: {}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn the_reference_verifies_our_fixtures() {
    let Some(reference) = reference() else {
        eprintln!("skipping: no nup tool found (set $NUP)");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    for zstd in [false, true] {
        let path = dir.path().join(format!("game-{zstd}.nup"));
        std::fs::write(&path, nup::game(zstd)).unwrap();
        // not `nup info`: its meta types are off by one (a55uka/nup#35), and
        // it fails on a spec-numbered source dump name read as localized titles
        run(&reference, &["verify".as_ref(), path.as_os_str()]);
    }
}

#[test]
fn we_read_what_the_reference_packs() {
    let Some(reference) = reference() else {
        eprintln!("skipping: no nup tool found (set $NUP)");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let dump = dir.path().join("dump");
    let files: &[(&str, &[u8])] = &[
        ("base/exefs/main", b"NSO0 main"),
        ("base/romfs/data/level.bin", &[7; 9000]),
        ("base/romfs/same.bin", &[7; 9000]),
        ("updates/131072/romfs/data/level.bin", &[8; 9000]),
        ("dlc/0400a3a01ee4d001/0/romfs/dlc.bin", b"dlc"),
    ];
    for (path, content) in files {
        let path = dump.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }
    let packed = dir.path().join("game.nup");
    let args = [
        "pack",
        "--title-id",
        "0400A3A01EE4C000",
        "--name",
        "Packed Game",
        "--display-version",
        "1.2.0",
        "--publisher",
        "oxyromon",
        "--lang-name",
        "ja=ゲーム",
        "-q",
    ];
    let mut args: Vec<&std::ffi::OsStr> = args.iter().map(|arg| arg.as_ref()).collect();
    args.extend([dump.as_os_str(), packed.as_os_str()]);
    run(&reference, &args);

    let nup = Nup::open(&packed).unwrap();
    nup.verify(&mut |_| {}).unwrap();
    let kinds: Vec<Kind> = nup.packages().iter().map(|package| package.kind).collect();
    assert_eq!(kinds, [Kind::Base, Kind::Update, Kind::Addon]);
    let base = &nup.packages()[0];
    assert_eq!(base.title_id, 0x0400_A3A0_1EE4_C000);
    assert_eq!(base.meta.name.as_deref(), Some("Packed Game"));
    assert_eq!(base.meta.display_version.as_deref(), Some("1.2.0"));
    assert_eq!(base.meta.publisher.as_deref(), Some("oxyromon"));
    assert_eq!(base.meta.names, [("ja".to_string(), "ゲーム".to_string())]);
    assert_eq!(nup.packages()[1].version, 131072);
    assert_eq!(nup.packages()[2].title_id, 0x0400_A3A0_1EE4_D001);

    for (index, prefix) in [
        (0, "base"),
        (1, "updates/131072"),
        (2, "dlc/0400a3a01ee4d001/0"),
    ] {
        let output = dir.path().join("out").join(prefix);
        nup.extract(index, &output, &mut |_| {}).unwrap();
        for (path, content) in files.iter().filter(|(path, _)| path.starts_with(prefix)) {
            let path = output.join(path.strip_prefix(prefix).unwrap().trim_start_matches('/'));
            assert_eq!(
                std::fs::read(&path).unwrap(),
                *content,
                "{}",
                path.display()
            );
        }
    }
}
