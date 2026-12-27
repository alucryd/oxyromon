use super::*;
use crate::test_support::TestEnv;

/// An archive of a whole game is named after its only ROM, or after the game
/// when it has several, on an arcade system, or for a PS3 package's files,
/// whose names say nothing of the game.
#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::with_dat("Test System (20240704) (IRD).dat").await;
    let mut system = env.system().await;
    let mut game = find_games(&mut env.connection).await.remove(0);
    game.name = String::from("Game v1.0");
    let mut rom = find_roms(&mut env.connection).await.remove(0);
    let name = |system: &System, roms: &[&Rom]| {
        archive_path(Path::new("roms"), system, &game, roms, "zip")
    };

    // then
    rom.name = String::from("ROM v1.0.bin");
    assert_eq!(name(&system, &[&rom]), Path::new("roms/ROM v1.0.zip"));
    assert_eq!(
        name(&system, &[&rom, &rom]),
        Path::new("roms/Game v1.0.zip")
    );
    for package in ["UP0001.pkg", "UP0001.PKG", "UP0001.rap", "PS3UPDAT.PUP"] {
        rom.name = package.to_string();
        assert_eq!(name(&system, &[&rom]), Path::new("roms/Game v1.0.zip"));
    }
    rom.name = String::from("ROM");
    assert_eq!(name(&system, &[&rom]), Path::new("roms/ROM.zip"));
    system.arcade = true;
    assert_eq!(name(&system, &[&rom]), Path::new("roms/Game v1.0.zip"));
}
