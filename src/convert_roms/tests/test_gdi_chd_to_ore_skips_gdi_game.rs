use super::*;
use crate::test_support::{RecordingTerm, SyntheticGdiSpec, TestEnv, rom_entry};

const GDI_GAME: &str = "Dreamcast Game (USA)";
const DISC_GAME: &str = "Test Game (USA)";

#[tokio::test]
async fn test() {
    // given a GDI-backed CHD game and a disc's CHD in one system
    let mut env = TestEnv::new().await;
    let set = env.create_synthetic_gdi_set(
        "Test System",
        &[SyntheticGdiSpec {
            game_name: GDI_GAME,
            companion_name: Some("IP.BIN"),
            seed: 81,
            ..Default::default()
        }],
    );
    let iso_path = env.fixture("Test Game (USA).iso").await;
    let iso = std::fs::read(&iso_path).unwrap();
    let dat = std::fs::read_to_string(&set.dat_path).unwrap().replace(
        "</datafile>",
        &format!(
            "\t<game name=\"{DISC_GAME}\">\n\t\t<description>{DISC_GAME}</description>\n{}\t</game>\n</datafile>",
            rom_entry("Test Game (USA).iso", &iso)
        ),
    );
    std::fs::write(&set.dat_path, dat).unwrap();
    env.run(&["import-dats", set.dat_path.to_str().unwrap()])
        .await
        .unwrap();
    env.import_roms(&[set.games[0].zip_path.as_path(), iso_path.as_path()])
        .await;
    env.run(&["convert-roms", "-f", "ORIGINAL", "-a"])
        .await
        .unwrap();
    env.run(&["convert-roms", "-f", "CHD", "-a"]).await.unwrap();

    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let disc_chd = system_directory.join(format!("{DISC_GAME}.chd"));
    assert!(system_directory.join(format!("{GDI_GAME}.chd")).is_file());
    assert!(disc_chd.is_file());
    let before = game_state(&mut env, &system, GDI_GAME).await;

    // when
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    env.run(&["convert-roms", "-f", "ORE", "-a"]).await.unwrap();

    // then the GDI game is skipped and left as it was, and the disc converted
    let output = term.contents();
    assert!(
        output.contains("GD-ROM CHDs with a GDI sheet are not converted to ORE"),
        "{output}"
    );
    assert_eq!(game_state(&mut env, &system, GDI_GAME).await, before);
    assert!(!disc_chd.exists());
    assert!(system_directory.join(format!("{DISC_GAME}.ore")).is_file());
    let disc_romfile = env
        .romfiles()
        .await
        .into_iter()
        .find(|romfile| romfile.path.contains(DISC_GAME))
        .unwrap();
    assert!(disc_romfile.path.ends_with(".ore"), "{}", disc_romfile.path);
}
