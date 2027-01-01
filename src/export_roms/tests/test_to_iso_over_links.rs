use super::*;
use crate::test_support::{DAT, TestEnv, dir_entry_names, snapshot, test_cases, write_zip};

const DEFLATED: zip::CompressionMethod = zip::CompressionMethod::Deflated;

struct LinkCase<'a> {
    dat: &'a str,
    /// The fixtures imported.
    roms: &'a [&'a str],
    /// The entry that holds the ISO fixture in a ZIP imported too, if any.
    zip_entry: Option<&'a str>,
    /// The extension of the library file that the links lead to.
    linked: &'a str,
    /// The ISO exported, relative to the output directory.
    iso: &'a str,
}

const CUE_BIN: LinkCase<'static> = LinkCase {
    dat: DAT,
    roms: &[],
    zip_entry: None,
    linked: ".rom",
    iso: "Test Game (USA, Europe) (CUE BIN).iso",
};

async fn library_file(env: &mut TestEnv, extension: &str) -> PathBuf {
    let romfile = env
        .romfiles()
        .await
        .into_iter()
        .find(|romfile| romfile.path.ends_with(extension))
        .unwrap();
    env.romfile_path(&romfile)
}

/// A game exported to an empty directory, then where its ISO is a link to a
/// library file: the ISO is the same, and the library is as it was.
async fn run_link_case(case: &LinkCase<'_>) {
    // given
    let mut env = TestEnv::with_dat(case.dat).await;
    let mut paths = vec![];
    for rom in case.roms {
        paths.push(env.fixture(rom).await);
    }
    let zip_path = env.tmp_directory.join("Test Game.zip");
    let iso = std::fs::read(env.fixture_source("Test Game (USA, Europe).iso")).unwrap();
    if let Some(entry) = case.zip_entry {
        write_zip(&zip_path, &[(entry, &iso)], DEFLATED);
        paths.push(zip_path);
    }
    env.import_roms(&paths.iter().map(PathBuf::as_path).collect::<Vec<_>>())
        .await;
    if let Some(entry) = case.zip_entry {
        // importing took the entry out of its folder
        write_zip(
            &library_file(&mut env, ".zip").await,
            &[(entry, &iso)],
            DEFLATED,
        );
    }
    let linked_path = library_file(&mut env, case.linked).await;
    let files = snapshot(&env.rom_directory);
    let rows = env.rows().await;

    let mut isos = vec![];
    for link in ["none", "hard", "symbolic"] {
        if link == "symbolic" && !cfg!(unix) {
            continue;
        }
        let destination = env.tmp_directory.join(link);
        let iso_path = destination.join(case.iso);
        std::fs::create_dir_all(iso_path.parent().unwrap()).unwrap();
        match link {
            "hard" => std::fs::hard_link(&linked_path, &iso_path).unwrap(),
            #[cfg(unix)]
            "symbolic" => std::os::unix::fs::symlink(&linked_path, &iso_path).unwrap(),
            _ => {}
        }

        // when
        env.run(&[
            "export-roms",
            "-s",
            "%",
            "-f",
            "ISO",
            "-d",
            destination.to_str().unwrap(),
        ])
        .await
        .unwrap();

        // then
        assert!(snapshot(&env.rom_directory) == files, "{link}");
        assert_eq!(env.rows().await, rows, "{link}");
        assert!(!iso_path.is_symlink(), "{link}");
        isos.push(std::fs::read(&iso_path).unwrap());
        assert!(!isos[0].is_empty());
        assert!(isos.last() == isos.first(), "{link}");
        // nothing else is left there
        let top = Path::new(case.iso).iter().next().unwrap();
        assert_eq!(
            dir_entry_names(&destination),
            HashSet::from([top.to_str().unwrap().to_owned()]),
            "{link}"
        );
        // with the permissions of any new file
        let new_path = destination.join("new");
        std::fs::File::create(&new_path).unwrap();
        assert_eq!(
            iso_path.metadata().unwrap().permissions(),
            new_path.metadata().unwrap().permissions(),
            "{link}"
        );
    }
}

test_cases! {
    run_link_case;
    cue_bin: LinkCase {
        roms: &[
            "Test Game (USA, Europe).rom",
            "Test Game (USA, Europe) (Multiple Tracks).cue",
            "Test Game (USA, Europe) (CUE BIN) (Track 01).bin",
            "Test Game (USA, Europe) (CUE BIN) (Track 02).bin",
        ],
        ..CUE_BIN
    },
    archived_cue_bin: LinkCase {
        roms: &["Test Game (USA, Europe).rom", "Test Game (USA, Europe) (Full).7z"],
        ..CUE_BIN
    },
    cd_chd: LinkCase {
        dat: "Test System (20240229) (Single Track).dat",
        roms: &[
            "Test Game (USA, Europe) (Single Track).cue",
            "Test Game (USA, Europe) (Single Track).chd",
        ],
        linked: ".cue",
        ..CUE_BIN
    },
    sevenzip_iso: LinkCase {
        roms: &["Test Game (USA, Europe).rom", "Test Game (USA, Europe).iso.7z"],
        iso: "Test Game (USA, Europe) (ISO).iso",
        ..CUE_BIN
    },
    zip_iso: LinkCase {
        roms: &["Test Game (USA, Europe).rom"],
        zip_entry: Some("Test Game (USA, Europe) (ISO).iso"),
        iso: "Test Game (USA, Europe) (ISO).iso",
        ..CUE_BIN
    },
    zip_iso_in_a_folder: LinkCase {
        roms: &["Test Game (USA, Europe).rom"],
        zip_entry: Some("folder/Test Game (USA, Europe) (ISO).iso"),
        iso: "folder/Test Game (USA, Europe) (ISO).iso",
        ..CUE_BIN
    },
}
