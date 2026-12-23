use super::*;
use crate::test_support::{NSP_DAT, RVZ_DAT, TestEnv, WUD_DAT, test_cases};

/// A game in one format: its DAT, the fixtures to import, and the format they
/// are then converted to, if any.
struct Case {
    dat: &'static str,
    fixtures: &'static [&'static str],
    convert: Option<&'static str>,
}

const fn case(dat: &'static str, fixtures: &'static [&'static str]) -> Case {
    Case {
        dat,
        fixtures,
        convert: None,
    }
}

const fn ore(dat: &'static str, fixtures: &'static [&'static str]) -> Case {
    Case {
        dat,
        fixtures,
        convert: Some("ORE"),
    }
}

/// Imports the case's game, then its library again: under its own system,
/// where every file is a duplicate of itself, and under another listing the
/// same game by another name, whose ROMs have no file yet. The file must stay
/// the first system's either way.
async fn check(case: &Case) {
    // given
    let mut env = TestEnv::with_dat(case.dat).await;
    let system = env.system().await;
    let mut paths = Vec::new();
    for fixture in case.fixtures {
        paths.push(env.fixture(fixture).await);
    }
    let paths: Vec<&Path> = paths.iter().map(PathBuf::as_path).collect();
    env.import_roms(&paths).await;
    if let Some(format) = case.convert {
        env.run(&["convert-roms", "-f", format, "-a"])
            .await
            .unwrap();
        assert!(env.single_romfile().await.path.ends_with(".ore"));
    }
    let linked = env.roms_with_romfiles(&system).await.len();
    assert!(linked > 0);
    let library = env.rom_directory.clone();

    // when, then
    for flags in [&["-f", "-t"][..], &["-f", "-d"]] {
        env.assert_import_keeps_library(flags, &library).await;
    }

    // given
    env.import_dat_replacing(
        case.dat,
        &[
            (
                &format!("<name>{}</name>", system.name),
                "<name>Other System</name>",
            ),
            ("Test Game", "Other Game"),
        ],
    )
    .await;
    let library = env.system_directory(&system).await;

    // when, then
    for flags in [&["-f"][..], &["-f", "-t"], &["-f", "-d"]] {
        env.assert_import_keeps_library(flags, &library).await;
    }
    assert_eq!(env.roms_with_romfiles(&system).await.len(), linked);
}

test_cases! { check;
    loose: case("Test System (20200721).dat", &["Test Game (USA, Europe).rom"]),
    zip: case("Test System (20200721).dat", &["Test Game (USA, Europe).rom.zip"]),
    sevenzip: case("Commodore - Amiga (20261125).dat", &["Test Game (Europe).7z"]),
    chd: case("Test System (20200721).dat", &["Test Game (USA, Europe) (ISO).chd"]),
    cia: case("Test System (20231024) (CIA).dat", &["Test Game (USA, Europe).cia"]),
    cso: case("Test System (20200721).dat", &["Test Game (USA, Europe).cso"]),
    zso: case("Test System (20200721).dat", &["Test Game (USA, Europe).zso"]),
    nsz: case(NSP_DAT, &["Test Game (USA).nsz"]),
    rvz: case(RVZ_DAT, &["Test Game (USA).rvz"]),
    wux: case(WUD_DAT, &["Test Game (USA).wux"]),
    nus: case("Test System (20261025) (CDN).dat", &["Test Game (USA) (Update)"]),
    ore_disc: ore(RVZ_DAT, &["Test Game (USA).iso"]),
    ore_cd: ore("Test System (20200721).dat", &[
        "Test Game (USA, Europe) (Multiple Tracks).cue",
        "Test Game (USA, Europe) (CUE BIN) (Track 01).bin",
        "Test Game (USA, Europe) (CUE BIN) (Track 02).bin",
    ]),
    ore_set: ore("Commodore - Amiga (20261125).dat", &[
        "Test Game (Europe) (Disk 1).ipf",
        "Test Game (Europe) (Disk 2).ipf",
    ]),
    ore_title: ore("Test System (20261025) (CDN).dat", &["Test Game (USA) (Update)"]),
}
