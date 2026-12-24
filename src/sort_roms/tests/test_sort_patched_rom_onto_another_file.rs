use super::*;
use crate::alloy::tests::{alloy_env, payload_recipe, write_recipe};

/// The system's ROM files and patches, by their path in its folder.
async fn files(env: &mut TestEnv) -> Vec<String> {
    let mut files: Vec<String> = env
        .romfiles()
        .await
        .into_iter()
        .map(|romfile| {
            assert!(env.romfile_path(&romfile).is_file(), "{}", romfile.path);
            romfile.path.split_once('/').unwrap().1.to_owned()
        })
        .collect();
    files.sort();
    files
}

/// Sorts a patched ROM to `1G1R` with another file at the place of the one of
/// this extension: the ROM, its patch and its delta stay together, and move once
/// that place is free.
async fn check(extension: &&str) {
    // given
    let mut env = TestEnv::with_dat("Test System (20240908) (Patches).dat").await;
    let rom = env.fixture("Test Game (USA, Europe).rom").await;
    env.import_roms(&[&rom]).await;
    let patch = env.fixture("Test Game (USA, Europe).bps").await;
    let system = env.system().await;
    let rom_id = env.roms_with_romfiles(&system).await[0].id.to_string();
    env.run(&["import-patches", patch.to_str().unwrap(), "--rom", &rom_id])
        .await
        .unwrap();
    let before = files(&mut env).await;
    assert_eq!(before.len(), 3);
    let directory = env.system_directory(&system).await.join("1G1R");
    let place = directory.join(format!("Test Game (USA, Europe).{extension}"));
    std::fs::create_dir(&directory).unwrap();
    std::fs::write(&place, b"another file").unwrap();
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when
    env.run(&["sort-roms", "-a", "-y", "-o", "US"])
        .await
        .unwrap();

    // then
    assert_eq!(files(&mut env).await, before);
    assert_eq!(std::fs::read(&place).unwrap(), b"another file");
    let output = term.contents();
    assert!(
        output.contains(&format!(
            "{extension}\" is already taken, leaving \"Test System/Test Game (USA, Europe).rom\" \
             and its patches where they are"
        )),
        "{output}"
    );

    // and when
    std::fs::remove_file(&place).unwrap();
    env.run(&["sort-roms", "-a", "-y", "-o", "US"])
        .await
        .unwrap();

    // then
    let after: Vec<String> = before.iter().map(|path| format!("1G1R/{path}")).collect();
    assert_eq!(files(&mut env).await, after);
}

crate::test_support::test_cases! { check;
    test_rom: "rom",
    test_patch: "bps",
    test_delta: "flux",
}

#[tokio::test]
async fn test_recipe_file() {
    // given another file at the place of one of a recipe's
    let (mut env, inputs, output) = alloy_env().await;
    let recipe = write_recipe(&env, &payload_recipe(&inputs, &output));
    let sound = recipe.with_extension("").join("sound");
    std::fs::create_dir_all(&sound).unwrap();
    std::fs::write(sound.join("voice.bin"), [2; 900]).unwrap();
    env.run(&["import-patches", recipe.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let place = system_directory.join("1G1R/Game (Europe)/sound/voice.bin");
    std::fs::create_dir_all(place.parent().unwrap()).unwrap();
    std::fs::write(&place, b"another file").unwrap();

    // when
    env.run(&["sort-roms", "-a", "-y", "-o", "EU"])
        .await
        .unwrap();

    // then the ROM, the recipe and its files stay, and the other game moves
    assert_eq!(std::fs::read(&place).unwrap(), b"another file");
    let files = files(&mut env).await;
    for path in [
        "Game (Europe).3ds",
        "Game (Europe).toml",
        "Game (Europe)/sound/voice.bin",
        "Trash/Game (Japan).3ds",
    ] {
        assert!(files.contains(&path.to_owned()), "{path}: {files:?}");
    }
}
