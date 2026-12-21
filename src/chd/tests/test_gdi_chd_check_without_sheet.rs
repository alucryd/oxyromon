use super::*;
use crate::database::{create_romfile, find_games_by_system_id, update_rom_romfile};

const TRACKS: [&str; 3] = ["low.bin", "audio.raw", "high.bin"];

/// The folder of a GDI set whose tracks' names are not in the order of its
/// tracks, and its game's ROMs, none of them imported.
async fn unsorted_gdi_set(env: &mut TestEnv) -> (PathBuf, Vec<Rom>) {
    let set = env.create_synthetic_gdi_set(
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
    (set.games[0].folder.clone(), roms)
}

/// The ROMs of the tracks, by name.
fn track_roms(roms: &[Rom]) -> Vec<&Rom> {
    let mut track_roms: Vec<&Rom> = roms.iter().filter(|rom| rom.name != "disc.gdi").collect();
    track_roms.sort_by(|a, b| a.name.cmp(&b.name));
    track_roms
}

async fn pack(env: &TestEnv, folder: &Path) -> ChdRomfile {
    load_gdi(folder, "disc.gdi")
        .to_chd_named(
            &env.progress_bar,
            &env.tmp_directory,
            "Game",
            &[],
            &None,
            None,
        )
        .await
        .unwrap()
        .romfile
        .as_chd()
        .await
        .unwrap()
}

async fn check(env: &mut TestEnv, chd: &ChdRomfile, roms: &[&Rom]) -> Result<()> {
    chd.check(&mut env.connection, &env.progress_bar, &None, roms)
        .await
}

#[tokio::test]
async fn test_any_order() {
    // given a CHD whose game has no sheet
    let mut env = TestEnv::new().await;
    let (folder, roms) = unsorted_gdi_set(&mut env).await;
    let chd = pack(&env, &folder).await;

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
    let (folder, roms) = unsorted_gdi_set(&mut env).await;
    env.corrupt(&folder.join("high.bin")).await;
    let chd = pack(&env, &folder).await;

    // when, then it fails
    assert!(check(&mut env, &chd, &track_roms(&roms)).await.is_err());
}

#[tokio::test]
async fn test_track_twice() {
    // given a CHD whose game has no sheet, holding a track twice and another not at all
    let mut env = TestEnv::new().await;
    let (folder, roms) = unsorted_gdi_set(&mut env).await;
    std::fs::copy(folder.join("low.bin"), folder.join("high.bin")).unwrap();
    let chd = pack(&env, &folder).await;

    // when, then it fails
    assert!(check(&mut env, &chd, &track_roms(&roms)).await.is_err());
}

#[tokio::test]
async fn test_sheet_archived_alone() {
    // given a CHD in the library whose game's sheet is in a ZIP
    let mut env = TestEnv::new().await;
    let (folder, mut roms) = unsorted_gdi_set(&mut env).await;
    let chd = pack(&env, &folder).await;
    let system = env.system().await;
    let mut romfile_ids = Vec::new();
    for path in ["Test Dreamcast/Game.chd", "Test Dreamcast/Game.zip"] {
        let romfile_id = create_romfile(
            &mut env.connection,
            path,
            1,
            RomfileType::Romfile,
            Some(system.id),
        )
        .await
        .unwrap();
        romfile_ids.push(romfile_id);
    }
    for rom in &mut roms {
        let romfile_id = romfile_ids[usize::from(rom.name == "disc.gdi")];
        update_rom_romfile(&mut env.connection, rom.id, Some(romfile_id)).await;
        rom.romfile_id = Some(romfile_id);
    }

    // when, then its ROMs pass in any order
    check(&mut env, &chd, &track_roms(&roms)).await.unwrap();
}
