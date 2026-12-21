use super::*;

const GAME: &str = "Test Game (USA, Europe)";

#[tokio::test]
async fn test() {
    // given an arcade game of a disk and a ROM in its ZIP
    let mut env = TestEnv::with_dat("Test System (20241230) (MAME Mixed).dat").await;
    let rom_path = env.fixture("Test Game (USA, Europe).rom").await;
    let chd_path = env.fixture("Test Game (USA, Europe) (RDSK).chd").await;
    env.import_roms(&[&rom_path, &chd_path]).await;
    env.run(&["rebuild-roms", "-a", "-m", "MERGED"])
        .await
        .unwrap();
    let extensions: HashSet<String> = env
        .romfiles()
        .await
        .into_iter()
        .map(|romfile| romfile.path.rsplit('.').next().unwrap().to_owned())
        .collect();
    assert_eq!(
        extensions,
        HashSet::from(["zip".to_owned(), "chd".to_owned()])
    );

    // when
    let (destination, _) = export_system(&mut env, "ZIP").await;

    // then the disk is exported
    let zip_path = destination.join(format!("{GAME}.zip"));
    let archive = zip::ZipArchive::new(std::fs::File::open(zip_path).unwrap()).unwrap();
    let names: Vec<String> = archive
        .file_names()
        .map(|name| name.unwrap().into_owned())
        .collect();
    assert_eq!(names, [format!("{GAME}.rdsk")]);

    // when
    let (destination, _) = export_system(&mut env, "ORIGINAL").await;

    // then the ROM is
    assert_eq!(
        dir_entry_names(&destination),
        HashSet::from([GAME.to_owned()])
    );
    assert_eq!(
        dir_entry_names(&destination.join(GAME)),
        HashSet::from([format!("{GAME}.rom")])
    );
}
