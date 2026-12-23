use crate::test_support::{TestEnv, write_zip};

#[tokio::test]
async fn test() {
    // given a game of two files imported as one ZIP
    let mut env = TestEnv::with_dat("Commodore - Amiga (20261125).dat").await;
    let [first, second] = [
        "Test Game (Europe) (Disk 1).ipf",
        "Test Game (Europe) (Disk 2).ipf",
    ]
    .map(|disk| (disk, std::fs::read(env.fixture_source(disk)).unwrap()));
    let archive = env.tmp_directory.join("Test Game (Europe).zip");
    write_zip(
        &archive,
        &[
            (first.0, first.1.as_slice()),
            (second.0, second.1.as_slice()),
        ],
        zip::CompressionMethod::Deflated,
    );
    env.import_roms(&[&archive]).await;
    assert!(env.single_romfile().await.path.ends_with(".zip"));
    let library = env.rom_directory.clone();

    // when the library is imported again, then the ZIP stays
    for flags in [&["-f"][..], &["-f", "-t"], &["-f", "-d"]] {
        env.assert_import_keeps_library(flags, &library).await;
    }
}
