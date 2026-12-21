use super::*;
use crate::test_support::{RecordingTerm, TestEnv};

#[tokio::test]
async fn test() {
    // given a GDI set whose files' names are all taken in its folder in the library, by files
    // the database does not know, its system preferring ZIP
    let mut env = TestEnv::new().await;
    let (folder, game_directory) = gdi_set_in_library(&mut env).await;
    let names = file_names(&folder);
    for name in &names {
        std::fs::write(game_directory.join(name), name).unwrap();
    }
    let system = env.system().await;
    env.set_string("PREFER_FORMAT", "ZIP", system.id).await;

    // when it is imported from elsewhere
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    env.run(&["import-roms", "-u", "skip", folder.to_str().unwrap()])
        .await
        .unwrap();

    // then every file stays where it is, and nothing is converted
    assert_eq!(file_names(&folder), names);
    assert_eq!(file_names(&game_directory), names);
    for name in &names {
        assert_eq!(
            std::fs::read(game_directory.join(name)).unwrap(),
            name.as_bytes()
        );
    }
    assert!(env.romfiles().await.is_empty());
    let output = term.contents();
    assert_eq!(
        output.matches("already exists, skipping").count(),
        names.len(),
        "{output}"
    );
    assert!(!output.contains("Auto-conversion"), "{output}");
}
