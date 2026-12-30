use super::*;
use crate::archive::{ArchiveCompression, ArchiveType};

const ALPHA: GameRoms<'_> = (
    "Alpha",
    &[
        ("alpha.rom", b"alpha's own"),
        ("shared.rom", b"what the games share"),
    ],
);
const GAMMA: GameRoms<'_> = ("Gamma", &[ALPHA.1[1]]);
const FORMATS: [(&str, ArchiveType); 2] =
    [("ZIP", ArchiveType::Zip), ("7Z", ArchiveType::Sevenzip)];
const WARNING: &str = "already has a file named as one of \"Alpha\", skipping";

/// Puts a copy of the loose `alpha.rom` in an archive of "Alpha", and returns its path.
async fn archive_first_file(
    env: &TestEnv,
    directory: &PathBuf,
    archive_type: ArchiveType,
) -> PathBuf {
    CommonRomfile::from_path(&directory.join("alpha.rom"))
        .unwrap()
        .to_archive(
            &env.progress_bar,
            directory,
            directory,
            "Alpha",
            &archive_type,
            &ArchiveCompression::Default,
            false,
        )
        .await
        .unwrap()
        .romfile
        .path
}

/// Moves the file at `from`, and its row, to `to`, whose own file it replaces.
async fn move_file(env: &mut TestEnv, from: &Path, to: &Path) {
    let stored_path = env.stored_path(from);
    let romfiles = env.romfiles().await;
    let romfile = romfiles.iter().find(|romfile| romfile.path == stored_path);
    let romfile = romfile.unwrap();
    std::fs::rename(from, to).unwrap();
    let size = std::fs::metadata(to).unwrap().len();
    let stored_path = env.stored_path(to);
    let connection = &mut env.connection;
    update_romfile(
        connection,
        romfile.id,
        &stored_path,
        size,
        romfile.system_id,
    )
    .await
    .unwrap();
}

async fn entry_names(path: &Path) -> Vec<String> {
    let entries = archive::parse_archive_entries(path).await.unwrap();
    entries.into_iter().map(|(name, ..)| name).collect()
}

/// An archive that the database does not know, as earlier versions left when another file
/// of the game failed its check.
#[tokio::test]
async fn test_left_over() {
    for (format, archive_type) in FORMATS {
        for alpha in [ALPHA, ("Alpha", &ALPHA.1[..1])] {
            // given
            let (mut env, directory) =
                loose_games(&[alpha, ("Omega", &[("omega.rom", b"omega's own")])]).await;
            archive_first_file(&env, &directory, archive_type).await;
            let mut files = contents(&directory);

            // when
            let output = convert_all(&mut env, &[format]).await;

            // then
            assert!(output.contains(WARNING), "{output}");
            assert!(!output.contains("rebuild-roms"), "{output}");
            files.remove(&directory.join("omega.rom")).unwrap();
            let mut left = contents(&directory);
            let omega = directory.join(format!("Omega.{archive_type}"));
            assert!(left.remove(&omega).is_some());
            assert_eq!(left, files);
        }
    }
}

/// The archive has another game's file of the same name, and "Alpha" would fail its check.
#[tokio::test]
async fn test_other_games_file() {
    for (format, archive_type) in FORMATS {
        // given
        let (mut env, directory) = loose_games(&[ALPHA, GAMMA]).await;
        convert_all(&mut env, &[format, "--game-exact", "Gamma"]).await;
        let archive_path = directory.join(format!("Alpha.{archive_type}"));
        let gamma_path = directory.join(format!("Gamma.{archive_type}"));
        move_file(&mut env, &gamma_path, &archive_path).await;
        env.corrupt(&directory.join("alpha.rom")).await;
        let files = contents(&directory);
        let rows = env.rows().await;

        // when
        let output = convert_all(&mut env, &[format]).await;

        // then
        assert!(output.contains(WARNING), "{output}");
        assert_eq!(contents(&directory), files);
        assert_eq!(env.rows().await, rows);
    }
}

/// The game's files are added to an archive that has only files of other names, and are
/// taken out of it again when one of them fails its check.
#[tokio::test]
async fn test_other_names() {
    for (format, archive_type) in FORMATS {
        // given
        let (mut env, directory) =
            loose_games(&[ALPHA, ("Omega", &[("omega.rom", b"omega's own")])]).await;
        convert_all(&mut env, &[format, "--game-exact", "Omega"]).await;
        let archive_path = directory.join(format!("Alpha.{archive_type}"));
        let omega_path = directory.join(format!("Omega.{archive_type}"));
        move_file(&mut env, &omega_path, &archive_path).await;
        env.corrupt(&directory.join("alpha.rom")).await;

        // when
        let output = convert_all(&mut env, &[format]).await;

        // then
        assert!(output.contains("Integrity check failed"), "{output}");
        assert_eq!(entry_names(&archive_path).await, ["omega.rom"]);

        // when
        std::fs::write(directory.join("alpha.rom"), ALPHA.1[0].1).unwrap();
        convert_all(&mut env, &[format]).await;

        // then
        let names = ["omega.rom", "alpha.rom", "shared.rom"];
        assert_eq!(entry_names(&archive_path).await, names);
        assert!(contents(&directory).into_keys().eq([archive_path]));
    }
}

/// "Alpha" has one file, and its archive holds another game's: it is added there, and
/// that game's file stays when "Alpha" fails its check.
#[tokio::test]
async fn test_other_names_single_file() {
    for (format, archive_type) in FORMATS {
        // given
        let alpha = ("Alpha", &ALPHA.1[..1]);
        let (mut env, directory) =
            loose_games(&[alpha, ("Omega", &[("omega.rom", b"omega's own")])]).await;
        convert_all(&mut env, &[format, "--game-exact", "Omega"]).await;
        let archive_path = directory.join(format!("Alpha.{archive_type}"));
        let omega_path = directory.join(format!("Omega.{archive_type}"));
        move_file(&mut env, &omega_path, &archive_path).await;
        env.corrupt(&directory.join("alpha.rom")).await;

        // when
        let output = convert_all(&mut env, &[format]).await;

        // then
        assert!(output.contains("Integrity check failed"), "{output}");
        assert_eq!(entry_names(&archive_path).await, ["omega.rom"]);

        // when
        std::fs::write(directory.join("alpha.rom"), ALPHA.1[0].1).unwrap();
        convert_all(&mut env, &[format]).await;

        // then
        assert_eq!(entry_names(&archive_path).await, ["omega.rom", "alpha.rom"]);
        assert!(contents(&directory).into_keys().eq([archive_path]));
    }
}
