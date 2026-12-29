use super::*;

const ALPHA: &str = "Alpha (USA)";
const BETA: &str = "Beta (Europe)";

/// Sorts `Alpha` to `1G1R` and `Beta` to `Trash`, twice, and checks that `Alpha`
/// stays, with a warning each time, and that `Beta` moves all the same.
async fn assert_alpha_stays(env: &mut TestEnv, term: &RecordingTerm) {
    for _ in 0..2 {
        env.run(&["sort-roms", "-a", "-y", "-o", "US"])
            .await
            .unwrap();
        assert_places(env, &[(ALPHA, "1.rom"), (BETA, "Trash/1.rom")]).await;
    }
    let output = term.contents();
    assert_eq!(
        output
            .matches("1G1R/1.rom\" is already taken, leaving \"Test System/1.rom\" where it is")
            .count(),
        2,
        "{output}"
    );
}

/// `Alpha` and `Beta`, which `sort-roms -o US` moves to `1G1R` and `Trash`, and
/// the place `Alpha` goes to.
async fn two_games() -> (TestEnv, RecordingTerm, PathBuf) {
    let (mut env, term) = library(&[(ALPHA, "a", "1.rom"), (BETA, "b", "Old/1.rom")]).await;
    let system = env.system().await;
    let directory = env.system_directory(&system).await.join("1G1R");
    std::fs::create_dir(&directory).unwrap();
    (env, term, directory.join("1.rom"))
}

#[tokio::test]
async fn test_unknown_file() {
    // given a file the database does not know, of the same size
    let (mut env, term, place) = two_games().await;
    std::fs::write(&place, b"c").unwrap();

    // when, then
    assert_alpha_stays(&mut env, &term).await;
    assert_eq!(std::fs::read(&place).unwrap(), b"c");
}

/// Nothing tells whether it is the same file, and the rest is sorted.
#[cfg(unix)]
#[tokio::test]
async fn test_unreadable_file() {
    use std::os::unix::fs::PermissionsExt;

    // given
    let (mut env, term, place) = two_games().await;
    std::fs::write(&place, b"c").unwrap();
    std::fs::set_permissions(&place, PermissionsExt::from_mode(0o000)).unwrap();

    // when, then
    assert_alpha_stays(&mut env, &term).await;
    assert!(place.is_file());
}

#[tokio::test]
async fn test_directory() {
    // given
    let (mut env, term, place) = two_games().await;
    std::fs::create_dir(&place).unwrap();

    // when, then
    assert_alpha_stays(&mut env, &term).await;
    assert!(place.is_dir());
}

#[tokio::test]
async fn test_same_bytes() {
    // given the file itself, as a run cut short while it copied it leaves it
    let (mut env, term, place) = two_games().await;
    std::fs::write(&place, b"a").unwrap();

    // when
    env.run(&["sort-roms", "-a", "-y", "-o", "US"])
        .await
        .unwrap();

    // then
    assert_places(&mut env, &[(ALPHA, "1G1R/1.rom"), (BETA, "Trash/1.rom")]).await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    assert!(!system_directory.join("1.rom").exists());
    let output = term.contents();
    assert!(!output.contains("already taken"), "{output}");
}

/// The database knows the file there, which stays.
#[tokio::test]
async fn test_known_file() {
    // given
    let gamma = "Gamma (Japan)";
    let (mut env, term) = library(&[
        (ALPHA, "a", "1.rom"),
        (gamma, "g", "1G1R/1.rom"),
        (BETA, "b", "Old/1.rom"),
    ])
    .await;

    // when, twice
    for _ in 0..2 {
        env.run(&["sort-roms", "-a", "-y", "-o", "US", "JP"])
            .await
            .unwrap();

        // then
        assert_places(
            &mut env,
            &[
                (ALPHA, "1.rom"),
                (gamma, "1G1R/1.rom"),
                (BETA, "Trash/1.rom"),
            ],
        )
        .await;
    }
    let output = term.contents();
    assert!(
        output.contains("1G1R/1.rom\" is already taken, leaving"),
        "{output}"
    );
}

#[tokio::test]
async fn test_known_file_that_is_gone() {
    // given
    let (mut env, term) = library(&[(ALPHA, "a", "1.rom"), (BETA, "b", "1G1R/1.rom")]).await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    std::fs::remove_file(system_directory.join("1G1R/1.rom")).unwrap();
    let paths = async |env: &mut TestEnv| -> Vec<String> {
        let romfiles = env.romfiles().await;
        romfiles.into_iter().map(|romfile| romfile.path).collect()
    };
    let before = paths(&mut env).await;

    // when
    env.run(&["sort-roms", "-a", "-y", "-o", "US", "EU"])
        .await
        .unwrap();

    // then
    assert_eq!(std::fs::read(system_directory.join("1.rom")).unwrap(), b"a");
    assert_eq!(paths(&mut env).await, before);
    let output = term.contents();
    assert!(output.contains("is already taken, leaving"), "{output}");
}

