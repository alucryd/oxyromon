use super::*;
use crate::test_support::{TestEnv, write_zip};
use zip::CompressionMethod;

#[tokio::test]
async fn test() {
    let mut env = TestEnv::new().await;
    let zip_path = env.tmp_directory.join("merged.zip");
    let parent_data = b"parent prog.rom content";
    let clone_data = b"clone_a prog.rom content (different)";

    write_zip(
        &zip_path,
        &[("prog.rom", parent_data), ("clone_a/prog.rom", clone_data)],
        CompressionMethod::Deflated,
    );

    let entries = parse_archive_entries(&zip_path).await.unwrap();
    let parent_rom = make_rom("prog.rom", parent_data);
    let clone_rom = make_rom("prog.rom", clone_data);

    let resolved_parent = resolve_rom_entry(
        &mut env.connection,
        &env.progress_bar,
        &zip_path,
        &entries,
        &parent_rom,
        Some("parent"),
    )
    .await
    .unwrap();
    assert_eq!(resolved_parent.0, "prog.rom");

    let resolved_clone = resolve_rom_entry(
        &mut env.connection,
        &env.progress_bar,
        &zip_path,
        &entries,
        &clone_rom,
        Some("clone_a"),
    )
    .await
    .unwrap();
    assert_eq!(resolved_clone.0, "clone_a/prog.rom");

    // When two candidates have identical bytes, `<game>/<rom>` wins for the clone
    // and `<rom>` wins for the parent.
    let dup_zip = env.tmp_directory.join("identical.zip");
    write_zip(
        &dup_zip,
        &[("prog.rom", parent_data), ("clone_a/prog.rom", parent_data)],
        CompressionMethod::Deflated,
    );
    let dup_entries = parse_archive_entries(&dup_zip).await.unwrap();
    let for_clone = resolve_rom_entry(
        &mut env.connection,
        &env.progress_bar,
        &dup_zip,
        &dup_entries,
        &parent_rom,
        Some("clone_a"),
    )
    .await
    .unwrap();
    assert_eq!(for_clone.0, "clone_a/prog.rom");

    let for_parent = resolve_rom_entry(
        &mut env.connection,
        &env.progress_bar,
        &dup_zip,
        &dup_entries,
        &parent_rom,
        Some("parent"),
    )
    .await
    .unwrap();
    assert_eq!(for_parent.0, "prog.rom");
}
