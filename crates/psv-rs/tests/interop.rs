//! Agreement with the reference implementation: petra's `extract` and this
//! crate write the same files from the same card.
//!
//! Skipped unless a petra binary is reachable through `$PETRA` or `$PATH`.

use std::path::{Path, PathBuf};
use std::process::Command;

use test_support::vita;

fn petra() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("PETRA") {
        return Some(PathBuf::from(path));
    }
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|dir| dir.join(if cfg!(windows) { "petra.exe" } else { "petra" }))
        .find(|path| path.is_file())
}

fn tree(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut files = vec![];
    let mut dirs = vec![dir.to_path_buf()];
    while let Some(at) = dirs.pop() {
        for entry in std::fs::read_dir(&at).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
            } else {
                let name = path
                    .strip_prefix(dir)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                files.push((name, std::fs::read(&path).unwrap()));
            }
        }
    }
    files.sort();
    files
}

#[test]
fn extraction_matches_petra() {
    let Some(petra) = petra() else {
        eprintln!("skipping: no petra binary found (set $PETRA)");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let card = vita::card();
    let theirs = dir.path().join("theirs");
    std::fs::create_dir(&theirs).unwrap();
    std::fs::write(theirs.join("card.img"), &card.img).unwrap();
    let status = Command::new(&petra)
        .arg("extract")
        .arg("card.img")
        .current_dir(&theirs)
        .output()
        .unwrap();
    assert!(
        status.status.success(),
        "{}",
        String::from_utf8_lossy(&status.stdout)
    );

    let input = dir.path().join("card.img");
    std::fs::write(&input, &card.img).unwrap();
    let ours = dir.path().join("ours");
    psv_rs::extract(&input, &ours, &mut |_| {}).unwrap();

    // petra sizes a file by its valid data, where exFAT reads zeros past it
    let theirs = tree(&theirs.join("card"));
    let ours: Vec<(String, Vec<u8>)> = tree(&ours)
        .into_iter()
        .map(|(path, mut bytes)| {
            if path.ends_with("save.dat") {
                bytes.truncate(2000);
            }
            // and zeroes what is unique to the card in its license, which it
            // keeps aside
            if path.ends_with(".rif") {
                bytes[0x50..0x60].fill(0);
                bytes[0xA0..0x200].fill(0);
            }
            (path, bytes)
        })
        .collect();
    assert_eq!(ours.len(), theirs.len());
    for ((our_path, our_bytes), (their_path, their_bytes)) in ours.iter().zip(&theirs) {
        assert_eq!(our_path, their_path);
        assert!(our_bytes == their_bytes, "{our_path} differs");
    }
}

/// Agreement with PSVgameSD itself: a card's VCI dump exports to the PSV dump
/// PSVgameSD wrote of the same card, byte for byte. Dumps hold the card's
/// keys, so none ships: skipped unless `$PSV_VCI` and `$PSV_PSV` name a pair.
#[test]
fn a_vci_dump_exports_to_psvgamesds_own_dump() {
    let (Some(vci), Some(psv)) = (std::env::var_os("PSV_VCI"), std::env::var_os("PSV_PSV")) else {
        eprintln!("skipped: set PSV_VCI and PSV_PSV to two dumps of one card");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("out.psv");
    psv_rs::vci_to_psv(Path::new(&vci), &output, &mut |_| {}).unwrap();
    let (mut ours, mut theirs) = (
        std::fs::File::open(&output).unwrap(),
        std::fs::File::open(&psv).unwrap(),
    );
    assert_eq!(
        ours.metadata().unwrap().len(),
        theirs.metadata().unwrap().len()
    );
    // compared a chunk at a time: a card runs to gigabytes
    let (mut a, mut b) = (vec![0u8; 1 << 20], vec![0u8; 1 << 20]);
    let mut at = 0u64;
    loop {
        use std::io::Read;
        let n = ours.read(&mut a).unwrap();
        if n == 0 {
            break;
        }
        theirs.read_exact(&mut b[..n]).unwrap();
        assert!(
            a[..n] == b[..n],
            "differs within bytes {at}..{}",
            at + n as u64
        );
        at += n as u64;
    }
}
