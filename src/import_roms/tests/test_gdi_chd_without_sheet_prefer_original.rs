use super::*;
use crate::test_support::{RecordingTerm, SyntheticGdiSpec, TestEnv};

const SHEETLESS_GAME: &str = "Sheetless Game (USA)";
const ZIP_GAME: &str = "Zip Game (USA)";

#[tokio::test]
async fn test() {
    // given a GD-ROM CHD without its sheet and a GDI game in a ZIP, their system preferring ORIGINAL
    let mut env = TestEnv::new().await;
    let set = env.create_synthetic_gdi_set(
        "Sega - Dreamcast",
        &[
            SyntheticGdiSpec {
                game_name: SHEETLESS_GAME,
                seed: 65,
                ..Default::default()
            },
            SyntheticGdiSpec {
                game_name: ZIP_GAME,
                data_ext: "iso",
                data_sector_size: 2048,
                seed: 66,
                ..Default::default()
            },
        ],
    );
    env.run(&["import-dats", set.dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    env.set_string("PREFER_FORMAT", "ORIGINAL", system.id).await;
    let chd_path = gdi_chd(&env, &set.games[0].folder.join("disc.gdi"), SHEETLESS_GAME).await;

    // when both are imported in one run
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    env.run(&[
        "import-roms",
        "-u",
        "skip",
        chd_path.to_str().unwrap(),
        set.games[1].zip_path.to_str().unwrap(),
    ])
    .await
    .unwrap();

    // then the CHD is kept with a warning, and the ZIP's game converted
    let output = term.contents();
    assert!(output.contains("No CUE or GDI file"), "{output}");
    assert!(!output.contains("Auto-conversion"), "{output}");
    assert!(
        system_directory
            .join(format!("{SHEETLESS_GAME}.{CHD_EXTENSION}"))
            .is_file()
    );
    assert!(system_directory.join(ZIP_GAME).join("disc.gdi").is_file());
    assert!(
        env.romfiles()
            .await
            .iter()
            .all(|romfile| !romfile.path.ends_with(".zip"))
    );
}
