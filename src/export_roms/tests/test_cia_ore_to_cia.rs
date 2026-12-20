use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given a 3DS title's CIA, imported and stored as its CDN folder in an ORE
    let mut env = TestEnv::with_dat("Test System (20231024) (CIA).dat").await;
    let cia = env.fixture("Test Game (USA, Europe).cia").await;
    let original = std::fs::read(&cia).unwrap();
    env.run(&["import-roms", cia.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;
    let destination_directory = env.tmp_directory.join("destination");
    let copied = destination_directory.join("copied");
    let packed = destination_directory.join("packed");
    for directory in [&copied, &packed] {
        create_directory(&env.progress_bar, directory, true)
            .await
            .unwrap();
    }
    let export = |destination: &Path| {
        ["export-roms", "-s", &system.name, "-f", "CIA", "-d"]
            .map(String::from)
            .into_iter()
            .chain([destination.to_str().unwrap().to_owned()])
            .collect::<Vec<_>>()
    };

    // when exported while still a CIA
    let args = export(&copied);
    env.run(&args.iter().map(String::as_str).collect::<Vec<_>>())
        .await
        .unwrap();

    // then it is copied as it is
    assert!(std::fs::read(copied.join("Test Game (USA, Europe).cia")).unwrap() == original);

    // when exported from its ORE
    env.run(&["convert-roms", "-f", "ORE", "-a"]).await.unwrap();
    let args = export(&packed);
    env.run(&args.iter().map(String::as_str).collect::<Vec<_>>())
        .await
        .unwrap();

    // then its CDN folder packs back into the CIA, but for its meta section
    let mut expected = original;
    expected.truncate(0x11_F900);
    expected[0x14..0x18].fill(0);
    assert!(std::fs::read(packed.join("Test Game (USA, Europe).cia")).unwrap() == expected);
}
