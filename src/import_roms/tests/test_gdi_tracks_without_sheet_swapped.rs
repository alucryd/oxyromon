use super::*;
use crate::test_support::{RecordingTerm, TestEnv};

/// Imports with `args` a GDI set in its folder in the library, two tracks under each other's
/// names and its sheet missing, and checks that neither track replaces the other.
async fn assert_neither_replaced(args: &[&str]) {
    // given
    let mut env = TestEnv::new().await;
    let (folder, game_directory) = gdi_set_in_library(&mut env).await;
    std::fs::remove_file(game_directory.join("disc.gdi")).unwrap();
    swap_data_tracks(&folder, &game_directory);

    // when
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    let library = env.rom_directory.to_str().unwrap().to_owned();
    let mut argv = vec!["import-roms", "-u", "skip"];
    argv.extend(args);
    argv.push(&library);
    env.run(&argv).await.unwrap();

    // then both stay without a romfile, and the rest of the set is imported
    let output = term.contents();
    assert_data_tracks_swapped(&folder, &game_directory);
    for name in ["track01.bin", "track03.bin"] {
        let warning = format!(
            "Target file \"{}\" already exists, skipping",
            game_directory.join(name).display()
        );
        assert!(output.contains(&warning), "{output}");
    }
    let mut paths: Vec<String> = romfiles_on_disk(&mut env)
        .await
        .into_iter()
        .map(|(path, _)| path)
        .collect();
    paths.sort();
    assert_eq!(
        paths,
        ["IP.BIN", "track02.raw"].map(|name| format!("Sega - Dreamcast/Game A/{name}"))
    );
}

#[tokio::test]
async fn test() {
    assert_neither_replaced(&[]).await;
}

#[tokio::test]
async fn test_trash() {
    assert_neither_replaced(&["-t"]).await;
}

#[tokio::test]
async fn test_delete() {
    assert_neither_replaced(&["-d"]).await;
}

#[tokio::test]
async fn test_force() {
    assert_neither_replaced(&["-f"]).await;
}
