use super::patch_support::*;
use super::*;

/// A patched track takes its place in the folder, and one whose patch fails is left out.
#[tokio::test]
async fn test() {
    for format in ["ORIGINAL", "ZIP"] {
        // given
        let (mut env, set) = gdi_sets(format).await;
        let system = env.system().await;
        let roms = env.roms_with_romfiles(&system).await;
        let rom_id = |name: &str| roms.iter().find(|rom| rom.name == name).unwrap().id;
        let ips = write_ips(&env.tmp_directory, "track03.ips", 5, 0x7f);
        import_patch(&mut env, rom_id("track03.bin"), &ips).await;
        let bps = env.fixture(BPS).await;
        import_patch(&mut env, rom_id("track03.iso"), &bps).await;
        let destination = new_destination(&env, "export");

        // when
        let output = export_gdi_games(&mut env, &["ORIGINAL", "--patch"], &destination).await;

        // then
        let [game_a, game_b] = &set.games[..] else {
            unreachable!()
        };
        let mut patched = std::fs::read(game_a.folder.join("track03.bin")).unwrap();
        patched[5] = 0x7f;
        let path = destination.join("Game A/track03.bin");
        assert!(std::fs::read(&path).unwrap() == patched);
        std::fs::remove_file(path).unwrap();
        assert_gdi_folder_without(&destination.join("Game A"), game_a, &["track03.bin"]);

        assert!(
            output.contains("Failed to patch \"track03.iso\""),
            "{output}"
        );
        assert_gdi_folder_without(&destination.join("Game B"), game_b, &["track03.iso"]);
    }
}
