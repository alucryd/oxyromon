use super::*;
use crate::database::{find_games_by_system_id, find_roms_by_game_id_no_parents};
use crate::test_support::{SyntheticGdiSpec, TestEnv, rom_hashes};
use tokio::fs;

#[tokio::test]
async fn test() {
    let mut env = TestEnv::new().await;
    let set = env.create_synthetic_gdi_set(
        "Test Dreamcast ISO",
        &[SyntheticGdiSpec {
            game_name: "Iso Game (USA)",
            data_ext: "iso",
            data_sector_size: 2048,
            seed: 22,
            ..Default::default()
        }],
    );
    env.run(&["import-dats", set.dat_path.to_str().unwrap()])
        .await
        .unwrap();

    let system = env.system().await;
    let game = &find_games_by_system_id(&mut env.connection, system.id).await[0];
    let roms = find_roms_by_game_id_no_parents(&mut env.connection, game.id).await;
    let track_names = ["track01.iso", "track02.raw", "track03.iso"];
    let track_roms: Vec<&Rom> = track_names
        .iter()
        .map(|name| roms.iter().find(|rom| rom.name == *name).unwrap())
        .collect();

    let game_fixture = &set.games[0];
    let gdi = load_gdi(&game_fixture.folder, "disc.gdi");
    let out_dir = env.tmp_directory.join("out");
    let extracted_dir = env.tmp_directory.join("extracted");
    fs::create_dir(&out_dir).await.unwrap();
    fs::create_dir(&extracted_dir).await.unwrap();

    let chd = gdi
        .to_chd_named(
            &env.progress_bar,
            &out_dir,
            "Custom Game v1.0",
            &[],
            &None,
            None,
        )
        .await
        .unwrap();
    assert_eq!(chd.romfile.path, out_dir.join("Custom Game v1.0.chd"));
    assert!(chd.chd_type == ChdType::Cd);
    assert!(chd.is_gdrom);
    assert_eq!(chd.track_count, 3);

    let reopened = chd.romfile.as_chd().await.unwrap();
    assert!(reopened.is_gdrom);

    let original_gdi = gdi.gdi_romfile.clone();
    let extracted = reopened
        .to_gdi(
            &env.progress_bar,
            &extracted_dir,
            Some(original_gdi.clone()),
            &track_roms,
            true,
        )
        .await
        .unwrap();

    assert_eq!(extracted.gdi_romfile.path, original_gdi.path);
    assert!(!extracted_dir.join(".Custom Game v1.0.gdi").exists());
    assert_eq!(extracted.track_romfiles.len(), 3);

    for (expected_name, track_romfile) in track_names.iter().zip(&extracted.track_romfiles) {
        assert_eq!(track_romfile.path, extracted_dir.join(expected_name));
        let bytes = fs::read(&track_romfile.path).await.unwrap();
        let (size, _, _, sha1) = rom_hashes(&bytes);
        assert_eq!(
            (size as u64, sha1),
            game_fixture.file_hashes[*expected_name]
        );
    }
}
