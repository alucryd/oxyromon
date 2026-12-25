use super::*;

/// The games of a merged set are converted one by one: each goes to a folder of
/// its own, and the ZIP they share is deleted after the last one.
#[tokio::test]
async fn test() {
    for check in [&[][..], &["--no-check"]] {
        // given
        let (mut env, directory) = merged_set(&MERGED_ZIP).await;

        // when
        let args = [&["convert-roms", "-f", "ORIGINAL", "-a"], check].concat();
        env.run(&args).await.unwrap();

        // then
        assert_roms_kept(&mut env, &MERGED_SET_ROMS).await;
        for (game, name, data) in MERGED_SET_ROMS {
            let path = directory.join(game).join(name);
            assert_eq!(std::fs::read(&path).unwrap(), data, "{}", path.display());
        }
        assert!(!directory.join("parent.zip").exists());
        assert_eq!(env.romfiles().await.len(), MERGED_SET_ROMS.len());
    }
}
