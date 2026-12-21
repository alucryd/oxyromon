use super::*;
use crate::test_support::{RecordingTerm, TestEnv};

#[tokio::test]
async fn test() {
    // given a GDI set in its folder in the library, two tracks under each other's names
    let mut env = TestEnv::new().await;
    let (folder, game_directory) = gdi_set_in_library(&mut env).await;
    let tracks = [
        ("track01.bin", "track03.bin"),
        ("track03.bin", "track01.bin"),
    ];
    for (name, content_name) in tracks {
        std::fs::copy(folder.join(content_name), game_directory.join(name)).unwrap();
    }

    // when
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    let library = env.rom_directory.to_str().unwrap().to_owned();
    env.run(&["import-roms", "-u", "skip", &library])
        .await
        .unwrap();

    // then neither replaces the other, and the rest of the set is imported
    for (name, content_name) in tracks {
        assert!(
            std::fs::read(game_directory.join(name)).unwrap()
                == std::fs::read(folder.join(content_name)).unwrap(),
            "{name} was replaced"
        );
    }
    let mut paths: Vec<String> = romfiles_on_disk(&mut env)
        .await
        .into_iter()
        .map(|(path, _)| path)
        .collect();
    paths.sort();
    assert_eq!(
        paths,
        ["IP.BIN", "disc.gdi", "track02.raw"].map(|name| format!("Sega - Dreamcast/Game A/{name}"))
    );
    let output = term.contents();
    for (name, _) in tracks {
        let warning = format!(
            "Target file \"{}\" already exists, skipping",
            game_directory.join(name).display()
        );
        assert!(output.contains(&warning), "{output}");
    }
    let system = env.system().await;
    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(games[0].completion, 1);
}
