use super::*;
use crate::test_support::{RecordingTerm, SyntheticGdiSpec, TestEnv};

const GDI_GAME: &str = "Dreamcast Game (USA)";
const CUE_BIN_GAME: &str = "Test Game (USA, Europe) (CUE BIN)";

#[tokio::test]
async fn test() {
    // given a GDI-backed CHD game whose sheet is gone but whose IP.BIN is
    // still imported, and a CUE/BIN game's CHD in one system
    let mut env = TestEnv::new().await;
    let set = env.create_synthetic_gdi_set(
        "Test System",
        &[SyntheticGdiSpec {
            game_name: GDI_GAME,
            companion_name: Some("IP.BIN"),
            seed: 82,
            ..Default::default()
        }],
    );
    let fixture_dat =
        std::fs::read_to_string(env.fixture_source("Test System (20200721).dat")).unwrap();
    let start = fixture_dat
        .find(&format!("\t<game name=\"{CUE_BIN_GAME}\">"))
        .unwrap();
    let end = start + fixture_dat[start..].find("</game>\n").unwrap() + "</game>\n".len();
    let dat = std::fs::read_to_string(&set.dat_path).unwrap().replace(
        "</datafile>",
        &format!("{}</datafile>", &fixture_dat[start..end]),
    );
    std::fs::write(&set.dat_path, dat).unwrap();
    env.run(&["import-dats", set.dat_path.to_str().unwrap()])
        .await
        .unwrap();
    env.import_roms(&[set.games[0].zip_path.as_path()]).await;
    env.run(&["convert-roms", "-f", "ORIGINAL", "-a"])
        .await
        .unwrap();
    env.run(&["convert-roms", "-f", "CHD", "-a"]).await.unwrap();
    let chd_path = env
        .fixture("Test Game (USA, Europe) (Multiple Tracks).chd")
        .await;
    let cue_path = env
        .fixture("Test Game (USA, Europe) (Multiple Tracks).cue")
        .await;
    env.import_roms(&[chd_path.as_path(), cue_path.as_path()])
        .await;

    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let gdi_chd = system_directory.join(format!("{GDI_GAME}.chd"));
    let gdi_folder = system_directory.join(GDI_GAME);
    let cue_bin_chd = system_directory.join(format!("{CUE_BIN_GAME}.chd"));
    assert!(gdi_chd.is_file());
    assert!(gdi_folder.join("IP.BIN").is_file());
    assert!(cue_bin_chd.is_file());
    std::fs::remove_file(gdi_folder.join("disc.gdi")).unwrap();
    env.run(&["purge-roms", "-m"]).await.unwrap();

    let before = game_state(&mut env, &system, GDI_GAME).await;
    assert!(before.1.contains(&("disc.gdi".to_owned(), None)));

    // when the system goes to ORE as an import's PREFER_FORMAT takes it,
    // incomplete games included
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    let opts = ConvertOpts {
        recompress: false,
        diff: false,
        check: true,
        prompt_for_parents: false,
    };
    let system = env.system().await;
    convert_system(
        &mut env.connection,
        &env.progress_bar,
        system,
        "ORE",
        games,
        &opts,
    )
    .await
    .unwrap();
    let system = env.system().await;

    // then the GDI game is skipped and left as it was, and the CUE/BIN game converted
    let output = term.contents();
    assert!(output.contains("No CUE or GDI file, skipping"), "{output}");
    assert_eq!(game_state(&mut env, &system, GDI_GAME).await, before);
    assert!(!cue_bin_chd.exists());
    assert!(
        system_directory
            .join(format!("{CUE_BIN_GAME}.ore"))
            .is_file()
    );
}
