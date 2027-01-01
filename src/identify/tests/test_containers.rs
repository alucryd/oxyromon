use super::*;

#[tokio::test]
async fn containers() {
    let mut env = TestEnv::new().await;
    for (suffix, fact) in [
        (".cia", "Title ID: 000400000F800100"),
        (".iso", "Files: 1 (256 bytes)"),
        (".cso", "358400 logical bytes"),
        (".zso", "358400 logical bytes"),
        (" (ISO).chd", "CHD v5"),
        (".rom.7z", "Files: 1 (256 bytes)"),
        (".rom.zip", "Files: 1 (256 bytes)"),
    ] {
        let path = env.fixture_source(&format!("Test Game (USA, Europe){suffix}"));
        let text = identify(&mut env, &path, false).await;
        assert!(text.contains(fact), "{text}");
    }
    let path = env.tmp_directory.join("wrong.chd");
    std::fs::copy(env.fixture_source("Test Game (USA, Europe).rom.zip"), &path).unwrap();
    let text = identify(&mut env, &path, false).await;
    assert!(
        text.contains("ZIP (signature)") && text.contains("Files: 1"),
        "{text}"
    );
}

#[tokio::test]
async fn switch_and_vita() {
    use ::test_support::{nup, switch, vita};
    let mut env = TestEnv::new().await;
    let card = vita::game_card(&[("dir/data.bin".into(), vec![1; 42])]);
    for (bytes, fact) in [
        (nup::game(false), "Synthetic Game"),
        (
            switch::program_nsp(&[("main", b"code")], &[("data", b"sample")]).img,
            "Switch NSP",
        ),
        (vita::psv(&card.img, b"PSV\0"), "dir/data.bin"),
    ] {
        let path = env.tmp_directory.join("unknown");
        std::fs::write(&path, bytes).unwrap();
        let text = identify(&mut env, &path, false).await;
        assert!(text.contains(fact), "{text}");
    }
}

#[tokio::test]
async fn secure_partition_and_package() {
    use ::test_support::{ps3, switch};
    let mut env = TestEnv::new().await;
    let path = env.tmp_directory.join("unknown");
    std::fs::write(&path, switch::xci(&[("game.nca", b"sample")], true)).unwrap();
    let text = identify(&mut env, &path, false).await;
    assert!(
        text.contains("Secure partition") && text.contains("game.nca"),
        "{text}"
    );
    std::fs::write(&path, ps3::package(0x8000).bytes).unwrap();
    let text = identify(&mut env, &path, false).await;
    assert!(text.contains(ps3::PKG_CONTENT_ID), "{text}");
}

#[tokio::test]
async fn compressed_disc_sizes() {
    let mut env = TestEnv::new().await;
    let raw = env.tmp_directory.join("disc.iso");
    let rvz = raw.with_extension("rvz");
    let wux = raw.with_extension("wux");
    std::fs::write(&raw, ::test_support::gcwii::gamecube_disc(0x580000)).unwrap();
    rvz_rs::compress(&raw, &rvz, &Default::default(), &[], &mut |_| {}).unwrap();
    wux_rs::compress(&raw, &wux, &mut |_| {}).unwrap();
    for path in [rvz, wux] {
        let text = identify(&mut env, &path, false).await;
        assert!(text.contains("5767168 logical bytes"), "{text}");
    }
}
