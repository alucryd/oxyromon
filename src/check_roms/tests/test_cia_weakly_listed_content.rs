use super::{checked, library_with_cia, synthetic_bytes, synthetic_cia};
use crate::test_support::{logiqx_dat, rom_entry, with_target_crc32};

/// A content that its DAT lists by its size alone, or with a CRC that another
/// content has too, isn't taken for the one listed by its SHA1.
#[tokio::test]
async fn test() {
    let content = synthetic_bytes(0x400, 3, 1);
    let crc = crc32fast::hash(&content);
    let other = with_target_crc32(&synthetic_bytes(0x3FC, 4, 1), crc);
    let (cia, tmd) = synthetic_cia(&[&content, &other]);
    let roms: [(&str, &[u8]); 3] = [
        ("00000000", &other),
        ("00000001", &content),
        ("tmd.0", &tmd),
    ];
    for hashes in [String::new(), format!("crc=\"{crc:08x}\"")] {
        // given
        let mut env = library_with_cia(&roms, &cia).await;
        let dat = logiqx_dat("Test System", &[("Title", &roms)]).replace(
            &rom_entry("00000000", &other),
            &format!("<rom name=\"00000000\" size=\"1024\" {hashes}/>\n"),
        );
        let dat_path = env.tmp_directory.join("Test System.dat");
        std::fs::write(&dat_path, dat).unwrap();
        env.run(&["import-dats", dat_path.to_str().unwrap()])
            .await
            .unwrap();
        let system = env.system().await;
        let listed = env.roms_with_romfiles(&system).await;
        assert_eq!(listed.len(), 3);
        assert!(listed[0].sha1.is_none());

        // when
        let report = checked(&mut env, &[]).await;

        // then
        assert_eq!(report.passed, 1, "{hashes}");
        assert!(!env.single_romfile().await.path.contains("/Trash/"));
    }
}
