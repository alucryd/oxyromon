use super::*;

#[tokio::test]
async fn card_tree() {
    let mut env = TestEnv::new().await;
    let path = env.tmp_directory.join("card.3ds");
    let names = (0..12).map(|i| format!("item{i:02}")).collect::<Vec<_>>();
    let files = names
        .iter()
        .map(|name| (name.as_str(), vec![1; 42]))
        .collect::<Vec<_>>();
    let card = ::test_support::ctr::card(&[], &files);
    std::fs::write(&path, card.img).unwrap();
    let text = identify(&mut env, &path, false).await;
    assert!(
        text.contains("item00") && !text.contains("item11") && text.contains("more"),
        "{text}"
    );
    let text = identify(&mut env, &path, true).await;
    assert!(text.contains("item11"), "{text}");
}

#[tokio::test]
async fn ds_and_its_ore_index() {
    let mut env = TestEnv::new().await;
    let raw = env.tmp_directory.join("game.nds");
    let ore = raw.with_extension("ore");
    let bytes = ::test_support::nds::card(1, &[("sound/sample", b"music")], 0xff, false);
    std::fs::write(&raw, bytes).unwrap();
    ore_rs::compress(&raw, &ore, &Default::default(), &[], &mut |_| {}).unwrap();
    for path in [raw, ore] {
        let text = identify(&mut env, &path, true).await;
        assert!(text.contains("sound/sample"), "{text}");
    }
}

#[tokio::test]
async fn floppy_set() {
    let mut env = TestEnv::new().await;
    let folder = env.tmp_directory.join("set");
    std::fs::create_dir(&folder).unwrap();
    for i in 1..=2 {
        let name = format!("Test Game (Europe) (Disk {i}).ipf");
        std::fs::copy(env.fixture_source(&name), folder.join(name)).unwrap();
    }
    let ore = folder.with_extension("ore");
    let options = ore_rs::Options {
        platform: Some("amiga"),
        ..Default::default()
    };
    ore_rs::compress(&folder, &ore, &options, &[], &mut |_| {}).unwrap();
    let text = identify(&mut env, &ore, false).await;
    assert!(
        text.contains("Files: 2") && text.contains("(Disk 2).ipf"),
        "{text}"
    );
}
