use super::create_uncompressed_hd;
use crate::check_roms::check_chd;
use crate::database::find_roms_with_romfile_by_system_id;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::with_dat("Test System (20241228) (MAME CHD).dat").await;
    let romfile_path = env.fixture("Test Game (USA, Europe) (RDSK).chd").await;
    env.import_roms(&[&romfile_path]).await;

    let romfile = env.single_romfile().await;
    let original_path = env.romfile_path(&romfile);
    let uncompressed_path = create_uncompressed_hd(&env).await;
    tokio::fs::copy(&uncompressed_path, &original_path)
        .await
        .unwrap();
    let system = env.system().await;
    let roms = find_roms_with_romfile_by_system_id(&mut env.connection, system.id).await;

    // when
    let Ok(Err(error)) = check_chd(
        &mut env.connection,
        &env.progress_bar,
        &None,
        &romfile,
        &roms.iter().collect::<Vec<_>>(),
    )
    .await
    else {
        panic!("the uncompressed CHD passed or was skipped");
    };

    // then it fails as uncompressed: an uncompressed CHD holds zeros where
    // its SHA-1s go, so no SHA-1 of a DAT could match it either
    assert_eq!(error.to_string(), "Cannot verify uncompressed CHD");

    // when
    env.run(&["check-roms", "-a"]).await.unwrap();

    // then
    assert!(!original_path.exists());
    let romfile = env.single_romfile().await;
    assert!(romfile.path.contains("/Trash/"));
    assert!(env.romfile_path(&romfile).is_file());
}
