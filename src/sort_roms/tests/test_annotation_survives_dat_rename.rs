use crate::test_support::TestEnv;
use std::path::Path;

#[tokio::test]
async fn test() {
    // given an annotated system holding the unknown USA release and the
    // European one whose name promises French
    let mut env = TestEnv::with_dat("Language Test System (20200721).dat").await;

    let rom = env.fixture("Language Game (USA).rom").await;
    env.import_roms(&[Path::new(&rom)]).await;
    let rom = env.fixture("Language Game (Europe) (En,Fr).rom").await;
    env.import_roms(&[Path::new(&rom)]).await;

    let annotation = env.fixture("Language Test System.json").await;
    env.run(&["import-metadata", annotation.to_str().unwrap()])
        .await
        .unwrap();

    // when a DAT update renames every game
    let renamed = env.fixture_source("Language Test System (20261208) (Renamed).dat");
    env.run(&["import-dats", "--update", renamed.to_str().unwrap()])
        .await
        .unwrap();

    // and the system sorts for a French user
    let system = env.system().await;
    env.set_bool("INFER_CLONES", true, system.id).await;
    env.set_string("ELECTION_ORDER", "language", system.id)
        .await;
    env.add_to_list("LANGUAGES_ONE", "Fr", system.id).await;
    env.run(&["sort-roms", "--all", "--yes", "--1g1r", "US", "EU"])
        .await
        .unwrap();

    // then the annotations, keyed by ROM SHA1, still match the renamed
    // games, and the USA release still wins on them
    let system_directory = env.system_directory(&system).await;
    let romfiles = env.romfiles_of(&system).await;
    for (name, folders) in [
        ("Language Game (USA).rom", &["1G1R"][..]),
        ("Language Game (Europe) (En,Fr).rom", &["Trash"][..]),
    ] {
        let romfile = romfiles
            .iter()
            .find(|romfile| romfile.path.ends_with(name))
            .unwrap_or_else(|| panic!("\"{name}\" should still have a romfile"));
        let mut path = system_directory.join(folders.join("/"));
        path = path.join(name);
        assert_eq!(romfile.path, env.stored_path(&path), "\"{name}\" position");
    }
}
