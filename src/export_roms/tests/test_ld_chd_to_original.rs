use super::*;
use crate::test_support::{LD_DAT, TestEnv};

const NAME: &str = "Test Game (USA, Europe) (LD)";

/// A LaserDisc's CHD is exported as the AVI it holds.
#[tokio::test]
async fn test_ld_chd_to_original() {
    // given
    let mut env = TestEnv::with_dat(LD_DAT).await;
    let chd_path = env.tmp_directory.join(format!("{NAME}.chd"));
    chd_rs::create_ld(
        &env.fixture_source(&format!("{NAME}.riff")),
        &chd_path,
        None,
        [u32::from_be_bytes(*b"avhu"), 0, 0, 0],
        None,
        &mut |_| {},
    )
    .unwrap();
    let riff_path = env.tmp_directory.join("expected.riff");
    let mut chd = chd_rs::Chd::open(&chd_path).unwrap();
    chd_rs::extract_ld(&mut chd, &riff_path, &mut |_| {}).unwrap();
    env.import_roms(&[&chd_path]).await;
    assert!(env.single_romfile().await.path.ends_with(".chd"));

    // when
    let (exported, _) = export_system(&mut env, "ORIGINAL").await;

    // then
    let name = format!("{NAME}.riff");
    assert_eq!(exported, HashSet::from([name.clone()]));
    let exported_path = env.tmp_directory.join("export-ORIGINAL").join(name);
    assert!(std::fs::read(exported_path).unwrap() == std::fs::read(riff_path).unwrap());
}
