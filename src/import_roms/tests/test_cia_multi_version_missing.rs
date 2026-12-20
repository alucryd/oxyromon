use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn missing_content_with_a_different_dat_name_keeps_the_title_partial() {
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
    let cia = env.fixture("Test Game (USA, Europe).cia").await;
    // Leave the TMD intact but clear content zero in the CIA presence bitmap.
    let mut bytes = std::fs::read(&cia).unwrap();
    bytes[0x20] &= !0x80;
    std::fs::write(&cia, bytes).unwrap();

    env.import_roms(&[&cia]).await;

    let roms = find_roms_with_romfile_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(roms.len(), 1);
    assert_eq!(roms[0].name, "tmd.2145");
    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(games[0].completion, Completion::Partial as i64);
}
