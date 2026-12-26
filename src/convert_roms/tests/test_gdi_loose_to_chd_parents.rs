use super::*;

/// A library of two discs of a game, the first in a CHD, which `CHD_PARENTS` makes
/// the parent of the second's, still loose. Returns its system's directory and the
/// files there before any conversion too.
async fn first_disc_in_chd() -> (TestEnv, PathBuf, BTreeMap<PathBuf, Vec<u8>>) {
    let sets = [("Game (Disc 1)", 1), ("Game (Disc 2)", 2)]
        .map(|(game, seed)| (game, gdi_files(game, BIN_EXTENSION, seed)));
    let (mut env, system_directory) = loose_gdi_sets("never", &sets).await;
    let system = env.system().await;
    env.set_bool("CHD_PARENTS", true, system.id).await;
    let before = contents(&system_directory);
    // generate-playlists takes Redump's systems, and CHDs but no GDI sheet
    sqlx::query("UPDATE systems SET url = ?")
        .bind(crate::download_dats::REDUMP_SYSTEM_URL)
        .execute(&mut *env.connection)
        .await
        .unwrap();
    let first = ["--game-exact", "Game (Disc 1)"];
    env.run(&[&["convert-roms", "-a", "-f", "CHD"], first.as_slice()].concat())
        .await
        .unwrap();
    env.run(&["generate-playlists", "-a"]).await.unwrap();
    (env, system_directory, before)
}

/// The second disc's CHD is a child of the first's, and is extracted before it.
#[tokio::test]
async fn test() {
    // given
    let (mut env, system_directory, before) = first_disc_in_chd().await;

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
    env.run(&["check-roms", "-a"]).await.unwrap();

    // when
    convert_all(&mut env, &["ORIGINAL"]).await;

    // then
    let mut after = contents(&system_directory);
    after.remove(&system_directory.join("Game.m3u"));
    assert_eq!(after, before);
}

/// Another run converts the first disc back while the second's CHD is made, which
/// cannot be read without it: that CHD goes and the second disc stays loose.
#[tokio::test]
async fn test_parent_converted_meanwhile() {
    // given
    let (mut env, system_directory, before) = first_disc_in_chd().await;
    let mut other = other_connection(&mut env).await;
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    term.on_text("Moving to", move || {
        block_on(async move {
            let matches = subcommand().get_matches_from(["convert-roms", "-a", "-f", "ORIGINAL"]);
            main(&mut other, &matches, &ProgressBar::hidden())
                .await
                .unwrap();
        });
    });

    // when
    env.run(&["convert-roms", "-a", "-f", "CHD"]).await.unwrap();

    // then
    let output = term.contents();
    assert!(
        output.contains("Parent CHD converted or moved meanwhile, skipping"),
        "{output}"
    );
    let mut after = contents(&system_directory);
    after.remove(&system_directory.join("Game.m3u"));
    assert_eq!(after, before);
    assert_all_complete(&mut env).await;
}
