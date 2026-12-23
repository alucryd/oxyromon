use crate::test_support::{TestEnv, chd_sha1};

#[tokio::test]
async fn test() {
    // given an arcade system with a game missing one of its two disks, its
    // completion computed by two imports, and another game whose CHD is corrupt
    let mut env = TestEnv::new().await;
    let partial = "Test Game (USA, Europe) (ISO).chd";
    let corrupt = "Test Game (USA, Europe) (RDSK).chd";
    let partial_sha1 = chd_sha1(&env.fixture_source(partial)).await;
    let corrupt_sha1 = chd_sha1(&env.fixture_source(corrupt)).await;
    env.import_mame_disk_dat(
        "Test System (MAME)",
        &[
            (
                "partial",
                None,
                &[
                    ("held", &partial_sha1),
                    ("missing", "0000000000000000000000000000000000000001"),
                ],
            ),
            ("corrupt", None, &[("corruptdisk", &corrupt_sha1)]),
        ],
    )
    .await;
    for fixture in [partial, corrupt] {
        let chd_path = env.fixture(fixture).await;
        env.import_roms(&[&chd_path]).await;
    }
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let held_path = system_directory.join("partial").join("held.chd");
    let corrupt_path = system_directory.join("corrupt").join("corruptdisk.chd");
    let mut data = tokio::fs::read(&corrupt_path).await.unwrap();
    // flip a byte of hunk data: past the 124-byte header, and before the map,
    // which this fixture keeps at its end
    let index = data.len() * 3 / 4;
    data[index] ^= 0xFF;
    tokio::fs::write(&corrupt_path, &data).await.unwrap();

    // when
    env.run(&["check-roms", "-a"]).await.unwrap();

    // then the corrupt CHD is in the trash, where its row says it is, and
    // nothing stands in for the missing disk
    assert!(!corrupt_path.exists());
    assert!(held_path.is_file());
    let romfiles = env.romfiles().await;
    assert_eq!(romfiles.len(), 2);
    let trashed = romfiles
        .iter()
        .find(|romfile| romfile.path.ends_with("corruptdisk.chd"))
        .unwrap();
    assert!(trashed.path.contains("/Trash/"));
    assert!(env.romfile_path(trashed).is_file());
    assert!(
        romfiles
            .iter()
            .any(|romfile| romfile.path == env.stored_path(&held_path))
    );
}
