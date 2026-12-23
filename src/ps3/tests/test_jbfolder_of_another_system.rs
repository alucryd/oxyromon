use super::*;

#[tokio::test]
async fn test() {
    // given a JB folder imported into a system whose folder is a symlink to a
    // directory elsewhere, and another system listing the same game
    let mut env = TestEnv::new().await;
    let (disc, _) = setup(&mut env).await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let elsewhere = env.sibling_directory("elsewhere");
    std::os::unix::fs::symlink(&elsewhere, &system_directory).unwrap();
    import_jbfolder(&mut env, &disc).await;
    let dat = env.tmp_directory.join("PS3.dat");
    let xml = std::fs::read_to_string(&dat).unwrap();
    std::fs::write(&dat, xml.replace("Sony - PlayStation 3", "Other Discs")).unwrap();
    env.run(&["import-dats", dat.to_str().unwrap()])
        .await
        .unwrap();
    let ird = env.tmp_directory.join(format!("{GAME}.ird"));
    std::fs::write(&ird, &disc.ird).unwrap();
    env.run(&["import-irds", "-s", "Other Discs", ird.to_str().unwrap()])
        .await
        .unwrap();
    let folder = elsewhere.join(GAME);
    let files = crate::test_support::snapshot(&folder);
    assert!(!files.is_empty());

    // when the folder is imported into the other system, then its files stay
    // the first one's
    env.assert_import_keeps_library(&["-s", "Other Discs"], &folder)
        .await;
    assert_eq!(crate::test_support::snapshot(&folder), files);
}
