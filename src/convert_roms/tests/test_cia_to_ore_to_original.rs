use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given a 3DS title's CIA, its ROMs the CDN's files it holds
    let mut env = TestEnv::with_dat("Test System (20231024) (CIA).dat").await;

    let cia = env.fixture("Test Game (USA, Europe).cia").await;
    env.run(&["import-roms", cia.to_str().unwrap()])
        .await
        .unwrap();

    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let cia = system_directory.join("Test Game (USA, Europe).cia");
    assert!(cia.is_file());

    // when
    let matches = subcommand().get_matches_from(["convert-roms", "-f", "ORE", "-a"]);
    main(&mut env.connection, &matches, &env.progress_bar)
        .await
        .unwrap();

    // then the CIA becomes one ORE beside it, of its CDN folder, and the
    // system's folder, its only other, stays
    assert!(!cia.exists());
    assert!(system_directory.is_dir());
    let ore = system_directory.join("Test Game (USA, Europe).ore");
    let romfiles = find_romfiles(&mut env.connection).await;
    assert_eq!(romfiles.len(), 1);
    assert_eq!(
        romfiles[0].path,
        ore.strip_prefix(&env.rom_directory)
            .unwrap()
            .to_str()
            .unwrap()
    );
    let roms = find_roms_with_romfile_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(roms.len(), 2);
    assert!(
        roms.iter()
            .all(|rom| rom.romfile_id == Some(romfiles[0].id))
    );

    // when
    let matches = subcommand().get_matches_from(["convert-roms", "-f", "ORIGINAL", "-a"]);
    main(&mut env.connection, &matches, &env.progress_bar)
        .await
        .unwrap();

    // then its CDN folder comes back, a romfile a ROM, as its DAT names them
    assert!(!ore.exists());
    let roms = find_roms_with_romfile_by_system_id(&mut env.connection, system.id).await;
    let romfiles = find_romfiles(&mut env.connection).await;
    assert_eq!(romfiles.len(), 2);
    let game_directory = system_directory.join("Test Game (USA, Europe)");
    for rom in &roms {
        let romfile = romfiles
            .iter()
            .find(|romfile| Some(romfile.id) == rom.romfile_id)
            .unwrap();
        assert_eq!(
            env.rom_directory.join(&romfile.path),
            game_directory.join(&rom.name)
        );
    }
    let matches = crate::check_roms::subcommand().get_matches_from(["check-roms", "-a"]);
    crate::check_roms::main(&mut env.connection, &matches, &env.progress_bar)
        .await
        .unwrap();
    assert_eq!(find_romfiles(&mut env.connection).await.len(), 2);
}
