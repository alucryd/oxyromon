use super::*;
use crate::test_support::RecordingTerm;

#[tokio::test]
async fn test() {
    // given a file the database does not know where one of a JB folder's goes
    let mut env = TestEnv::new().await;
    let (disc, _) = setup(&mut env).await;
    let system = env.system().await;
    let name = "PS3_GAME/PARAM.SFO";
    let place = env
        .system_directory(&system)
        .await
        .join(GAME)
        .join("PS3_GAME")
        .join("PARAM.SFO");
    std::fs::create_dir_all(place.parent().unwrap()).unwrap();
    std::fs::write(&place, b"another file").unwrap();
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when
    import_jbfolder(&mut env, &disc).await;

    // then both stay, and the folder's other files are imported
    assert_eq!(std::fs::read(&place).unwrap(), b"another file");
    assert_eq!(
        std::fs::read(env.tmp_directory.join(GAME).join(name)).unwrap(),
        disc.file(name)
    );
    let imported = romfiles_by_rom(&mut env).await;
    assert!(!imported.is_empty());
    assert!(!imported.contains_key(name));
    let output = term.contents();
    assert!(
        output.contains("PARAM.SFO\" is already there, not replacing it"),
        "{output}"
    );
}
