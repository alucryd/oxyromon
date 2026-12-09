use super::*;

#[tokio::test]
async fn test() {
    // given the PSN entry imported, its package and its licence, and the
    // system's ORE store on, a game at a time
    let mut env = TestEnv::new().await;
    let staged = psn_setup(&mut env, true).await;
    let paths: Vec<&std::path::Path> = staged.iter().map(AsRef::as_ref).collect();
    env.import_roms(&paths).await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    env.set_bool("ORE_STORE", true, system.id).await;
    env.set_string("ORE_STORE_BATCH", "game", system.id).await;

    // when
    env.run(&["convert-roms", "-f", "ORE", "-a"]).await.unwrap();

    // then the two files are one thin ORE, named after the entry
    let ore = system_directory.join(format!("{PSN_GAME}.ore"));
    let by_rom = romfiles_by_rom(&mut env).await;
    assert_eq!(by_rom[PKG_NAME], ore);
    assert_eq!(by_rom[RAP_NAME], ore);
    assert!(
        ore_rs::Reader::inspect(&ore)
            .unwrap()
            .store_uuid()
            .is_some()
    );
    // which checks against the DAT
    env.run(&["check-roms", "-a"]).await.unwrap();
    assert_eq!(romfiles_by_rom(&mut env).await[PKG_NAME], ore);
}
