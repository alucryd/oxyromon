use super::super::actions::check_result;
use crate::check_roms::report::{Report, Status};

/// A file moved to Trash is the tool's work done; a store past repair is an
/// error, told with the whole report.
#[test]
fn test() {
    let mut report = Report::default();
    report.add(Status::Moved, "Bad.rom", "Checksum mismatch".to_owned());
    assert_eq!(check_result(&report).is_error, Some(false));

    report.add(Status::Error, "store", "1 group(s) past repair".to_owned());
    let result = check_result(&report);
    assert_eq!(result.is_error, Some(true));
    let content = result.structured_content.unwrap();
    assert_eq!(content["sections"][0]["files"][0]["path"], "store");
    assert_eq!(content["sections"][1]["files"][0]["path"], "Bad.rom");
}
