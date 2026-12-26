use super::*;

/// `CHD_PARENTS` makes the CHD of a game's first disc the parent of the second's, both
/// out of archives, and the second goes back to its archive before the first.
#[tokio::test]
async fn test() {
    // given
    let sets = [("Game (Disc 1)", 1), ("Game (Disc 2)", 2)]
        .map(|(game, seed)| (game, gdi_files(game, BIN_EXTENSION, seed)));
    let (mut env, system_directory) = loose_gdi_sets("never", &sets).await;
    let system = env.system().await;
    env.set_bool("CHD_PARENTS", true, system.id).await;
    // generate-playlists takes Redump's systems
    sqlx::query("UPDATE systems SET url = ?")
        .bind(crate::download_dats::REDUMP_SYSTEM_URL)
        .execute(&mut *env.connection)
        .await
        .unwrap();
    let before = contents(&system_directory);
    convert_all(&mut env, &["ZIP"]).await;
    convert_all(&mut env, &["CHD", "--game-exact", "Game (Disc 1)"]).await;
    env.run(&["generate-playlists", "-a"]).await.unwrap();

    // when
    convert_all(&mut env, &["CHD"]).await;

    // then
    let romfiles = env.romfiles().await;
    let [parent, child] = [1, 2].map(|disc| {
        let name = format!("Game (Disc {disc}).chd");
        let romfile = romfiles
            .iter()
            .find(|romfile| romfile.path.ends_with(&name));
        romfile.unwrap()
    });
    assert_eq!(child.parent_id, Some(parent.id));
    let parents = romfiles
        .iter()
        .filter(|romfile| romfile.parent_id.is_some());
    assert_eq!(parents.count(), 1);
    env.run(&["check-roms", "-a"]).await.unwrap();

    // when
    convert_all(&mut env, &["7Z"]).await;

    // then
    for disc in [1, 2] {
        assert!(
            system_directory
                .join(format!("Game (Disc {disc}).7z"))
                .is_file()
        );
        assert!(
            !system_directory
                .join(format!("Game (Disc {disc}).chd"))
                .exists()
        );
    }
    convert_all(&mut env, &["ORIGINAL"]).await;
    let mut after = contents(&system_directory);
    after.remove(&system_directory.join("Game.m3u"));
    assert_eq!(after, before);
}
