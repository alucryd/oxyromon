use super::*;

/// The sheet counts on both sides, as it stays; the companion on none.
#[tokio::test]
async fn test() {
    // given
    let files = gdi_files("", BIN_EXTENSION, 1);
    let size = |name: &str| files.iter().find(|file| file.0 == name).unwrap().1.len() as u64;
    let sheet = size("disc.gdi");
    let set: u64 = files.iter().map(|(_, data)| data.len() as u64).sum::<u64>() - size("IP.BIN");
    let (mut env, system_directory) = loose_gdi_sets("never", &[("Game", files)]).await;

    // when
    let output = convert_all(&mut env, &["CHD", "--diff"]).await;

    // then
    let chd = system_directory.join("Game.chd").metadata().unwrap().len();
    let after = sheet + chd;
    let expected = format!(
        "Before: {} (100.0%); After: {} ({:.1}%); Original: {}",
        HumanBytes(set),
        HumanBytes(after),
        after as f64 / set as f64 * 100f64,
        HumanBytes(set)
    );
    assert!(output.contains(&expected), "{expected}: {output}");
}
