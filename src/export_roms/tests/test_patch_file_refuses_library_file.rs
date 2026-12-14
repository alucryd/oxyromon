use super::patch_support::*;
use super::strip_header_support::make_rom;
use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    let env = TestEnv::new().await;
    let rom = make_rom(ROM, 256, "00000000", "", "");
    // a disc converted onto the library file of the same name
    let library_file = env.tmp_directory.join(ROM);
    std::fs::copy(env.fixture_source(ROM), &library_file).unwrap();
    let ips = write_ips(&env.tmp_directory, "hack.ips", 0, 0xAA);
    let patching = Patching {
        patches: HashMap::from([(rom.id, vec![CommonRomfile::from_path(&ips).unwrap()])]),
        header: None,
        tmp_directory: TempDir::new_in(&env.tmp_directory).unwrap(),
    };
    let managed_paths = HashSet::from([std::fs::canonicalize(&library_file).unwrap()]);

    let error = patch_file(
        &env.progress_bar,
        &library_file,
        &rom,
        Some(&patching),
        &managed_paths,
    )
    .await
    .unwrap_err();

    assert!(error.to_string().contains("Refusing"), "{error}");
    assert_eq!(
        std::fs::read(&library_file).unwrap(),
        std::fs::read(env.fixture_source(ROM)).unwrap()
    );
}
