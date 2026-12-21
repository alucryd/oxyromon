use super::*;
use crate::test_support::TestEnv;

const GAME: &str = "Dreamcast Game (USA)";

#[tokio::test]
async fn test() {
    // given a GDI game with a track in a CHD of its own
    let mut env = TestEnv::with_gdi_game_partly_in_chd_and_disc().await;
    let system = env.system().await;

    // when
    env.run(&["convert-roms", "-f", "ORIGINAL", "-a"])
        .await
        .unwrap();

    // then the track is loose again, and sorting puts it beside its sheet
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();
    let game_directory = env.system_directory(&system).await.join(GAME);
    let names = ["disc.gdi", "track01.iso", "track02.raw", "track03.iso"];
    assert_eq!(
        dir_entry_names(&game_directory),
        names.map(str::to_owned).into()
    );
    let (_, rows) = game_state(&mut env, &system, GAME).await;
    let expected = names.map(|name| {
        let path = env.stored_path(&game_directory.join(name));
        (name.to_owned(), Some(path))
    });
    assert_eq!(rows, expected);
}
