use super::*;
use crate::test_support::TestEnv;
use std::os::unix::fs::symlink;

/// The files are gone from a folder and from a symlink to it, which leads nowhere once
/// the purge deletes the empty folder: they were missing before that, so both rows go.
#[tokio::test]
async fn test() {
    for name in ["Old", "Trash"] {
        // given
        let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
        let system = env.system().await;
        let system_directory = env.system_directory(&system).await;
        // sorts before the symlink, so its row goes first
        let folder = system_directory.join("Bin");
        let link = system_directory.join(name);
        for (directory, name) in [
            (&folder, "Test Game (Asia).rom"),
            (&link, "Test Game (Japan).rom"),
        ] {
            let path = env.fixture(name).await;
            env.import_roms(&[&path]).await;
            let old_path = system_directory.join(name);
            let romfiles = env.romfiles().await;
            let romfile = romfiles
                .iter()
                .find(|romfile| env.romfile_path(romfile) == old_path)
                .unwrap();
            std::fs::remove_file(&old_path).unwrap();
            let stored_path = env.stored_path(&directory.join(name));
            update_romfile(
                &mut env.connection,
                romfile.id,
                &stored_path,
                romfile.size as u64,
                romfile.system_id,
            )
            .await
            .unwrap();
        }
        std::fs::create_dir(&folder).unwrap();
        symlink(&folder, &link).unwrap();

        // when
        env.run(&["purge-roms", "-m"]).await.unwrap();

        // then
        assert!(env.romfiles().await.is_empty());
        assert!(!folder.exists());
        assert!(link.is_symlink());
    }
}
