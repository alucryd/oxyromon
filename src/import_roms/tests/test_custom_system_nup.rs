use super::custom_system::*;
use test_support::nup;

/// A NUP is listed and stored as the file it is, with `--as-is` or without, and
/// one whose game is there already takes the name of its file.
#[tokio::test]
async fn test() {
    for args in [&["-s", "System"][..], &["-s", "System", "--as-is"]] {
        let mut env = custom_library().await;
        let folder = env.tmp_directory.join("folder");
        std::fs::create_dir(&folder).unwrap();
        let files = [("a.nup", nup::game(true)), ("b.nup", nup::game(false))];
        assert_ne!(files[0].1, files[1].1);
        for (name, data) in &files {
            std::fs::write(folder.join(name), data).unwrap();
        }

        import_with(&mut env, args, &folder).await;

        let title = "Synthetic Game [0400A3A01EE4C000] (v1.2.0)";
        assert_eq!(games_of(&mut env, "System").await, ["Known", title, "b"]);
        for (name, data) in &files {
            let stored = env.rom_directory.join("System").join(name);
            assert_eq!(&std::fs::read(stored).unwrap(), data);
        }
    }
}
