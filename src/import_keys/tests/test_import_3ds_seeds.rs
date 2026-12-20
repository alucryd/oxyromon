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

#[tokio::test]
async fn a_seed_is_replaced_whatever_its_case_and_a_bad_one_refused() {
    let env = TestEnv::new().await;
    // given a hand-written seed, its title ID lower case
    let keys = env.tmp_directory.join("aes_keys.txt");
    std::fs::write(
        &keys,
        format!(
            "generatorConstant={}\nseed_000400000017c100={}\n",
            "11".repeat(16),
            "AA".repeat(16)
        ),
    )
    .unwrap();
    import_keys(&env.progress_bar, &[&keys], &env.tmp_directory).unwrap();

    // when seeddb.bin gives the title another seed
    let seeds = env.tmp_directory.join("seeddb.bin");
    std::fs::write(&seeds, seed_db(&[(0x0004_0000_0017_C100, [0xbb; 16])])).unwrap();
    import_keys(&env.progress_bar, &[&seeds], &env.tmp_directory).unwrap();

    // then it replaces the one before, which is not kept beside it
    let destination = env.tmp_directory.join(N3DS_KEYS_FILE);
    assert_eq!(
        std::fs::read_to_string(&destination).unwrap(),
        format!(
            "generatorConstant={}\nseed_000400000017C100={}\n",
            "11".repeat(16),
            "BB".repeat(16)
        )
    );

    // and a seed that is not 16 bytes is refused, nothing written
    let bad = env.tmp_directory.join("bad.txt");
    std::fs::write(&bad, "seed_0004000000123400=AB\n").unwrap();
    let error = import_keys(&env.progress_bar, &[&bad], &env.tmp_directory).unwrap_err();
    assert!(format!("{error:#}").contains("16-byte key"), "{error:#}");
    assert!(
        !std::fs::read_to_string(&destination)
            .unwrap()
            .contains("123400")
    );
}
