use super::*;
use crate::test_support::snapshot;

/// The files of an earlier export are replaced, and no other.
#[tokio::test]
async fn test() {
    for format in ["ORIGINAL", "ZIP", "CHD"] {
        // given
        let (mut env, set) = gdi_sets(format).await;
        let destination = new_destination(&env, "export");
        let folder = destination.join("Game A");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("track01.bin"), b"old").unwrap();
        std::fs::write(folder.join("save.bin"), b"save").unwrap();
        std::fs::write(destination.join("Game A.chd"), b"old").unwrap();

        // when
        for args in [["ORIGINAL"], ["CHD"]] {
            export_gdi_games(&mut env, &args, &destination).await;
        }

        // then
        assert_eq!(std::fs::read(folder.join("save.bin")).unwrap(), b"save");
        std::fs::remove_file(folder.join("save.bin")).unwrap();
        assert_gdi_folder_without(&folder, &set.games[0], &[]);
        assert!(std::fs::read(destination.join("Game A.chd")).unwrap().len() > 3);
    }
}

/// A set that can no longer be exported leaves the earlier export as it was.
#[tokio::test]
async fn test_damaged_since() {
    // given
    let (mut env, _) = gdi_sets("ORIGINAL").await;
    let destination = new_destination(&env, "export");
    let game = ["--game-exact", "Game A"];
    for format in ["ORIGINAL", "CHD"] {
        let args = [&[format], game.as_slice()].concat();
        export_gdi_games(&mut env, &args, &destination).await;
    }
    let before = snapshot(&destination);
    let system = env.system().await;
    let directory = env.system_directory(&system).await;
    std::fs::remove_file(directory.join("Game A/track03.bin")).unwrap();

    for format in ["ORIGINAL", "GDI", "CHD"] {
        // when
        let args = [&[format], game.as_slice()].concat();
        let output = export_gdi_games(&mut env, &args, &destination).await;

        // then
        assert!(output.contains("Failed to export \"Game A\""), "{output}");
        assert_eq!(snapshot(&destination), before);
    }
}
