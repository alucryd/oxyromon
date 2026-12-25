use super::*;
use crate::test_support::synthetic_bytes;

const TRACKS: [&str; 3] = ["Game A (1).bin", "Game A (2).bin", "Game A (3).bin"];

async fn assert_skipped(env: &mut TestEnv, flags: &[&str], tracks: usize, roms: usize) {
    let warning =
        format!("\"Sega - Dreamcast/Game A.chd\" holds {tracks} tracks for {roms} ROMs, skipping");
    assert_skipped_in(env, "ORIGINAL", flags, &warning).await;
}

/// The CHD's third track is no ROM's.
async fn assert_more_tracks_skipped(flags: &[&str]) {
    let mut env = TestEnv::with_games_in_chds(&[
        ("Game A.cue", false),
        (TRACKS[0], true),
        (TRACKS[1], true),
        (TRACKS[2], true),
    ])
    .await;
    let system = env.system().await;
    let roms = env.roms_with_romfiles(&system).await;
    let rom = roms.iter().find(|rom| rom.name == TRACKS[2]).unwrap();
    update_rom_romfile(&mut env.connection, rom.id, None).await;

    assert_skipped(&mut env, flags, 3, 2).await;
}

/// The third ROM is linked to a CHD that does not hold it.
async fn assert_fewer_tracks_skipped(flags: &[&str]) {
    let mut env = TestEnv::with_games_in_chds(&[
        ("Game A.cue", false),
        (TRACKS[0], true),
        (TRACKS[1], true),
        (TRACKS[2], false),
    ])
    .await;
    let system = env.system().await;
    let roms = env.roms_with_romfiles(&system).await;
    let [first, third] =
        [TRACKS[0], TRACKS[2]].map(|name| roms.iter().find(|rom| rom.name == name).unwrap());
    update_rom_romfile(&mut env.connection, third.id, first.romfile_id).await;
    delete_romfile_by_id(&mut env.connection, third.romfile_id.unwrap()).await;
    std::fs::remove_file(env.system_directory(&system).await.join(TRACKS[2])).unwrap();

    assert_skipped(&mut env, flags, 2, 3).await;
}

/// The DAT lists the whole disc as one BIN, which a CHD splits into its tracks.
async fn assert_whole_disc_skipped(flags: &[&str]) {
    let mut env = TestEnv::new().await;
    let staging = env.tmp_directory.join("staging");
    std::fs::create_dir(&staging).unwrap();
    let sheet = |name: &str, starts: &[&str]| {
        let mut sheet = format!("FILE \"{name}\" BINARY\n");
        for (index, start) in starts.iter().enumerate() {
            let number = index + 1;
            sheet += &format!("  TRACK {number:02} MODE1/2352\n    INDEX 01 {start}\n");
        }
        sheet.into_bytes()
    };
    let game_a = [
        (
            "Game A.cue",
            sheet("Game A.bin", &["00:00:00", "00:01:00", "00:02:00"]),
        ),
        ("Game A.bin", synthetic_bytes(3 * 75 * 2352, b'A', 0)),
    ];
    let game_b = [
        ("Game B.cue", sheet("Game B.bin", &["00:00:00"])),
        ("Game B.bin", synthetic_bytes(75 * 2352, b'B', 0)),
    ];
    for (name, data) in game_a.iter().chain(&game_b) {
        std::fs::write(staging.join(name), data).unwrap();
    }
    let [game_a, game_b] =
        [&game_a, &game_b].map(|roms| roms.each_ref().map(|(n, d)| (*n, &d[..])));
    env.import_games_dat(
        "Sega - Dreamcast",
        "1",
        &[("Game A", &game_a), ("Game B", &game_b)],
    )
    .await;
    env.import_roms(&[&staging]).await;
    env.run(&["convert-roms", "-f", "CHD", "-a"]).await.unwrap();

    assert_skipped(&mut env, flags, 3, 1).await;
}

#[tokio::test]
async fn test_more_tracks() {
    assert_more_tracks_skipped(&[]).await;
}

#[tokio::test]
async fn test_more_tracks_no_check() {
    assert_more_tracks_skipped(&["--no-check"]).await;
}

#[tokio::test]
async fn test_fewer_tracks() {
    assert_fewer_tracks_skipped(&[]).await;
}

#[tokio::test]
async fn test_fewer_tracks_no_check() {
    assert_fewer_tracks_skipped(&["--no-check"]).await;
}

#[tokio::test]
async fn test_whole_disc_in_one_bin() {
    assert_whole_disc_skipped(&[]).await;
}

#[tokio::test]
async fn test_whole_disc_in_one_bin_no_check() {
    assert_whole_disc_skipped(&["--no-check"]).await;
}
