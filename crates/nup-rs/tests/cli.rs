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
