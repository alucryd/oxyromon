use super::*;

#[tokio::test]
async fn test() {
    // given a game of two ISOs, the second already in a CHD
    let mut env = TestEnv::new().await;
    let system = env.import_iso_and_chd_game().await;
    let destination = env.tmp_directory.join("destination");
    std::fs::create_dir(&destination).unwrap();

    // when
    env.run(&[
        "export-roms",
        "-s",
        system.name.as_str(),
        "-f",
        "CHD",
        "-d",
        destination.to_str().unwrap(),
    ])
    .await
    .unwrap();

    // then it is exported from its loose ISO
    assert_eq!(
        dir_entry_names(&destination),
        HashSet::from(["Two Images (A).chd".to_owned()])
    );
}
