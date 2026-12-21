use super::*;
use crate::test_support::chd_sha1;

const CHD: &str = "Test Game (USA, Europe) (Multiple Tracks).chd";

/// [`write_gdi_dat`], with a game named `disk_game` that lists the MAME disk `sha1`, before the
/// others when `disk_first`.
fn write_gdi_and_disk_dat(
    env: &TestEnv,
    version: &str,
    games: &[(&str, u8)],
    disk_game: &str,
    sha1: &str,
    disk_first: bool,
) -> (PathBuf, Vec<SyntheticGdiGame>) {
    let (dat_path, games) = write_gdi_dat(env, version, games);
    let entry = format!(
        "\t<game name=\"{disk_game}\">\n\t\t<description>{disk_game}</description>\n\t\t<disk name=\"cdrom\" sha1=\"{sha1}\" status=\"verified\" />\n\t</game>\n"
    );
    let dat = std::fs::read_to_string(&dat_path).unwrap();
    let dat = if disk_first {
        dat.replacen("\t<game ", &format!("{entry}\t<game "), 1)
    } else {
        dat.replace("</datafile>", &format!("{entry}</datafile>"))
    };
    std::fs::write(&dat_path, dat).unwrap();
    (dat_path, games)
}

/// An environment whose library holds the GDI sets `games` and, for the game `disk_game`, the
/// CHD of a MAME disk; the system's directory and the disk's SHA-1.
async fn gdi_and_disk_library(
    games: &[(&str, u8)],
    disk_game: &str,
    disk_first: bool,
) -> (TestEnv, PathBuf, String) {
    let mut env = TestEnv::new().await;
    let chd_path = env.fixture(CHD).await;
    let sha1 = chd_sha1(&chd_path).await;
    let (dat_path, games) =
        write_gdi_and_disk_dat(&env, "20260101", games, disk_game, &sha1, disk_first);
    env.run(&["import-dats", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    for game in &games {
        env.import_roms(&[&game.folder]).await;
    }
    env.import_roms(&[&chd_path]).await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    assert!(system_directory.join(format!("{disk_game}.chd")).is_file());
    (env, system_directory, sha1)
}

/// The SHA1 of the disk's CHD as a file, not the one its header has, which the DAT lists.
fn chd_file_sha1(env: &TestEnv) -> String {
    rom_hashes(&std::fs::read(env.fixture_source(CHD)).unwrap()).3
}

/// Updates two GDI sets and a disk with a DAT that gives the first set the second's name, the
/// second the disk game's and the disk game the first's.
async fn assert_all_traded(disk_first: bool) {
    // given
    let (mut env, system_directory, sha1) =
        gdi_and_disk_library(&[("Game 1", 11), ("Game 2", 22)], "Game 3", disk_first).await;
    let games = [("Game 2", 11), ("Game 3", 22)];
    let (dat_path, new_games) =
        write_gdi_and_disk_dat(&env, "20260202", &games, "Game 1", &sha1, disk_first);

    // when
    let output = update_dat(&mut env, &dat_path).await;

    // then every file has its new place
    let sets: BTreeMap<String, String> = games
        .iter()
        .zip(&new_games)
        .flat_map(|((game_name, _), game)| gdi_files(game_name, game))
        .collect();
    let mut files = sets.clone();
    files.insert("Game 1.chd".to_owned(), chd_file_sha1(&env));
    assert_eq!(files_on_disk(&system_directory), files);
    let mut files = sets;
    files.insert("Game 1.chd".to_owned(), sha1);
    assert_eq!(files_in_database(&mut env).await, files);
    assert_eq!(env.romfiles().await.len(), files.len());
    assert!(
        completions(&mut env)
            .await
            .values()
            .all(|completion| *completion == Completion::Full as i64)
    );
    assert_taken_places(&output, &system_directory, &[]);
}

#[tokio::test]
async fn test_traded_names_disk_first() {
    assert_all_traded(true).await;
}

#[tokio::test]
async fn test_traded_names_disk_last() {
    assert_all_traded(false).await;
}

#[tokio::test]
async fn test_taken_places() {
    // given a GDI set and a disk, and files the database does not know where an update puts the
    // set's track 1 and the disk's CHD
    let (mut env, system_directory, sha1) =
        gdi_and_disk_library(&[("Game 1", 11)], "Disk 1", false).await;
    let other_track = synthetic_bytes(500, 5, 1);
    let other_chd = synthetic_bytes(500, 5, 2);
    std::fs::create_dir_all(system_directory.join("Game 2")).unwrap();
    std::fs::write(system_directory.join("Game 2/track01.bin"), &other_track).unwrap();
    std::fs::write(system_directory.join("Disk 2.chd"), &other_chd).unwrap();
    let (dat_path, games) =
        write_gdi_and_disk_dat(&env, "20260202", &[("Game 2", 11)], "Disk 2", &sha1, false);

    // when
    let output = update_dat(&mut env, &dat_path).await;

    // then nothing is replaced: the track stays in its folder, the CHD goes to the trash
    let mut set = gdi_files("Game 2", &games[0]);
    let track01 = set.remove("Game 2/track01.bin").unwrap();
    assert_eq!(files_in_database(&mut env).await, set);
    let mut files = set;
    files.insert("Game 1/track01.bin".to_owned(), track01);
    files.insert("Game 2/track01.bin".to_owned(), rom_hashes(&other_track).3);
    files.insert("Disk 2.chd".to_owned(), rom_hashes(&other_chd).3);
    files.insert("Trash/Disk 1.chd".to_owned(), chd_file_sha1(&env));
    assert_eq!(files_on_disk(&system_directory), files);
    assert_taken_places(
        &output,
        &system_directory,
        &[("Game 1/track01.bin", "Game 2/track01.bin")],
    );
}
