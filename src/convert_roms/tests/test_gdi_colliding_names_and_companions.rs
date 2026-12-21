use super::*;
use crate::test_support::{SyntheticGdiSpec, TestEnv, rom_hashes, snapshot};
use std::collections::HashSet;

async fn assert_no_trash(env: &mut TestEnv, step: &str) {
    env.run(&["check-roms", "-a"]).await.unwrap();
    for romfile in env.romfiles().await {
        assert!(
            !romfile.path.contains("/Trash/"),
            "trashed romfile after {step}: {}",
            romfile.path
        );
    }
}

async fn run_multi_disc_layout_case(game_subfolders: &str) {
    let mut env = TestEnv::new().await;
    let set = env.create_synthetic_gdi_set(
        "Sega - Dreamcast",
        &[
            SyntheticGdiSpec {
                game_name: "Game A (Disc 1)",
                companion_name: Some("IP.BIN"),
                seed: 41,
                shared_audio_seed: Some(90),
                shared_companion_seed: Some(71),
                ..Default::default()
            },
            SyntheticGdiSpec {
                game_name: "Game A (Disc 2)",
                companion_name: Some("ip.bin"),
                seed: 42,
                shared_audio_seed: Some(90),
                shared_companion_seed: Some(72),
                reverse_dat_order: true,
                ..Default::default()
            },
        ],
    );
    env.run(&["import-dats", set.dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;
    env.set_string("GAME_SUBFOLDERS", game_subfolders, system.id)
        .await;

    env.import_roms(&[
        set.games[0].zip_path.as_path(),
        set.games[1].zip_path.as_path(),
    ])
    .await;
    // sorted into their GAME_SUBFOLDERS layout first
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();

    let system_dir = env.system_directory(&system).await;
    let container_base = if game_subfolders == "never" {
        system_dir.clone()
    } else {
        system_dir.join("Game A")
    };
    let disc1_dir = container_base.join("Game A (Disc 1)");
    let disc2_dir = container_base.join("Game A (Disc 2)");

    // when the ZIPs go to CHD
    env.run(&["convert-roms", "-f", "CHD", "-a"]).await.unwrap();

    let disc1_chd = container_base.join("Game A (Disc 1).chd");
    let disc2_chd = container_base.join("Game A (Disc 2).chd");
    assert!(disc1_chd.is_file(), "missing {}", disc1_chd.display());
    assert!(disc2_chd.is_file(), "missing {}", disc2_chd.display());
    assert_eq!(
        dir_entry_names(&disc1_dir),
        HashSet::from(["disc.gdi".to_owned(), "IP.BIN".to_owned()])
    );
    assert_eq!(
        dir_entry_names(&disc2_dir),
        HashSet::from(["disc.gdi".to_owned(), "ip.bin".to_owned()])
    );

    // then converting to CHD again without -r changes nothing
    let before_noop = snapshot(&system_dir);
    env.run(&["convert-roms", "-f", "CHD", "-a"]).await.unwrap();
    assert_eq!(
        snapshot(&system_dir),
        before_noop,
        "re-running convert-roms -f CHD without -r must be a no-op under {game_subfolders}"
    );

    assert_no_trash(&mut env, "ZIP -> CHD").await;

    // and sort-roms agrees with convert-roms, moving nothing
    let before_sort = snapshot(&system_dir);
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();
    assert_eq!(
        snapshot(&system_dir),
        before_sort,
        "sort-roms moved files after CHD conversion under {game_subfolders}"
    );
    assert_no_trash(&mut env, "sort-roms after CHD").await;

    // when the CHDs go back to their original files
    env.run(&["convert-roms", "-f", "ORIGINAL", "-a"])
        .await
        .unwrap();
    assert!(!disc1_chd.exists());
    assert!(!disc2_chd.exists());

    for (dir, fixture) in [(&disc1_dir, &set.games[0]), (&disc2_dir, &set.games[1])] {
        let entries = dir_entry_names(dir);
        for (name, (expected_size, expected_sha1)) in &fixture.file_hashes {
            assert!(
                entries.contains(name),
                "missing exact filename {name} in {entries:?}"
            );
            let data = std::fs::read(dir.join(name)).unwrap();
            let (size, _, _, sha1) = rom_hashes(&data);
            assert_eq!(size as u64, *expected_size);
            assert_eq!(sha1, *expected_sha1);
        }
    }
    assert_no_trash(&mut env, "CHD -> ORIGINAL").await;

    let before_sort = snapshot(&system_dir);
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();
    assert_eq!(
        snapshot(&system_dir),
        before_sort,
        "sort-roms moved files after ORIGINAL conversion under {game_subfolders}"
    );

    // when the original files go to ZIP
    env.run(&["convert-roms", "-f", "ZIP", "-a"]).await.unwrap();
    assert!(container_base.join("Game A (Disc 1).zip").is_file());
    assert!(container_base.join("Game A (Disc 2).zip").is_file());
    assert!(!disc1_dir.exists(), "leftover {}", disc1_dir.display());
    assert!(!disc2_dir.exists(), "leftover {}", disc2_dir.display());
    assert_no_trash(&mut env, "ORIGINAL -> ZIP").await;

    // when the ZIPs go to CHD and back
    env.run(&["convert-roms", "-f", "CHD", "-a"]).await.unwrap();
    env.run(&["convert-roms", "-f", "ZIP", "-a"]).await.unwrap();
    assert!(container_base.join("Game A (Disc 1).zip").is_file());
    assert!(container_base.join("Game A (Disc 2).zip").is_file());
    assert!(!disc1_dir.exists(), "leftover {}", disc1_dir.display());
    assert!(!disc2_dir.exists(), "leftover {}", disc2_dir.display());
    assert_no_trash(&mut env, "CHD -> ZIP").await;
}

#[tokio::test]
async fn test_never() {
    run_multi_disc_layout_case("never").await;
}

#[tokio::test]
async fn test_multiple() {
    run_multi_disc_layout_case("multiple").await;
}

#[tokio::test]
async fn test_always() {
    run_multi_disc_layout_case("always").await;
}

#[tokio::test]
async fn test_single_disc_always() {
    let mut env = TestEnv::new().await;
    let set = env.create_synthetic_gdi_set(
        "Sega - Dreamcast",
        &[SyntheticGdiSpec {
            game_name: "Solo Game (USA)",
            companion_name: Some("IP.BIN"),
            seed: 55,
            ..Default::default()
        }],
    );
    env.run(&["import-dats", set.dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;
    env.set_string("GAME_SUBFOLDERS", "always", system.id).await;
    env.import_roms(&[set.games[0].zip_path.as_path()]).await;
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();

    let system_dir = env.system_directory(&system).await;
    let game_dir = system_dir.join("Solo Game (USA)");

    // when the ZIP goes to CHD, the CHD, sheet and IP.BIN stay in the game's folder
    env.run(&["convert-roms", "-f", "CHD", "-a"]).await.unwrap();
    assert!(game_dir.join("Solo Game (USA).chd").is_file());
    assert!(game_dir.join("disc.gdi").is_file());
    assert!(game_dir.join("IP.BIN").is_file());
    assert!(!game_dir.join("Solo Game (USA)").exists());

    let before_sort = snapshot(&system_dir);
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();
    assert_eq!(snapshot(&system_dir), before_sort);
    assert_no_trash(&mut env, "single always ZIP -> CHD").await;

    // when the CHD goes back to its original files
    env.run(&["convert-roms", "-f", "ORIGINAL", "-a"])
        .await
        .unwrap();
    assert!(game_dir.join("track01.bin").is_file());
    let before_sort = snapshot(&system_dir);
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();
    assert_eq!(snapshot(&system_dir), before_sort);

    // when the loose files go to CHD
    env.run(&["convert-roms", "-f", "CHD", "-a"]).await.unwrap();
    assert!(game_dir.join("Solo Game (USA).chd").is_file());
    let before_sort = snapshot(&system_dir);
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();
    assert_eq!(snapshot(&system_dir), before_sort);

    // when the CHD goes to ZIP, the ZIP stays in the game's folder
    env.run(&["convert-roms", "-f", "ZIP", "-a"]).await.unwrap();
    assert!(game_dir.join("Solo Game (USA).zip").is_file());
    let before_sort = snapshot(&system_dir);
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();
    assert_eq!(snapshot(&system_dir), before_sort);

    // when the ZIP goes back to its original files, they go in the game's folder, not one in it
    env.run(&["convert-roms", "-f", "ORIGINAL", "-a"])
        .await
        .unwrap();
    assert!(game_dir.join("disc.gdi").is_file());
    assert!(!game_dir.join("Solo Game (USA)").exists());
    let before_sort = snapshot(&system_dir);
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();
    assert_eq!(snapshot(&system_dir), before_sort);

    // when the loose files go to ZIP, the ZIP stays in the game's folder
    env.run(&["convert-roms", "-f", "ZIP", "-a"]).await.unwrap();
    assert!(game_dir.join("Solo Game (USA).zip").is_file());
    let before_sort = snapshot(&system_dir);
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();
    assert_eq!(snapshot(&system_dir), before_sort);
    assert_no_trash(&mut env, "single always Loose -> ZIP").await;
}
