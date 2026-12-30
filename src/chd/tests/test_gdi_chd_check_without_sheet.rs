use super::*;
use crate::database::update_rom_romfile;
use crate::database::{create_romfile, find_games_by_system_id};
use crate::test_support::SyntheticGdiGame;

const TRACKS: [&str; 3] = ["low.bin", "audio.raw", "high.bin"];

/// A GDI set whose tracks' names are not in the order of its
/// tracks, and its game's ROMs, none of them imported.
async fn unsorted_gdi_set(env: &mut TestEnv) -> (SyntheticGdiGame, Vec<Rom>) {
    let mut set = env.create_synthetic_gdi_set(
        "Test Dreamcast",
        &[SyntheticGdiSpec {
            game_name: "Game",
            track_names: Some(TRACKS),
            seed: 12,
            ..Default::default()
        }],
    );
    env.run(&["import-dats", set.dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;
    let game = &find_games_by_system_id(&mut env.connection, system.id).await[0];
    let roms = find_roms_by_game_id_no_parents(&mut env.connection, game.id).await;
    (set.games.remove(0), roms)
}

/// The ROMs of the tracks, by name.
fn track_roms(roms: &[Rom]) -> Vec<&Rom> {
    let mut track_roms: Vec<&Rom> = roms.iter().filter(|rom| rom.name != "disc.gdi").collect();
    track_roms.sort_by(|a, b| a.name.cmp(&b.name));
    track_roms
}

async fn check(env: &mut TestEnv, chd: &ChdRomfile, roms: &[&Rom]) -> Result<()> {
    chd.check(&mut env.connection, &env.progress_bar, &None, roms)
        .await
}

#[tokio::test]
async fn test_any_order() {
    // given a CHD whose game has no sheet
    let mut env = TestEnv::new().await;
    let (set, roms) = unsorted_gdi_set(&mut env).await;
    let chd = gdi_chd(&env, &set.folder).await;

    // when, then its ROMs pass in any order
    let mut roms = track_roms(&roms);
    check(&mut env, &chd, &roms).await.unwrap();
    roms.reverse();
    check(&mut env, &chd, &roms).await.unwrap();

    // but not one short
    assert!(check(&mut env, &chd, &roms[..2]).await.is_err());
}

#[tokio::test]
async fn test_altered_track() {
    // given a CHD whose game has no sheet, a track altered
    let mut env = TestEnv::new().await;
    let (set, roms) = unsorted_gdi_set(&mut env).await;
    env.corrupt(&set.folder.join("high.bin")).await;
    let chd = gdi_chd(&env, &set.folder).await;

    // when, then it fails
    assert!(check(&mut env, &chd, &track_roms(&roms)).await.is_err());
}

#[tokio::test]
async fn test_track_twice() {
    // given a CHD whose game has no sheet, holding a track twice and another not at all
    let mut env = TestEnv::new().await;
    let (set, roms) = unsorted_gdi_set(&mut env).await;
    std::fs::copy(set.folder.join("low.bin"), set.folder.join("high.bin")).unwrap();
    let chd = gdi_chd(&env, &set.folder).await;

    // when, then it fails
    assert!(check(&mut env, &chd, &track_roms(&roms)).await.is_err());
}

#[tokio::test]
async fn test_zipped_sheet() {
    // given a CHD whose game's sheet is in a ZIP
    let mut env = TestEnv::new().await;
    let (set, mut roms) = unsorted_gdi_set(&mut env).await;
    let chd = gdi_chd(&env, &set.folder).await;
    let system = env.system().await;
    let zip_path = env.system_directory(&system).await.join("Game.zip");
    std::fs::create_dir_all(zip_path.parent().unwrap()).unwrap();
    std::fs::copy(&set.zip_path, &zip_path).unwrap();
    let stored_path = env.stored_path(&zip_path);
    let romfile_id = create_romfile(
        &mut env.connection,
        &stored_path,
        zip_path.metadata().unwrap().len(),
        RomfileType::Romfile,
        Some(system.id),
    )
    .await
    .unwrap();
    let gdi_rom = roms.iter().find(|rom| rom.name == "disc.gdi").unwrap();
    update_rom_romfile(&mut env.connection, gdi_rom.id, Some(romfile_id)).await;

    // when, then its ROMs pass in any order
    check(&mut env, &chd, &track_roms(&roms)).await.unwrap();

    // but, all of them still in the ZIP, only in the order of the sheet
    for rom in &mut roms {
        rom.romfile_id = Some(romfile_id);
    }
    let roms = track_roms(&roms);
    let [audio, high, low] = [roms[0], roms[1], roms[2]];
    check(&mut env, &chd, &[low, audio, high]).await.unwrap();
    let error = check(&mut env, &chd, &[audio, high, low]).await;
    assert!(format!("{:#}", error.unwrap_err()).contains("mismatch"));
}
