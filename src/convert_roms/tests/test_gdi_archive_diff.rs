use super::*;

/// The whole set counts on both sides, the companion included: all of it is in the
/// archive.
#[tokio::test]
async fn test() {
    // given
    let files = gdi_files("", BIN_EXTENSION, 1);
    let set: u64 = files.iter().map(|(_, data)| data.len() as u64).sum();
    let (mut env, system_directory) = loose_gdi_sets("never", &[("Game", files)]).await;
    convert_all(&mut env, &["ZIP"]).await;
    let size = || -> u64 {
        contents(&system_directory)
            .values()
            .map(|data| data.len() as u64)
            .sum()
    };
    let archived = size();

    for format in ["CHD", "ZIP"] {
        // when
        let before = size();
        let output = convert_all(&mut env, &[format, "--diff"]).await;

        // then
        let after = size();
        let expected = format!(
            "Before: {} ({:.1}%); After: {} ({:.1}%); Original: {}",
            HumanBytes(before),
            before as f64 / set as f64 * 100f64,
            HumanBytes(after),
            after as f64 / set as f64 * 100f64,
            HumanBytes(set)
        );
        assert!(output.contains(&expected), "{expected}: {output}");
    }
    assert_eq!(size(), archived);
}
