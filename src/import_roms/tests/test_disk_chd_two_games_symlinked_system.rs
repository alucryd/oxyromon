use super::*;
use crate::test_support::{TestEnv, chd_sha1};

#[tokio::test]
async fn test() {
    // given a system whose folder is a symlink, two games listing one disk, and
    // its CHD at its place in the folder of the first
    let mut env = TestEnv::new().await;
    let source = env.fixture_source("Test Game (USA, Europe) (ISO).chd");
    let sha1 = chd_sha1(&source).await;
    env.import_mame_disk_dat(
        "Test System (MAME DVD CHD)",
        &[
            ("gamea", None, &[("dvddisk", &sha1)]),
            ("gameb", None, &[("dvddisk", &sha1)]),
        ],
    )
    .await;
    let system = env.system().await;
    let library = env.tmp_directory.join("library");
    let chd_path = library.join("gamea").join("dvddisk.chd");
    std::fs::create_dir_all(chd_path.parent().unwrap()).unwrap();
    std::fs::copy(&source, &chd_path).unwrap();
    let system_directory = env.system_directory(&system).await;
    std::os::unix::fs::symlink(&library, &system_directory).unwrap();
    let folder = system_directory.to_str().unwrap();
    env.run(&["import-roms", "-u", "first", folder])
        .await
        .unwrap();
    let romfile = env.single_romfile().await;
    let row_path = system_directory.join("gamea").join("dvddisk.chd");
    assert_eq!(env.romfile_path(&romfile), row_path);

    // when its folder is imported again, deleting duplicates: the file is met
    // under the path the symlink leads to, not the one the first game's row has
    env.run(&["import-roms", "-u", "first", "-d", folder])
        .await
        .unwrap();

    // then the second game does not take the first one's file
    let contents = std::fs::read(&source).unwrap();
    assert!(
        std::fs::read(&chd_path).is_ok_and(|kept| kept == contents),
        "the file is not at its place"
    );
    assert!(!library.join("gameb").exists());
    assert_eq!(env.single_romfile().await.id, romfile.id);
    let roms = env.roms_with_romfiles(&system).await;
    assert_eq!(roms.len(), 1);
    assert_eq!(roms[0].romfile_id, Some(romfile.id));
    let game = find_game_by_id(&mut env.connection, roms[0].game_id).await;
    assert_eq!(game.name, "gamea");
}
