use super::actions::ActionReport;
use super::output::{DownloadDatsOut, FailedSystemOut};

#[test]
fn report_batch_outcomes() {
    let mut batch = DownloadDatsOut {
        imported: Vec::new(),
        up_to_date: vec!["A".into()],
        failed: Vec::new(),
    };
    let skipped = batch.report("Downloading DATs");
    assert_eq!(skipped["success"], true);
    assert_eq!(skipped["skipped"], true);

    batch.imported.push("B".into());
    let imported = batch.report("Downloading DATs");
    assert_eq!(imported["success"], true);
    assert_eq!(imported["skipped"], false);

    batch.failed.push(FailedSystemOut {
        system: "C".into(),
        error: "timed out".into(),
    });
    let partial = batch.report("Downloading DATs");
    assert_eq!(partial["success"], false);
    assert_eq!(partial["skipped"], false);
    assert!(
        partial["message"]
            .as_str()
            .unwrap()
            .contains("C: timed out")
    );
}
