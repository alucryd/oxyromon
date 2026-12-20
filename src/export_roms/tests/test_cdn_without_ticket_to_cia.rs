use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given a 3DS title's CDN folder without its ticket, as its DAT lists it
    let mut env = TestEnv::with_dat("Test System (20231024) (CIA).dat").await;
    let cia = env.fixture("Test Game (USA, Europe).cia").await;
    let original = std::fs::read(&cia).unwrap();
    env.run(&["import-roms", cia.to_str().unwrap()])
        .await
        .unwrap();
    env.run(&["convert-roms", "-f", "ORE", "-a"]).await.unwrap();
    env.run(&["convert-roms", "-f", "ORIGINAL", "-a"])
        .await
        .unwrap();
    let system = env.system().await;
    let folder = env
        .system_directory(&system)
        .await
        .join("Test Game (USA, Europe)");
    let _ = std::fs::remove_file(folder.join("cetk"));
    let data_directory = env.tmp_directory.join("data");
    std::fs::create_dir(&data_directory).unwrap();
    crate::config::TEST_DATA_DIRECTORY.set(Some(data_directory.clone()));
    let destination_directory = env.tmp_directory.join("destination");
    create_directory(&env.progress_bar, &destination_directory, true)
        .await
        .unwrap();
    let output = destination_directory.join("Test Game (USA, Europe).cia");
    let export = [
        "export-roms",
        "-s",
        &system.name,
        "-f",
        "CIA",
        "-d",
        destination_directory.to_str().unwrap(),
    ];

    // when exported with no title key imported
    env.run(&export).await.unwrap();

    // then it is skipped
    assert!(!output.exists());

    // when the console's title keys and certificates are imported, the
    // title's from its real ticket, the XS certificate inside a database
    let ticket = &original[0x2A40..0x2A40 + 0x350];
    let mut enc_title_keys = vec![0u8; 16 + 32];
    enc_title_keys[0] = 1;
    enc_title_keys[16..20].copy_from_slice(&(ticket[0x1F1] as u32).to_le_bytes());
    enc_title_keys[24..32].copy_from_slice(&ticket[0x1DC..0x1E4]);
    enc_title_keys[32..48].copy_from_slice(&ticket[0x1BF..0x1CF]);
    let certs_db = [
        &[0xAA; 0x123][..],
        &original[0x2440..0x2740],
        &[0x55; 0x200],
    ]
    .concat();
    let keys = env.tmp_directory.join("encTitleKeys.bin");
    let certs = env.tmp_directory.join("certs.db");
    std::fs::write(&keys, enc_title_keys).unwrap();
    std::fs::write(&certs, certs_db).unwrap();
    env.run(&[
        "import-keys",
        keys.to_str().unwrap(),
        certs.to_str().unwrap(),
    ])
    .await
    .unwrap();
    env.run(&export).await.unwrap();

    // then it is packed with a generic ticket: the CIA but for that ticket's
    // signature, ID and rights
    let packed = std::fs::read(&output).unwrap();
    let mut expected = original;
    expected.truncate(0x11_F900);
    expected[0x14..0x18].fill(0);
    assert_eq!(packed.len(), expected.len());
    let ticket = 0x2A40;
    assert!((0..packed.len()).all(|at| {
        packed[at] == expected[at]
            || (ticket + 0x004..ticket + 0x104).contains(&at)
            || (ticket + 0x1D0..ticket + 0x1D8).contains(&at)
            || (ticket + 0x2D0..ticket + 0x350).contains(&at)
    }));
}
