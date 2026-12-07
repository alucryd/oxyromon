//! The `psvrs` command line, run as a user would.

// It runs psvrs, which only builds with the cli feature
#![cfg(feature = "cli")]

use std::process::Command;

use test_support::vita;

#[test]
fn a_dump_without_a_footer_drops_an_earlier_one() {
    let dir = tempfile::tempdir().unwrap();
    let card = vita::card();
    let psv = dir.path().join("Game.psv");
    std::fs::write(&psv, vita::psv(&card.img, b"PSV\0")).unwrap();
    // left by an earlier dump of the same name
    let ftr = dir.path().join("Game.ftr");
    std::fs::write(&ftr, b"stale").unwrap();
    let status = Command::new(env!("CARGO_BIN_EXE_psvrs"))
        .arg(&psv)
        .status()
        .unwrap();
    assert!(status.success());
    assert!(dir.path().join("Game.img").is_file());
    assert!(!ftr.exists());
}
