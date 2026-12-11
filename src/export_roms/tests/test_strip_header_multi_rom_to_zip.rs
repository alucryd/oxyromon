use super::strip_header_support::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    let mut env = TestEnv::new().await;
    let (system, payload_a, payload_b) = import_multi_rom_headered_nes(&mut env).await;

    // Multi-ROM loose -> ZIP
    let loose_dest = env.tmp_directory.join("loose_dest");
    std::fs::create_dir_all(&loose_dest).unwrap();
    env.run(&[
        "export-roms",
        "-s",
        &system.name,
        "-f",
        "ZIP",
        "--strip-header",
        "-d",
        loose_dest.to_str().unwrap(),
    ])
    .await
    .unwrap();
    let mut entries = read_zip_entries(&loose_dest.join("Multi Game (USA).zip"));
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(
        entries,
        vec![
            ("part1.nes".to_owned(), payload_a.clone()),
            ("part2.nes".to_owned(), payload_b.clone()),
        ]
    );

    // Multi-ROM ZIP -> ZIP (bypassing same-type copy shortcut)
    env.run(&["convert-roms", "-f", "ZIP", "-a"]).await.unwrap();
    let zip_dest = env.tmp_directory.join("zip_dest");
    std::fs::create_dir_all(&zip_dest).unwrap();
    env.run(&[
        "export-roms",
        "-s",
        &system.name,
        "-f",
        "ZIP",
        "--strip-header",
        "-d",
        zip_dest.to_str().unwrap(),
    ])
    .await
    .unwrap();
    let mut zip_entries = read_zip_entries(&zip_dest.join("Multi Game (USA).zip"));
    zip_entries.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(
        zip_entries,
        vec![
            ("part1.nes".to_owned(), payload_a.clone()),
            ("part2.nes".to_owned(), payload_b.clone()),
        ]
    );

    // Multi-ROM ORE -> ZIP
    env.run(&["convert-roms", "-f", "ORE", "-a"]).await.unwrap();
    let ore_dest = env.tmp_directory.join("ore_dest");
    std::fs::create_dir_all(&ore_dest).unwrap();
    env.run(&[
        "export-roms",
        "-s",
        &system.name,
        "-f",
        "ZIP",
        "--strip-header",
        "-d",
        ore_dest.to_str().unwrap(),
    ])
    .await
    .unwrap();
    let mut ore_entries = read_zip_entries(&ore_dest.join("Multi Game (USA).zip"));
    ore_entries.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(
        ore_entries,
        vec![
            ("part1.nes".to_owned(), payload_a),
            ("part2.nes".to_owned(), payload_b),
        ]
    );
}