#[tokio::test]
async fn test_missing_file() {
    // given a file to move that is gone, and another at its new place
    let (mut env, _, place) = two_games().await;
    std::fs::write(&place, b"c").unwrap();
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    std::fs::remove_file(system_directory.join("1.rom")).unwrap();

    // when
    let error = env
        .run(&["sort-roms", "-a", "-y", "-o", "US"])
        .await
        .unwrap_err();

    // then the run says that it is gone
    assert!(format!("{error:#}").contains("No such file"), "{error:#}");
    assert_eq!(std::fs::read(&place).unwrap(), b"c");
}

/// Sorts to `1G1R` the game of a system that shares its folder with another, whose
/// game has a file of this name there.
async fn sort_beside_another_system(other: &[u8]) -> (TestEnv, Vec<String>) {
    let mut env = TestEnv::new().await;
    for (system, game, bytes) in [
        ("Test System (Headered)", "Other (USA)", other),
        ("Test System (Headerless)", ALPHA, b"a"),
    ] {
        env.import_games_dat(system, "20260101", &[(game, &[("1.rom", bytes)])])
            .await;
        let path = env.tmp_directory.join("1.rom");
        std::fs::write(&path, bytes).unwrap();
        env.run(&["import-roms", "-s", system, path.to_str().unwrap()])
            .await
            .unwrap();
        env.run(&["sort-roms", "-s", system, "-y", "-o", "US"])
            .await
            .unwrap();
    }
    let paths = env.romfiles().await.into_iter().map(|r| r.path).collect();
    (env, paths)
}

#[tokio::test]
async fn test_another_systems_file() {
    let (env, paths) = sort_beside_another_system(b"o").await;
    assert_eq!(paths, ["Test System/1.rom", "Test System/1G1R/1.rom"]);
    for (path, bytes) in paths.iter().zip([b"a", b"o"]) {
        assert_eq!(std::fs::read(env.rom_directory.join(path)).unwrap(), bytes);
    }
}

/// Where the files of all the games are, whatever their system.
async fn linked_paths(env: &mut TestEnv) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT romfiles.path FROM roms JOIN romfiles ON romfiles.id = roms.romfile_id",
    )
    .fetch_all(&mut *env.connection)
    .await
    .unwrap()
}

/// The systems share the file, and sorting one never takes it from the other.
#[tokio::test]
async fn test_another_systems_file_with_the_same_bytes() {
    // given, when
    let (mut env, paths) = sort_beside_another_system(b"a").await;

    // then
    assert_eq!(paths, ["Test System/1.rom", "Test System/1G1R/1.rom"]);
    assert_eq!(linked_paths(&mut env).await, ["Test System/1G1R/1.rom"; 2]);

    // and when only the other system's game is kept, then it has its file after a purge
    for args in [
        &[
            "sort-roms",
            "-s",
            "Test System (Headerless)",
            "-y",
            "-r",
            "JP",
        ][..],
        &["purge-roms", "-t", "-y"],
    ] {
        env.run(args).await.unwrap();
    }
    assert_eq!(linked_paths(&mut env).await, ["Test System/1G1R/1.rom"; 2]);
    assert!(env.rom_directory.join("Test System/1G1R/1.rom").is_file());

    // and when both games are to leave `1G1R`, then they do
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();
    assert_eq!(linked_paths(&mut env).await, ["Test System/1.rom"; 2]);
    assert!(env.rom_directory.join("Test System/1.rom").is_file());
}

#[cfg(unix)]
#[tokio::test]
async fn test_symlink_to_another_file() {
    // given
    let (mut env, term, place) = two_games().await;
    let target = env.tmp_directory.join("target");
    std::fs::write(&target, b"c").unwrap();
    std::os::unix::fs::symlink(&target, &place).unwrap();

    // when, then
    assert_alpha_stays(&mut env, &term).await;
    assert_eq!(std::fs::read_link(&place).unwrap(), target);
}

#[cfg(unix)]
#[tokio::test]
async fn test_symlink_to_the_file() {
    // given
    let (mut env, _, place) = two_games().await;
    std::os::unix::fs::symlink("../1.rom", &place).unwrap();

    // when
    env.run(&["sort-roms", "-a", "-y", "-o", "US"])
        .await
        .unwrap();

    // then the file replaces it
    assert_places(&mut env, &[(ALPHA, "1G1R/1.rom"), (BETA, "Trash/1.rom")]).await;
    assert!(!place.is_symlink());
}

/// A link that leads nowhere is moved like any other file.
#[cfg(unix)]
#[tokio::test]
async fn test_broken_symlink_onto_another_file() {
    // given
    let (mut env, term, place) = two_games().await;
    std::fs::write(&place, b"c").unwrap();
    let system = env.system().await;
    let path = env.system_directory(&system).await.join("1.rom");
    std::fs::remove_file(&path).unwrap();
    std::os::unix::fs::symlink("gone", &path).unwrap();

    // when
    env.run(&["sort-roms", "-a", "-y", "-o", "US"])
        .await
        .unwrap();

    // then
    assert!(path.is_symlink());
    assert_eq!(std::fs::read(&place).unwrap(), b"c");
    let output = term.contents();
    assert!(output.contains("is already taken, leaving"), "{output}");
}
