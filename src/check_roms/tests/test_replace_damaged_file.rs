use crate::model::Completion;
use crate::test_support::TestEnv;

const GAME: &str = "Test Game (USA, Europe).rom";

/// A library whose only file failed its check.
async fn checked() -> TestEnv {
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let romfile_path = env.fixture(GAME).await;
    env.import_roms(&[&romfile_path]).await;
    let romfile = env.single_romfile().await;
    env.corrupt(&env.romfile_path(&romfile)).await;
    env.run(&["check-roms", "-a"]).await.unwrap();
    env
}

async fn has_rom(env: &mut TestEnv) -> bool {
    let system = env.system().await;
    !env.roms_with_romfiles(&system).await.is_empty()
}

#[tokio::test]
async fn test_game_is_missing() {
    let mut env = checked().await;

    assert!(!has_rom(&mut env).await);
    let system = env.system().await;
    assert_ne!(system.completion, Completion::Full as i64);
}

/// The good copy takes the place of the file in the trash, even with an option
/// that deletes the files already imported.
#[tokio::test]
async fn test_import_good_copy() {
    for flags in [&[][..], &["--delete"]] {
        let mut env = checked().await;
        let good = env.fixture(GAME).await;
        let mut args = vec!["import-roms"];
        args.extend(flags);
        args.push(good.to_str().unwrap());

        env.run(&args).await.unwrap();

        assert!(has_rom(&mut env).await, "{flags:?}");
        let romfiles = env.romfiles().await;
        assert_eq!(romfiles.len(), 2);
        for romfile in &romfiles {
            assert!(env.romfile_path(romfile).is_file());
        }

        // only the damaged file goes with the trash
        env.run(&["purge-roms", "--trash", "--yes"]).await.unwrap();
        let romfile = env.single_romfile().await;
        assert!(!romfile.path.contains("/Trash/"));
        env.run(&["check-roms", "-a"]).await.unwrap();
        assert!(has_rom(&mut env).await);
    }
}

#[tokio::test]
async fn test_sort_leaves_it_in_the_trash() {
    let mut env = checked().await;

    env.run(&["sort-roms", "--all", "--yes"]).await.unwrap();

    let romfile = env.single_romfile().await;
    assert!(romfile.path.contains("/Trash/"));
    assert!(env.romfile_path(&romfile).is_file());
}

/// A damaged file that an earlier version moved to the trash, its ROM still in it,
/// is let go of by the next check, and a good one there is not.
#[tokio::test]
async fn test_file_already_in_the_trash() {
    for damaged in [true, false] {
        let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
        let romfile_path = env.fixture(GAME).await;
        env.import_roms(&[&romfile_path]).await;
        let romfile = env.single_romfile().await;
        let trashed_path = env.trash(&env.romfile_path(&romfile)).await;
        if damaged {
            env.corrupt(&trashed_path).await;
        }

        env.run(&["check-roms", "-a"]).await.unwrap();

        assert_eq!(has_rom(&mut env).await, !damaged);
        let romfile = env.single_romfile().await;
        assert_eq!(env.romfile_path(&romfile), trashed_path);
        assert!(trashed_path.is_file());
    }
}
