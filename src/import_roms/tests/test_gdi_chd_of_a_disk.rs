use super::*;
use crate::test_support::{RecordingTerm, TestEnv, chd_sha1, logiqx_dat};

/// The CHD of a GDI set, which a software list's DAT lists as the disk of its
/// game `agame`, imported there.
struct ImportedDisk {
    env: TestEnv,
    softlist: System,
    /// Where the software list has the CHD
    disk_path: PathBuf,
    /// Another copy of it, outside the library
    copy_path: PathBuf,
}

/// `games` are those "Sega - Dreamcast" lists: a name, and which of the set's
/// files it has.
async fn import_as_disk(games: &[(&str, &[&str])]) -> ImportedDisk {
    let mut env = TestEnv::new().await;
    let files = gdi_only_set(61);
    let copy_path = gdi_only_chd(&env, &files, "dump").await;
    let sha1 = chd_sha1(&copy_path).await;
    let name = "Dreamcast (Software List)";
    env.import_game_disk_dat(name, &[("agame", None, &[("cdrom", &sha1)])])
        .await;
    let softlist = env.system().await;
    let path = env.tmp_directory.join("disk.chd");
    std::fs::copy(&copy_path, &path).unwrap();
    env.import_roms(&[&path]).await;
    let romfile = env.single_romfile().await;
    let disk_path = env.romfile_path(&romfile);
    assert_eq!(
        disk_path,
        env.system_directory(&softlist).await.join("agame.chd")
    );

    if !games.is_empty() {
        let roms: Vec<Vec<(&str, &[u8])>> = games
            .iter()
            .map(|(_, names)| {
                files
                    .iter()
                    .filter(|(name, _)| names.contains(name))
                    .map(|(name, bytes)| (*name, bytes.as_slice()))
                    .collect()
            })
            .collect();
        let games: Vec<_> = games
            .iter()
            .zip(&roms)
            .map(|((name, _), roms)| (*name, roms.as_slice()))
            .collect();
        let dat_path = env.tmp_directory.join("Sega - Dreamcast.dat");
        std::fs::write(&dat_path, logiqx_dat("Sega - Dreamcast", &games)).unwrap();
        env.run(&["import-dats", dat_path.to_str().unwrap()])
            .await
            .unwrap();
    }
    ImportedDisk {
        env,
        softlist,
        disk_path,
        copy_path,
    }
}

impl ImportedDisk {
    /// Imports `path` with `flags`, returning what was printed, and checks that
    /// the software list still has its CHD.
    async fn import(&mut self, flags: &[&str], path: &Path) -> String {
        let bytes = std::fs::read(&self.disk_path).unwrap();
        let (progress_bar, term) = RecordingTerm::progress_bar();
        self.env.progress_bar = progress_bar;
        let mut args = vec!["import-roms", "-u", "skip"];
        args.extend(flags);
        args.push(path.to_str().unwrap());
        self.env.run(&args).await.unwrap();
        assert!(std::fs::read(&self.disk_path).unwrap() == bytes);
        assert_eq!(
            self.env.roms_with_romfiles(&self.softlist).await.len(),
            1,
            "{}",
            term.contents()
        );
        term.contents()
    }
}

const ALL: &[&str] = &["disc.gdi", "track01.iso", "track02.raw", "track03.iso"];

#[tokio::test]
async fn test_copy_is_a_gdi_sets() {
    // given
    let mut disk = import_as_disk(&[("Game A", ALL)]).await;

    // when
    let copy_path = disk.copy_path.clone();
    let output = disk.import(&["-t"], &copy_path).await;

    // then the GDI set's game takes it, matched by its GDI tracks
    assert!(!copy_path.exists());
    let romfiles = disk.env.romfiles().await;
    assert_eq!(romfiles.len(), 2);
    let set_romfile = romfiles
        .iter()
        .find(|romfile| romfile.system_id != Some(disk.softlist.id))
        .unwrap();
    assert_eq!(set_romfile.path, "Sega - Dreamcast/Game A.chd");
    assert!(disk.env.romfile_path(set_romfile).is_file());
    let roms = find_roms_by_romfile_id(&mut disk.env.connection, set_romfile.id).await;
    let names: Vec<&str> = roms.iter().map(|rom| rom.name.as_str()).collect();
    assert_eq!(names, ALL[1..]);
    assert!(!output.contains("No match"), "{output}");
}

#[tokio::test]
async fn test_copy_no_set_lists() {
    // given
    let mut disk = import_as_disk(&[]).await;

    // when
    let copy_path = disk.copy_path.clone();
    let output = disk.import(&["-t"], &copy_path).await;

    // then it is trashed as the disk's duplicate
    assert!(!copy_path.exists());
    let romfiles = disk.env.romfiles().await;
    assert_eq!(romfiles.len(), 2);
    let trashed = romfiles
        .iter()
        .find(|romfile| romfile.path.contains("Trash/Duplicate/"))
        .unwrap();
    assert!(disk.env.romfile_path(trashed).is_file());
    assert!(
        output.contains("Already imported") && !output.contains("No match"),
        "{output}"
    );
}

#[tokio::test]
async fn test_copy_with_a_skipped_track() {
    // given a track that two games have, and one that none has
    let mut disk = import_as_disk(&[
        ("Game A", &["disc.gdi", "track01.iso", "track03.iso"]),
        ("Game B", &["track01.iso"]),
    ])
    .await;
    let copy_path = disk.copy_path.clone();

    for flag in ["-t", "-d"] {
        // when
        let output = disk.import(&[flag], &copy_path).await;

        // then it is left where it is, as it may be either's
        assert!(output.contains("Multiple matches, skipping"), "{output}");
        assert!(copy_path.is_file(), "{output}");
        assert_eq!(disk.env.romfiles().await.len(), 1);
    }
}

#[tokio::test]
async fn test_its_file_imported_again() {
    // given
    let mut disk = import_as_disk(&[("Game A", ALL)]).await;
    let disk_path = disk.disk_path.clone();

    for flag in ["-t", "-d"] {
        // when
        let output = disk.import(&["-f", flag], &disk_path).await;

        // then it stays the disk's, and the GDI set does not take it
        assert!(output.contains("Already imported"), "{output}");
        assert_eq!(disk.env.romfiles().await.len(), 1);
    }
}
