use crate::test_support::{RecordingTerm, TestEnv, rom_hashes, write_zip};

const ROM_OF_A: &[u8] = b"Game A's ROM";
const ROM_OF_B: &[u8] = b"Game B's ROM";

/// Two games that each list a `2.rom`, with bytes of its own. `Game A` has
/// another ROM, so that an archive of its `2.rom` alone is extracted.
async fn two_games() -> (TestEnv, RecordingTerm) {
    let mut env = TestEnv::new().await;
    env.import_games_dat(
        "Test System",
        "20260101",
        &[
            (
                "Game A",
                &[("1.rom", b"Game A's other ROM"), ("2.rom", ROM_OF_A)],
            ),
            ("Game B", &[("2.rom", ROM_OF_B)]),
        ],
    )
    .await;
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    (env, term)
}

/// The one ROM imported is the one of these `bytes`, and its file holds them.
async fn assert_only_imported(env: &mut TestEnv, bytes: &[u8]) {
    let system = env.system().await;
    let romfile = env.single_romfile().await;
    let path = env.romfile_path(&romfile);
    assert_eq!(path, env.system_directory(&system).await.join("2.rom"));
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    let roms = env.roms_with_romfiles(&system).await;
    assert_eq!(roms.len(), 1);
    assert_eq!(roms[0].crc, Some(rom_hashes(bytes).1));
}

fn assert_said_so(term: &RecordingTerm) {
    let output = term.contents();
    assert!(
        output.contains("2.rom\" is already there, not replacing it"),
        "{output}"
    );
}

/// Imports `Game B`'s ROM, then `file`, holding `Game A`'s of the same name,
/// without and with the flags that take a file away.
async fn check(file: &str) {
    for flags in [&[][..], &["-t"], &["-d"]] {
        // given
        let (mut env, term) = two_games().await;
        let loose = env.tmp_directory.join("2.rom");
        std::fs::write(&loose, ROM_OF_B).unwrap();
        env.import_roms(&[&loose]).await;
        assert_only_imported(&mut env, ROM_OF_B).await;
        let path = env.tmp_directory.join(file);
        if file.ends_with(".zip") {
            write_zip(
                &path,
                &[("2.rom", ROM_OF_A)],
                zip::CompressionMethod::Stored,
            );
        } else {
            std::fs::write(&path, ROM_OF_A).unwrap();
        }
        let contents = std::fs::read(&path).unwrap();

        // when
        let mut args = vec!["import-roms"];
        args.extend(flags);
        args.push(path.to_str().unwrap());
        env.run(&args).await.unwrap();

        // then
        assert_only_imported(&mut env, ROM_OF_B).await;
        assert_eq!(std::fs::read(&path).unwrap(), contents, "{flags:?}");
        assert_said_so(&term);
    }
}

#[tokio::test]
async fn loose() {
    check("2.rom").await;
}

#[tokio::test]
async fn extracted() {
    check("Game A.zip").await;
}

#[tokio::test]
async fn both_in_one_archive() {
    // given
    let (mut env, term) = two_games().await;
    let path = env.tmp_directory.join("Both.zip");
    write_zip(
        &path,
        &[("Game B/2.rom", ROM_OF_B), ("Game A/2.rom", ROM_OF_A)],
        zip::CompressionMethod::Stored,
    );

    // when
    env.import_roms(&[&path]).await;

    // then the first one extracted is imported, and the other is not
    assert_only_imported(&mut env, ROM_OF_B).await;
    assert!(path.is_file());
    assert_said_so(&term);
    let output = term.contents();
    assert!(output.contains("Extracted 1 of 2 file(s)"), "{output}");
}

/// Two systems share a folder when their names differ in what is between
/// parentheses only.
#[tokio::test]
async fn of_a_system_in_the_same_folder() {
    // given
    let mut env = TestEnv::new().await;
    for (system, rom) in [("Headered", ROM_OF_A), ("Headerless", ROM_OF_B)] {
        env.import_games_dat(
            &format!("Test System ({system})"),
            "20260101",
            &[("Game", &[("1.rom", rom)])],
        )
        .await;
    }
    let paths = [("a.rom", ROM_OF_A), ("b.rom", ROM_OF_B)].map(|(name, rom)| {
        let path = env.tmp_directory.join(name);
        std::fs::write(&path, rom).unwrap();
        path
    });
    env.import_roms(&[&paths[0]]).await;

    // when
    env.import_roms(&[&paths[1]]).await;

    // then
    let romfile = env.single_romfile().await;
    assert_eq!(romfile.path, "Test System/1.rom");
    assert_eq!(std::fs::read(env.romfile_path(&romfile)).unwrap(), ROM_OF_A);
    assert_eq!(std::fs::read(&paths[1]).unwrap(), ROM_OF_B);
}
