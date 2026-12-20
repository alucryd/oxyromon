use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn no_check_still_preserves_the_cia_when_a_dat_name_conflicts_with_the_ticket() {
    let mut env = TestEnv::new().await;
    let dat = env.fixture("Test System (20231024) (CIA).dat").await;
    let xml = std::fs::read_to_string(&dat)
        .unwrap()
        .replace(r#"name="00000000""#, r#"name="cetk""#);
    std::fs::write(&dat, xml).unwrap();
    env.run(&["import-dats", dat.to_str().unwrap()])
        .await
        .unwrap();
    let cia = env.fixture("Test Game (USA, Europe).cia").await;
    let original = std::fs::read(&cia).unwrap();
    env.import_roms(&[&cia]).await;
    let system = env.system().await;
    let directory = env.system_directory(&system).await;
    let source = directory.join("Test Game (USA, Europe).cia");
    assert!(source.is_file());

    let error = env
        .run(&["convert-roms", "-f", "ORE", "-a", "--no-check"])
        .await
        .unwrap_err();
    assert!(
        format!("{error:#}").contains("duplicate title filename"),
        "{error:#}"
    );
    assert!(std::fs::read(&source).unwrap() == original);
    assert!(!source.with_extension("ore").exists());
    let files = find_romfiles(&mut env.connection).await;
    assert_eq!(files.len(), 1);
    assert_eq!(env.rom_directory.join(&files[0].path), source);
}
