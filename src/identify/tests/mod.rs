use super::*;
use crate::test_support::TestEnv;

mod test_catalog;
mod test_containers;
mod test_files;
#[cfg(feature = "server")]
mod test_pool;
mod test_unreadable;

async fn identify(env: &mut TestEnv, path: &Path, all: bool) -> String {
    let mut args = vec![std::ffi::OsString::from("identify")];
    if all {
        args.push("--files".into());
    }
    args.push(path.into());
    let matches = subcommand().try_get_matches_from(args).unwrap();
    report(&mut *env.connection, &matches, &env.progress_bar)
        .await
        .unwrap()
        .join("\n")
}
