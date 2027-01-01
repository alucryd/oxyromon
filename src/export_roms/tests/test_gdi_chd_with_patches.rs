use super::patch_support::*;
use super::*;
use crate::test_support::dir_entry_names;

/// A patched track takes its place, and a set with one whose patch fails is skipped, as
/// any other disc in a CHD is.
#[tokio::test]
async fn test() {
    // given
    let (mut env, set) = gdi_sets("CHD").await;
    let system = env.system().await;
    let roms = env.roms_with_romfiles(&system).await;
    let rom_id = |name: &str| roms.iter().find(|rom| rom.name == name).unwrap().id;
    let ips = write_ips(&env.tmp_directory, "track03.ips", 5, 0x7f);
    import_patch(&mut env, rom_id("track03.bin"), &ips).await;
    let bps = env.fixture(BPS).await;
    import_patch(&mut env, rom_id("track03.iso"), &bps).await;
    let game = &set.games[0];
    let mut patched = std::fs::read(game.folder.join("track03.bin")).unwrap();
    patched[5] = 0x7f;

    for (format, name) in [("ORIGINAL", "Game A"), ("ZIP", "Game A.zip")] {
        // when
        let destination = new_destination(&env, format);
        let output = export_gdi_games(&mut env, &[format, "--patch"], &destination).await;

        // then
        assert!(
            output.contains("Failed to patch \"track03.iso\""),
            "{output}"
        );
        assert_eq!(
            dir_entry_names(&destination),
            HashSet::from([name.to_owned()])
        );
    }
    let folder = env.tmp_directory.join("ORIGINAL/Game A");
    assert!(std::fs::read(folder.join("track03.bin")).unwrap() == patched);
    std::fs::remove_file(folder.join("track03.bin")).unwrap();
    assert_gdi_folder_without(&folder, game, &["track03.bin"]);
    let archive = CommonRomfile::from_path(&env.tmp_directory.join("ZIP/Game A.zip")).unwrap();
    let files = archive.as_archive(&env.progress_bar, None).await.unwrap();
    let track = files.iter().find(|file| file.path == "track03.bin");
    let track = track.unwrap();
    let track = track.to_common(&env.progress_bar, &env.tmp_directory);
    assert!(std::fs::read(track.await.unwrap().path).unwrap() == patched);
}
