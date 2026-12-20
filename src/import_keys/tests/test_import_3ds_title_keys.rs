use super::*;
use crate::test_support::TestEnv;

/// An `encTitleKeys.bin` of `entries`: common key index, title ID, key.
fn title_keys(entries: &[(u32, u64, [u8; 16])]) -> Vec<u8> {
    let mut bytes = vec![0u8; 16];
    bytes[..4].copy_from_slice(&(entries.len() as u32).to_le_bytes());
    for (index, title_id, key) in entries {
        bytes.extend(index.to_le_bytes());
        bytes.extend([0; 4]);
        bytes.extend(title_id.to_be_bytes());
        bytes.extend(key);
    }
    bytes
}

#[tokio::test]
async fn test() {
    let env = TestEnv::new().await;
    // given GodMode9's encTitleKeys.bin, then a newer one
    let a = env.tmp_directory.join("encTitleKeys.bin");
    let b = env.tmp_directory.join("newer.bin");
    std::fs::write(
        &a,
        title_keys(&[
            (0, 0x0004_0000_0F80_0100, [0x11; 16]),
            (1, 0x0004_0010_0002_1000, [0x22; 16]),
            // no such common key: left out, the rest kept
            (7, 0x0004_0000_0000_0001, [0x33; 16]),
        ]),
    )
    .unwrap();
    std::fs::write(&b, title_keys(&[(0, 0x0004_0000_0F80_0100, [0xab; 16])])).unwrap();

    // when
    import_keys(&env.progress_bar, &[&a], &env.tmp_directory).unwrap();
    import_keys(&env.progress_bar, &[&b], &env.tmp_directory).unwrap();

    // then each title's common key index and key, the newer winning
    assert_eq!(
        std::fs::read_to_string(env.tmp_directory.join(N3DS_TITLE_KEYS_FILE)).unwrap(),
        format!(
            "000400000F800100 = 00{}\n0004001000021000 = 01{}\n",
            "AB".repeat(16),
            "22".repeat(16)
        )
    );
    // but no ticket without the XS certificate
    assert!(
        load_3ds_generic_ticket(&env.tmp_directory, 0x0004_0000_0F80_0100)
            .unwrap()
            .is_none()
    );
    assert!(!env.tmp_directory.join(N3DS_KEYS_FILE).exists());

    // nor with a certificate that is no XS certificate, the file named
    let path = env.tmp_directory.join(N3DS_TITLE_KEYS_FILE);
    let mut text = std::fs::read_to_string(&path).unwrap();
    text.push_str(&format!("XS0000000c = 00010004{}\n", "00".repeat(0x100)));
    std::fs::write(&path, text).unwrap();
    let error = load_3ds_generic_ticket(&env.tmp_directory, 0x0004_0000_0F80_0100).unwrap_err();
    assert!(
        format!("{error:#}").contains(N3DS_TITLE_KEYS_FILE),
        "{error:#}"
    );
}

#[tokio::test]
async fn decrypted_title_keys_are_refused() {
    let env = TestEnv::new().await;
    let path = env.tmp_directory.join("decTitleKeys.bin");
    std::fs::write(&path, title_keys(&[(0, 1, [0x11; 16])])).unwrap();
    let error = import_keys(&env.progress_bar, &[&path], &env.tmp_directory).unwrap_err();
    assert!(
        format!("{error:#}").contains("decrypted title keys"),
        "{error:#}"
    );
    assert!(!env.tmp_directory.join(N3DS_TITLE_KEYS_FILE).exists());
}
