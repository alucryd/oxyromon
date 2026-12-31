//! Rules on oxyromon's own source that neither the compiler nor clippy checks.

use std::path::Path;
use walkdir::WalkDir;

/// Calls `check` with the path and text of every source file but the tests'.
fn each_source(check: impl Fn(&Path, &str)) {
    let entries = WalkDir::new("src").into_iter();
    for entry in entries.filter_entry(|entry| entry.file_name() != "tests") {
        let path = entry.unwrap().into_path();
        if path.extension().is_some_and(|extension| extension == "rs") {
            check(&path, &std::fs::read_to_string(&path).unwrap());
        }
    }
}

#[test]
fn formats_are_handled_in_process() {
    each_source(|path, text| {
        for (i, line) in text.lines().enumerate() {
            assert!(
                !(line.contains("process::") && line.contains("Command")),
                "{}:{}: call a crate instead of spawning a process",
                path.display(),
                i + 1
            );
        }
    });
}

#[test]
fn output_goes_through_the_progress_helpers() {
    each_source(|path, text| {
        assert!(
            path.ends_with("progress.rs") || !text.contains(".println("),
            "{}: use the print_* helpers of progress.rs",
            path.display()
        );
    });
}
