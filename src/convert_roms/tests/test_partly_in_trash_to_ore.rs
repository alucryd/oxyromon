use super::*;
use crate::test_support::AMIGA_DAT;

const DISKS: [&str; 2] = [
    "Test Game (Europe) (Disk 1).ipf",
    "Test Game (Europe) (Disk 2).ipf",
];

#[tokio::test]
async fn test() {
    for trashed in DISKS {
        // given
        let mut env = TestEnv::with_dat(AMIGA_DAT).await;
        let disks = [env.fixture(DISKS[0]).await, env.fixture(DISKS[1]).await];
        env.import_roms(&[&disks[0], &disks[1]]).await;
        let system = env.system().await;
        let system_directory = env.system_directory(&system).await;
        trash_good_file(&mut env, &system_directory.join(trashed)).await;

        // when
        env.run(&["convert-roms", "-a", "-f", "ORE"]).await.unwrap();
        env.run(&["purge-roms", "-t", "-y"]).await.unwrap();

        // then
        let ore = system_directory.join("Test Game (Europe).ore");
        env.assert_set(&ore, "amiga", &DISKS);
        assert_eq!(env.single_romfile().await.path, env.stored_path(&ore));
        assert!(dir_entry_names(&system_directory.join("Trash")).is_empty());
    }
}
