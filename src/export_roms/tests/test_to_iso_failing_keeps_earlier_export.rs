use super::*;
use crate::test_support::{TestEnv, dir_entry_names, snapshot, synthetic_bytes, write_zip};

/// Exports the library to ISO, which fails, where an earlier export is: it is
/// kept, and nothing else is left there. Returns the error.
async fn assert_earlier_export_kept(env: &mut TestEnv, iso: &str) -> String {
    let files = snapshot(&env.rom_directory);
    let rows = env.rows().await;
    let destination = env.tmp_directory.join("destination");
    std::fs::create_dir(&destination).unwrap();
    std::fs::write(destination.join(iso), b"earlier export").unwrap();

    // when
    let error = env
        .run(&[
            "export-roms",
            "-s",
            "%",
            "-f",
            "ISO",
            "-d",
            destination.to_str().unwrap(),
        ])
        .await
        .unwrap_err();

    // then
    assert_eq!(
        std::fs::read(destination.join(iso)).unwrap(),
        b"earlier export"
    );
    assert_eq!(
        dir_entry_names(&destination),
        HashSet::from([iso.to_owned()])
    );
    assert_eq!(snapshot(&env.rom_directory), files);
    assert_eq!(env.rows().await, rows);
    error.to_string()
}

#[tokio::test]
async fn archived_iso() {
    // given
    let mut env = TestEnv::new().await;
    let iso = synthetic_bytes(64 * 2048, 1, 1);
    env.import_games_dat(
        "Test System",
        "20200721",
        &[("Game", &[("Game.iso", &iso)])],
    )
    .await;
    let zip_path = env.tmp_directory.join("Game.zip");
    write_zip(
        &zip_path,
        &[("Game.iso", &iso)],
        zip::CompressionMethod::Stored,
    );
    env.import_roms(&[&zip_path]).await;
    // found wrong only once the entry was read to its end
    let romfile = env.single_romfile().await;
    let library_path = env.romfile_path(&romfile);
    let mut archive = std::fs::read(&library_path).unwrap();
    let middle = archive.len() / 2;
    archive[middle] ^= 0xff;
    std::fs::write(&library_path, archive).unwrap();

    let error = assert_earlier_export_kept(&mut env, "Game.iso").await;
    assert!(
        error.starts_with("Failed to export \"Game.iso\" to "),
        "{error}"
    );
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn cue_bin() {
    // given
    let mut env = TestEnv::new().await;
    let cue = b"FILE \"Game.bin\" BINARY\n  TRACK 01 MODE1/2352\n    INDEX 01 00:00:00\n";
    let bin = synthetic_bytes(64 * 2352, 1, 1);
    let roms: [(&str, &[u8]); 2] = [("Game.cue", cue), ("Game.bin", &bin)];
    env.import_games_dat("Test System", "20200721", &[("Game", &roms)])
        .await;
    let mut paths = vec![];
    for (name, data) in roms {
        let path = env.tmp_directory.join(name);
        std::fs::write(&path, data).unwrap();
        paths.push(path);
    }
    env.import_roms(&[&paths[0], &paths[1]]).await;
    let romfile = env
        .romfiles()
        .await
        .into_iter()
        .find(|romfile| romfile.path.ends_with(".bin"))
        .unwrap();
    let library_path = env.romfile_path(&romfile);
    // ends before the size it gives, a memory page
    std::fs::remove_file(&library_path).unwrap();
    std::os::unix::fs::symlink("/sys/devices/system/cpu/online", &library_path).unwrap();

    assert_earlier_export_kept(&mut env, "Game.iso").await;
}
