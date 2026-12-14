use super::*;
use crate::config::set_string;
use crate::import_patches::{PatchType, import_patch};
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::new().await;
    set_string(&mut env.connection, "GAME_SUBFOLDERS", "always", None).await;
    env.import_dats(&["Test System (20200721).dat"]).await;

    let supplement_path = env.fixture_source("Test System Supplement (20200801).dat");
    env.run(&[
        "import-dats",
        "--into",
        "Test System",
        supplement_path.to_str().unwrap(),
    ])
    .await
    .unwrap();

    let romfile_path = env.fixture("Another Test Game (USA, Europe).rom").await;
    env.import_roms(&[&romfile_path]).await;

    let custom_game = find_games(&mut env.connection)
        .await
        .into_iter()
        .find(|game| game.custom)
        .unwrap();
    let custom_rom = find_roms(&mut env.connection)
        .await
        .into_iter()
        .find(|rom| rom.game_id == custom_game.id)
        .unwrap();
    let patch_path = env.fixture("Test Game (USA, Europe).ips").await;
    import_patch(
        &mut env.connection,
        &env.progress_bar,
        &patch_path,
        &PatchType::Ips,
        false,
        false,
        Some(custom_rom.id),
    )
    .await
    .unwrap();
    let patch = find_patches_by_rom_id(&mut env.connection, custom_rom.id)
        .await
        .pop()
        .unwrap();

    let renamed_path = env.fixture_source("Test System Supplement (20200803) (Renamed).dat");

    // when
    env.run(&[
        "import-dats",
        "--into",
        "Test System",
        renamed_path.to_str().unwrap(),
    ])
    .await
    .unwrap();

    // then
    let renamed_game = find_games(&mut env.connection)
        .await
        .into_iter()
        .find(|game| game.custom)
        .unwrap();
    assert_eq!(
        renamed_game.name,
        "Another Test Game - Renamed (USA, Europe)"
    );
    let renamed_rom = find_roms(&mut env.connection)
        .await
        .into_iter()
        .find(|rom| rom.game_id == renamed_game.id)
        .unwrap();
    let patches = find_patches_by_rom_id(&mut env.connection, renamed_rom.id).await;
    assert_eq!(patches.len(), 1);
    assert_eq!(patches[0].name, patch.name);
    assert_eq!(patches[0].index, patch.index);
    assert_eq!(patches[0].romfile_id, patch.romfile_id);
}
