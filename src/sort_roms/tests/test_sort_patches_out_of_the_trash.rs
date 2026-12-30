use super::*;
use crate::alloy::tests::{alloy_env, payload_recipe, write_recipe};

const ALPHA: &str = "Alpha (USA)";
const BETA: &str = "Beta (Europe)";
const USERS: &[u8] = b"mine";

/// Alpha and Beta share a file, in `Trash` with Alpha's patch and its delta, and a file
/// of the user's is at the place of the one elected.
async fn library_in_trash() -> (TestEnv, PathBuf) {
    let (mut env, _) = library(&[(ALPHA, "a", "1.rom"), (BETA, "a", "1.rom")]).await;
    import_patch(&mut env, ALPHA, "1.rom", b'b').await;
    sort(&mut env, &["-r", "JP"]).await;
    assert_files(&mut env, &["Trash/1.flux", "Trash/1.ips", "Trash/1.rom"]).await;
    let system = env.system().await;
    let directory = env.system_directory(&system).await;
    write_users(&directory.join("1G1R/1.rom"));
    (env, directory)
}

fn write_users(path: &Path) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, USERS).unwrap();
}

/// The row of this file in the trash.
async fn find_trashed(env: &mut TestEnv, name: &str) -> Romfile {
    let path = format!("Test System/Trash/{name}");
    let romfiles = find_romfiles_by_path(&mut env.connection, &path).await;
    romfiles.into_iter().next().unwrap()
}

/// Puts a recipe of the ROM and a file it needs in the trash.
async fn store_recipe(env: &mut TestEnv, directory: &Path) {
    store_patch(env, "Trash/1.toml", "1.rom").await;
    store_payload(env, directory, "a.bin").await;
}

/// Puts a file of that recipe in its folder in the trash.
async fn store_payload(env: &mut TestEnv, directory: &Path, name: &str) {
    let recipe = find_trashed(env, "1.toml").await;
    let path = directory.join("Trash/1").join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, b"payload").unwrap();
    let payload = CommonRomfile::from_path(&path)
        .unwrap()
        .create(
            &mut env.connection,
            &env.progress_bar,
            RomfileType::Patch,
            recipe.system_id,
        )
        .await
        .unwrap();
    update_romfile_parent(&mut env.connection, payload, Some(recipe.id)).await;
}

/// Sorts with these options, and returns what it printed.
async fn sort(env: &mut TestEnv, options: &[&str]) -> String {
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    env.run(&[&["sort-roms", "-a", "-y"], options].concat())
        .await
        .unwrap();
    term.contents()
}

/// Checks which files the system's folder has, and that each row's is there.
async fn assert_files(env: &mut TestEnv, expected: &[&str]) {
    let system = env.system().await;
    let files = files(&env.system_directory(&system).await);
    assert_eq!(files.keys().collect_vec(), expected);
    for romfile in env.romfiles().await {
        assert!(env.romfile_path(&romfile).is_file(), "{}", romfile.path);
    }
}

/// The patch goes beside the file its ROM uses. Its delta stays, which the purge keeps.
/// Both follow the ROM once its own place is free.
#[tokio::test]
async fn test_place_taken_then_free() {
    // given
    let (mut env, directory) = library_in_trash().await;
    let patch = std::fs::read(directory.join("Trash/1.ips")).unwrap();
    let options = ["-o", "US", "-r", "EU"];

    for round in 0..2 {
        // when
        let output = sort(&mut env, &options).await;
        env.run(&["purge-roms", "-t", "-y"]).await.unwrap();

        // then
        let expected = ["1.ips", "1.rom", "1G1R/1.rom", "Trash/1.flux"];
        assert_files(&mut env, &expected).await;
        assert_eq!(std::fs::read(directory.join("1.ips")).unwrap(), patch);
        assert_eq!(std::fs::read(directory.join("1G1R/1.rom")).unwrap(), USERS);
        let told = output.contains("\"Test System/Trash/1.ips\" → ");
        assert_eq!(told, round == 0, "{output}");
    }

    // and when
    std::fs::remove_file(directory.join("1G1R/1.rom")).unwrap();
    sort(&mut env, &options).await;

    // then
    let expected = ["1.rom", "1G1R/1.flux", "1G1R/1.ips", "1G1R/1.rom"];
    assert_files(&mut env, &expected).await;
    assert_places(&mut env, &[(ALPHA, "1G1R/1.rom"), (BETA, "1.rom")]).await;
}

