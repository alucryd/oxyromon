// A clone in a 7z is left in it by a merged rebuild: complete, but not in its
// parent's ZIP, so a stub would launch it without its files.

use super::*;
use crate::archive::{ArchiveType, ToArchive, get_archive_compression};
use crate::rebuild_roms::merged_set::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given the parent and first clone in ZIPs, the second clone in a 7z
    let mut env = TestEnv::new().await;
    let system = import_merged_dat(&mut env).await;
    for (game, entries) in [
        (
            "Test Parent",
            vec![
                ("Test Program.rom", "Test Game (USA, Europe).rom"),
                ("Test Common.rom", "Test Game (Japan).rom"),
            ],
        ),
        (
            "Test Clone 1",
            vec![
                ("Test Program.rom", "Test Game (USA) (Rev 1).rom"),
                ("Test Clones.rom", "Test Game (USA, Europe) (Beta).rom"),
            ],
        ),
    ] {
        let path = env.tmp_directory.join(format!("{game}.zip"));
        write_zip(&env, &path, &entries);
        env.run(&["import-roms", "-u", "skip", path.to_str().unwrap()])
            .await
            .unwrap();
    }
    let staging = env.tmp_directory.join("staging");
    let rom = staging.join("Test Clones.rom");
    std::fs::create_dir_all(&staging).unwrap();
    std::fs::copy(
        env.fixture_source("Test Game (USA, Europe) (Beta).rom"),
        &rom,
    )
    .unwrap();
    let compression =
        get_archive_compression(&mut env.connection, &ArchiveType::Sevenzip, None).await;
    let sevenzip = CommonRomfile::from_path(&rom)
        .unwrap()
        .to_archive(
            &env.progress_bar,
            &staging,
            &env.tmp_directory,
            "Test Clone 2",
            &ArchiveType::Sevenzip,
            &compression,
            false,
        )
        .await
        .unwrap()
        .romfile
        .path;
    env.run(&["import-roms", "-u", "skip", sevenzip.to_str().unwrap()])
        .await
        .unwrap();

    // and the set merged, with clone stubs on
    rebuild(&mut env.connection, &env.progress_bar, "MERGED").await;
    set_bool(
        &mut env.connection,
        "ARCADE_CLONE_STUBS",
        true,
        Some(system.id),
    )
    .await;
    let system_directory = get_system_directory(&mut env.connection, &system)
        .await
        .unwrap();
    assert!(system_directory.join("Test Clone 2.7z").is_file());

    // when
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();

    // then only the merged clone has a stub
    assert_eq!(
        std::fs::read(system_directory.join("Test Clone 1.zip")).unwrap(),
        EMPTY_ZIP
    );
    assert!(!system_directory.join("Test Clone 2.zip").exists());
    assert!(system_directory.join("Test Clone 2.7z").is_file());
}
