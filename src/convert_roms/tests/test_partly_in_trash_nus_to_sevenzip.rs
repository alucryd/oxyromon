use super::*;
use crate::test_support::CDN_DAT;

const TITLE: &str = "Test Game (USA) (Update)";

#[tokio::test]
async fn test() {
    // given a title with the first of its files by name in Trash
    let mut env = TestEnv::with_dat(CDN_DAT).await;
    let update_directory = env.fixture(TITLE).await;
    env.import_roms(&[&update_directory]).await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let folder = system_directory.join(TITLE);
    trash_good_file(&mut env, &folder.join("00000010")).await;

    // when
    env.run(&["convert-roms", "-a", "-f", "7Z"]).await.unwrap();

    // then
    assert!(!folder.exists());
    assert!(dir_entry_names(&system_directory.join("Trash")).is_empty());
    let archive_path = system_directory.join(format!("{TITLE}.7z"));
    assert_archive_outlives_purge(&mut env, &archive_path, 6).await;
}