/// The web UI's message counts Beta's ROM and the patch as moved, and Alpha's copy and the
/// delta as skipped, none of them as both.
#[cfg(feature = "server")]
#[tokio::test]
async fn test_message_of_a_reviewed_sort() {
    use crate::sort_roms::plan::{plan, sort_reviewed};
    // given
    let (mut env, _) = library_in_trash().await;
    let options = ["sort-roms", "-a", "-y", "-o", "US", "-r", "EU"];
    let matches = subcommand().get_matches_from(options);
    let plan = plan(&mut env.connection, &matches, &env.progress_bar)
        .await
        .unwrap();

    // when
    let message = sort_reviewed(
        &mut env.connection,
        &matches,
        &env.progress_bar,
        &plan.fingerprint,
    )
    .await
    .unwrap();

    // then
    let expected = ["1.ips", "1.rom", "1G1R/1.rom", "Trash/1.flux"];
    assert_files(&mut env, &expected).await;
    assert_eq!(
        message,
        "2 files moved, 2 skipped as another file has the place"
    );
}

/// The ROM has no place to go to, and is alone in using its file.
#[tokio::test]
async fn test_file_that_is_not_shared() {
    // given
    let (mut env, _) = library(&[(ALPHA, "a", "1.rom")]).await;
    let system = env.system().await;
    let directory = env.system_directory(&system).await;
    std::fs::create_dir(directory.join("Trash")).unwrap();
    store_patch(&mut env, "Trash/1.ips", "1.rom").await;
    write_users(&directory.join("1G1R/1.rom"));

    // when
    sort(&mut env, &["-o", "US"]).await;

    // then
    assert_files(&mut env, &["1.ips", "1.rom", "1G1R/1.rom"]).await;
}

/// The ROM is linked to Gamma's file, which has the same bytes: the patch goes there.
#[tokio::test]
async fn test_equal_file_out_of_the_trash() {
    // given
    let gamma = "Gamma (Japan)";
    let (mut env, _) = library(&[ALPHA, BETA, gamma].map(|game| (game, "a", "1.rom"))).await;
    import_patch(&mut env, ALPHA, "1.rom", b'b').await;
    sort(&mut env, &["-r", "JP"]).await;
    let expected = ["1.rom", "Trash/1.flux", "Trash/1.ips", "Trash/1.rom"];
    assert_files(&mut env, &expected).await;
    let system = env.system().await;
    write_users(&env.system_directory(&system).await.join("1G1R/1.rom"));

    // when
    sort(&mut env, &["-o", "US", "-r", "EU", "JP"]).await;

    // then
    let expected = [
        "1.ips",
        "1.rom",
        "1G1R/1.rom",
        "Trash/1.flux",
        "Trash/1.rom",
    ];
    assert_files(&mut env, &expected).await;
    let places = [ALPHA, BETA, gamma].map(|game| (game, "1.rom"));
    assert_places(&mut env, &places).await;
}

/// The file the ROM uses is in the trash as well: the patch stays with it.
#[tokio::test]
async fn test_file_in_the_trash() {
    // given
    let (mut env, _) = library(&[(ALPHA, "a", "1.rom")]).await;
    import_patch(&mut env, ALPHA, "1.rom", b'b').await;
    sort(&mut env, &["-r", "JP"]).await;
    let system = env.system().await;
    write_users(&env.system_directory(&system).await.join("1.rom"));

    // when
    let output = sort(&mut env, &["-r", "US"]).await;

    // then
    let expected = ["1.rom", "Trash/1.flux", "Trash/1.ips", "Trash/1.rom"];
    assert_files(&mut env, &expected).await;
    assert!(output.contains("is already taken"), "{output}");
    assert!(!output.contains("Trash/1.ips\""), "{output}");
}

