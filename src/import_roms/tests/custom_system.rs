//! What the tests of custom systems share.

use super::outcome::{ImportSummary, RUN, summarize};
use super::*;
use crate::test_support::TestEnv;

/// A system with one game, `Known`, whose ROM is `known.rom`.
pub const KNOWN: (&str, &[u8]) = ("known.rom", b"in the DAT");
pub const NEW: (&str, &[u8]) = ("New Game (Europe).rom", b"in no DAT");

/// The library with the custom system `System`.
pub async fn custom_library() -> TestEnv {
    let mut env = TestEnv::new().await;
    env.import_games_dat("System", "1", &[("Known", &[KNOWN])])
        .await;
    let system = env.system().await;
    env.set_bool(CUSTOM_SYSTEM, true, system.id).await;
    env
}

pub fn write(env: &TestEnv, (name, data): (&str, &[u8])) -> PathBuf {
    let path = env.tmp_directory.join(name);
    std::fs::write(&path, data).unwrap();
    path
}

/// `import-roms` on `path`, reading Switch files with made-up keys.
pub async fn import_with(env: &mut TestEnv, args: &[&str], path: &Path) -> ImportSummary {
    let mut argv = vec!["import-roms", "-u", "first"];
    argv.extend(args);
    argv.push(path.to_str().unwrap());
    let matches = subcommand().get_matches_from(argv);
    RUN.scope(RefCell::default(), async {
        import_paths(&mut env.connection, &matches, &env.progress_bar, || {
            Ok(test_support::switch::keys())
        })
        .await
        .unwrap();
        summarize(&mut env.connection).await
    })
    .await
}

/// The names of the games of `system`, which must exist.
pub async fn games_of(env: &mut TestEnv, system: &str) -> Vec<String> {
    let system = find_system_by_name(&mut env.connection, system)
        .await
        .unwrap();
    find_games_by_system_id(&mut env.connection, system.id)
        .await
        .into_iter()
        .map(|game| game.name)
        .collect()
}
