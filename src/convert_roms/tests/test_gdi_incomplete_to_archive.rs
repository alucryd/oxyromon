use super::*;
use crate::test_support::{SyntheticGdiSpec, TestEnv};

const GAME: &str = "Dreamcast Game (USA)";
const SHEET: &[&str] = &["disc.gdi"];
const TRACKS: &[&str] = &["track01.bin", "track02.raw", "track03.bin"];

/// An environment whose system prefers `format` and has `GAME_SUBFOLDERS` set
/// to `subfolders`, its directory, and the folder of a GDI set to import.
async fn gdi_set_to_archive(format: &str, subfolders: &str) -> (TestEnv, PathBuf, PathBuf) {
    let mut env = TestEnv::new().await;
    let set = env.create_synthetic_gdi_set(
        "Sega - Dreamcast",
        &[SyntheticGdiSpec {
            game_name: GAME,
            seed: 68,
            ..Default::default()
        }],
    );
    env.run(&["import-dats", set.dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;
    env.set_string("PREFER_FORMAT", format, system.id).await;
    env.set_string("GAME_SUBFOLDERS", subfolders, system.id)
        .await;
    let system_directory = env.system_directory(&system).await;
    (env, system_directory, set.games[0].folder.clone())
}

async fn import(env: &mut TestEnv, folder: &Path, names: &[&str]) {
    let paths: Vec<PathBuf> = names.iter().map(|name| folder.join(name)).collect();
    let paths: Vec<&Path> = paths.iter().map(PathBuf::as_path).collect();
    env.import_roms(&paths).await;
}

/// Checks that the only romfile is `archive`, holding `count` ROMs, and that
/// sort-roms leaves it there.
async fn assert_sorted(env: &mut TestEnv, archive: &Path, count: usize) {
    for sort in [false, true] {
        if sort {
            env.run(&["sort-roms", "-a", "-y"]).await.unwrap();
        }
        let romfile = env.single_romfile().await;
        assert_eq!(romfile.path, env.stored_path(archive), "sorted: {sort}");
        assert!(archive.is_file());
        let system = env.system().await;
        assert_eq!(env.roms_with_romfiles(&system).await.len(), count);
    }
}

#[tokio::test]
async fn test_beside_the_folder() {
    for (format, extension) in [("ZIP", "zip"), ("7Z", "7z")] {
        for names in [SHEET, TRACKS] {
            // given
            let (mut env, system_directory, folder) = gdi_set_to_archive(format, "never").await;

            // when a set is imported without its sheet, or its sheet alone
            import(&mut env, &folder, names).await;

            // then it is archived where sort-roms expects it, its folder gone
            let archive = system_directory.join(format!("{GAME}.{extension}"));
            assert_sorted(&mut env, &archive, names.len()).await;
            assert!(!system_directory.join(GAME).exists());
        }
    }
}

#[tokio::test]
async fn test_in_the_folder() {
    for names in [SHEET, TRACKS] {
        // given games in a folder each, whatever their format
        let (mut env, system_directory, folder) = gdi_set_to_archive("ZIP", "always").await;

        // when
        import(&mut env, &folder, names).await;

        // then the archive stays in the game's
        let archive = system_directory.join(GAME).join(format!("{GAME}.zip"));
        assert_sorted(&mut env, &archive, names.len()).await;
    }
}

#[tokio::test]
async fn test_other_file_in_the_folder() {
    for names in [SHEET, TRACKS] {
        // given a file the database does not know in the game's folder
        let (mut env, system_directory, folder) = gdi_set_to_archive("ZIP", "never").await;
        let game_directory = system_directory.join(GAME);
        std::fs::create_dir_all(&game_directory).unwrap();
        std::fs::write(game_directory.join("notes.txt"), b"notes").unwrap();

        // when
        import(&mut env, &folder, names).await;

        // then the folder stays with it
        let archive = system_directory.join(format!("{GAME}.zip"));
        assert_sorted(&mut env, &archive, names.len()).await;
        assert_eq!(
            Vec::from_iter(dir_entry_names(&game_directory)),
            ["notes.txt"]
        );
    }
}
