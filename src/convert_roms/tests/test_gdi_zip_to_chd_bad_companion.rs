use super::*;
use crate::test_support::{SyntheticGdiSpec, TestEnv, snapshot};

#[tokio::test]
async fn test() {
    // given two GDI games in ZIPs, the first's IP.BIN altered in its ZIP
    let mut env = TestEnv::new().await;
    let spec = |game_name, seed| SyntheticGdiSpec {
        game_name,
        companion_name: Some("IP.BIN"),
        seed,
        ..Default::default()
    };
    let set = env.create_synthetic_gdi_set(
        "Sega - Dreamcast",
        &[spec(BAD_GDI_GAME, 63), spec(GOOD_GDI_GAME, 64)],
    );
    env.run(&["import-dats", set.dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let companion = std::fs::read(set.games[0].folder.join("IP.BIN")).unwrap();
    env.import_roms(&[&set.games[0].zip_path, &set.games[1].zip_path])
        .await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let bad_zip = system_directory.join(format!("{BAD_GDI_GAME}.zip"));
    let mut bytes = std::fs::read(&bad_zip).unwrap();
    // the ZIP stores its entries as they are
    let start = bytes
        .windows(companion.len())
        .position(|window| window == companion)
        .unwrap();
    bytes[start] ^= 0xFF;
    std::fs::write(&bad_zip, bytes).unwrap();
    let is_bad = |path: &Path| path.to_string_lossy().contains(BAD_GDI_GAME);
    let bad_files = |system_directory: &Path| {
        let mut files = snapshot(system_directory);
        files.retain(|(path, ..)| is_bad(path));
        files
    };
    let before = bad_files(&system_directory);

    // when
    env.run(&["convert-roms", "-f", "CHD", "-a"]).await.unwrap();

    // then the first is left as it was, and the second converted
    assert_eq!(bad_files(&system_directory), before);
    assert_eq!(before.len(), 1);
    assert!(
        system_directory
            .join(format!("{GOOD_GDI_GAME}.chd"))
            .is_file()
    );
}
