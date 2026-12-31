use super::{checked, library_with_cia, synthetic_bytes, synthetic_cia};

/// A DAT can name each content by the ID of another: they are told by their
/// hashes.
#[tokio::test]
async fn test() {
    // given
    let contents = [synthetic_bytes(0x400, 3, 1), synthetic_bytes(0x800, 4, 1)];
    let (cia, tmd) = synthetic_cia(&[&contents[0], &contents[1]]);
    let roms: [(&str, &[u8]); 3] = [
        ("00000000", &contents[1]),
        ("00000001", &contents[0]),
        ("tmd.0", &tmd),
    ];
    let mut env = library_with_cia(&roms, &cia).await;
    let system = env.system().await;
    assert_eq!(env.roms_with_romfiles(&system).await.len(), 3);

    // when
    let report = checked(&mut env, &[]).await;

    // then
    assert_eq!(report.passed, 1);
    assert!(!env.single_romfile().await.path.contains("/Trash/"));
}
