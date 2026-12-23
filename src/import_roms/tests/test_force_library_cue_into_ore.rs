use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given a CD's cue sheet imported into one system, and in another listing
    // the same CD, an ORE of its tracks whose cue sheet is not the DAT's
    let dat = "Test System (20200721).dat";
    let mut env = TestEnv::with_dat(dat).await;
    let system = env.system().await;
    let cue_path = env
        .fixture("Test Game (USA, Europe) (Multiple Tracks).cue")
        .await;
    env.import_roms(&[&cue_path]).await;
    let cue_romfile = env.single_romfile().await;
    env.import_dat_replacing(
        dat,
        &[
            ("<name>Test System</name>", "<name>Other System</name>"),
            ("\"Test Game", "\"Other Game"),
        ],
    )
    .await;
    let other_system = find_systems(&mut env.connection)
        .await
        .into_iter()
        .find(|other| other.id != system.id)
        .unwrap();
    let dump_directory = env.tmp_directory.join("dump");
    std::fs::create_dir(&dump_directory).unwrap();
    for track in [
        "Test Game (USA, Europe) (CUE BIN) (Track 01).bin",
        "Test Game (USA, Europe) (CUE BIN) (Track 02).bin",
    ] {
        env.fixture_into(&dump_directory, track).await;
    }
    let dat_cue = std::fs::read_to_string(env.romfile_path(&cue_romfile)).unwrap();
    let dump_cue = dump_directory.join("dump.cue");
    std::fs::write(&dump_cue, format!("REM dumped by hand\r\n{dat_cue}")).unwrap();
    let ore_path = env.tmp_directory.join("dump.ore");
    ore_rs::compress(
        &dump_cue,
        &ore_path,
        &ore_rs::Options::default(),
        &[],
        &mut |_| {},
    )
    .unwrap();
    env.run(&[
        "import-roms",
        "-s",
        "Other System",
        ore_path.to_str().unwrap(),
    ])
    .await
    .unwrap();
    assert_eq!(env.roms_with_romfiles(&other_system).await.len(), 2);

    // when the first system's folder is imported again
    let system_directory = env.system_directory(&system).await;
    env.run(&["import-roms", "-f", system_directory.to_str().unwrap()])
        .await
        .unwrap();

    // then the cue sheet is put in the ORE and stays the first system's file
    let other_roms = env.roms_with_romfiles(&other_system).await;
    assert_eq!(other_roms.len(), 3);
    assert!(
        other_roms
            .iter()
            .all(|rom| rom.romfile_id == other_roms[0].romfile_id)
    );
    assert!(env.romfile_path(&cue_romfile).is_file());
    let roms = env.roms_with_romfiles(&system).await;
    assert_eq!(roms.len(), 1);
    assert_eq!(roms[0].romfile_id, Some(cue_romfile.id));
}
