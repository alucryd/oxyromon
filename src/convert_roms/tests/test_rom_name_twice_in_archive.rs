use super::*;

#[tokio::test]
async fn test() {
    // given an archive with another file of the ROM's name and size in a folder, and
    // a DAT without the CRC that would tell them apart
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let data = std::fs::read(fixtures.join("Test Game (USA).iso")).unwrap();
    let other = vec![0; data.len()];
    let (mut env, directory) = one_archive(
        &[("Game", &[("Game.iso", &data)])],
        &[("Game.iso", &data), ("extra/Game.iso", &other)],
    )
    .await;
    sqlx::query("UPDATE roms SET crc = NULL")
        .execute(&mut *env.connection)
        .await
        .unwrap();

    // when
    env.run(&["convert-roms", "-f", "CSO", "-a"]).await.unwrap();

    // then the file with the exact name is taken, which passes the check
    assert_eq!(
        dir_entry_names(&directory),
        HashSet::from(["Game.cso".to_string()])
    );
}
