use super::*;
use crate::test_support::{RecordingTerm, TestEnv, dir_entry_names};
use std::time::Duration;

/// Purges the foreign file `1.rom` in a system's own `ROM_DIRECTORY`, inside the
/// global one, while another run stores a row for the file `name`, moving
/// `1.rom` there. It holds the write lock until the purge has found `1.rom`.
/// Returns the files there are afterwards, and the output.
async fn purge_beside_import(name: &str, is_moved: bool) -> (HashSet<String>, String) {
    // given
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let system = env.system().await;
    let directory = env.rom_directory.join("NoIntro");
    env.set_system_rom_directory(&system, &directory).await;
    let path = directory.join("1.rom");
    std::fs::write(&path, b"1").unwrap();
    let mut other = other_connection(&mut env).await;
    let mut transaction = begin_immediate_transaction(&mut other).await;
    create_romfile(
        &mut transaction,
        name,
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
            while !term.contents().contains("Foreign file found") {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("the purge did not find the file");
        if is_moved {
            std::fs::rename(&path, directory.join(name)).unwrap();
        }
        commit_transaction(transaction).await;
    };
    let mut purge = Purge::new(true, None);
    let (result, ()) = tokio::join!(
        purge_foreign_romfiles(&mut env.connection, &progress_bar, &mut purge),
        import
    );
    result.unwrap();
    let files = if directory.is_dir() {
        dir_entry_names(&directory)
    } else {
        HashSet::new()
    };
    (files, term.contents())
}

#[tokio::test]
async fn test_in_place() {
    let (files, output) = purge_beside_import("1.rom", false).await;
    assert_eq!(files, HashSet::from(["1.rom".to_string()]));
    assert!(output.contains("keeping it"), "{output}");
}

#[tokio::test]
async fn test_moved() {
    let (files, output) = purge_beside_import("2.rom", true).await;
    assert_eq!(files, HashSet::from(["2.rom".to_string()]));
    assert!(output.contains("keeping it"), "{output}");
}

#[tokio::test]
async fn test_another_file() {
    let (files, output) = purge_beside_import("2.rom", false).await;
    assert!(files.is_empty(), "{files:?}");
    assert!(output.contains("Deleted 1 foreign"), "{output}");
}
