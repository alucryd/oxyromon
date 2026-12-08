use crate::test_support::{DAT, TestEnv, test_cases};
use std::path::Path;

/// The dat with clone relations for 1G1R.
const PARENT_CLONE_DAT: &str = "Test System (20200721) (Parent-Clone).dat";
/// The dat with categories on the releases.
const CATEGORIES_DAT: &str = "Test System (20261109) (Parent-Clone) (Categories).dat";
/// The dat with revisions alongside the parent.
const REVISIONS_DAT: &str = "Test System (20230112) (Parent-Clone) (Revisions).dat";
/// The dat for the election-order cells.
const LANGUAGE_DAT: &str = "Language Test System (20200721).dat";
/// The dat for the refresh-rate cells.
const RATE_DAT: &str = "Rate Test System (20261208).dat";

/// One value a sort cell writes into the system's settings before running.
enum Setting<'a> {
    Bool(&'a str, bool),
    Str(&'a str, &'a str),
    List(&'a str, &'a [&'a str]),
}

/// One cell of the sort matrix: a world with its fixtures imported, the
/// settings `sort-roms` reads back, the invocation, and where every
/// romfile ends up.
struct SortCase<'a> {
    /// The dat that gives the world its one system.
    dat: &'a str,
    /// Fixture roms, copied and imported one by one, in order.
    roms: &'a [&'a str],
    /// Annotation fixtures, copied and imported with `import-metadata`
    /// before the settings.
    annotations: &'a [&'a str],
    /// Settings applied to the system before sorting.
    settings: &'a [Setting<'a>],
    /// `sort-roms` arguments beyond `--all --yes`.
    args: &'a [&'a str],
    /// Where each romfile ends up: its name, and the folders between the
    /// system directory and it. Empty folders mean the system root.
    expected: &'a [(&'a str, &'a [&'a str])],
}

const DEFAULT: SortCase<'static> = SortCase {
    dat: DAT,
    roms: &[],
    annotations: &[],
    settings: &[],
    args: &[],
    expected: &[],
};

/// Default cell on the parent-clone dat.
const PARENT_CLONE: SortCase<'static> = SortCase {
    dat: PARENT_CLONE_DAT,
    ..DEFAULT
};
/// Default cell on the categories dat.
const CATEGORIES: SortCase<'static> = SortCase {
    dat: CATEGORIES_DAT,
    ..DEFAULT
};
/// Default cell on the revisions dat.
const REVISIONS: SortCase<'static> = SortCase {
    dat: REVISIONS_DAT,
    ..DEFAULT
};
/// Default cell on the language test dat.
const LANGUAGE: SortCase<'static> = SortCase {
    dat: LANGUAGE_DAT,
    ..DEFAULT
};
/// Default cell on the rate test dat.
const RATE: SortCase<'static> = SortCase {
    dat: RATE_DAT,
    ..DEFAULT
};

async fn run_sort_case(case: &SortCase<'_>) {
    let mut env = TestEnv::with_dat(case.dat).await;

    for rom in case.roms {
        let path = env.fixture(rom).await;
        env.import_roms(&[Path::new(&path)]).await;
    }

    for annotation in case.annotations {
        let path = env.fixture(annotation).await;
        env.run(&["import-metadata", path.to_str().unwrap()])
            .await
            .unwrap();
    }

    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;

    for setting in case.settings {
        match setting {
            Setting::Bool(key, value) => env.set_bool(key, *value, system.id).await,
            Setting::Str(key, value) => env.set_string(key, value, system.id).await,
            Setting::List(key, values) => {
                for value in *values {
                    env.add_to_list(key, value, system.id).await;
                }
            }
        }
    }

    let mut argv = vec!["sort-roms", "--all", "--yes"];
    argv.extend_from_slice(case.args);
    env.run(&argv).await.unwrap();

    let romfiles = env.romfiles_of(&system).await;
    assert_eq!(
        romfiles.len(),
        case.expected.len(),
        "the sort should have left every romfile accounted for"
    );

    for (name, folders) in case.expected {
        let romfile = romfiles
            .iter()
            .find(|romfile| romfile.path.ends_with(name))
            .unwrap_or_else(|| panic!("\"{name}\" should still have a romfile"));
        let mut path = system_directory.join(folders.join("/"));
        path = path.join(name);
        assert_eq!(romfile.path, env.stored_path(&path), "\"{name}\" position");
        assert!(
            env.rom_directory.join(&romfile.path).is_file(),
            "\"{name}\" should be on disk"
        );
    }
}

