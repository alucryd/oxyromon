use super::{checked, report::Status};
use crate::test_support::TestEnv;

/// Checks a CIA that `damage` changed since its import: it goes to the trash
/// for `reason`, its game without its ROMs.
async fn assert_trashed(damage: fn(&mut Vec<u8>), reason: &str) {
    // given
    let mut env = TestEnv::with_dat("Test System (20231024) (CIA).dat").await;
    let cia_path = env.fixture("Test Game (USA, Europe).cia").await;
    env.import_roms(&[&cia_path]).await;
    let romfile = env.single_romfile().await;
    let path = env.romfile_path(&romfile);
    let mut bytes = std::fs::read(&path).unwrap();
    damage(&mut bytes);
    std::fs::write(&path, bytes).unwrap();

    // when
    let report = checked(&mut env, &[]).await;

    // then
    let findings: Vec<_> = report.of(Status::Moved).collect();
    assert_eq!(findings.len(), 1);
    assert!(
        findings[0].reason.contains(reason),
        "{}",
        findings[0].reason
    );
    let romfile = env.single_romfile().await;
    assert!(romfile.path.contains("/Trash/"));
    assert!(env.romfile_path(&romfile).is_file());
    let system = env.system().await;
    assert!(env.roms_with_romfiles(&system).await.is_empty());
}

#[tokio::test]
async fn test_content() {
    assert_trashed(
        |bytes| bytes[0x10_0000] ^= 1,
        "\"00000000\" is damaged or missing",
    )
    .await;
}

/// The certificates the DAT's TMD ends with are in another part of the CIA.
#[tokio::test]
async fn test_certificates() {
    assert_trashed(
        |bytes| bytes[0x2100] ^= 1,
        "\"tmd.2145\" is damaged or missing",
    )
    .await;
}

#[tokio::test]
async fn test_cut_short() {
    assert_trashed(|bytes| bytes.truncate(0x10_0000), "file is too small").await;
}

#[tokio::test]
async fn test_not_a_cia() {
    assert_trashed(|bytes| bytes.fill(0xA5), "Failed to parse CIA").await;
}

/// The DAT lists the content too, but it isn't the CIA.
#[tokio::test]
async fn test_replaced_by_its_content() {
    assert_trashed(
        |bytes| *bytes = bytes[0x3900..][..1_163_264].to_vec(),
        "Failed to parse CIA",
    )
    .await;
}
