use super::*;

#[test]
fn test() {
    let dir = tempfile::tempdir().unwrap();
    // none imported
    assert!(bind_key(dir.path()).is_err());
    // imported among the others, made up
    let keys = dir.path().join(crate::import_keys::VITA_KEYS_FILE);
    std::fs::write(&keys, format!("vita_pfs_iv0 = {}\n", "11".repeat(16))).unwrap();
    assert!(bind_key(dir.path()).is_err());
    std::fs::write(
        &keys,
        format!(
            "vita_pfs_iv0 = {}\nvita_bind_key = {}\n",
            "11".repeat(16),
            "0A".repeat(16)
        ),
    )
    .unwrap();
    assert_eq!(bind_key(dir.path()).unwrap(), [0x0A; 16]);
    // of the wrong size
    std::fs::write(&keys, format!("vita_bind_key = {}\n", "0A".repeat(15))).unwrap();
    assert!(bind_key(dir.path()).is_err());
}