test_cases! {
    run_sort_case;
    // Sort all, without regions: everything stays where it is.
    sort: SortCase {
        roms: &[
            "Test Game (Asia).rom",
            "Test Game (Japan).rom",
            "Test Game (USA, Europe) (Beta).rom",
            "Test Game (USA, Europe).rom",
        ],
        expected: &[
            ("Test Game (Asia).rom", &[]),
            ("Test Game (Japan).rom", &[]),
            ("Test Game (USA, Europe) (Beta).rom", &[]),
            ("Test Game (USA, Europe).rom", &[]),
        ],
        ..DEFAULT
    },
    // 1G1R, with and without clone knowledge.
    sort_1g1r: SortCase {
        roms: &[
            "Test Game (USA, Europe).rom",
            "Test Game (Asia).rom",
            "Test Game (Japan).rom",
            "Test Game (USA, Europe) (Beta).rom",
        ],
        args: &["--1g1r", "US", "EU"],
        expected: &[
            ("Test Game (USA, Europe).rom", &["1G1R"]),
            ("Test Game (Asia).rom", &["Trash"]),
            ("Test Game (Japan).rom", &["Trash"]),
            ("Test Game (USA, Europe) (Beta).rom", &["Trash"]),
        ],
        ..PARENT_CLONE
    },
    sort_1g1r_infer_clones: SortCase {
        roms: &[
            "Test Game (USA, Europe).rom",
            "Test Game (Asia).rom",
            "Test Game (Japan).rom",
            "Test Game (USA, Europe) (Beta).rom",
        ],
        settings: &[Setting::Bool("INFER_CLONES", true)],
        args: &["--1g1r", "US", "EU"],
        expected: &[
            ("Test Game (USA, Europe).rom", &["1G1R"]),
            ("Test Game (Asia).rom", &["Trash"]),
            ("Test Game (Japan).rom", &["Trash"]),
            ("Test Game (USA, Europe) (Beta).rom", &["Trash"]),
        ],
        ..DEFAULT
    },
    sort_1g1r_without_parent_clone: SortCase {
        roms: &[
            "Test Game (USA, Europe) (Beta).rom",
            "Test Game (USA, Europe).rom",
            "Test Game (Asia).rom",
            "Test Game (Japan).rom",
        ],
        args: &["--1g1r", "US", "EU"],
        expected: &[
            ("Test Game (USA, Europe) (Beta).rom", &["1G1R"]),
            ("Test Game (USA, Europe).rom", &["1G1R"]),
            ("Test Game (Asia).rom", &["Trash"]),
            ("Test Game (Japan).rom", &["Trash"]),
        ],
        ..DEFAULT
    },
    sort_1g1r_lenient: SortCase {
        roms: &[
            "Test Game (USA, Europe) (Beta).rom",
            "Test Game (Asia).rom",
            "Test Game (Japan).rom",
        ],
        args: &["--1g1r", "US", "EU"],
        expected: &[
            ("Test Game (USA, Europe) (Beta).rom", &["1G1R"]),
            ("Test Game (Asia).rom", &["Trash"]),
            ("Test Game (Japan).rom", &["Trash"]),
        ],
        ..PARENT_CLONE
    },
    sort_1g1r_strict: SortCase {
        roms: &[
            "Test Game (Asia).rom",
            "Test Game (Japan).rom",
            "Test Game (USA, Europe) (Beta).rom",
        ],
        settings: &[Setting::Bool("REGIONS_ONE_STRICT", true)],
        args: &["--1g1r", "US", "EU"],
        expected: &[
            ("Test Game (Asia).rom", &["Trash"]),
            ("Test Game (Japan).rom", &["Trash"]),
            ("Test Game (USA, Europe) (Beta).rom", &["Trash"]),
        ],
        ..PARENT_CLONE
    },
    sort_1g1r_revisions: SortCase {
        roms: &[
            "Test Game (USA, Europe).rom",
            "Test Game (Japan).rom",
            "Test Game (USA) (Rev 1).rom",
            "Test Game (USA, Europe) (Beta).rom",
        ],
        settings: &[Setting::Str("PREFER_VERSIONS", "none")],
        args: &["--1g1r", "US", "EU"],
        expected: &[
            ("Test Game (USA, Europe).rom", &["1G1R"]),
            ("Test Game (Japan).rom", &["Trash"]),
            ("Test Game (USA) (Rev 1).rom", &["Trash"]),
            ("Test Game (USA, Europe) (Beta).rom", &["Trash"]),
        ],
        ..REVISIONS
    },
    // Discards, with and without 1G1R.
    sort_1g1r_discard_asia_and_beta: SortCase {
        roms: &[
            "Test Game (USA, Europe).rom",
            "Test Game (Japan).rom",
            "Test Game (Asia).rom",
            "Test Game (USA, Europe) (Beta).rom",
        ],
        settings: &[Setting::List("DISCARD_RELEASES", &["Beta"])],
        args: &["--regions", "JP", "--1g1r", "US", "EU"],
        expected: &[
            ("Test Game (USA, Europe).rom", &["1G1R"]),
            ("Test Game (Japan).rom", &[]),
            ("Test Game (Asia).rom", &["Trash"]),
            ("Test Game (USA, Europe) (Beta).rom", &["Trash"]),
        ],
        ..PARENT_CLONE
    },
    sort_1g1r_discard_categories: SortCase {
        roms: &[
            "Test Game (USA, Europe).rom",
            "Test Game (Japan).rom",
            "Test Game (Asia).rom",
            "Test Game (USA, Europe) (Beta).rom",
        ],
        settings: &[Setting::List("DISCARD_CATEGORIES", &["Demos"])],
        args: &["--regions", "JP", "--1g1r", "AS", "US", "EU"],
        expected: &[
            ("Test Game (USA, Europe).rom", &["1G1R"]),
            ("Test Game (Japan).rom", &[]),
            ("Test Game (Asia).rom", &["Trash"]),
            ("Test Game (USA, Europe) (Beta).rom", &["Trash"]),
        ],
        ..CATEGORIES
    },
    sort_discard_asia: SortCase {
        roms: &[
            "Test Game (Japan).rom",
            "Test Game (USA, Europe) (Beta).rom",
            "Test Game (USA, Europe).rom",
            "Test Game (Asia).rom",
        ],
        args: &["--regions", "US", "EU", "JP"],
        expected: &[
            ("Test Game (Japan).rom", &[]),
            ("Test Game (USA, Europe) (Beta).rom", &[]),
            ("Test Game (USA, Europe).rom", &[]),
            ("Test Game (Asia).rom", &["Trash"]),
        ],
        ..DEFAULT
    },
    sort_discard_asia_and_beta: SortCase {
        roms: &[
            "Test Game (Japan).rom",
            "Test Game (USA, Europe).rom",
            "Test Game (Asia).rom",
            "Test Game (USA, Europe) (Beta).rom",
        ],
        settings: &[Setting::List("DISCARD_RELEASES", &["Beta"])],
        args: &["--regions", "US", "EU", "JP"],
        expected: &[
            ("Test Game (Japan).rom", &[]),
            ("Test Game (USA, Europe).rom", &[]),
            ("Test Game (Asia).rom", &["Trash"]),
            ("Test Game (USA, Europe) (Beta).rom", &["Trash"]),
        ],
        ..DEFAULT
    },
    sort_discard_beta: SortCase {
        roms: &[
            "Test Game (Asia).rom",
            "Test Game (Japan).rom",
            "Test Game (USA, Europe).rom",
            "Test Game (USA, Europe) (Beta).rom",
        ],
        settings: &[Setting::List("DISCARD_RELEASES", &["Beta"])],
        expected: &[
            ("Test Game (Asia).rom", &[]),
            ("Test Game (Japan).rom", &[]),
            ("Test Game (USA, Europe).rom", &[]),
            ("Test Game (USA, Europe) (Beta).rom", &["Trash"]),
        ],
        ..DEFAULT
    },
    sort_discard_categories: SortCase {
        roms: &[
            "Test Game (Japan).rom",
            "Test Game (USA, Europe).rom",
            "Test Game (Asia).rom",
            "Test Game (USA, Europe) (Beta).rom",
        ],
        settings: &[Setting::List("DISCARD_CATEGORIES", &["Demos", "Preproduction"])],
        args: &["--regions", "US", "EU", "JP", "AS"],
        expected: &[
            ("Test Game (Japan).rom", &[]),
            ("Test Game (USA, Europe).rom", &[]),
            ("Test Game (Asia).rom", &["Trash"]),
            ("Test Game (USA, Europe) (Beta).rom", &["Trash"]),
        ],
        ..CATEGORIES
    },
    // Election order.
    sort_1g1r_language_then_region: SortCase {
        roms: &[
            "Language Game (USA).rom",
            "Language Game (Europe) (En,Fr).rom",
        ],
        settings: &[
            Setting::Bool("INFER_CLONES", true),
            Setting::Str("ELECTION_ORDER", "language|region"),
            Setting::List("LANGUAGES_ONE", &["Fr"]),
        ],
        args: &["--1g1r", "US", "EU"],
        expected: &[
            ("Language Game (Europe) (En,Fr).rom", &["1G1R"]),
            ("Language Game (USA).rom", &["Trash"]),
        ],
        ..LANGUAGE
    },
    sort_1g1r_region_then_language: SortCase {
        roms: &[
            "Language Game (USA).rom",
            "Language Game (Europe) (En,Fr).rom",
        ],
        settings: &[
            Setting::Bool("INFER_CLONES", true),
            Setting::Str("ELECTION_ORDER", "region|language"),
            Setting::List("LANGUAGES_ONE", &["Fr"]),
        ],
        args: &["--1g1r", "US", "EU"],
        expected: &[
            ("Language Game (USA).rom", &["1G1R"]),
            ("Language Game (Europe) (En,Fr).rom", &["Trash"]),
        ],
        ..LANGUAGE
    },
    sort_1g1r_language_only: SortCase {
        roms: &[
            "Language Game (USA).rom",
            "Language Game (Europe) (En,Fr).rom",
        ],
        settings: &[
            Setting::Bool("INFER_CLONES", true),
            Setting::Str("ELECTION_ORDER", "language"),
            Setting::List("LANGUAGES_ONE", &["Fr"]),
        ],
        args: &["--1g1r", "US", "EU"],
        expected: &[
            ("Language Game (Europe) (En,Fr).rom", &["1G1R"]),
            ("Language Game (USA).rom", &["Trash"]),
        ],
        ..LANGUAGE
    },
    sort_1g1r_language_demote_not_discard: SortCase {
        roms: &["Other Game (Europe) (De).rom"],
        settings: &[
            Setting::Bool("INFER_CLONES", true),
            Setting::Str("ELECTION_ORDER", "language|region"),
            Setting::List("LANGUAGES_ALL", &["Fr"]),
            Setting::List("LANGUAGES_ONE", &["Fr"]),
        ],
        args: &["--1g1r", "EU"],
        expected: &[("Other Game (Europe) (De).rom", &["1G1R"])],
        ..LANGUAGE
    },
    sort_1g1r_last_release_demoted_not_discarded: SortCase {
        // the language filter rules even without language ranking, but a
        // group's last releases are demoted, not dropped
        roms: &["Other Game (Europe) (De).rom"],
        settings: &[
            Setting::Bool("INFER_CLONES", true),
            Setting::List("LANGUAGES_ALL", &["Fr"]),
        ],
        args: &["--1g1r", "EU"],
        expected: &[("Other Game (Europe) (De).rom", &["1G1R"])],
        ..LANGUAGE
    },
    sort_1g1r_language_filter_overrides_ranking: SortCase {
        // LANGUAGES_ALL trims before the election: France speaks the top-ranked
        // language, but it is declared and unwanted, so the filter leaves the
        // language-unknown USA to be elected
        roms: &[
            "Language Game (France) (Fr).rom",
            "Language Game (USA).rom",
        ],
        settings: &[
            Setting::Bool("INFER_CLONES", true),
            Setting::Str("ELECTION_ORDER", "language|region"),
            Setting::List("LANGUAGES_ALL", &["En"]),
            Setting::List("LANGUAGES_ONE", &["Fr"]),
        ],
        args: &["--1g1r", "FR", "US"],
        expected: &[
            ("Language Game (USA).rom", &["1G1R"]),
            ("Language Game (France) (Fr).rom", &["Trash"]),
        ],
        ..LANGUAGE
    },
    sort_1g1r_language_order_empty: SortCase {
        roms: &[
            "Language Game (USA).rom",
            "Language Game (Europe) (En,Fr).rom",
        ],
        settings: &[
            Setting::Bool("INFER_CLONES", true),
            Setting::Str("ELECTION_ORDER", "language|region"),
            Setting::List("LANGUAGES_ALL", &["Fr"]),
        ],
        args: &["--1g1r", "US", "EU"],
        expected: &[
            ("Language Game (USA).rom", &["1G1R"]),
            ("Language Game (Europe) (En,Fr).rom", &["Trash"]),
        ],
        ..LANGUAGE
    },
    sort_1g1r_language_unranked: SortCase {
        roms: &[
            "Language Game (USA).rom",
            "Language Game (Europe) (En,Fr).rom",
        ],
        settings: &[
            Setting::Bool("INFER_CLONES", true),
            Setting::List("LANGUAGES_ONE", &["Fr"]),
        ],
        args: &["--1g1r", "US", "EU"],
        expected: &[
            ("Language Game (USA).rom", &["1G1R"]),
            ("Language Game (Europe) (En,Fr).rom", &["Trash"]),
        ],
        ..LANGUAGE
    },
    sort_1g1r_language_then_region_tiebreak: SortCase {
        roms: &[
            "Language Game (France) (Fr).rom",
            "Language Game (Europe) (En,Fr).rom",
        ],
        settings: &[
            Setting::Bool("INFER_CLONES", true),
            Setting::Str("ELECTION_ORDER", "language|region"),
            Setting::List("LANGUAGES_ONE", &["Fr"]),
        ],
        args: &["--1g1r", "FR", "EU"],
        expected: &[
            ("Language Game (France) (Fr).rom", &["1G1R"]),
            ("Language Game (Europe) (En,Fr).rom", &["Trash"]),
        ],
        ..LANGUAGE
    },
    sort_1g1r_language_then_region_revisions: SortCase {
        roms: &[
            "Revision Game (USA) (En).rom",
            "Revision Game (USA) (Rev 1) (En).rom",
        ],
        settings: &[
            Setting::Bool("INFER_CLONES", true),
            Setting::Str("ELECTION_ORDER", "language|region"),
            Setting::Str("PREFER_VERSIONS", "new"),
            Setting::List("LANGUAGES_ONE", &["En"]),
        ],
        args: &["--1g1r", "US"],
        expected: &[
            ("Revision Game (USA) (En).rom", &["Trash"]),
            ("Revision Game (USA) (Rev 1) (En).rom", &["1G1R"]),
        ],
        ..LANGUAGE
    },
    // Annotations.
    sort_1g1r_annotation_over_name_tags: SortCase {
        // the annotations, verified in the game, say the unknown USA release
        // ships French and the European one only English: they win over the
        // name's tags, and the election follows the games and not their
        // names, the Theme Park case
        roms: &[
            "Language Game (USA).rom",
            "Language Game (Europe) (En,Fr).rom",
        ],
        annotations: &["Language Test System.json"],
        settings: &[
            Setting::Bool("INFER_CLONES", true),
            Setting::Str("ELECTION_ORDER", "language"),
            Setting::List("LANGUAGES_ONE", &["Fr"]),
        ],
        args: &["--1g1r", "US", "EU"],
        expected: &[
            ("Language Game (USA).rom", &["1G1R"]),
            ("Language Game (Europe) (En,Fr).rom", &["Trash"]),
        ],
        ..LANGUAGE
    },
    // Refresh rate, on a system the annotations mark with a video standard.
    sort_1g1r_refresh_rate_active: SortCase {
        // the 60 Hz release wins over the 50 Hz one, even though the 50 is a
        // later revision a PREFER_VERSIONS=new would otherwise favor
        roms: &[
            "Rate Game (Spain) (Rev 1) (Es).rom",
            "Rate Game (Spain) (Es).rom",
        ],
        annotations: &["Rate Test System.json"],
        settings: &[
            Setting::Bool("INFER_CLONES", true),
            Setting::Str("ELECTION_ORDER", "refresh_rate"),
        ],
        args: &["--1g1r", "ES"],
        expected: &[
            ("Rate Game (Spain) (Es).rom", &["1G1R"]),
            ("Rate Game (Spain) (Rev 1) (Es).rom", &["Trash"]),
        ],
        ..RATE
    },
    sort_1g1r_refresh_rate_inert_without_video_standard: SortCase {
        // same world, but the annotations set no video standard: the refresh
        // rate is inert, the criterion ranks nothing, and the plain
        // PREFER_VERSIONS=new default picks the later 50 Hz revision
        roms: &[
            "Rate Game (Spain) (Rev 1) (Es).rom",
            "Rate Game (Spain) (Es).rom",
        ],
        annotations: &["Rate Test System (No Standard).json"],
        settings: &[
            Setting::Bool("INFER_CLONES", true),
            Setting::Str("ELECTION_ORDER", "refresh_rate"),
        ],
        args: &["--1g1r", "ES"],
        expected: &[
            ("Rate Game (Spain) (Rev 1) (Es).rom", &["1G1R"]),
            ("Rate Game (Spain) (Es).rom", &["Trash"]),
        ],
        ..RATE
    },
    sort_1g1r_language_outranks_refresh_rate: SortCase {
        // a Spanish user at language|refresh_rate|region: the Spanish 50 Hz
        // release wins over the English 60 Hz one, language ranking first
        roms: &[
            "Rate Game (Spain) (Rev 1) (Es).rom",
            "Rate Game (USA) (En).rom",
            "Rate Game (USA) (Rev 1) (En).rom",
        ],
        annotations: &["Rate Test System.json"],
        settings: &[
            Setting::Bool("INFER_CLONES", true),
            Setting::Str("ELECTION_ORDER", "language|refresh_rate|region"),
            Setting::List("LANGUAGES_ONE", &["Es"]),
        ],
        args: &["--1g1r", "ES", "US"],
        expected: &[
            ("Rate Game (Spain) (Rev 1) (Es).rom", &["1G1R"]),
            ("Rate Game (USA) (En).rom", &["Trash"]),
            ("Rate Game (USA) (Rev 1) (En).rom", &["Trash"]),
        ],
        ..RATE
    },
    sort_1g1r_refresh_rate_outranks_region: SortCase {
        // refresh_rate|region: the 60 Hz USA release wins over the 50 Hz
        // Spanish one even though Spain is the first preferred region
        roms: &[
            "Rate Game (Spain) (Rev 1) (Es).rom",
            "Rate Game (USA) (En).rom",
        ],
        annotations: &["Rate Test System.json"],
        settings: &[
            Setting::Bool("INFER_CLONES", true),
            Setting::Str("ELECTION_ORDER", "refresh_rate|region"),
        ],
        args: &["--1g1r", "ES", "US"],
        expected: &[
            ("Rate Game (USA) (En).rom", &["1G1R"]),
            ("Rate Game (Spain) (Rev 1) (Es).rom", &["Trash"]),
        ],
        ..RATE
    },
    sort_1g1r_refresh_rate_pal60_beats_50: SortCase {
        // a selectable 50/60 PAL release outranks a plain 50 one: PAL60
        roms: &[
            "Select Game (Europe) (Rev 1) (En).rom",
            "Select Game (Europe) (En).rom",
        ],
        annotations: &["Rate Test System.json"],
        settings: &[
            Setting::Bool("INFER_CLONES", true),
            Setting::Str("ELECTION_ORDER", "refresh_rate"),
        ],
        args: &["--1g1r", "EU"],
        expected: &[
            ("Select Game (Europe) (En).rom", &["1G1R"]),
            ("Select Game (Europe) (Rev 1) (En).rom", &["Trash"]),
        ],
        ..RATE
    },
    sort_1g1r_refresh_rate_region_inference_beats_unknown: SortCase {
        // region inference in action: with no annotation on either, the
        // Japanese release infers 60 Hz and wins over the Asian one whose
        // regions say nothing of a rate; the Asian is imported first, so it
        // keeps the pick the moment inference ranks nothing
        roms: &[
            "Rate Game (Asia) (En).rom",
            "Rate Game (Japan) (Ja).rom",
        ],
        annotations: &["Rate Test System.json"],
        settings: &[
            Setting::Bool("INFER_CLONES", true),
            Setting::Str("ELECTION_ORDER", "refresh_rate"),
        ],
        args: &["--1g1r", "AS", "JP"],
        expected: &[
            ("Rate Game (Japan) (Ja).rom", &["1G1R"]),
            ("Rate Game (Asia) (En).rom", &["Trash"]),
        ],
        ..RATE
    },
    sort_1g1r_refresh_rate_annotation_corrects_region: SortCase {
        // the annotation is verified in the game and says the word against
        // its region: the Japanese revision annotated 50 Hz sinks below the
        // release its regions only infer 60 Hz for, as unknown outranks
        // known-absent in the languages
        roms: &[
            "Rate Game (Japan) (Rev 1) (Ja).rom",
            "Rate Game (Japan) (Ja).rom",
        ],
        annotations: &["Rate Test System.json"],
        settings: &[
            Setting::Bool("INFER_CLONES", true),
            Setting::Str("ELECTION_ORDER", "refresh_rate"),
        ],
        args: &["--1g1r", "JP"],
        expected: &[
            ("Rate Game (Japan) (Ja).rom", &["1G1R"]),
            ("Rate Game (Japan) (Rev 1) (Ja).rom", &["Trash"]),
        ],
        ..RATE
    },
}
