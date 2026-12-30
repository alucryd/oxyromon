use super::*;

const TRACKS: [&str; 2] = ["track01.bin", "track02.bin"];

/// A library whose DAT lists these `games`, of the first of which the files are imported
/// and converted to `format` before those of the second are imported, and its system's
/// directory.
async fn converted_then_loose(games: &[(&str, GdiFiles); 2], format: &str) -> (TestEnv, PathBuf) {
    let mut env = TestEnv::new().await;
    let roms = games.each_ref().map(|(_, files)| {
        let files = files.iter();
        files
            .map(|(name, data)| (&**name, &**data))
            .collect::<Vec<_>>()
    });
    let dat_games = [
        (games[0].0, roms[0].as_slice()),
        (games[1].0, roms[1].as_slice()),
    ];
    env.import_games_dat("Test System", "1", &dat_games).await;
    for (index, (game, files)) in games.iter().enumerate() {
        let folder = env.tmp_directory.join(game);
        std::fs::create_dir(&folder).unwrap();
        for (name, data) in files {
            std::fs::write(folder.join(name), data).unwrap();
        }
        env.run(&["import-roms", "-u", "first", folder.to_str().unwrap()])
            .await
            .unwrap();
        if index == 0 {
            convert_all(&mut env, &[format]).await;
        }
    }
    assert_all_complete(&mut env).await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    (env, system_directory)
}

/// The files of a CD: `tracks`, whose bytes are those of `seed`, and their cue `sheet`.
fn cd(sheet: &str, tracks: &[&str], seed: u8) -> GdiFiles {
    let mut text = String::new();
    let mut files = vec![];
    for (index, track) in tracks.iter().enumerate() {
        text += &format!(
            "FILE \"{track}\" BINARY\n  TRACK {:02} AUDIO\n    INDEX 01 00:00:00\n",
            index + 1
        );
        files.push((
            (*track).to_owned(),
            synthetic_bytes(300 * 2352, seed, index as u8),
        ));
    }
    files.push((sheet.to_owned(), text.into_bytes()));
    files
}

/// Two discs have cue sheets of one name, which the file each is converted to takes: the
/// second is skipped, until `sort-roms` has given the first one's file its own name.
async fn assert_first_disc_kept(format: &str) {
    // given
    let games =
        [("Game A", 1), ("Game B", 2)].map(|(game, seed)| (game, cd("disc.cue", &TRACKS, seed)));
    let (mut env, system_directory) = converted_then_loose(&games, format).await;
    let files = contents(&system_directory);
    let rows = env.rows().await;

    // when
    let output = convert_all(&mut env, &[format]).await;

    // then
    let name = format!("disc.{}", format.to_lowercase());
    assert!(
        output.contains(&format!("{name}\" already exists, skipping")),
        "{output}"
    );
    assert!(contents(&system_directory) == files);
    assert_eq!(env.rows().await, rows);
    assert_all_complete(&mut env).await;

    // when
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();
    convert_all(&mut env, &[format]).await;

    // then
    let extension = format.to_lowercase();
    let is_converted = |path: &&PathBuf| path.extension().unwrap() == extension.as_str();
    let files = contents(&system_directory);
    assert_eq!(
        files.keys().filter(is_converted).count(),
        2,
        "{:?}",
        files.keys()
    );
    assert!(!system_directory.join(TRACKS[0]).exists());
    assert_all_complete(&mut env).await;
}

#[tokio::test]
async fn test_to_chd() {
    assert_first_disc_kept("CHD").await;
}

#[tokio::test]
async fn test_to_ore() {
    assert_first_disc_kept("ORE").await;
}

/// The second track of a disc has the name of another game's loose file.
async fn assert_loose_file_kept(format: &str) {
    // given
    let games = [
        ("Game A", cd("Game A.cue", &TRACKS, 1)),
        ("Game B", cd("Game B.cue", &TRACKS[1..], 2)),
    ];
    let (mut env, _) = converted_then_loose(&games, format).await;

    // when, then
    assert_not_converted(&mut env, "track02.bin\" already exists, skipping").await;
    assert_all_complete(&mut env).await;
}

#[tokio::test]
async fn test_chd_to_original() {
    assert_loose_file_kept("CHD").await;
}

#[tokio::test]
async fn test_ore_to_original() {
    assert_loose_file_kept("ORE").await;
}

/// Two games of one run are converted to files of one name: the first to get there stays.
#[tokio::test]
async fn test_in_one_run() {
    // given
    let iso = synthetic_bytes(64 * 2048, 1, 1);
    let games = [
        ("Game A", vec![("disc.iso".to_owned(), iso)]),
        ("Game B", cd("disc.cue", &TRACKS, 2)),
    ];
    let (mut env, system_directory) = converted_then_loose(&games, "ORIGINAL").await;

    // when
    let output = convert_all(&mut env, &["CHD"]).await;

    // then
    assert!(
        output.contains("disc.chd\" already exists, skipping"),
        "{output}"
    );
    assert!(system_directory.join("disc.chd").is_file());
    let is_iso_left = system_directory.join("disc.iso").is_file();
    let is_cd_left = system_directory.join(TRACKS[0]).is_file();
    assert!(is_iso_left != is_cd_left);
    assert_all_complete(&mut env).await;
}
