use super::*;
use crate::test_support::{DAT, RVZ_DAT, TestEnv, test_cases};

struct HardLinkCase<'a> {
    dat: &'a str,
    /// The fixtures imported, all of them exported as they are.
    roms: &'a [&'a str],
    format: &'a str,
}

/// Exports over hard links to the library's own files, as a tool that removes
/// duplicates leaves them: the library keeps its files, and the exported ones
/// share nothing with them.
async fn run_hard_link_case(case: &HardLinkCase<'_>) {
    // given
    let mut env = TestEnv::with_dat(case.dat).await;
    let mut fixtures = vec![];
    for rom in case.roms {
        fixtures.push(env.fixture(rom).await);
    }
    env.import_roms(&fixtures.iter().map(PathBuf::as_path).collect::<Vec<_>>())
        .await;

    let destination = env.tmp_directory.join("destination");
    std::fs::create_dir(&destination).unwrap();
    let mut files = vec![];
    for romfile in env.romfiles().await {
        let library_path = env.romfile_path(&romfile);
        let content = std::fs::read(&library_path).unwrap();
        assert!(!content.is_empty());
        let exported_path = destination.join(library_path.file_name().unwrap());
        std::fs::hard_link(&library_path, &exported_path).unwrap();
        files.push((library_path, exported_path, content));
    }
    assert_eq!(files.len(), case.roms.len());

    // when
    env.run(&[
        "export-roms",
        "-s",
        "%",
        "-f",
        case.format,
        "-d",
        destination.to_str().unwrap(),
    ])
    .await
    .unwrap();

    // then
    for (library_path, exported_path, content) in &files {
        assert!(
            std::fs::read(library_path).unwrap() == *content,
            "\"{}\" changed",
            library_path.display()
        );
        assert!(std::fs::read(exported_path).unwrap() == *content);
        std::fs::write(exported_path, b"changed").unwrap();
        assert!(
            std::fs::read(library_path).unwrap() == *content,
            "\"{}\" is still linked to the exported file",
            library_path.display()
        );
    }
    assert_eq!(
        crate::test_support::dir_entry_names(&destination).len(),
        files.len()
    );
}

test_cases! {
    run_hard_link_case;
    loose: HardLinkCase {
        dat: DAT,
        roms: &["Test Game (USA, Europe).rom"],
        format: "ORIGINAL",
    },
    zip: HardLinkCase {
        dat: DAT,
        roms: &["Test Game (USA, Europe).rom.zip"],
        format: "ZIP",
    },
    sevenzip: HardLinkCase {
        dat: DAT,
        roms: &["Test Game (USA, Europe).rom.7z"],
        format: "7Z",
    },
    chd: HardLinkCase {
        dat: DAT,
        roms: &["Test Game (USA, Europe) (ISO).chd"],
        format: "CHD",
    },
    cso: HardLinkCase {
        dat: DAT,
        roms: &["Test Game (USA, Europe).cso"],
        format: "CSO",
    },
    rvz: HardLinkCase {
        dat: RVZ_DAT,
        roms: &["Test Game (USA).rvz"],
        format: "RVZ",
    },
}
