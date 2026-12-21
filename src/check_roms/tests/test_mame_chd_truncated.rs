use crate::test_support::{TestEnv, chd_sha1};
use std::path::Path;

#[tokio::test]
async fn test() {
    // given two disks: one cut short of the map chd-rs reads on opening, one
    // left as imported
    let mut env = TestEnv::new().await;
    let fixtures = [
        "Test Game (USA, Europe) (RDSK).chd",
        "Test Game (USA, Europe) (Single Track).chd",
    ];
    let mut sha1s = Vec::new();
    for fixture in fixtures {
        sha1s.push(chd_sha1(&env.fixture_source(fixture)).await);
    }
    env.import_mame_disk_dat(
        "Test System (MAME)",
        &[
            ("truncated", None, &[("truncateddisk", &sha1s[0])]),
            ("valid", None, &[("validdisk", &sha1s[1])]),
        ],
    )
    .await;
    let mut paths = Vec::new();
    for fixture in fixtures {
        paths.push(env.fixture(fixture).await);
    }
    env.import_roms(
        &paths
            .iter()
            .map(|path| path.as_path())
            .collect::<Vec<&Path>>(),
    )
    .await;

    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let truncated_path = system_directory.join("truncated").join("truncateddisk.chd");
    let valid_path = system_directory.join("valid").join("validdisk.chd");
    env.truncate(&truncated_path, 1024).await;

    // when
    env.run(&["check-roms", "-a"]).await.unwrap();

    // then the truncated disk fails, and the check goes on to pass the other
    assert!(!truncated_path.exists());
    assert!(valid_path.is_file());
    let romfiles = env.romfiles().await;
    assert_eq!(romfiles.len(), 2);
    for (file_name, trashed) in [("truncateddisk.chd", true), ("validdisk.chd", false)] {
        let romfile = romfiles
            .iter()
            .find(|romfile| romfile.path.ends_with(file_name))
            .unwrap();
        assert_eq!(romfile.path.contains("/Trash/"), trashed, "{file_name}");
        assert!(env.romfile_path(romfile).is_file());
    }
    let valid = romfiles
        .iter()
        .find(|romfile| romfile.path.ends_with("validdisk.chd"))
        .unwrap();
    assert_eq!(valid.path, env.stored_path(&valid_path));
}
