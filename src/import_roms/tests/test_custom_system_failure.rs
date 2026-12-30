use super::custom_system::*;
use super::outcome::Outcome;

/// The place of the new file is taken: neither file is touched, and no empty
/// game is left behind.
#[tokio::test]
async fn test() {
    let mut env = custom_library().await;
    let path = write(&env, NEW);
    let system_directory = env.rom_directory.join("System");
    std::fs::create_dir_all(&system_directory).unwrap();
    std::fs::write(system_directory.join(NEW.0), b"in the way").unwrap();

    for flags in [&["-s", "System"][..], &["-d", "-s", "System"]] {
        let summary = import_with(&mut env, flags, &path).await;

        assert_eq!(summary.inputs[0].outcome, Outcome::Failed);
        assert_eq!(
            summary.inputs[0].reason.as_deref(),
            Some("another file is already at \"New Game (Europe).rom\"")
        );
        assert_eq!(games_of(&mut env, "System").await, ["Known"]);
        assert_eq!(std::fs::read(&path).unwrap(), NEW.1);
        assert_eq!(
            std::fs::read(system_directory.join(NEW.0)).unwrap(),
            b"in the way"
        );
    }
}
