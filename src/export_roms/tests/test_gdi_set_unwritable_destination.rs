use super::*;

/// No set can be exported there, which is not to pass for a success.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn test_unwritable() {
    for format in ["GDI", "ORIGINAL", "CHD"] {
        let (mut env, _) = gdi_sets("ORIGINAL").await;
        // root cannot write there either
        let error = env
            .run(&["export-roms", "-s", "%", "-f", format, "-d", "/proc"])
            .await
            .unwrap_err();
        assert_eq!(error.to_string(), "Failed to write to \"/proc\"");
    }
}

#[test]
fn test_full() {
    let full = || std::io::Error::from(std::io::ErrorKind::StorageFull);
    let copy = anyhow::Error::from(full()).context("Failed to copy");
    assert!(is_disk_full(&copy.context("Failed to export")));
    let chd = anyhow::Error::from(chd_rs::Error::from(full()));
    assert!(is_disk_full(&chd.context("Failed to export")));
    let sevenzip = anyhow::Error::from(sevenz_rust2::Error::from(full()));
    assert!(is_disk_full(&sevenzip.context("Failed to export")));
    let missing = std::io::Error::from(std::io::ErrorKind::NotFound);
    assert!(!is_disk_full(&anyhow::Error::from(missing)));
}
