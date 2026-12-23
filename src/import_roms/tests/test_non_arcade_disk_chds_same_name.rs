use super::*;
use crate::test_support::{TestEnv, chd_sha1};

#[tokio::test]
async fn test() {
    // given a system that is not arcade, two of its games each with a disk
    // of the same name
    let mut env = TestEnv::new().await;
    let (system, system_directory, paths) = non_arcade_disk_chds(
        &mut env,
        &[("gamea", &[("cdrom", 0)]), ("gameb", &[("cdrom", 1)])],
    )
    .await;
    assert!(!system.arcade);

    // when
    env.import_roms(
        &paths
            .iter()
            .map(|path| path.as_path())
            .collect::<Vec<&Path>>(),
    )
    .await;

    // then each disk is a file of its own, named after its game as sort-roms
    // names it
    let roms = find_roms_with_romfile_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(roms.len(), 2);
    assert_ne!(roms[0].romfile_id, roms[1].romfile_id);
    for rom in &roms {
        let game = find_game_by_id(&mut env.connection, rom.game_id).await;
        let romfile = find_romfile_by_id(&mut env.connection, rom.romfile_id.unwrap()).await;
        let path = system_directory.join(format!("{}.chd", game.name));
        assert_eq!(romfile.path, env.stored_path(&path));
        assert_eq!(Some(chd_sha1(&path).await), rom.sha1);
    }
    let romfile_paths: Vec<String> = env
        .romfiles()
        .await
        .into_iter()
        .map(|romfile| romfile.path)
        .collect();
    assert_eq!(romfile_paths.len(), 2);

    // when
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();

    // then
    let sorted_paths: Vec<String> = env
        .romfiles()
        .await
        .into_iter()
        .map(|romfile| romfile.path)
        .collect();
    assert_eq!(sorted_paths, romfile_paths);
}
