use super::strip_header_support::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    let mut env = TestEnv::with_dat(NES_HEADERED_DAT).await;
    let system = import_headered_nes_rom(&mut env).await;

    let destination = env.tmp_directory.join("destination");
    let err = env
        .run(&[
            "export-roms",
            "-s",
            &system.name,
            "-f",
            "ORE",
            "--strip-header",
            "-d",
            destination.to_str().unwrap(),
        ])
        .await
        .unwrap_err()
        .to_string();

    assert!(err.contains("--strip-header"), "{err}");
    assert!(err.contains("ORIGINAL"), "{err}");
    assert!(err.contains("ZIP"), "{err}");
    assert!(err.contains("7Z"), "{err}");
}
