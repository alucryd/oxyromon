use super::*;

#[tokio::test]
async fn test() {
    // given the entry's package alone: the DAT lists no licence for it,
    // as most DLC entries go, and the entry is complete on the package
    let mut env = TestEnv::new().await;
    let staged = psn_setup(&mut env, false).await;
    let package = ps3::package(0x8000);
    env.import_roms(&[&staged[0]]).await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;

    // when
    env.run(&["convert-roms", "-f", "ORE", "-a"]).await.unwrap();

    // then the package converted on its own, one file one ORE
    let ore = system_directory.join(format!("{PSN_GAME}.ore"));
    assert_eq!(romfiles_by_rom(&mut env).await[PKG_NAME], ore);
    // which checks against the DAT
    env.run(&["check-roms", "-a"]).await.unwrap();

    // and it comes back byte for byte, loose, under its DAT name
    env.run(&["convert-roms", "-f", "ORIGINAL", "-a"])
        .await
        .unwrap();
    assert_eq!(
        std::fs::read(system_directory.join(PKG_NAME)).unwrap(),
        package.bytes
    );
}
