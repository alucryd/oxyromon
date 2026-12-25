use super::*;

/// Converts the entry with `trashed`, a good file of it, in `Trash`, where
/// `check-roms` moves one it can't read at that moment.
async fn assert_ore_outside_trash(trashed: &str) {
    // given
    let mut env = TestEnv::new().await;
    let staged = psn_setup(&mut env, true).await;
    let paths: Vec<&std::path::Path> = staged.iter().map(AsRef::as_ref).collect();
    env.import_roms(&paths).await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let path = romfiles_by_rom(&mut env).await.remove(trashed).unwrap();
    let data = std::fs::read(&path).unwrap();
    env.corrupt(&path).await;
    env.run(&["check-roms", "-a"]).await.unwrap();
    let trashed_path = romfiles_by_rom(&mut env).await.remove(trashed).unwrap();
    assert!(trashed_path.starts_with(system_directory.join("Trash")));
    std::fs::write(&trashed_path, data).unwrap();

    // when
    env.run(&["convert-roms", "-f", "ORE", "-a"]).await.unwrap();
    env.run(&["purge-roms", "-t", "-y"]).await.unwrap();

    // then
    assert!(!trashed_path.exists());
    let ore = system_directory.join(format!("{PSN_GAME}.ore"));
    assert!(ore.is_file());
    let by_rom = romfiles_by_rom(&mut env).await;
    assert_eq!(by_rom[PKG_NAME], ore);
    assert_eq!(by_rom[RAP_NAME], ore);
}

/// The first of the entry's files by name.
#[tokio::test]
async fn test_licence() {
    assert_ore_outside_trash(RAP_NAME).await;
}

#[tokio::test]
async fn test_package() {
    assert_ore_outside_trash(PKG_NAME).await;
}