/// Only the patch's place is another file's: its delta stays with it, and the purge leaves
/// no row without a file.
#[tokio::test]
async fn test_place_for_the_delta_alone() {
    // given
    let (mut env, directory) = library_in_trash().await;
    write_users(&directory.join("1.ips"));

    // when
    sort(&mut env, &["-o", "US", "-r", "EU"]).await;

    // then
    let mut expected = vec![
        "1.ips",
        "1.rom",
        "1G1R/1.rom",
        "Trash/1.flux",
        "Trash/1.ips",
    ];
    assert_files(&mut env, &expected).await;

    // and when
    env.run(&["purge-roms", "-t", "-y"]).await.unwrap();

    // then
    expected.truncate(3);
    assert_files(&mut env, &expected).await;
    assert_eq!(env.romfiles().await.len(), 1);
}

/// Beta has a patch of its own at that place: Alpha's stays, with a warning.
#[tokio::test]
async fn test_two_patches_for_one_place() {
    // given
    let (mut env, directory) = library_in_trash().await;
    import_patch(&mut env, BETA, "1.rom", b'c').await;
    let patches = ["1.ips", "Trash/1.ips"].map(|path| directory.join(path));
    let bytes = patches.each_ref().map(|path| std::fs::read(path).unwrap());

    // when
    let output = sort(&mut env, &["-o", "US", "-r", "EU"]).await;

    // then
    assert_places(&mut env, &[(ALPHA, "1.rom"), (BETA, "1.rom")]).await;
    assert_eq!(patches.map(|path| std::fs::read(path).unwrap()), bytes);
    assert!(
        output.contains("1.ips\" is already taken, leaving \"Test System/Trash/1.ips\" in Trash"),
        "{output}"
    );
}

/// Alpha is ignored: its patch belongs in the trash, though its copy can't go there.
#[tokio::test]
async fn test_ignored_game() {
    // given
    let (mut env, directory) = library_in_trash().await;
    let system = env.system().await;
    env.set_string("GAME_SUBFOLDERS", "always", system.id).await;
    write_users(&directory.join("Trash/Alpha (USA)/1.rom"));

    // when
    sort(&mut env, &["-r", "EU"]).await;

    // then
    let expected = [
        "1G1R/1.rom",
        "Beta (Europe)/1.rom",
        "Trash/1.flux",
        "Trash/1.ips",
        "Trash/Alpha (USA)/1.rom",
    ];
    assert_files(&mut env, &expected).await;
}

/// A patch or a recipe deleted by hand stops neither this run nor the next.
#[tokio::test]
async fn test_patches_that_are_gone() {
    // given
    let (mut env, directory) = library_in_trash().await;
    store_recipe(&mut env, &directory).await;
    for name in ["1.ips", "1.toml"] {
        std::fs::remove_file(directory.join("Trash").join(name)).unwrap();
    }

    for _ in 0..2 {
        // when
        sort(&mut env, &["-o", "US", "-r", "EU"]).await;

        // then
        assert_places(&mut env, &[(ALPHA, "1.rom"), (BETA, "1.rom")]).await;
        assert!(directory.join("Trash/1/a.bin").is_file());
    }
}

