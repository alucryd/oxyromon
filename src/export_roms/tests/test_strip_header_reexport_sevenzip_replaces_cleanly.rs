use super::strip_header_support::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    let mut env = TestEnv::with_dat(NES_HEADERED_DAT).await;
    let system = import_headered_nes_rom(&mut env).await;
    let expected_unheadered = std::fs::read(env.fixture_source(UNHEADERED_FIXTURE)).unwrap();
    let destination = env.tmp_directory.join("destination");
    std::fs::create_dir_all(&destination).unwrap();

    for _ in 0..2 {
        env.run(&[
            "export-roms",
            "-s",
            &system.name,
            "-f",
            "7Z",
            "--strip-header",
            "-d",
            destination.to_str().unwrap(),
        ])
        .await
        .unwrap();
    }

    let entries = read_sevenzip_entries(
        &destination.join(EXPORTED_7Z),
        &env.tmp_directory.join("extract_reexport_7z"),
    )
    .await;
    assert_eq!(entries.len(), 1);
    assert_eq!(
        entries,
        vec![(EXPORTED_NES_ROM.to_owned(), expected_unheadered)]
    );

    let dest_names: Vec<String> = std::fs::read_dir(&destination)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(dest_names, vec![EXPORTED_7Z]);
}
