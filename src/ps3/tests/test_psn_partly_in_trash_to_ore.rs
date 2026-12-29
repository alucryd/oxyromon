use super::*;

/// Converts the entry with `trashed`, a good file of it, in `Trash`.
async fn assert_ore_outside_trash(trashed: &str) {
    // given
    let mut env = TestEnv::new().await;
    let staged = psn_setup(&mut env, true).await;
    let paths: Vec<&std::path::Path> = staged.iter().map(AsRef::as_ref).collect();
    env.import_roms(&paths).await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let path = romfiles_by_rom(&mut env).await.remove(trashed).unwrap();
    let trashed_path = env.trash(&path).await;
    assert_eq!(romfiles_by_rom(&mut env).await[trashed], trashed_path);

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
