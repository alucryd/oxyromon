use super::*;
use crate::test_support::TestEnv;

/// A `seeddb.bin` of `entries`: title ID and seed.
fn seed_db(entries: &[(u64, [u8; 16])]) -> Vec<u8> {
    let mut bytes = vec![0u8; 16];
    bytes[..4].copy_from_slice(&(entries.len() as u32).to_le_bytes());
    for (title_id, seed) in entries {
        bytes.extend(title_id.to_le_bytes());
        bytes.extend(seed);
        bytes.extend([0; 8]);
    }
    bytes
}

#[tokio::test]
async fn test() {
    let env = TestEnv::new().await;
    // given Azahar's aes_keys.txt, then a seeddb.bin
    let keys = env.tmp_directory.join("aes_keys.txt");
    let seeds = env.tmp_directory.join("seeddb.bin");
    std::fs::write(
        &keys,
        "generatorConstant=11111111111111111111111111111111\n",
    )
    .unwrap();
    std::fs::write(
        &seeds,
        seed_db(&[
            (0x0004_0000_0017_C100, [0xab; 16]),
            (0x0004_0000_0018_6700, [0x12; 16]),
        ]),
    )
    .unwrap();

    // when
    import_keys(&env.progress_bar, &[&keys, &seeds], &env.tmp_directory).unwrap();

    // then the seeds join the 3DS keys by title ID, and are no title keys
    assert_eq!(
        std::fs::read_to_string(env.tmp_directory.join(N3DS_KEYS_FILE)).unwrap(),
        format!(
            "generatorConstant=11111111111111111111111111111111\n\
             seed_000400000017C100={}\n\
             seed_0004000000186700={}\n",
            "AB".repeat(16),
            "12".repeat(16)
        )
    );
    assert!(!env.tmp_directory.join(N3DS_TITLE_KEYS_FILE).exists());
}
