use super::{GdiChdWithSheet, gdi_chd_with_sheet};
use crate::database::{
    find_games_by_system_id, find_roms_by_game_id_no_parents, find_roms_by_romfile_id,
    find_systems, update_rom_romfile,
};
use crate::test_support::{TestEnv, chd_sha1};
use crate::util::compute_system_completion;

/// A GDI game's CHD, its sheet loose, linked to the disk of a software list's
/// game too, which lists it under the SHA-1 `listed`, or its own.
async fn gdi_chd_and_disk(listed: Option<&str>) -> (TestEnv, GdiChdWithSheet) {
    let mut env = TestEnv::new().await;
    let game = gdi_chd_with_sheet(&mut env, "Disk Game (USA)", 71).await;
    let sha1 = match listed {
        Some(sha1) => sha1.to_owned(),
        None => chd_sha1(&game.chd_path).await,
    };
    let name = "Dreamcast (Software List)";
    env.import_game_disk_dat(name, &[("diskgame", None, &[("cdrom", &sha1)])])
        .await;
    let systems = find_systems(&mut env.connection).await;
    let softlist = systems.iter().find(|system| system.name == name).unwrap();
    let softlist_game = &find_games_by_system_id(&mut env.connection, softlist.id).await[0];
    let disks = find_roms_by_game_id_no_parents(&mut env.connection, softlist_game.id).await;
    update_rom_romfile(&mut env.connection, disks[0].id, Some(game.chd_romfile_id)).await;
    compute_system_completion(&mut env.connection, &env.progress_bar, softlist)
        .await
        .unwrap();
    (env, game)
}

/// Checks that nothing was trashed and that the CHD is linked to the ROMs `names`.
async fn assert_linked(env: &mut TestEnv, game: &GdiChdWithSheet, names: &[&str]) {
    assert!(game.chd_path.is_file());
    assert!(game.gdi_path.is_file());
    assert!(
        env.romfiles()
            .await
            .iter()
            .all(|romfile| !romfile.path.contains("/Trash/"))
    );
    let roms = find_roms_by_romfile_id(&mut env.connection, game.chd_romfile_id).await;
    let linked: Vec<&str> = roms.iter().map(|rom| rom.name.as_str()).collect();
    assert_eq!(linked, names);
}

const BOTH: [&str; 4] = ["cdrom", "track01.bin", "track02.raw", "track03.bin"];
const NO_SHA1: &str = "00000000000000000000000000000000000000ff";

#[tokio::test]
async fn test_both_held() {
    // given
    let (mut env, game) = gdi_chd_and_disk(None).await;

    // when
    env.run(&["check-roms", "-a"]).await.unwrap();

    // then it stays the set's tracks and the disk
    assert_linked(&mut env, &game, &BOTH).await;
}

#[tokio::test]
async fn test_disk_not_held() {
    // given a disk whose SHA-1 the CHD does not have
    let (mut env, game) = gdi_chd_and_disk(Some(NO_SHA1)).await;

    // when the disk's system alone is checked
    env.run(&["check-roms", "-s", "Dreamcast (Software List)"])
        .await
        .unwrap();

    // then it lets go of the disk and stays the set's tracks
    assert_linked(&mut env, &game, &BOTH[1..]).await;
}
