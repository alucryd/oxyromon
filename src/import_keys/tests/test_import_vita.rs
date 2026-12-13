use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    let env = TestEnv::new().await;
    // given the PS Vita keys over two files, the second updating a key of
    // the first, made up
    let a = env.tmp_directory.join("vita.txt");
    let b = env.tmp_directory.join("newer.txt");
    std::fs::write(
        &a,
        format!(
            "# PS Vita\n\
             vita_bind_key = {}\n\
             vita_contract_key0 = {}\n",
            "1".repeat(32),
            "2".repeat(32)
        ),
    )
    .unwrap();
    std::fs::write(
        &b,
        format!(
            "vita_bind_key = {}\n\
             vita_pfs_hmac_key0 = {}\n\
             vita_pfs_hmac_key1 = {}\n\
             vita_pfs_iv0 = {}\n",
            "a".repeat(32),
            "3".repeat(40),
            "4".repeat(40),
            "5".repeat(32)
        ),
    )
    .unwrap();

    // when
    import_keys(&env.progress_bar, &[&a], &env.tmp_directory).unwrap();
    import_keys(&env.progress_bar, &[&b], &env.tmp_directory).unwrap();

    // then they are merged by name, the newer value winning, upper case,
    // taken for no other system's, and ore-rs reads them
    let destination = env.tmp_directory.join(VITA_KEYS_FILE);
    let text = std::fs::read_to_string(&destination).unwrap();
    assert_eq!(
        text,
        format!(
            "vita_bind_key = {}\n\
             vita_contract_key0 = {}\n\
             vita_pfs_hmac_key0 = {}\n\
             vita_pfs_hmac_key1 = {}\n\
             vita_pfs_iv0 = {}\n",
            "A".repeat(32),
            "2".repeat(32),
            "3".repeat(40),
            "4".repeat(40),
            "5".repeat(32)
        )
    );
    assert!(ore_rs::VitaKeys::parse(&text).is_ok());
    assert!(!env.tmp_directory.join(SWITCH_KEYS_FILE).exists());
    assert!(!env.tmp_directory.join(N3DS_KEYS_FILE).exists());

    // and a key of the wrong size is refused, nothing written
    let bad = env.tmp_directory.join("bad.txt");
    std::fs::write(&bad, "vita_pfs_iv0 = 1234\n").unwrap();
    assert!(import_keys(&env.progress_bar, &[&bad], &env.tmp_directory).is_err());
    assert_eq!(std::fs::read_to_string(&destination).unwrap(), text);
}
