use crate::{TASKS, cli};

/// Every command is under one task of `--help`.
#[test]
fn test_every_command_has_a_task() {
    let mut listed: Vec<&str> = TASKS
        .iter()
        .flat_map(|(_, names)| names.iter().copied())
        .filter(|name| match *name {
            "server" => cfg!(feature = "server"),
            "mcp" => cfg!(feature = "mcp"),
            _ => true,
        })
        .collect();
    listed.sort_unstable();
    let cli = cli();
    let mut commands: Vec<&str> = cli.get_subcommands().map(|c| c.get_name()).collect();
    commands.sort_unstable();
    assert_eq!(listed, commands);
}
