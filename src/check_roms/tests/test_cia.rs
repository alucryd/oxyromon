use super::checked;
use crate::model::Completion;
use crate::test_support::TestEnv;

/// A CIA is checked by the content and the TMD its DAT lists, whichever hashes
/// it lists of them.
#[tokio::test]
async fn test() {
    let content_crc = (" crc=\"062ee486\"", "");
    let tmd_crc = (" crc=\"db775b78\"", "");
    let tmd_md5 = (" md5=\"c3a317307032269bf91ac3d61e79b662\"", "");
    for missing_hashes in [
        &[][..],
        &[content_crc, tmd_crc],
        &[content_crc],
        &[tmd_crc, tmd_md5],
    ] {
        // given
        let mut env = TestEnv::new().await;
        env.import_dat_replacing("Test System (20231024) (CIA).dat", missing_hashes)
            .await;
        let cia_path = env.fixture("Test Game (USA, Europe).cia").await;
        env.import_roms(&[&cia_path]).await;
        let imported_path = env.single_romfile().await.path;

        // when
        let report = checked(&mut env, &[]).await;

        // then
        assert_eq!(report.passed, 1, "{missing_hashes:?}");
        let romfile = env.single_romfile().await;
        assert_eq!(romfile.path, imported_path);
        assert!(env.romfile_path(&romfile).is_file());
        assert_eq!(env.system().await.completion, Completion::Full as i64);
    }
}
