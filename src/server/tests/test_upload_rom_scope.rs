use super::*;
use crate::database::find_romfiles;
use crate::test_support::TestEnv;

const OTHER: &str = "Other System";

async fn upload(env: &TestEnv, fixture: &str, fields: &[(&str, &str)]) -> Value {
    let data = std::fs::read(env.fixture_source(fixture)).unwrap();
    upload_rom_to(&app_state(env), fixture, &data, fields)
        .await
        .1
}

/// The same ROM in two systems is a choice, which naming one makes.
#[tokio::test]
async fn test_same_rom_in_two_systems() {
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    env.import_dat_replacing(
        "Test System (20200721).dat",
        &[("<name>Test System</name>", "<name>Other System</name>")],
    )
    .await;
    let rom = "Test Game (USA, Europe).rom";

    let skipped = upload(&env, rom, &[("unattended", "skip")]).await;
    assert_eq!(skipped["import"]["needs_choice"], 1, "{skipped}");
    assert!(find_romfiles(&mut env.connection).await.is_empty());

    let scoped = upload(&env, rom, &[("unattended", "skip"), ("system", OTHER)]).await;
    assert_eq!(scoped["import"]["added"], 1, "{scoped}");
    let romfiles = find_romfiles(&mut env.connection).await;
    let [romfile] = romfiles.as_slice() else {
        panic!("{} files", romfiles.len());
    };
    assert!(romfile.path.starts_with(OTHER), "{}", romfile.path);
}

/// A name with a character that is also a wildcard only selects its own system.
#[tokio::test]
async fn test_system_with_a_wildcard_in_its_name() {
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    env.import_dat_replacing(
        "Test System (20200721).dat",
        &[("<name>Test System</name>", "<name>Test_System</name>")],
    )
    .await;

    let fields = [("unattended", "skip"), ("system", "Test_System")];
    let finished = upload(&env, "Test Game (USA, Europe).rom", &fields).await;

    assert_eq!(finished["import"]["added"], 1, "{finished}");
    let romfiles = find_romfiles(&mut env.connection).await;
    assert!(romfiles[0].path.starts_with("Test_System"));
}

/// Naming a system only narrows the search: a file whose hash it does not list
/// is left out, even one named after its game, or that another system lists.
#[tokio::test]
async fn test_file_of_no_game_of_the_system() {
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    env.import_games_dat(
        OTHER,
        "1",
        &[("Other Game", &[("Other Game.rom", b"other")])],
    )
    .await;

    for (name, data) in [
        ("Test Game (USA, Europe).rom", b"wrong".as_slice()),
        ("Other Game.rom", b"other"),
    ] {
        let fields = [("system", "Test System")];
        let (_, finished) = upload_rom_to(&app_state(&env), name, data, &fields).await;
        assert_eq!(finished["import"]["unmatched"], 1, "{finished}");
    }
    assert!(find_romfiles(&mut env.connection).await.is_empty());
}

/// A headered dump of a DAT without headers only matches in a named system.
#[tokio::test]
async fn test_headered() {
    let mut env = TestEnv::with_dat("Test System (20210402) (Headered).dat").await;
    let system = env.system().await;
    let rom = "Test Game (USA, Europe) (Headered).rom";

    let unscoped = upload(&env, rom, &[]).await;
    assert_eq!(unscoped["import"]["unmatched"], 1, "{unscoped}");

    let scoped = upload(&env, rom, &[("system", &system.name)]).await;
    assert_eq!(scoped["import"]["added"], 1, "{scoped}");
}

/// The files of a disc can be uploaded one by one, in any order: the game is
/// incomplete until the last one.
#[tokio::test]
async fn test_missing_track() {
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let system = env.system().await;
    let fields = [("system", system.name.as_str())];

    for (fixture, complete) in [
        ("Test Game (USA, Europe) (CUE BIN) (Track 02).bin", false),
        ("Test Game (USA, Europe) (Multiple Tracks).cue", false),
        ("Test Game (USA, Europe) (CUE BIN) (Track 01).bin", true),
    ] {
        let finished = upload(&env, fixture, &fields).await;
        assert_eq!(finished["import"]["added"], 1, "{fixture}: {finished}");
        assert_eq!(finished["import"]["games"][0]["complete"], complete);
    }
}
