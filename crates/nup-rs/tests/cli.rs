//! The `nuprs` command line, run as a user would.

// It runs nuprs, which only builds with the cli feature
#![cfg(feature = "cli")]

use std::process::Command;

use test_support::nup;

#[test]
fn packages_are_extracted_as_the_reference_packer_reads_them() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("Game.nup");
    std::fs::write(&input, nup::game(true)).unwrap();
    let status = Command::new(env!("CARGO_BIN_EXE_nuprs"))
        .arg(&input)
        .status()
        .unwrap();
    assert!(status.success());
    let output = dir.path().join("Game");
    assert!(output.join("base/exefs/main").is_file());
    assert!(output.join("updates/131072/exefs/main").is_file());
    assert!(
        output
            .join("dlc/0400a3a01ee4d001/0/romfs/dlc.bin")
            .is_file()
    );
}

#[test]
fn verify_writes_nothing_and_fails_on_corruption() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("Game.nup");
    let mut bytes = nup::game(false);
    std::fs::write(&input, &bytes).unwrap();
    let nuprs = || {
        Command::new(env!("CARGO_BIN_EXE_nuprs"))
            .arg("--verify")
            .arg(&input)
            .status()
            .unwrap()
    };
    assert!(nuprs().success());
    assert!(!dir.path().join("Game").exists());

    let at = bytes.windows(3).position(|w| w == b"dlc").unwrap();
    bytes[at] = b'X';
    std::fs::write(&input, &bytes).unwrap();
    assert!(!nuprs().success());
}

#[test]
fn an_output_folder_holding_an_input_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let inside = dir.path().join("Game/base");
    std::fs::create_dir_all(&inside).unwrap();
    let input = inside.join("Game.nup");
    std::fs::write(&input, nup::game(false)).unwrap();
    let status = Command::new(env!("CARGO_BIN_EXE_nuprs"))
        .arg("-o")
        .arg(dir.path())
        .arg(&input)
        .status()
        .unwrap();
    assert!(!status.success());
    assert!(input.is_file());
}

#[test]
fn a_failed_extraction_keeps_the_earlier_one_whole() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("Game.nup");
    let mut bytes = nup::game(false);
    std::fs::write(&input, &bytes).unwrap();
    let nuprs = || {
        Command::new(env!("CARGO_BIN_EXE_nuprs"))
            .arg(&input)
            .status()
            .unwrap()
    };
    assert!(nuprs().success());

    // the DLC, extracted last, corrupt
    let at = bytes.windows(3).position(|w| w == b"dlc").unwrap();
    bytes[at] = b'X';
    std::fs::write(&input, &bytes).unwrap();
    assert!(!nuprs().success());
    let output = dir.path().join("Game");
    assert!(output.join("base/exefs/main").is_file());
    assert!(
        output
            .join("dlc/0400a3a01ee4d001/0/romfs/dlc.bin")
            .is_file()
    );
    assert!(!dir.path().join("Game.part").exists());
}

#[test]
fn an_input_reached_through_dot_dot_is_still_refused() {
    let dir = tempfile::tempdir().unwrap();
    let inside = dir.path().join("Game/base");
    std::fs::create_dir_all(&inside).unwrap();
    std::fs::create_dir_all(dir.path().join("other")).unwrap();
    std::fs::write(inside.join("Game.nup"), nup::game(false)).unwrap();
    let input = dir.path().join("other/../Game/base/Game.nup");
    let status = Command::new(env!("CARGO_BIN_EXE_nuprs"))
        .arg("-o")
        .arg(dir.path())
        .arg(&input)
        .status()
        .unwrap();
    assert!(!status.success());
    assert!(inside.join("Game.nup").is_file());
}

#[test]
fn staging_never_deletes_an_earlier_output() {
    // the first extracts to out/Game.part, which the second would stage in
    let dir = tempfile::tempdir().unwrap();
    let (a, b, out) = (
        dir.path().join("a"),
        dir.path().join("b"),
        dir.path().join("out"),
    );
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    std::fs::write(a.join("Game.part.nup"), nup::game(false)).unwrap();
    std::fs::write(b.join("Game.nup"), nup::game(false)).unwrap();
    let status = Command::new(env!("CARGO_BIN_EXE_nuprs"))
        .arg("-o")
        .arg(&out)
        .arg(a.join("Game.part.nup"))
        .arg(b.join("Game.nup"))
        .status()
        .unwrap();
    assert!(!status.success());
    assert!(out.join("Game.part/base/exefs/main").is_file());
    assert!(!out.join("Game").exists());
}

#[test]
fn a_bare_file_name_is_extracted_next_to_it() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("Game.nup"), nup::game(false)).unwrap();
    let status = Command::new(env!("CARGO_BIN_EXE_nuprs"))
        .current_dir(dir.path())
        .arg("Game.nup")
        .status()
        .unwrap();
    assert!(status.success());
    assert!(dir.path().join("Game/base/exefs/main").is_file());
}

#[test]
fn a_missing_input_fails_alone() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("Game.nup");
    std::fs::write(&input, nup::game(false)).unwrap();
    let status = Command::new(env!("CARGO_BIN_EXE_nuprs"))
        .arg(&input)
        .arg(dir.path().join("Missing.nup"))
        .status()
        .unwrap();
    assert!(!status.success());
    assert!(dir.path().join("Game/base/exefs/main").is_file());
}
