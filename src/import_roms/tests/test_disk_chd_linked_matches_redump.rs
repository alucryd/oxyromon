use super::*;

#[tokio::test]
async fn test() {
    for narrowed in [true, false] {
        // given a DVD that is both a Redump game and a software list's disk,
        // imported into the software list, then kept outside the library, a
        // symlink to it in its place
        let (mut env, softlist, redump) =
            import_redump_chd_as_disk("Test Game (USA, Europe) (ISO).chd", "dvdrom").await;
        let link_path = env.system_directory(&softlist).await.join("xgame.chd");
        let chd_path = env.tmp_directory.join("xgame.chd");
        let contents = std::fs::read(&link_path).unwrap();
        std::fs::rename(&link_path, &chd_path).unwrap();
        std::os::unix::fs::symlink(&chd_path, &link_path).unwrap();

        // when it is imported itself, into the Redump system or into whichever
        // system it matches
        let mut args = vec!["import-roms", chd_path.to_str().unwrap()];
        if narrowed {
            args.extend(["-s", &redump.name]);
        }
        env.run(&args).await.unwrap();

        // then the Redump game does not take the disk's file
        assert!(
            std::fs::read(&chd_path).is_ok_and(|kept| kept == contents),
            "the file was moved, -s: {narrowed}"
        );
        assert_eq!(std::fs::read_link(&link_path).unwrap(), chd_path);
        assert!(env.romfiles_of(&redump).await.is_empty());
        let romfile = env.single_romfile().await;
        assert_eq!(env.romfile_path(&romfile), link_path);
    }
}
