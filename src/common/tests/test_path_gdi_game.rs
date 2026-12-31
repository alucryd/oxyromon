use super::*;
use crate::test_support::TestEnv;

/// The loose files of a GDI set are in a folder of its game's own, and an archive, a CHD
/// and the files of a CUE game are where any game's are.
#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::new().await;
    let gdi: &[(&str, &[u8])] = &[("disc.gdi", b"gdi"), ("track01.bin", b"track")];
    let cue: &[(&str, &[u8])] = &[("disc.cue", b"cue"), ("track01.bin", b"track")];
    env.import_games_dat(
        "Sega - Dreamcast",
        "1",
        &[
            ("Alpha", gdi),
            ("Beta (Disc 1)", gdi),
            ("Beta (Disc 2)", gdi),
            ("Cue", cue),
        ],
    )
    .await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let games = find_games_by_system_id(&mut env.connection, system.id).await;

    // when, then
    for (subfolders, name, loose, contained) in [
        ("never", "Alpha", "Alpha", ""),
        ("never", "Beta (Disc 1)", "Beta (Disc 1)", ""),
        ("never", "Cue", "", ""),
        ("multiple", "Alpha", "Alpha", ""),
        ("multiple", "Beta (Disc 1)", "Beta/Beta (Disc 1)", "Beta"),
        ("multiple", "Cue", "Cue", ""),
        ("always", "Alpha", "Alpha", "Alpha"),
        ("always", "Beta (Disc 1)", "Beta/Beta (Disc 1)", "Beta"),
        ("always", "Cue", "Cue", "Cue"),
    ] {
        env.set_string("GAME_SUBFOLDERS", subfolders, system.id)
            .await;
        let game = games.iter().find(|game| game.name == name).unwrap();
        let roms = find_roms_by_game_id_no_parents(&mut env.connection, game.id).await;
        let rom = roms.iter().find(|rom| rom.name == "track01.bin").unwrap();
        let track = CommonRomfile::from_path(&env.tmp_directory.join(&rom.name)).unwrap();
        for (extension, folder, file_name) in [
            (None, loose, "track01.bin".to_owned()),
            (Some(ZIP_EXTENSION), contained, format!("{name}.zip")),
            (Some(CHD_EXTENSION), contained, format!("{name}.chd")),
        ] {
            let path = track
                .get_sorted_path(&mut env.connection, &system, game, rom, &None, &extension)
                .await
                .unwrap();
            assert_eq!(
                path,
                system_directory.join(folder).join(file_name),
                "{subfolders}"
            );
        }
    }
}
