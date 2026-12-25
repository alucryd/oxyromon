use super::*;
use crate::test_support::TestEnv;

const SYSTEM: &str = "Arcade (MAME CHD)";

/// An arcade system of "onetwo", a game of two disks, and "solo", of one.
async fn arcade_disks() -> TestEnv {
    let mut env = TestEnv::new().await;
    let staging = env.tmp_directory.join("staging");
    std::fs::create_dir(&staging).unwrap();
    let mut disks = Vec::new();
    for disk in ["one", "two", "three"] {
        let raw_path = env.tmp_directory.join("disk.raw");
        let chd_path = staging.join(format!("{disk}.chd"));
        std::fs::write(&raw_path, disk.repeat(64 * 512)).unwrap();
        chd_rs::create_hd(
            &raw_path,
            &chd_path,
            512,
            4096,
            [u32::from_be_bytes(*b"zlib"), 0, 0, 0],
            None,
            None,
            &mut |_| {},
        )
        .unwrap();
        disks.push((disk, crate::test_support::chd_sha1(&chd_path).await));
    }
    let disks: Vec<(&str, &str)> = disks
        .iter()
        .map(|(disk, sha1)| (*disk, sha1.as_str()))
        .collect();
    env.import_mame_disk_dat(
        SYSTEM,
        &[("onetwo", None, &disks[..2]), ("solo", None, &disks[2..])],
    )
    .await;
    env.import_roms(&[&staging]).await;
    assert_eq!(env.romfiles().await.len(), 3);
    env
}

/// The game of two disks is skipped.
async fn assert_two_disks_skipped(format: &str, exported_solo: &str) {
    // given
    let mut env = arcade_disks().await;

    // when
    let (exported, output) = export_system(&mut env, format).await;

    // then
    assert!(output.contains("Multiple CHDs found"), "{output}");
    assert_eq!(exported, HashSet::from([exported_solo.to_owned()]));
}

#[tokio::test]
async fn test_two_disks_to_original() {
    assert_two_disks_skipped("ORIGINAL", "three.rdsk").await;
}

#[tokio::test]
async fn test_two_disks_to_zip() {
    assert_two_disks_skipped("ZIP", "solo.zip").await;
}

/// An arcade game of a ROM and a disk, both loose.
async fn arcade_rom_and_disk() -> TestEnv {
    let mut env = TestEnv::with_dat("Test System (20241230) (MAME Mixed).dat").await;
    let rom_path = env.fixture("Test Game (USA, Europe).rom").await;
    let chd_path = env.fixture("Test Game (USA, Europe) (RDSK).chd").await;
    env.import_roms(&[&rom_path, &chd_path]).await;
    assert_eq!(env.romfiles().await.len(), 2);
    env
}

/// The disk alone is exported to ZIP when the ROM is in an archive.
#[tokio::test]
async fn test_disk_beside_an_archive() {
    // given
    let mut env = arcade_rom_and_disk().await;
    env.run(&["rebuild-roms", "-a", "-m", "MERGED"])
        .await
        .unwrap();
    let romfiles = env.romfiles().await;
    assert!(
        romfiles
            .iter()
            .any(|romfile| romfile.path.ends_with(".zip"))
    );

    // when
    let (exported, _) = export_system(&mut env, "ZIP").await;

    // then
    assert_eq!(
        exported,
        HashSet::from(["Test Game (USA, Europe).zip".to_owned()])
    );
    let zip_path = env
        .tmp_directory
        .join("export-ZIP")
        .join("Test Game (USA, Europe).zip");
    let archive = zip::ZipArchive::new(std::fs::File::open(zip_path).unwrap()).unwrap();
    let names: Vec<String> = archive
        .file_names()
        .map(|name| name.unwrap().into_owned())
        .collect();
    assert_eq!(names, ["Test Game (USA, Europe).rdsk"]);
}

#[tokio::test]
async fn test_disk_beside_a_loose_rom_skips_game() {
    for format in ["ORIGINAL", "ZIP"] {
        // given
        let mut env = arcade_rom_and_disk().await;

        // when
        let (exported, output) = export_system(&mut env, format).await;

        // then
        assert!(output.contains("Other ROMs beside"), "{format}: {output}");
        assert_eq!(exported, HashSet::new(), "{format}");
    }
}
