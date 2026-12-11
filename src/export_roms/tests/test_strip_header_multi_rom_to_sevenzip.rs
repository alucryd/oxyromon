use super::strip_header_support::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    let mut env = TestEnv::new().await;
    let (system, payload_a, payload_b) = import_multi_rom_headered_nes(&mut env).await;

    let dest = env.tmp_directory.join("sevenzip_dest");
    std::fs::create_dir_all(&dest).unwrap();
    env.run(&[
        "export-roms",
        "-s",
        &system.name,
        "-f",
        "7Z",
        "--strip-header",
        "-d",
        dest.to_str().unwrap(),
    ])
    .await
    .unwrap();

    let mut entries = read_sevenzip_entries(
        &dest.join("Multi Game (USA).7z"),
        &env.tmp_directory.join("extract_multi_7z"),
    )
    .await;
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(
        entries,
        vec![
            ("part1.nes".to_owned(), payload_a),
            ("part2.nes".to_owned(), payload_b),
        ]
    );
    assert!(!has_staging_dirs(&dest));
}
