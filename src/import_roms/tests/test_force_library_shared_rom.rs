use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given two games of one system sharing a file, the first one's imported
    let mut env = TestEnv::new().await;
    env.import_dat_replacing(
        "Test System (20200721).dat",
        &[
            ("310212e8", "cc721e14"),
            (
                "d14b417004b9cc868286a0eafb257d2b",
                "c1fe7a7ed317bd069b0cb7bdbc40be01",
            ),
            (
                "5fcce2e41101d4e0f22a9279e65839145fa61846",
                "4b3e49f0f22c7ce5f1eb7c30a2bbd6fb4fdc6f3d",
            ),
        ],
    )
    .await;
    let system = env.system().await;
    let path = env.fixture("Test Game (USA, Europe).rom").await;
    env.run(&["import-roms", "-u", "first", path.to_str().unwrap()])
        .await
        .unwrap();
    let roms = env.roms_with_romfiles(&system).await;
    assert_eq!(roms.len(), 1);
    assert_eq!(roms[0].name, "Test Game (USA, Europe).rom");
    let library = env.rom_directory.clone();

    // when the library is imported again, then the file is not taken to the
    // second game's name
    env.assert_import_keeps_library(&["-f"], &library).await;
    let roms = env.roms_with_romfiles(&system).await;
    assert_eq!(roms.len(), 1);
    assert_eq!(roms[0].name, "Test Game (USA, Europe).rom");
}
