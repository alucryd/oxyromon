use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn obsolete_content_of_the_same_size_cannot_complete_a_renamed_title() {
    let mut env = TestEnv::new().await;
    let (cia, content) = cia_with_separate_content(&env).await;

    // The obsolete file has the same length but a different hash. Neither
    // DAT name matches the ID in the newest TMD.
    let mut bytes = std::fs::read(&content).unwrap();
    bytes[0] ^= 1;
    let old = env.tmp_directory.join("00000001");
    std::fs::write(&old, &bytes).unwrap();
    let dat = env.fixture("Test System (20231024) (CIA).dat").await;
    let xml = std::fs::read_to_string(&dat).unwrap().replace(
        "</game>",
        &format!(
            r#"<rom name="tmd.1" size="4660" crc="12345678"/>
            <rom name="00000001" size="{}" crc="{:08x}"/></game>"#,
            bytes.len(),
            crc32fast::hash(&bytes),
        ),
    );
    std::fs::write(&dat, xml).unwrap();
    env.run(&["import-dats", dat.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;
    env.import_roms(&[&cia, &old]).await;

    let roms = find_roms_with_romfile_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(roms.len(), 2);
    assert!(roms.iter().any(|rom| rom.name == "00000001"));
    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(games[0].completion, Completion::Partial as i64);

    env.import_roms(&[&content]).await;
    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(games[0].completion, Completion::Full as i64);
}
