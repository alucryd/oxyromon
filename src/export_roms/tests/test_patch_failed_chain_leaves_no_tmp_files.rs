use super::patch_support::*;
use super::strip_header_support::make_rom;
use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    let env = TestEnv::new().await;
    let rom = make_rom(ROM, 256, "00000000", "", "");
    let source = env.fixture(ROM).await;
    // the second BPS checks for the original, but gets the first's output
    let mut patches = vec![];
    for name in ["first.bps", "second.bps"] {
        let bps = env.tmp_directory.join(name);
        std::fs::copy(env.fixture_source(BPS), &bps).unwrap();
        patches.push(CommonRomfile::from_path(&bps).unwrap());
    }
    let patching = Patching {
        patches: HashMap::from([(rom.id, patches)]),
        header: None,
        tmp_directory: TempDir::new_in(&env.tmp_directory).unwrap(),
    };

    assert!(
        apply_patches(&env.progress_bar, &source, &rom, &patching)
            .await
            .is_err()
    );

    // not even the first patch's output waits for the system to finish
    assert_eq!(
        std::fs::read_dir(patching.tmp_directory.path())
            .unwrap()
            .count(),
        0
    );
}
