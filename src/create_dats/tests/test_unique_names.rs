use super::*;
use crate::test_support::TestEnv;
use test_support::nup;
use test_support::switch;

#[tokio::test]
async fn test() {
    // given two copies of a game, the second named as the first's title
    // reads, which its file name would take again, and two files of one
    // stem
    let mut env = TestEnv::new().await;
    let system_directory = env.tmp_directory.join("Test System");
    std::fs::create_dir(&system_directory).unwrap();
    let title = "Synthetic Game [0400A3A01EE4C000] (v1.2.0)";
    std::fs::write(system_directory.join("0.nup"), nup::game(true)).unwrap();
    std::fs::write(
        system_directory.join(format!("{title}.nup")),
        nup::game(true),
    )
    .unwrap();
    std::fs::write(system_directory.join("other.bin"), b"a").unwrap();
    std::fs::write(system_directory.join("other.rom"), b"b").unwrap();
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

    // then every game has a name of its own
    let dat = std::fs::read_to_string(dat_directory.join("Test System (42).dat")).unwrap();
    for expected in [
        format!(r#"<game name="{title}">"#),
        format!(r#"<game name="{title}.nup">"#),
        r#"<game name="other">"#.to_string(),
        r#"<game name="other.rom">"#.to_string(),
    ] {
        assert!(dat.contains(&expected), "{expected} not in {dat}");
    }
    assert_eq!(dat.matches("<game ").count(), 4);
}
