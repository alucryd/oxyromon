use super::command::{Shell, command};
use super::*;
use crate::test_support::{TestEnv, snapshot};

const NASTY: &str = r#"It's "50% Off" $HOME `id` \ ;_ (USA)"#;

/// What `sh` makes of a command, without the program's name.
#[cfg(unix)]
fn parsed(command: &str) -> Vec<String> {
    let words = command.strip_prefix("oxyromon ").unwrap();
    let output = std::process::Command::new("sh")
        .args(["-c", &format!("printf '%s\\0' {words}")])
        .output()
        .unwrap();
    assert!(output.status.success());
    let output = String::from_utf8(output.stdout).unwrap();
    output.split_terminator('\0').map(str::to_owned).collect()
}

/// Pasted in a shell, the command of a game whose title is full of quotes exports
/// that game and no other, and the library stays as it was.
#[cfg(unix)]
#[tokio::test]
async fn test_quoted_title() {
    // given
    let mut env = TestEnv::new().await;
    let escaped = NASTY.replace('"', "&quot;");
    let games = [
        (&*escaped, &[("nasty.rom", b"nasty".as_slice())][..]),
        ("Other (USA)", &[("other.rom", b"other".as_slice())]),
    ];
    env.import_games_dat("O'System", "1", &games).await;
    for (_, roms) in games {
        let path = env.tmp_directory.join(roms[0].0);
        std::fs::write(&path, roms[0].1).unwrap();
        env.import_roms(&[&path]).await;
    }
    let destination = env.tmp_directory.join("it's here");
    std::fs::create_dir(&destination).unwrap();
    let files = snapshot(&env.rom_directory);
    let rows = env.rows().await;

    // when
    let directory = destination.to_str().unwrap();
    let command = command("O'System", Some(NASTY), "ORIGINAL", directory, Shell::Posix).unwrap();
    let arguments = parsed(&command);
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    env.run(&arguments).await.unwrap();

    // then
    let exported: Vec<PathBuf> = walkdir::WalkDir::new(&destination)
        .into_iter()
        .map(|entry| entry.unwrap().into_path())
        .filter(|path| path.is_file())
        .collect();
    assert_eq!(exported.len(), 1, "{exported:?}");
    assert_eq!(std::fs::read(&exported[0]).unwrap(), b"nasty");
    assert_eq!(snapshot(&env.rom_directory), files);
    assert_eq!(env.rows().await, rows);
}

/// PowerShell takes everything between single quotes as it is, but closes them on
/// the curly ones too.
#[test]
fn test_powershell() {
    let command = command("A'B’C $x", None, "ZIP", r"C:\My Games", Shell::PowerShell).unwrap();
    assert_eq!(
        command,
        r"oxyromon export-roms --system 'A''B’’C $x' --format ZIP --directory 'C:\My Games'"
    );
}

#[test]
fn test_refused() {
    assert!(command("System", None, "NOPE", "/tmp", Shell::Posix).is_err());
}
