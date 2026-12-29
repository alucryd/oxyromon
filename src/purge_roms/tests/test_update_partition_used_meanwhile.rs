use super::*;
use crate::test_support::{RecordingTerm, TestEnv};
use std::time::Duration;

/// An update partition that a WUA another run imports while the purge is under
/// way uses is kept.
#[tokio::test]
async fn test() {
    // given a WUA and its store, neither known, and an import of it under way
    let mut env = TestEnv::with_dat("Test System (20261025) (WUD).dat").await;
    let system = env.system().await;
    let directory = env.system_directory(&system).await;
    std::fs::create_dir_all(&directory).unwrap();
    let wua = directory.join("Test Game (USA).wua");
    let store = directory.join(STORE_DIR);
    let keys = wux_rs::load_keys(&env.fixture_source("Test Game (USA).keys.txt")).unwrap();
    wux_rs::to_wua(
        &[&env.fixture_source("Test Game (USA).wux")],
        &wua,
        &keys,
        Some(&store),
        &mut |_| {},
    )
    .unwrap();
    let entry = store.join(&wux_rs::store_entries(&wua).unwrap()[0]);
    let mut other = other_connection(&mut env).await;
    let mut transaction = begin_immediate_transaction(&mut other).await;
    create_romfile(
        &mut transaction,
        wua.strip_prefix(&env.rom_directory)
            .unwrap()
            .to_str()
            .unwrap(),
        1,
        RomfileType::Romfile,
        Some(system.id),
    )
    .await
    .unwrap();

    // when
    let (progress_bar, term) = RecordingTerm::progress_bar();
    let import = async {
        tokio::time::timeout(Duration::from_secs(30), async {
            while !term.contents().contains("Unused update partition found") {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("the purge did not find the update partition");
        commit_transaction(transaction).await;
    };
    let mut purge = Purge::new(true, None);
    let (result, ()) = tokio::join!(
        purge_unused_update_partitions(&mut env.connection, &progress_bar, &mut purge),
        import
    );

    // then
    result.unwrap();
    assert!(entry.is_file());
    assert!(term.contents().contains("is used now, keeping it"));
}
