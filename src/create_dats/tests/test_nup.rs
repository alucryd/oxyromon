use super::*;
use crate::test_support::TestEnv;
use test_support::nup::{self, BASE, Package};
use test_support::switch;

#[tokio::test]
async fn test() {
    // given a game bundling its update and a DLC, a second copy of it, and a
    // container without a title name
    let mut env = TestEnv::new().await;
    let system_directory = env.tmp_directory.join("Test System");
    std::fs::create_dir(&system_directory).unwrap();
    std::fs::write(system_directory.join("game.nup"), nup::game(true)).unwrap();
    std::fs::write(system_directory.join("copy.nup"), nup::game(true)).unwrap();
    std::fs::write(
        system_directory.join("nameless.nup"),
        nup::build(
            &[Package::new(BASE, 1, 0).file("romfs/a", b"a".to_vec())],
            false,
        ),
    )
    .unwrap();
    let dat_directory = env.tmp_directory.join("DAT");

    // when
    create_dat(
        &mut env.connection,
        &env.progress_bar,
        &system_directory,
        Some(&dat_directory),
        None,
        None,
        Some(&String::from("42")),
        None,
        None,
        || Ok(switch::keys()),
    )
    .await
    .unwrap();

    // then each is one game in the system's DAT, named after the game it
    // bundles, the copy listed second after its file, the nameless one too
    let dat = std::fs::read_to_string(dat_directory.join("Test System (42).dat")).unwrap();
    for expected in [
        r#"<game name="Synthetic Game [0400A3A01EE4C000] (v1.2.0)">"#,
        "<description>Synthetic Game [0400A3A01EE4C000] (v1.2.0) + Update v1.2.0 + DLC [0400A3A01EE4D001]</description>",
        "<serial>0400A3A01EE4C000</serial>",
        "<version>1.2.0</version>",
        r#"<rom name="copy.nup""#,
        r#"<game name="game">"#,
        r#"<game name="nameless">"#,
    ] {
        assert!(dat.contains(expected), "{expected} not in {dat}");
    }
    assert!(
        !dat_directory
            .join("Test System (Updates) (42).dat")
            .exists()
    );
    assert!(!dat_directory.join("Test System (DLC) (42).dat").exists());
}
