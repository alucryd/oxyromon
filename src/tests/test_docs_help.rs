use crate::cli;
use std::env;
use std::fs;
use std::path::Path;

/// The user documentation includes every command's `--help` from
/// `docs/src/commands/help`: this fails when one is stale, and rewrites them
/// all with `UPDATE_DOCS=1`.
#[test]
fn test_docs_help() {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/src/commands/help");
    let update = env::var_os("UPDATE_DOCS").is_some();

    let mut cli = cli();
    cli.build();
    let mut pages = vec![(String::from("oxyromon"), cli.render_help().to_string())];
    for subcommand in cli.get_subcommands_mut() {
        if subcommand.get_name() != "help" {
            pages.push((
                subcommand.get_name().to_string(),
                subcommand.render_help().to_string(),
            ));
        }
    }

    let mut stale = Vec::new();
    for (name, help) in pages {
        let path = directory.join(format!("{name}.txt"));
        if update {
            fs::create_dir_all(&directory).unwrap();
            fs::write(&path, help).unwrap();
        } else if fs::read_to_string(&path).ok() != Some(help) {
            stale.push(name);
        }
    }
    assert!(
        stale.is_empty(),
        "stale help in docs/src/commands/help for {stale:?}: run `UPDATE_DOCS=1 cargo test --features server test_docs_help`"
    );
}
