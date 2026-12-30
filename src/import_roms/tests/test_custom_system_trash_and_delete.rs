use super::custom_system::*;
use super::outcome::Outcome;

/// A file added counts as matched, while a copy of an imported one still goes.
#[tokio::test]
async fn test() {
    for flag in ["--trash", "--delete"] {
        let mut env = custom_library().await;
        let path = write(&env, NEW);

        let summary = import_with(&mut env, &[flag, "-s", "System"], &path).await;
        assert_eq!(summary.inputs[0].outcome, Outcome::Added);
        assert!(env.rom_directory.join("System").join(NEW.0).is_file());

        let copy = write(&env, NEW);
        let summary = import_with(&mut env, &[flag, "-s", "System"], &copy).await;
        assert_eq!(summary.inputs[0].outcome, Outcome::Present);
        assert!(!copy.exists());
        assert!(env.rom_directory.join("System").join(NEW.0).is_file());
    }
}
