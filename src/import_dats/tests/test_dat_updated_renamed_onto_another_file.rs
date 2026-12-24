use super::*;
use crate::test_support::{TestEnv, write_zip};

const ROM_OF_A: &[u8] = b"Game A's ROM";
const ROM_OF_B: &[u8] = b"Game B's ROM";

/// Imports a DAT of two games, their ROMs under these names.
async fn import_dat(env: &mut TestEnv, version: &str, name_of_a: &str, name_of_b: &str) {
    env.import_games_dat(
        "Test System",
        version,
        &[
            ("Game A", &[(name_of_a, ROM_OF_A)]),
            ("Game B", &[(name_of_b, ROM_OF_B)]),
        ],
    )
    .await;
}

/// Two games imported, their ROMs in `a.rom` and `b.rom`, and the system's
/// directory.
async fn library() -> (TestEnv, PathBuf) {
    let mut env = TestEnv::new().await;
    import_dat(&mut env, "20260101", "a.rom", "b.rom").await;
    for (name, bytes) in [("a.rom", ROM_OF_A), ("b.rom", ROM_OF_B)] {
        let path = env.tmp_directory.join(name);
        std::fs::write(&path, bytes).unwrap();
        env.import_roms(&[&path]).await;
    }
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    assert_eq!(env.roms_with_romfiles(&system).await.len(), 2);
    (env, system_directory)
}

#[tokio::test]
async fn unknown_file() {
    // given a file the database does not know at the place a ROM is renamed to
    let (mut env, system_directory) = library().await;
    let place = system_directory.join("new.rom");
    std::fs::write(&place, b"another file").unwrap();

    // when
    import_dat(&mut env, "20260102", "new.rom", "b.rom").await;

    // then it stays, and the ROM's file is kept in the Trash
    assert_eq!(std::fs::read(&place).unwrap(), b"another file");
    assert_eq!(
        std::fs::read(system_directory.join("Trash").join("a.rom")).unwrap(),
        ROM_OF_A
    );
    assert_eq!(
        std::fs::read(system_directory.join("b.rom")).unwrap(),
        ROM_OF_B
    );
}

#[tokio::test]
async fn names_swapped() {
    // given
    let (mut env, system_directory) = library().await;

    // when
    import_dat(&mut env, "20260102", "b.rom", "a.rom").await;

    // then the file moved first finds its place taken, and is kept in the
    // Trash, from where it can be imported now that the other one has moved
    let trash = system_directory.join("Trash");
    assert_eq!(std::fs::read_dir(&trash).unwrap().count(), 1);
    env.run(&["import-roms", "-f", trash.to_str().unwrap()])
        .await
        .unwrap();
    assert_eq!(
        std::fs::read(system_directory.join("b.rom")).unwrap(),
        ROM_OF_A
    );
    assert_eq!(
        std::fs::read(system_directory.join("a.rom")).unwrap(),
        ROM_OF_B
    );
    let system = env.system().await;
    assert_eq!(env.roms_with_romfiles(&system).await.len(), 2);
}

#[tokio::test]
async fn archive_no_longer_of_a_whole_game() {
    // given a game's archive, and files the database does not know at the
    // places its ROMs are extracted to once its game has one more
    let mut env = TestEnv::new().await;
    env.import_games_dat(
        "Test System",
        "20260101",
        &[("Game A", &[("a.rom", ROM_OF_A), ("b.rom", ROM_OF_B)])],
    )
    .await;
    let path = env.tmp_directory.join("Game A.zip");
    write_zip(
        &path,
        &[("a.rom", ROM_OF_A), ("b.rom", ROM_OF_B)],
        zip::CompressionMethod::Stored,
    );
    env.import_roms(&[&path]).await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    assert!(system_directory.join("Game A.zip").is_file());
    let places = ["new a.rom", "new b.rom"].map(|name| system_directory.join(name));
    for place in &places {
        std::fs::write(place, b"another file").unwrap();
    }

    // when
    env.import_games_dat(
        "Test System",
        "20260102",
        &[(
            "Game A",
            &[
                ("new a.rom", ROM_OF_A),
                ("new b.rom", ROM_OF_B),
                ("new c.rom", b"Game A's third ROM"),
            ],
        )],
    )
    .await;

    // then nothing is extracted, and the archive is kept in the Trash
    for place in &places {
        assert_eq!(std::fs::read(place).unwrap(), b"another file");
    }
    let romfile = env.single_romfile().await;
    assert_eq!(
        env.romfile_path(&romfile),
        system_directory.join("Trash").join("Game A.zip")
    );
    assert!(env.romfile_path(&romfile).is_file());
}

#[tokio::test]
async fn archive_with_one_place_taken() {
    // given a game's archive, and a file the database does not know at the
    // place one of its ROMs is extracted to once its game has one more
    let mut env = TestEnv::new().await;
    env.import_games_dat(
        "Test System",
        "20260101",
        &[("Game A", &[("a.rom", ROM_OF_A), ("b.rom", ROM_OF_B)])],
    )
    .await;
    let path = env.tmp_directory.join("Game A.zip");
    write_zip(
        &path,
        &[("a.rom", ROM_OF_A), ("b.rom", ROM_OF_B)],
        zip::CompressionMethod::Stored,
    );
    env.import_roms(&[&path]).await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let place = system_directory.join("new b.rom");
    std::fs::write(&place, b"another file").unwrap();

    // when
    env.import_games_dat(
        "Test System",
        "20260102",
        &[(
            "Game A",
            &[
                ("new a.rom", ROM_OF_A),
                ("new b.rom", ROM_OF_B),
                ("new c.rom", b"Game A's third ROM"),
            ],
        )],
    )
    .await;

    // then the other ROM is imported, and the archive, which alone holds the
    // refused one, is kept in the Trash with a row of its own
    assert_eq!(std::fs::read(&place).unwrap(), b"another file");
    assert_eq!(
        std::fs::read(system_directory.join("new a.rom")).unwrap(),
        ROM_OF_A
    );
    let mut paths: Vec<PathBuf> = Vec::new();
    for romfile in env.romfiles().await {
        paths.push(env.romfile_path(&romfile));
    }
    paths.sort();
    assert_eq!(
        paths,
        [
            system_directory.join("Trash").join("Game A.zip"),
            system_directory.join("new a.rom"),
        ]
    );
    assert!(paths.iter().all(|path| path.is_file()));
}
