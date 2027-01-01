use super::*;
use crate::test_support::{RecordingTerm, TestEnv, dir_entry_names, snapshot};
use std::sync::{Arc, Mutex};

const ROMS: &[(&str, &[u8])] = &[("1.rom", b"the first ROM"), ("2.rom", b"the second ROM")];

/// A game of two loose files.
async fn two_loose_files() -> TestEnv {
    let mut env = TestEnv::new().await;
    import_loose_games(&mut env, "Test System", &[("Game", ROMS)]).await;
    env
}

/// Deletes the second file, for the packing to fail once it has the first.
async fn delete_second_file(env: &mut TestEnv) {
    let romfiles = env.romfiles().await;
    let second = romfiles
        .iter()
        .find(|romfile| romfile.path.ends_with("2.rom"))
        .unwrap();
    std::fs::remove_file(env.romfile_path(second)).unwrap();
}

#[tokio::test]
async fn test_over_an_earlier_export() {
    for (format, extension) in ARCHIVE_FORMATS {
        // given
        let mut env = two_loose_files().await;
        let destination = env.tmp_directory.join("destination");
        export_over(&mut env, format, &destination).await.unwrap();
        let exported = snapshot(&destination);
        delete_second_file(&mut env).await;

        // when
        export_over(&mut env, format, &destination)
            .await
            .unwrap_err();

        // then the earlier export stays, alone
        assert_eq!(snapshot(&destination), exported, "{format}");
        assert_archive_holds(&destination.join(format!("Game.{extension}")), ROMS).await;
    }
}

#[tokio::test]
async fn test_in_an_empty_directory() {
    for (format, _) in ARCHIVE_FORMATS {
        // given
        let mut env = two_loose_files().await;
        delete_second_file(&mut env).await;
        let destination = env.tmp_directory.join("destination");

        // when
        export_over(&mut env, format, &destination)
            .await
            .unwrap_err();

        // then nothing stays, not even the archive of the first file
        assert_eq!(dir_entry_names(&destination), HashSet::new(), "{format}");
    }
}

/// The archive grows in the output directory: the temporary one can be small, and on
/// another file system.
#[tokio::test]
async fn test_packed_in_the_output_directory() {
    for (format, extension) in ARCHIVE_FORMATS {
        // given
        let mut env = two_loose_files().await;
        let destination = env.tmp_directory.join("destination");
        std::fs::create_dir(&destination).unwrap();
        let (progress_bar, term) = RecordingTerm::progress_bar();
        env.progress_bar = progress_bar;
        let packed: Arc<Mutex<Vec<PathBuf>>> = Arc::default();
        let (files, directory) = (packed.clone(), destination.clone());
        term.on_text("2.rom", move || {
            let entries = snapshot(&directory).into_iter().map(|(path, ..)| path);
            files.lock().unwrap().extend(entries);
        });

        // when
        export_over(&mut env, format, &destination).await.unwrap();

        // then the first file was packed there, but not under the archive's name yet
        let name = format!("Game.{extension}");
        let packed = packed.lock().unwrap();
        assert!(
            packed.iter().any(|path| path.ends_with(&name)),
            "{packed:?}"
        );
        assert!(!packed.contains(&destination.join(&name)), "{packed:?}");
        assert_eq!(dir_entry_names(&destination), HashSet::from([name]));
    }
}