/// Gamma's patch is to go where Alpha's would: it goes first, as its ROM would stay
/// without it.
#[tokio::test]
async fn test_place_another_move_needs() {
    // given
    let mut env = TestEnv::new().await;
    let games: [GameRoms; 3] = [
        (ALPHA, &[("2.rom", b"a")]),
        (BETA, &[("2.rom", b"a")]),
        ("Gamma (Europe)", &[("2.bin", b"c")]),
    ];
    let directory = flat_library(&mut env, &games).await;
    misplace(&mut env, &directory, "2.bin", "Old/2.bin").await;
    store_patch(&mut env, "Old/2.ips", "2.bin").await;
    std::fs::create_dir(directory.join("Trash")).unwrap();
    store_patch(&mut env, "Trash/2.ips", "2.rom").await;
    write_users(&directory.join("1G1R/2.rom"));

    // when
    sort(&mut env, &["-o", "US", "-r", "EU"]).await;

    // then
    let expected = ["1G1R/2.rom", "2.bin", "2.ips", "2.rom", "Trash/2.ips"];
    assert_files(&mut env, &expected).await;
    assert_eq!(std::fs::read(directory.join("2.ips")).unwrap(), b"2.bin");
}

/// A recipe and the files it needs only go together: sorting one without them fails.
#[tokio::test]
async fn test_recipe_whose_payload_has_no_place() {
    // given
    let (mut env, directory) = library_in_trash().await;
    store_recipe(&mut env, &directory).await;
    write_users(&directory.join("1/a.bin"));

    for _ in 0..2 {
        // when
        sort(&mut env, &["-o", "US", "-r", "EU"]).await;

        // then
        let expected = [
            "1.ips",
            "1.rom",
            "1/a.bin",
            "1G1R/1.rom",
            "Trash/1.flux",
            "Trash/1.toml",
            "Trash/1/a.bin",
        ];
        assert_files(&mut env, &expected).await;
    }

    // and when
    std::fs::remove_file(directory.join("1/a.bin")).unwrap();
    sort(&mut env, &["-o", "US", "-r", "EU"]).await;

    // then
    let expected = [
        "1.ips",
        "1.rom",
        "1.toml",
        "1/a.bin",
        "1G1R/1.rom",
        "Trash/1.flux",
    ];
    assert_files(&mut env, &expected).await;
}

/// A recipe is where `import-patches` puts it, outside the trash, and has a folder of that
/// name: its files stay with it.
#[tokio::test]
async fn test_recipe_with_a_folder_named_trash() {
    // given
    let (mut env, inputs, output) = alloy_env().await;
    let system = env.system().await;
    env.set_string("GAME_SUBFOLDERS", "always", system.id).await;
    sort(&mut env, &[]).await;
    let recipe = write_recipe(&env, &payload_recipe(&inputs, &output));
    for (name, bytes) in [
        ("sound/voice.bin", &[2; 900][..]),
        ("Trash/extra", b"extra"),
    ] {
        let path = recipe.with_extension("").join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, bytes).unwrap();
    }
    env.run(&["import-patches", recipe.to_str().unwrap()])
        .await
        .unwrap();
    let directory = env.system_directory(&system).await;
    write_users(&directory.join("1G1R/Game (Europe)/Game (Europe).3ds"));

    for _ in 0..2 {
        // when
        let output = sort(&mut env, &["-o", "EU", "-r", "JP"]).await;

        // then
        let expected = [
            "1G1R/Game (Europe) (Undub)/Game (Europe) (Undub).3ds",
            "1G1R/Game (Europe)/Game (Europe).3ds",
            "Game (Europe).toml",
            "Game (Europe)/Game (Europe).3ds",
            "Game (Europe)/Trash/extra",
            "Game (Europe)/sound/voice.bin",
            "Game (Japan)/Game (Japan).3ds",
        ];
        assert_files(&mut env, &expected).await;
        assert!(!output.contains("Trash/extra\" → "), "{output}");
    }
}

