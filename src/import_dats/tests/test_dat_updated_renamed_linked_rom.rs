use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    let dat = "Test System (20200721).dat";
    for (fixture, name) in [
        ("Test Game (USA, Europe).rom", "Test Game (USA, Europe).rom"),
        (
            "Test Game (USA, Europe).rom.zip",
            "Test Game (USA, Europe).zip",
        ),
        (
            "Test Game (USA, Europe).cso",
            "Test Game (USA, Europe) (ISO).cso",
        ),
    ] {
        // given an imported ROM, and the same ROM of another system imported
        // as a symlink to its file
        let mut env = TestEnv::with_dat(dat).await;
        let system = env.system().await;
        let path = env.fixture(fixture).await;
        env.import_roms(&[&path]).await;
        let romfile = env.single_romfile().await;
        let romfile_path = env.romfile_path(&romfile);
        assert!(romfile.path.ends_with(name), "{}", romfile.path);
        env.import_dat_replacing(
            dat,
            &[("<name>Test System</name>", "<name>Other System</name>")],
        )
        .await;
        let other_system = find_systems(&mut env.connection)
            .await
            .into_iter()
            .find(|other| other.id != system.id)
            .unwrap();
        let other_directory = env.system_directory(&other_system).await;
        std::fs::create_dir_all(&other_directory).unwrap();
        std::os::unix::fs::symlink(&romfile_path, other_directory.join(name)).unwrap();
        env.import_roms(&[&other_directory]).await;
        assert_eq!(
            env.roms_with_romfiles(&other_system).await.len(),
            1,
            "{fixture}"
        );

        // when an update renames the first system's game
        env.import_dat_replacing(
            dat,
            &[
                ("<version>20", "<version>21"),
                ("Test Game", "Renamed Game"),
            ],
        )
        .await;

        // then its file follows it, whatever the other system's row leads to
        let renamed_name = romfile.path.replace("Test Game", "Renamed Game");
        let renamed_path = env.rom_directory.join(&renamed_name);
        assert!(
            renamed_path.is_file() && !renamed_path.is_symlink(),
            "{fixture}"
        );
        let romfiles = env.romfiles_of(&system).await;
        assert_eq!(romfiles.len(), 1, "{fixture}");
        assert_eq!(romfiles[0].path, renamed_name, "{fixture}");
    }
}
