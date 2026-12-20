use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn separate_import_completes_a_cia_with_a_renamed_missing_content() {
    let mut env = TestEnv::new().await;
    // The TMD calls the content 7926fc67, the DAT calls it 00000000.
    let dat = env.fixture("Test System (20231024) (CIA).dat").await;
    let xml = std::fs::read_to_string(&dat).unwrap().replace(
        "</game>",
        r#"<rom name="tmd.1" size="4660" crc="12345678"/></game>"#,
    );
    std::fs::write(&dat, xml).unwrap();
    env.run(&["import-dats", dat.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;
    let (cia, content) = cia_with_separate_content(&env).await;

    env.import_roms(&[&cia]).await;

    let roms = find_roms_with_romfile_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(roms.len(), 1);
    assert_eq!(roms[0].name, "tmd.2145");
    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(games[0].completion, Completion::Partial as i64);

    // Import the actual member through the loose-file path. Its DAT name
    // still differs from the ID in the CIA's TMD.
    env.import_roms(&[&content]).await;
    let roms = find_roms_with_romfile_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(roms.len(), 2);
    assert_ne!(roms[0].romfile_id, roms[1].romfile_id);
    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(games[0].completion, Completion::Full as i64);

    env.run(&["purge-roms"]).await.unwrap();
    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(games[0].completion, Completion::Full as i64);
}
