use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given the update partitions a legacy lossless WUA needs beside it, which
    // no row leads to
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let system = env.system().await;
    let store = env.system_directory(&system).await.join(wux_rs::STORE_DIR);
    std::fs::create_dir_all(&store).unwrap();
    std::fs::write(store.join("partition"), b"update partition").unwrap();
    let library = env.rom_directory.clone();

    // when the library is imported, then they stay
    for flags in [&[][..], &["-t"], &["-d"], &["-f", "-d"]] {
        env.assert_import_keeps_library(flags, &library).await;
    }
}
