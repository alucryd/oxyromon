use super::{checked, library_with_cia, synthetic_bytes, synthetic_cia};

/// A CIA without one of its title's contents, imported as a file of its own, is
/// checked by the ones it holds.
#[tokio::test]
async fn test() {
    // given
    let contents = [synthetic_bytes(0x400, 3, 1), synthetic_bytes(0x800, 4, 1)];
    let (mut cia, tmd) = synthetic_cia(&[&contents[0], &contents[1]]);
    // the second content's bit among those that say which are present
    cia[0x20] &= !0x40;
    let roms: [(&str, &[u8]); 3] = [
        ("00000000", &contents[0]),
        ("00000001", &contents[1]),
        ("tmd.0", &tmd),
    ];
    let mut env = library_with_cia(&roms, &cia).await;
    let content_path = env.tmp_directory.join("00000001");
    std::fs::write(&content_path, &contents[1]).unwrap();
    env.import_roms(&[&content_path]).await;
    let romfiles = env.romfiles().await;
    assert_eq!(romfiles.len(), 2);

    // when
    let report = checked(&mut env, &[]).await;

    // then
    assert_eq!(report.passed, 2);
    for (before, after) in romfiles.iter().zip(env.romfiles().await) {
        assert_eq!(before.path, after.path);
        assert!(env.romfile_path(&after).is_file());
    }
}
