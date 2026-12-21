use super::*;
use crate::test_support::{TestEnv, write_zip};

#[tokio::test]
async fn test() {
    // given the ZIPs of two GDI games naming their files alike, each with a file the DAT does
    // not list
    let mut env = TestEnv::new().await;
    let set = env.create_synthetic_gdi_set("Sega - Dreamcast", &gdi_games_sharing_tracks());
    env.run(&["import-dats", set.dat_path.to_str().unwrap()])
        .await
        .unwrap();
    for game in &set.games {
        let mut files: Vec<(String, Vec<u8>)> = file_names(&game.folder)
            .into_iter()
            .map(|name| {
                let data = std::fs::read(game.folder.join(&name)).unwrap();
                (name, data)
            })
            .collect();
        files.push(("readme.txt".to_owned(), b"readme".to_vec()));
        let entries: Vec<(&str, &[u8])> = files
            .iter()
            .map(|(name, data)| (name.as_str(), data.as_slice()))
            .collect();
        write_zip(&game.zip_path, &entries, zip::CompressionMethod::Stored);
    }

    // when
    for game in &set.games {
        env.run(&["import-roms", "-u", "skip", game.zip_path.to_str().unwrap()])
            .await
            .unwrap();
    }

    // then each game has its own files, in its own folder
    assert_eq!(romfiles_on_disk(&mut env).await.len(), 10);
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    for game in &set.games {
        let game_directory = system_directory.join(game.folder.file_name().unwrap());
        let names = file_names(&game.folder);
        assert_eq!(file_names(&game_directory), names);
        for name in names {
            assert_eq!(
                std::fs::read(game_directory.join(&name)).unwrap(),
                std::fs::read(game.folder.join(&name)).unwrap(),
                "{name}"
            );
        }
    }
}
