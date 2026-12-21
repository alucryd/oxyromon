use super::*;
use crate::test_support::{HD_DAT, LD_DAT, RecordingTerm, TestEnv, logiqx_dat, rom_entry};

#[tokio::test]
async fn test_iso() {
    // given a game of two ISOs, one loose under the game's name, the other in a CHD that
    // sort-roms gave that name too, and a game after it
    let mut env = TestEnv::new().await;
    let staging = env.tmp_directory.join("staging");
    std::fs::create_dir_all(&staging).unwrap();
    let images = [
        ("Dr. Images.iso", "Test Game (USA, Europe) (Disc 1).iso"),
        (
            "Dr. Images (Bonus).iso",
            "Test Game (USA, Europe) (Disc 2).iso",
        ),
        ("Z Disc.iso", "Test Game (USA).iso"),
    ]
    .map(|(name, fixture)| (name, std::fs::read(env.fixture_source(fixture)).unwrap()));
    let roms = images
        .each_ref()
        .map(|(name, data)| (*name, data.as_slice()));
    let dat_path = staging.join("Test System.dat");
    std::fs::write(
        &dat_path,
        logiqx_dat(
            "Test System",
            &[("Dr. Images", &roms[..2]), ("Z Disc", &roms[2..])],
        ),
    )
    .unwrap();
    env.run(&["import-dats", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    for (name, data) in &images {
        let path = staging.join(name);
        std::fs::write(&path, data).unwrap();
        env.import_roms(&[&path]).await;
    }
    env.run(&["convert-roms", "-f", "CHD", "-a"]).await.unwrap();
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    assert_eq!(
        dir_entry_names(&system_directory),
        ["Dr. Images.chd", "Dr. Images.iso", "Z Disc.chd"]
            .map(str::to_owned)
            .into()
    );

    // when, then the first game is skipped and the second extracted
    assert_not_extracted_over(&mut env, "Dr. Images", "Dr. Images.iso").await;
    assert!(system_directory.join("Z Disc.iso").is_file());
}

#[tokio::test]
async fn test_rdsk() {
    // given a hard disk's CHD, a stray file where it would be extracted
    let mut env = TestEnv::with_dat(HD_DAT).await;
    let chd_path = env.fixture("Test Game (USA, Europe) (RDSK).chd").await;
    env.import_roms(&[&chd_path]).await;
    let name = "Test Game (USA, Europe) (RDSK).rdsk";
    write_stray(&mut env, name).await;

    // when, then
    assert_not_extracted_over(&mut env, "Test Game (USA, Europe) (RDSK)", name).await;
}

#[tokio::test]
async fn test_riff() {
    // given a LaserDisc's CHD, a stray file where it would be extracted
    let mut env = TestEnv::with_dat(LD_DAT).await;
    let chd_path = env.tmp_directory.join("Test Game (USA, Europe) (LD).chd");
    chd_rs::create_ld(
        &env.fixture_source("Test Game (USA, Europe) (LD).riff"),
        &chd_path,
        None,
        [u32::from_be_bytes(*b"avhu"), 0, 0, 0],
        None,
        &mut |_| {},
    )
    .unwrap();
    env.import_roms(&[&chd_path]).await;
    let name = "Test Game (USA, Europe) (LD).riff";
    write_stray(&mut env, name).await;

    // when, then
    assert_not_extracted_over(&mut env, "Test Game (USA, Europe) (LD)", name).await;
}

#[tokio::test]
async fn test_single_track() {
    // given a CD of one track in a CHD, and beside its sheet a loose ROM named after the game
    let mut env = TestEnv::new().await;
    let name = "Test Game (USA, Europe) (CUE BIN).bin";
    let dat =
        std::fs::read_to_string(env.fixture_source("Test System (20240229) (Single Track).dat"))
            .unwrap();
    let dat_path = env.tmp_directory.join("Test System.dat");
    std::fs::write(
        &dat_path,
        dat.replace("</game>", &format!("{}</game>", rom_entry(name, b"extra"))),
    )
    .unwrap();
    env.run(&["import-dats", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let chd_path = env
        .fixture("Test Game (USA, Europe) (Single Track).chd")
        .await;
    let cue_path = env
        .fixture("Test Game (USA, Europe) (Single Track).cue")
        .await;
    let extra_path = env.tmp_directory.join("extra.bin");
    std::fs::write(&extra_path, b"extra").unwrap();
    env.import_roms(&[&chd_path, &cue_path, &extra_path]).await;
    assert_eq!(env.romfiles().await.len(), 3);

    // when, then
    assert_not_extracted_over(&mut env, "Test Game (USA, Europe) (CUE BIN)", name).await;
}

async fn write_stray(env: &mut TestEnv, name: &str) {
    let system = env.system().await;
    let path = env.system_directory(&system).await.join(name);
    std::fs::write(path, b"stray").unwrap();
}

/// Converts to ORIGINAL a library where the file `name` is in the way of the CHD of `game`,
/// and checks the game's files and rows are left as they were.
async fn assert_not_extracted_over(env: &mut TestEnv, game: &str, name: &str) {
    let system = env.system().await;
    let path = env.system_directory(&system).await.join(name);
    let content = std::fs::read(&path).unwrap();
    let before = game_state(env, &system, game).await;
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    env.run(&["convert-roms", "-f", "ORIGINAL", "-a"])
        .await
        .unwrap();

    let output = term.contents();
    assert!(
        output.contains(&format!("{name}\" already exists, skipping")),
        "{output}"
    );
    assert_eq!(game_state(env, &system, game).await, before);
    assert_eq!(std::fs::read(&path).unwrap(), content);
}
