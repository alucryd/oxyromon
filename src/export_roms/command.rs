//! The command line that exports what the web UI shows, which it can't run
//! itself: the user pastes it in a shell.

use super::*;

/// The shells a command can be quoted for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, async_graphql::Enum)]
pub(crate) enum Shell {
    Posix,
    PowerShell,
}

/// `oxyromon export-roms` for one system, or for one `game` of it.
pub(crate) fn command(
    system: &str,
    game: Option<&str>,
    format: &str,
    directory: &str,
    shell: Shell,
) -> Result<String> {
    let mut arguments = vec!["export-roms", "--system", system];
    if let Some(game) = game {
        arguments.extend(["--game-exact", game]);
    }
    arguments.extend(["--format", format, "--directory", directory]);
    // what the CLI would refuse is told here, not once pasted
    subcommand().try_get_matches_from(&arguments)?;
    if arguments.iter().any(|argument| argument.contains('\0')) {
        bail!("A command can't hold a null character");
    }
    let words = arguments.iter().map(|argument| quote(argument, shell));
    Ok(["oxyromon".to_owned()]
        .into_iter()
        .chain(words)
        .collect::<Vec<_>>()
        .join(" "))
}

fn quote(argument: &str, shell: Shell) -> String {
    let is_plain = !argument.is_empty()
        && argument
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'));
    if is_plain {
        return argument.to_owned();
    }
    match shell {
        Shell::Posix => format!("'{}'", argument.replace('\'', r"'\''")),
        // PowerShell also closes a string on the curly single quotes
        Shell::PowerShell => {
            let mut quoted = String::from("'");
            for c in argument.chars() {
                if matches!(c, '\'' | '\u{2018}'..='\u{201b}') {
                    quoted.push(c);
                }
                quoted.push(c);
            }
            quoted.push('\'');
            quoted
        }
    }
}
