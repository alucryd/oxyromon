use super::*;

#[tokio::test]
async fn test() {
    // given the PSN entry imported, its package and its licence
    let mut env = TestEnv::new().await;
    let staged = psn_setup(&mut env, true).await;
    let package = ps3::package(0x8000);
    let paths: Vec<&std::path::Path> = staged.iter().map(AsRef::as_ref).collect();
    env.import_roms(&paths).await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;

    // when
    env.run(&["convert-roms", "-f", "ORE", "-a"]).await.unwrap();

    // then the two files are one ORE, named after the entry
    let ore = system_directory.join(format!("{PSN_GAME}.ore"));
    let by_rom = romfiles_by_rom(&mut env).await;
    assert_eq!(by_rom[PKG_NAME], ore);
    assert_eq!(by_rom[RAP_NAME], ore);
    // which checks against the DAT
    env.run(&["check-roms", "-a"]).await.unwrap();
    assert_eq!(romfiles_by_rom(&mut env).await[PKG_NAME], ore);

    // and both come back byte for byte, by the names the DAT gives them
    env.run(&["convert-roms", "-f", "ORIGINAL", "-a"])
        .await
        .unwrap();
    let folder = system_directory.join(PSN_GAME);
    assert_eq!(std::fs::read(folder.join(PKG_NAME)).unwrap(), package.bytes);
    assert_eq!(std::fs::read(folder.join(RAP_NAME)).unwrap(), ps3::RAP);
}
