use super::library_folder_support::*;
use super::*;

#[tokio::test]
async fn test_system_directory() {
    // given
    let (mut env, library_path) = with_arcade_game("Game", "Game/1.rom").await;
    let system_directory = library_path.ancestors().nth(2).unwrap();

    assert_refused(&mut env, "ORIGINAL", system_directory).await;
}

/// The global one, and one of the system's own outside it, each with a folder that has
/// the name of the game exported.
#[tokio::test]
async fn test_rom_directory() {
    for is_own in [false, true] {
        // given
        let (mut env, library_path) = with_arcade_game("System B", "1.rom").await;
        let mut rom_directory = env.rom_directory.clone();
        if is_own {
            rom_directory = env.tmp_directory.join("own");
            let system = find_system_by_name(&mut env.connection, "System B")
                .await
                .unwrap();
            env.set_system_rom_directory(&system, &rom_directory).await;
            std::fs::rename(
                library_path.parent().unwrap(),
                rom_directory.join("System B"),
            )
            .unwrap();
        }

        assert_refused(&mut env, "ORIGINAL", &rom_directory).await;
    }
}
