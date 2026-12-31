use super::custom_system::import_with;
use super::*;
use crate::test_support::{GameRoms, TestEnv, dir_entry_names};

async fn library_with(games: &[GameRoms<'_>]) -> TestEnv {
    let mut env = TestEnv::new().await;
    env.import_games_dat("System", "1", games).await;
    let system = env.system().await;
    env.set_bool(CUSTOM_SYSTEM, true, system.id).await;
    env
}

/// A sheet listed as a game by itself, as `create-dats` does, is a file like any
/// other: the tracks beside it become games, and copies of all of them go.
#[tokio::test]
async fn test_sheet_alone() {
    for flag in ["-t", "-d"] {
        // given
        let set = gdi_only_set(1);
        let roms = as_roms(&set);
        let mut env = library_with(&[("disc", &roms[..1]), ("track03", &roms[3..])]).await;
        let path = write_set(&env, &set, "dump");

        // when
        import_with(&mut env, &[flag, "-s", "System"], &path).await;

        // then
        let names = set.iter().map(|(name, _)| (*name).to_owned()).collect();
        let system_directory = env.rom_directory.join("System");
        assert_eq!(dir_entry_names(&system_directory), names);
        assert_eq!(env.romfiles().await.len(), 4);
        assert!(dir_entry_names(&path).is_empty());

        // when
        write_set(&env, &set, "dump");
        import_with(&mut env, &[flag, "-s", "System"], &path).await;

        // then
        assert_eq!(dir_entry_names(&system_directory), names);
        assert!(dir_entry_names(&path).is_empty(), "{flag}");
    }
}

/// The file no game lists in a set's folder becomes a game, and the set stays one.
#[tokio::test]
async fn test_set() {
    // given
    let sets = gdi_sets_sharing_files();
    let roms = sets.each_ref().map(|set| as_roms(set));
    let mut env = library_with(&[("Game A", &*roms[0]), ("Game B", &*roms[1])]).await;
    let path = write_set(&env, &sets[1], "dump");
    std::fs::write(path.join("readme.txt"), b"readme").unwrap();

    // when
    import_with(&mut env, &["-d", "-s", "System"], &path).await;

    // then
    assert_set_in_library(&mut env, "Game B", &sets[1]).await;
    assert!(env.rom_directory.join("System/readme.txt").is_file());
    assert_eq!(env.romfiles().await.len(), 6);
}