/// The ignored game's copy goes to the trash, and the kept one's ROM stays: its patch goes
/// beside the file it still uses.
#[tokio::test]
async fn test_copy_in_the_trash() {
    // given
    let zeta = "Zeta (USA)";
    let (mut env, _) = library(&[(BETA, "a", "1.rom"), (zeta, "a", "1.rom")]).await;
    import_patch(&mut env, zeta, "1.rom", b'b').await;
    sort(&mut env, &["-r", "JP"]).await;
    let system = env.system().await;
    let directory = env.system_directory(&system).await;
    write_users(&directory.join("1G1R/1.rom"));
    write_users(&directory.join("1.ips"));
    sort(&mut env, &["-o", "US", "-r", "EU"]).await;
    std::fs::remove_file(directory.join("1.ips")).unwrap();
    assert_places(&mut env, &[(BETA, "1.rom"), (zeta, "1.rom")]).await;
    env.set_string("GAME_SUBFOLDERS", "always", system.id).await;
    write_users(&directory.join("Zeta (USA)/1.rom"));

    // when
    sort(&mut env, &["-r", "US"]).await;

    // then
    let expected = [
        "1.ips",
        "1.rom",
        "1G1R/1.rom",
        "Trash/1.flux",
        "Trash/Beta (Europe)/1.rom",
        "Zeta (USA)/1.rom",
    ];
    assert_files(&mut env, &expected).await;
}

/// A link or a file of the user's is where the recipe's folder would go: sorting refuses a
/// recipe whose files are behind a link, so it stays in the trash, and the run goes on.
#[cfg(unix)]
#[tokio::test]
async fn test_recipe_folder_that_is_no_folder() {
    for is_link in [true, false] {
        // given
        let (mut env, directory) = library_in_trash().await;
        store_recipe(&mut env, &directory).await;
        let elsewhere = env.tmp_directory.join("elsewhere");
        std::fs::create_dir(&elsewhere).unwrap();
        let place = directory.join("1");
        match is_link {
            true => std::os::unix::fs::symlink(&elsewhere, &place).unwrap(),
            false => write_users(&place),
        }

        for _ in 0..2 {
            // when
            let output = sort(&mut env, &["-o", "US", "-r", "EU"]).await;

            // then
            for path in ["1.ips", "Trash/1.toml", "Trash/1/a.bin"] {
                assert!(directory.join(path).is_file(), "{path}: {output}");
            }
            assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0);
            let warning = "leaving \"Test System/Trash/1/a.bin\" in Trash";
            assert!(output.contains(warning), "{output}");
        }

        // and when
        std::fs::remove_file(&place).unwrap();
        sort(&mut env, &["-o", "US", "-r", "EU"]).await;

        // then
        let expected = [
            "1.ips",
            "1.rom",
            "1.toml",
            "1/a.bin",
            "1G1R/1.rom",
            "Trash/1.flux",
        ];
        assert_files(&mut env, &expected).await;
    }
}

/// One of the recipe's files is named as a recipe is: the folder that is checked is still
/// the recipe's, so nothing goes behind the link there.
#[cfg(unix)]
#[tokio::test]
async fn test_recipe_file_named_as_a_recipe() {
    // given
    let (mut env, directory) = library_in_trash().await;
    store_recipe(&mut env, &directory).await;
    store_payload(&mut env, &directory, "b.toml").await;
    let elsewhere = env.tmp_directory.join("elsewhere");
    std::fs::create_dir(&elsewhere).unwrap();
    let place = directory.join("1");
    std::os::unix::fs::symlink(&elsewhere, &place).unwrap();

    for _ in 0..2 {
        // when
        let output = sort(&mut env, &["-o", "US", "-r", "EU"]).await;

        // then
        for path in ["Trash/1.toml", "Trash/1/a.bin", "Trash/1/b.toml"] {
            assert!(directory.join(path).is_file(), "{path}: {output}");
        }
        assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0);
    }

    // and when
    std::fs::remove_file(&place).unwrap();
    sort(&mut env, &["-o", "US", "-r", "EU"]).await;

    // then
    let expected = [
        "1.ips",
        "1.rom",
        "1.toml",
        "1/a.bin",
        "1/b.toml",
        "1G1R/1.rom",
        "Trash/1.flux",
    ];
    assert_files(&mut env, &expected).await;
}
