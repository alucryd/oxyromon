use super::*;
use crate::test_support::{
    NSP_DAT, RVZ_DAT, RecordingTerm, TestEnv, WUD_DAT, snapshot, test_cases,
};

/// A game's DAT, and the fixture to import.
type Case = (&'static str, &'static str);

/// Imports the case's game where files the database does not know already have
/// the places its own would take: all of them stay, and nothing is imported.
async fn check((dat, fixture): &Case) {
    // given
    let mut env = TestEnv::with_dat(dat).await;
    let path = env.fixture(fixture).await;
    env.import_roms(&[&path]).await;
    let places: Vec<String> = env
        .romfiles()
        .await
        .into_iter()
        .map(|romfile| romfile.path)
        .collect();
    assert!(!places.is_empty());

    let mut env = TestEnv::with_dat(dat).await;
    for place in &places {
        let place = env.rom_directory.join(place);
        std::fs::create_dir_all(place.parent().unwrap()).unwrap();
        std::fs::write(&place, b"another file").unwrap();
    }
    let path = env.fixture(fixture).await;
    let library = snapshot(&env.rom_directory);
    let source = snapshot(&env.tmp_directory);
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when
    env.import_roms(&[&path]).await;

    // then
    assert_eq!(snapshot(&env.rom_directory), library);
    assert_eq!(snapshot(&env.tmp_directory), source);
    assert!(env.romfiles().await.is_empty());
    let output = term.contents();
    for place in &places {
        let name = Path::new(place).file_name().unwrap().to_str().unwrap();
        assert!(
            output.contains(&format!("{name}\" is already there, not replacing it")),
            "{name}:\n{output}"
        );
    }
}

test_cases! { check;
    loose: ("Test System (20200721).dat", "Test Game (USA, Europe).rom"),
    zip: ("Test System (20200721).dat", "Test Game (USA, Europe).rom.zip"),
    sevenzip: ("Commodore - Amiga (20261125).dat", "Test Game (Europe).7z"),
    chd_iso: ("Test System (20200721).dat", "Test Game (USA, Europe) (ISO).chd"),
    chd_cd: ("Test System (20200721).dat", "Test Game (USA, Europe) (Multiple Tracks).chd"),
    cia: ("Test System (20231024) (CIA).dat", "Test Game (USA, Europe).cia"),
    cso: ("Test System (20200721).dat", "Test Game (USA, Europe).cso"),
    zso: ("Test System (20200721).dat", "Test Game (USA, Europe).zso"),
    nsz: (NSP_DAT, "Test Game (USA).nsz"),
    rvz: (RVZ_DAT, "Test Game (USA).rvz"),
    wux: (WUD_DAT, "Test Game (USA).wux"),
    nus: ("Test System (20261025) (CDN).dat", "Test Game (USA) (Update)"),
}
