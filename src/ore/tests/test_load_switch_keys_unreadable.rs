use super::*;
use crate::import_keys::SWITCH_KEYS_FILE;
use crate::test_support::RecordingTerm;

/// Switch keys that cannot be read, one here being half a byte short, are told and left
/// out.
#[test]
fn test() {
    // given
    let data_directory = tempfile::tempdir().unwrap();
    std::fs::write(
        data_directory.path().join(SWITCH_KEYS_FILE),
        "aes_kek_generation_source = 000\n",
    )
    .unwrap();
    crate::config::TEST_DATA_DIRECTORY.set(Some(data_directory.path().to_path_buf()));
    let (progress_bar, term) = RecordingTerm::progress_bar();

    // when
    let keys = load_switch_keys(&progress_bar);

    // then
    assert!(keys.is_none());
    let contents = term.contents();
    assert!(
        contents.contains("Failed to read the Switch keys"),
        "{contents}"
    );
}
