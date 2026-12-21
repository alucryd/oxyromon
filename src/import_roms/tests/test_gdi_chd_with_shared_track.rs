use super::*;
use crate::test_support::{SyntheticGdiSpec, TestEnv};

#[tokio::test]
async fn test() {
    // given two GDI games sharing track02.raw, the first packed in a CHD
    let mut env = TestEnv::new().await;
    let game_a = "Iso Gdi Game A (USA)";
    let game_b = "Iso Gdi Game B (USA)";
    let [spec_a, spec_b] = [(game_a, 41), (game_b, 51)].map(|(game_name, seed)| SyntheticGdiSpec {
        game_name,
        data_ext: "iso",
        data_sector_size: 2048,
        seed,
        shared_audio_seed: Some(99),
        ..Default::default()
    });
    let set = env.create_synthetic_gdi_set("Sega - Dreamcast", &[spec_a, spec_b]);
    env.run(&["import-dats", set.dat_path.to_str().unwrap()])
        .await
        .unwrap();

    let chd_path = gdi_chd(
        &env,
        &set.games[0].folder.join("disc.gdi"),
        "standalone-gdi-a",
    )
    .await;

    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;

    // when it is imported under -u skip, which skips a file matching several games
    env.run(&["import-roms", "-u", "skip", chd_path.to_str().unwrap()])
        .await
        .unwrap();

    // then its first track's game takes every track, the shared one too, and Game B none
    let romfiles = env.romfiles().await;
    assert_eq!(romfiles.len(), 1);
    let expected_path = system_directory.join(format!("{game_a}.{CHD_EXTENSION}"));
    assert!(expected_path.is_file());
    assert_eq!(romfiles[0].path, env.stored_path(&expected_path));

    let linked_roms = find_roms_with_romfile_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(linked_roms.len(), 3);
    let game_a_row = find_games_by_system_id(&mut env.connection, system.id)
        .await
        .into_iter()
        .find(|g| g.name == game_a)
        .unwrap();
    assert!(linked_roms.iter().all(|r| r.game_id == game_a_row.id));

    // when a copy of it is imported again with -t
    let dup_gdi_chd = env.tmp_directory.join("dup-gdi-a.chd");
    std::fs::copy(&expected_path, &dup_gdi_chd).unwrap();
    env.run(&[
        "import-roms",
        "-u",
        "skip",
        "-t",
        dup_gdi_chd.to_str().unwrap(),
    ])
    .await
    .unwrap();

    // then the copy is neither trashed nor matched to Game B
    assert!(
        dup_gdi_chd.is_file(),
        "duplicate GDI CHD was moved or trashed"
    );
    assert_eq!(env.romfiles().await.len(), 1);
    let linked_after = find_roms_with_romfile_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(linked_after.len(), 3);
    assert!(linked_after.iter().all(|r| r.game_id == game_a_row.id));
}
