use super::*;

/// Extracted as GDI, the CHD's tracks are not those the DAT lists: the others are
/// taken, whatever the check.
async fn assert_tracks_of_the_dat(flags: &[&str]) {
    // given
    let (mut env, folder) = TestEnv::with_gdi_game_in_cue_bin_chd().await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await.join("Game");

    let sheet = std::fs::read(system_directory.join("disc.gdi")).unwrap();

    // when
    convert_all(&mut env, &[&["ORIGINAL"], flags].concat()).await;

    // then
    let names = ["disc.gdi", "track01.bin", "track02.bin", "track03.bin"];
    assert_eq!(
        dir_entry_names(&system_directory),
        names.map(str::to_owned).into()
    );
    assert_eq!(
        std::fs::read(system_directory.join("disc.gdi")).unwrap(),
        sheet
    );
    for name in &names[1..] {
        let data = std::fs::read(system_directory.join(name)).unwrap();
        assert!(data == std::fs::read(folder.join(name)).unwrap(), "{name}");
    }
    assert_all_complete(&mut env).await;
}

#[tokio::test]
async fn test() {
    assert_tracks_of_the_dat(&[]).await;
}

#[tokio::test]
async fn test_no_check() {
    assert_tracks_of_the_dat(&["--no-check"]).await;
}
