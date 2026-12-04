use super::merged_set::*;
use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given a merged set with a stub beside its parent for each clone
    let mut env = TestEnv::new().await;
    let system = import_split_set(&mut env).await;
    let system_directory = get_system_directory(&mut env.connection, &system)
        .await
        .unwrap();
    crate::config::set_bool(
        &mut env.connection,
        "ARCADE_CLONE_STUBS",
        true,
        Some(system.id),
    )
    .await;
    rebuild(&mut env.connection, &env.progress_bar, "MERGED").await;
    assert!(entry_names(&system_directory.join("Test Clone 1.zip")).is_empty());

    // when
    let system = rebuild(&mut env.connection, &env.progress_bar, "NON_MERGED").await;

    // then each clone's own ZIP takes its stub's place, and no stub is left
    assert_eq!(
        entry_names(&system_directory.join("Test Clone 1.zip")),
        ["Test Clones.rom", "Test Common.rom", "Test Program.rom"]
    );
    assert_eq!(
        entry_names(&system_directory.join("Test Clone 2.zip")),
        ["Test Clones.rom", "Test Common.rom"]
    );
    assert!(
        find_romfiles_owned_by_system_id(&mut env.connection, system.id)
            .await
            .iter()
            .all(|romfile| romfile.romfile_type != RomfileType::Stub as i64)
    );
    assert_checks(&mut env.connection, &env.progress_bar).await;
}
