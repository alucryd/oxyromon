use super::patch_support::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    let mut env = TestEnv::with_dat(PATCHES_DAT).await;
    let (system, _) = import_rom(&mut env).await;
    let destination = env.tmp_directory.join("destination");

    let error = env
        .run(&[
            "export-roms",
            "-s",
            &system,
            "-f",
            "CHD",
            "--patch",
            "-d",
            destination.to_str().unwrap(),
        ])
        .await
        .unwrap_err();

    assert!(error.to_string().contains("--patch"), "{error}");
}
