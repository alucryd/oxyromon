use super::*;
use crate::test_support::synthetic_bytes;

/// Converts to CHD a disc of two tracks whose CUE sheet writes their names as
/// `write_name` does, and checks that it holds them both.
async fn assert_converted(write_name: fn(&str) -> String) {
    // given
    let mut env = TestEnv::new().await;
    let names = ["track1.bin", "track2.bin"];
    let sheet: String = names
        .iter()
        .enumerate()
        .map(|(index, name)| {
            format!(
                "FILE {} BINARY\n  TRACK {:02} AUDIO\n    INDEX 01 00:00:00\n",
                write_name(name),
                index + 1
            )
        })
        .collect();
    let tracks = [1, 2].map(|seed| synthetic_bytes(16 * 2352, seed, 0));
    let files: [(&str, &[u8]); 3] = [
        ("Game.cue", sheet.as_bytes()),
        (names[0], &tracks[0]),
        (names[1], &tracks[1]),
    ];
    env.import_games_dat("Test System", "20261225", &[("Game", &files)])
        .await;
    let staged = env.sibling_directory("staged");
    std::fs::create_dir_all(&staged).unwrap();
    for (name, data) in files {
        std::fs::write(staged.join(name), data).unwrap();
    }
    env.import_roms(&[&staged]).await;
    let system = env.system().await;
    let directory = env.system_directory(&system).await;
    for name in names {
        let link = directory.join(format!("linked {name}"));
        std::fs::hard_link(directory.join(name), link).unwrap();
    }

    // when
    env.run(&["convert-roms", "-f", "CHD", "-a"]).await.unwrap();

    // then
    let mut paths: Vec<String> = env.romfiles().await.into_iter().map(|r| r.path).collect();
    paths.sort();
    assert_eq!(paths.len(), 2, "{sheet}: {paths:?}");
    assert!(paths[0].ends_with("Game.chd"), "{sheet}: {paths:?}");
    assert!(paths[1].ends_with("Game.cue"), "{sheet}: {paths:?}");
}

#[tokio::test]
async fn test_double_quotes() {
    assert_converted(|name| format!("\"{name}\"")).await;
}

#[tokio::test]
async fn test_single_quotes() {
    assert_converted(|name| format!("'{name}'")).await;
}

#[tokio::test]
async fn test_no_quotes() {
    assert_converted(|name| name.to_string()).await;
}

// stands for a name in another case, on a file system that ignores it
#[cfg(unix)]
#[tokio::test]
async fn test_other_name_of_the_file() {
    assert_converted(|name| format!("\"linked {name}\"")).await;
}

#[tokio::test]
async fn test_path() {
    assert_converted(|name| format!("\"./{name}\"")).await;
    assert_converted(|name| format!("\"../Test System/{name}\"")).await;
}
