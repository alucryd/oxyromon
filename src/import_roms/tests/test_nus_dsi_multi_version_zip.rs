use super::*;
use crate::test_support::{RecordingTerm, TestEnv, snapshot};

#[tokio::test]
async fn test() {
    // given a DSi title whose entry lists two versions, each with a TMD laid
    // out as the Wii's, zipped whole; the ZIP's bytes read as a Wii U TMD
    // listing one content the DAT does not
    let mut env = TestEnv::new().await;
    env.import_dats(&["Test System (20261129) (CDN DSi).dat"])
        .await;
    let system = env.system().await;
    let archive = env.fixture("Test Game (USA) (DSiWare).zip").await;
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when
    env.run(&["import-roms", archive.to_str().unwrap()])
        .await
        .unwrap();

    // then every ROM is in the one ZIP, the title is complete as the DAT
    // lists it, and nothing warns
    let romfile = env.single_romfile().await;
    let system_directory = env.system_directory(&system).await;
    let rom_directory = get_rom_directory(&mut env.connection).await;
    assert_eq!(
        Path::new(&romfile.path),
        system_directory
            .join("Test Game (USA) (DSiWare).zip")
            .strip_prefix(&rom_directory)
            .unwrap()
    );
    assert!(rom_directory.join(&romfile.path).is_file());
    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    let roms = find_roms_by_game_id_no_parents(&mut env.connection, games[0].id).await;
    assert_eq!(roms.len(), 4);
    assert!(roms.iter().all(|rom| rom.romfile_id == Some(romfile.id)));
    assert_eq!(games[0].completion, Completion::Full as i64);
    // the recording holds what import printed, so a warning would show
    assert!(
        term.contents().contains("Matches \"tmd.512\""),
        "{}",
        term.contents()
    );
    assert!(!term.contents().contains('⚠'), "{}", term.contents());

    // and computing its completion again changes no file
    let files = snapshot(&env.rom_directory);
    compute_system_completion(&mut env.connection, &env.progress_bar, &system)
        .await
        .unwrap();
    assert_eq!(snapshot(&env.rom_directory), files);
    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(games[0].completion, Completion::Full as i64);
    assert!(!term.contents().contains('⚠'), "{}", term.contents());
}
