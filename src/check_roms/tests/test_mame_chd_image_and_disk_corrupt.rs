use super::{damage_dvd_metadata, import_chd_as_image_and_disk};

#[tokio::test]
async fn test() {
    // given a game listing an image and a disk, the one CHD that holds both
    // linked to both, since damaged in its metadata: its image reads as it was
    // and, the disk's name coming last, heads the ROMs and matches, so only the
    // CHD's own verification can fail it
    let (mut env, chd_path) = import_chd_as_image_and_disk(
        "Test Game (USA, Europe) (ISO)",
        "zzz disk",
        "Test Game (USA, Europe) (ISO).chd",
    )
    .await;
    damage_dvd_metadata(&chd_path).await;

    // when
    env.run(&["check-roms", "-a"]).await.unwrap();

    // then it fails its own verification, and is in the trash
    assert!(!chd_path.exists());
    let romfile = env.single_romfile().await;
    assert!(romfile.path.contains("/Trash/"));
    assert!(env.romfile_path(&romfile).is_file());
}
