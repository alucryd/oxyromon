use super::gdi_chd_with_sheet;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given a GDI game's CHD cut short of the map chd-rs reads on opening
    let mut env = TestEnv::new().await;
    let game = gdi_chd_with_sheet(&mut env, "Sheet Game (USA)", 71).await;
    env.truncate(&game.chd_path, 1024).await;

    // when
    env.run(&["check-roms", "-a"]).await.unwrap();

    // then it alone is trashed, its sheet passing
    let romfiles = env.romfiles().await;
    assert_eq!(romfiles.len(), 2);
    for (id, trashed) in [(game.chd_romfile_id, true), (game.gdi_romfile_id, false)] {
        let romfile = romfiles.iter().find(|romfile| romfile.id == id).unwrap();
        assert_eq!(
            romfile.path.contains("/Trash/"),
            trashed,
            "{}",
            romfile.path
        );
        assert!(env.romfile_path(romfile).is_file());
    }
}
