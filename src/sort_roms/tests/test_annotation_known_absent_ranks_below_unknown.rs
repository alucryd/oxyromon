use crate::test_support::TestEnv;
use std::path::Path;

#[tokio::test]
async fn test() {
    // given two releases, one whose name says nothing and one whose name
    // promises French
    let mut env = TestEnv::with_dat("Language Test System (20200721).dat").await;

    let rom = env.fixture("Language Game (USA).rom").await;
    env.import_roms(&[Path::new(&rom)]).await;
    let rom = env.fixture("Language Game (Europe) (En,Fr).rom").await;
    env.import_roms(&[Path::new(&rom)]).await;

    // and an annotation that checked the European one and found only
    // German in it, whatever its name says
    let path = env.tmp_directory.join("Language Test System.json");
    std::fs::write(
        &path,
        r#"{
            "version": "2026-12-07",
            "releases": [
                {
                    "name": "Language Game (Europe) (En,Fr)",
                    "sha1": ["03f4d640ffc8fc9adc9ff0474d1c0caaafc2852d"],
                    "languages": ["De"],
                    "source": "tested on hardware"
                }
            ]
        }"#,
    )
    .unwrap();
    env.run(&["import-metadata", path.to_str().unwrap()])
        .await
        .unwrap();

    // when the system sorts for a French user
    let system = env.system().await;
    env.set_bool("INFER_CLONES", true, system.id).await;
    env.set_string("ELECTION_ORDER", "language", system.id)
        .await;
    env.add_to_list("LANGUAGES_ONE", "Fr", system.id).await;
    env.run(&["sort-roms", "--all", "--yes", "--1g1r", "US", "EU"])
        .await
        .unwrap();

    // then the annotation demotes the European release to known-absent,
    // below the unknown USA one: a release that says so isn't wanted, one
    // that says nothing may still be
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
