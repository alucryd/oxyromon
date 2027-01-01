use super::*;
use crate::test_support::dir_entry_names;

/// The CHD that a link in the output directory leads to stays as it is.
#[cfg(unix)]
#[tokio::test]
async fn test_link_to_library_file() {
    let (mut env, _) = gdi_sets("CHD").await;
    let system = env.system().await;
    let path = env.system_directory(&system).await.join("Game A.chd");
    let data = std::fs::read(&path).unwrap();
    let destination = new_destination(&env, "export");
    std::os::unix::fs::symlink(&path, destination.join("Game A.chd")).unwrap();
    let output = export_gdi_games(&mut env, &["CHD"], &destination).await;
    let warning = "Failed to export \"Game A\": Refusing to overwrite managed library file";
    assert!(output.contains(warning), "{output}");
    assert!(std::fs::read(&path).unwrap() == data);
    assert!(destination.join("Game B.chd").is_file());
}

/// The archive that a link in the output directory leads to stays as it is, also when it is
/// a symlink itself, to another disk for example.
#[cfg(unix)]
#[tokio::test]
async fn test_link_to_library_archive() {
    for is_symlink in [false, true] {
        // given
        let (mut env, _) = gdi_sets("CHD").await;
        import_loose_games(&mut env, "Test System", &[("Game A", &[("1.rom", b"1")])]).await;
        env.run(&["convert-roms", "-s", "Test System", "-a", "-f", "ZIP"])
            .await
            .unwrap();
        let romfiles = env.romfiles().await;
        let romfile = romfiles.iter().find(|file| file.path.ends_with("zip"));
        let path = env.romfile_path(romfile.unwrap());
        if is_symlink {
            let moved_path = env.tmp_directory.join("moved.zip");
            std::fs::rename(&path, &moved_path).unwrap();
            std::os::unix::fs::symlink(&moved_path, &path).unwrap();
        }
        let destination = new_destination(&env, "export");
        std::os::unix::fs::symlink(&path, destination.join("Game A.zip")).unwrap();

        // when
        let args = ["ZIP", "--game-exact", "Game A"];
        let output = export_gdi_games(&mut env, &args, &destination).await;

        // then
        let warning = "Failed to export \"Game A\": Refusing to overwrite managed library file";
        assert!(output.contains(warning), "{output}");
        assert_eq!(path.is_symlink(), is_symlink);
        assert_archive_holds(&path, &[("1.rom", b"1")]).await;
    }
}

/// A hard link to a library file, as a tool that removes duplicates leaves one, is
/// replaced and not written through.
#[tokio::test]
async fn test_hard_link_to_library_file() {
    // given
    let (mut env, _) = gdi_sets("CHD").await;
    let system = env.system().await;
    let directory = env.system_directory(&system).await;
    let destination = new_destination(&env, "export");
    std::fs::create_dir(destination.join("Game A")).unwrap();
    let names = ["Game A.chd", "Game A/disc.gdi"];
    for name in names {
        std::fs::hard_link(directory.join(name), destination.join(name)).unwrap();
    }

    // when
    for format in ["CHD", "ORIGINAL"] {
        export_gdi_games(&mut env, &[format], &destination).await;
    }

    // then
    for name in names {
        let data = std::fs::read(directory.join(name)).unwrap();
        assert!(std::fs::read(destination.join(name)).unwrap() == data);
        std::fs::write(destination.join(name), b"changed").unwrap();
        assert!(std::fs::read(directory.join(name)).unwrap() == data);
    }
}

#[tokio::test]
async fn test_folder_for_the_file() {
    for format in ["CHD", "ZIP"] {
        let (mut env, _) = gdi_sets("CHD").await;
        let destination = new_destination(&env, "export");
        let names = ["Game A", "Game B"].map(|game| format!("{game}.{}", format.to_lowercase()));
        std::fs::create_dir(destination.join(&names[0])).unwrap();
        let output = export_gdi_games(&mut env, &[format], &destination).await;
        let warning = format!("{}\" is a folder, skipping", names[0]);
        assert!(output.contains(&warning), "{output}");
        assert!(destination.join(&names[1]).is_file());
        assert_eq!(dir_entry_names(&destination.join(&names[0])).len(), 0);
    }
}
