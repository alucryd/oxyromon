use super::*;
use crate::test_support::TestEnv;
use tokio::fs;

#[tokio::test]
async fn test() {
    let env = TestEnv::new().await;
    let folder = gdi_set(&env);
    let gdi = load_gdi(&folder, "disc.gdi");
    let out_dir = env.tmp_directory.join("out");
    let extracted_dir = env.tmp_directory.join("extracted");
    fs::create_dir(&out_dir).await.unwrap();
    fs::create_dir(&extracted_dir).await.unwrap();

    let chd = gdi
        .to_chd_named(
            &env.progress_bar,
            &out_dir,
            "Custom Game Name",
            &[],
            &None,
            None,
        )
        .await
        .unwrap();
    assert_eq!(chd.romfile.path, out_dir.join("Custom Game Name.chd"));
    assert!(chd.chd_type == ChdType::Cd);
    assert!(chd.is_gdrom);
    assert_eq!(chd.track_count, 3);

    let reopened = chd.romfile.as_chd().await.unwrap();
    assert!(reopened.chd_type == ChdType::Cd);
    assert!(reopened.is_gdrom);
    assert_eq!(reopened.track_count, 3);

    let extracted = reopened
        .to_gdi(&env.progress_bar, &extracted_dir, None, &[], true)
        .await
        .unwrap();
    assert!(extracted.gdi_romfile.path.exists());
    assert_eq!(extracted.track_romfiles.len(), 3);

    let expected_names = ["track01.bin", "track02.raw", "track03.bin"];
    for (expected_name, track_romfile) in expected_names.iter().zip(&extracted.track_romfiles) {
        let expected_bytes = fs::read(folder.join(expected_name)).await.unwrap();
        let actual_bytes = fs::read(&track_romfile.path).await.unwrap();
        assert_eq!(
            actual_bytes, expected_bytes,
            "extracted track mismatch for {expected_name}"
        );
    }
}
