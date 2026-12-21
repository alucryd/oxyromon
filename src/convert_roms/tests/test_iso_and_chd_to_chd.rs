use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given a game of two ISOs, the second already in a CHD
    let mut env = TestEnv::new().await;
    let system = env.import_iso_and_chd_game().await;

    // when
    env.run(&["convert-roms", "-f", "CHD", "-a"]).await.unwrap();

    // then its loose ISO is converted too
    let roms = env.roms_with_romfiles(&system).await;
    assert_eq!(roms.len(), 2);
    for rom in &roms {
        let romfile = find_romfile_by_id(&mut env.connection, rom.romfile_id.unwrap()).await;
        assert!(
            romfile.path.ends_with(".chd"),
            "{} is in {}",
            rom.name,
            romfile.path
        );
        assert!(env.romfile_path(&romfile).is_file());
    }
}
