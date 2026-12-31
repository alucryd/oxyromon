use super::custom_system::*;
use super::outcome::Outcome;

/// A search of every system, of one that isn't custom, or of both kinds adds
/// nothing.
#[tokio::test]
async fn test() {
    let mut env = custom_library().await;
    env.import_games_dat("Official", "1", &[("Other", &[("other.rom", b"other")])])
        .await;
    let path = write(&env, NEW);

    for flags in [&[][..], &["-s", "Official"], &["-s", "%"]] {
        let summary = import_with(&mut env, flags, &path).await;

        assert_eq!(summary.inputs[0].outcome, Outcome::Unmatched, "{flags:?}");
        assert!(path.exists());
        assert_eq!(games_of(&mut env, "System").await, ["Known"]);
        assert_eq!(games_of(&mut env, "Official").await, ["Other"]);
    }
}
