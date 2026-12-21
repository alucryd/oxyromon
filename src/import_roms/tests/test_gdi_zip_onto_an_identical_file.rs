use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given a GDI set's ZIP, which is extracted, and one of its tracks in its place already
    let mut env = TestEnv::new().await;

    // when
    let (_, folder, zip_path, output) = import_gdi_zip_onto(&mut env, &[], |folder| {
        std::fs::read(folder.join("track01.bin")).unwrap()
    })
    .await;

    // then the track is the game's
    assert!(zip_path.is_file());
    let romfiles = romfiles_on_disk(&mut env).await;
    assert_eq!(romfiles.len(), file_names(&folder).len());
    let system = env.system().await;
    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(games[0].completion, 2);
    assert!(!output.contains("already exists"), "{output}");
    assert!(output.contains("Extracted 4 of 6 file(s)"), "{output}");
}
