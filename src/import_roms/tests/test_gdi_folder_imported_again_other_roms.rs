use super::*;
use crate::test_support::{TestEnv, logiqx_dat, synthetic_bytes};

#[tokio::test]
async fn test() {
    // given an imported GDI set, and a flat folder holding it again with another system's ROM
    let mut env = TestEnv::new().await;
    let set = env.create_synthetic_gdi_set("Sega - Dreamcast", &gdi_games_sharing_tracks()[..1]);
    let other_rom = synthetic_bytes(1024, 5, 1);
    let other_dat_path = env.tmp_directory.join("Other System.dat");
    std::fs::write(
        &other_dat_path,
        logiqx_dat(
            "Other System",
            &[("Other Game", &[("Other Game.rom", other_rom.as_slice())])],
        ),
    )
    .unwrap();
    for dat_path in [&set.dat_path, &other_dat_path] {
        env.run(&["import-dats", dat_path.to_str().unwrap()])
            .await
            .unwrap();
    }
    let folder = &set.games[0].folder;
    let dump = gdi_dump(&env, folder, "Game A", None);
    env.run(&["import-roms", "-u", "skip", dump.to_str().unwrap()])
        .await
        .unwrap();
    assert_eq!(env.romfiles().await.len(), 5);

    let downloads = gdi_dump(&env, folder, "downloads", None);
    std::fs::write(downloads.join("other.rom"), &other_rom).unwrap();

    // when
    env.run(&["import-roms", "-u", "skip", downloads.to_str().unwrap()])
        .await
        .unwrap();

    // then the other ROM is imported, and the set's files stay
    assert_eq!(env.romfiles().await.len(), 6);
    let other_system = find_systems(&mut env.connection)
        .await
        .into_iter()
        .find(|system| system.name == "Other System")
        .unwrap();
    let full_games = find_full_games_by_system_id(&mut env.connection, other_system.id).await;
    assert_eq!(full_games.len(), 1);
    assert_eq!(file_names(&downloads), file_names(folder));
}
