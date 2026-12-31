use super::custom_system::*;
use super::outcome::Outcome;
use super::*;
use crate::test_support::TestEnv;
use nsz_rs::format::nacp::{Board, Language};
use test_support::switch::{ADD_ON_CONTENT, APPLICATION, PATCH, Title, nsp};

const BASE: u64 = 0x0100_0000_0001_0000;
const NAMES: &[(Language, &str)] = &[(Language::BritishEnglish, "Test Game: Colour")];
const DLC: &str = "dump [0100000000011001] (USA) (DLC)";
const LANGUAGES: &[Language] = &[Language::BritishEnglish, Language::French];

fn title(title_type: u8, version: u32) -> Title<'static> {
    Title {
        title_id: match title_type {
            APPLICATION => BASE,
            PATCH => BASE | 0x800,
            _ => BASE + 0x1001,
        },
        application_id: BASE,
        version,
        title_type,
        nacp: match title_type {
            ADD_ON_CONTENT => None,
            _ if version == 0 => Some((NAMES, "1.0.0")),
            _ => Some((NAMES, "1.0.2")),
        },
        languages: LANGUAGES,
        rated: &[Board::Cero],
    }
}

fn write_title(env: &TestEnv, name: &str, title_type: u8, version: u32) -> PathBuf {
    write(env, (name, &nsp(&title(title_type, version))))
}

/// The names `create-dats` gives the game, update and DLC in one folder.
async fn dat_names(env: &mut TestEnv) -> Vec<String> {
    let folder = env.tmp_directory.join("Reference");
    std::fs::create_dir(&folder).unwrap();
    for (name, title_type, version) in [
        ("game (USA).nsp", APPLICATION, 0),
        ("update.nsp", PATCH, 0x20000),
        ("dlc.nsp", ADD_ON_CONTENT, 0x10000),
    ] {
        let path = write_title(env, name, title_type, version);
        std::fs::rename(path, folder.join(name)).unwrap();
    }
    let dats = env.tmp_directory.join("DAT");
    crate::create_dats::create_dat(
        &mut env.connection,
        &env.progress_bar,
        &folder,
        Some(&dats),
        None,
        None,
        Some(&"1".to_owned()),
        None,
        None,
        || Ok(test_support::switch::keys()),
    )
    .await
    .unwrap();
    let mut names = vec![];
    for suffix in ["", " (Updates)", " (DLC)"] {
        let dat = std::fs::read_to_string(dats.join(format!("Reference{suffix} (1).dat"))).unwrap();
        let name = dat.split("<game name=\"").nth(1).unwrap();
        names.push(name.split('"').next().unwrap().to_owned());
    }
    std::fs::remove_dir_all(folder).unwrap();
    names
}

/// Each file, given alone, is named as `create-dats` names it beside its game,
/// and goes in the system for its kind, which the first one creates.
#[tokio::test]
async fn test_one_at_a_time() {
    let mut env = custom_library().await;
    let names = dat_names(&mut env).await;
    assert_eq!(
        names[2],
        "Test Game - Colour [0100000000011001] (USA) (En,Fr) (DLC)"
    );

    for (name, title_type, version, system, game) in [
        ("game (USA).nsp", APPLICATION, 0, "System", &names[0]),
        ("up.nsp", PATCH, 0x20000, "System (Updates)", &names[1]),
        (
            "dlc.nsp",
            ADD_ON_CONTENT,
            0x10000,
            "System (DLC)",
            &names[2],
        ),
    ] {
        let path = write_title(&env, name, title_type, version);
        let summary = import_with(&mut env, &["-s", "System"], &path).await;
        assert_eq!(
            summary.message(),
            format!("Added \"{game}\" as a new game.")
        );
        assert!(games_of(&mut env, system).await.contains(game));
        let system = find_system_by_name(&mut env.connection, system)
            .await
            .unwrap();
        assert!(get_bool(&mut env.connection, CUSTOM_SYSTEM, Some(system.id)).await);
    }

    // a newer update goes beside the first, whichever system is searched, and
    // one known already is found there
    let path = write_title(&env, "newer.nsp", PATCH, 0x30000);
    let summary = import_with(&mut env, &["-s", "System (Updates)"], &path).await;
    // the same display version, so the same name: it is named after its file
    assert_eq!(summary.message(), "Added \"newer\" as a new game.");
    let path = write_title(&env, "copy.nsp", PATCH, 0x30000);
    let summary = import_with(&mut env, &["-s", "System"], &path).await;
    assert_eq!(summary.inputs[0].outcome, Outcome::Present);
    assert_eq!(games_of(&mut env, "System (Updates)").await.len(), 2);
}

/// A folder with an update read before its game names it after the game all the
/// same.
#[tokio::test]
async fn test_folder() {
    let mut env = custom_library().await;
    let names = dat_names(&mut env).await;
    let folder = env.tmp_directory.join("folder");
    std::fs::create_dir(&folder).unwrap();
    for (name, title_type, version) in [
        ("a dlc.nsp", ADD_ON_CONTENT, 0x10000),
        ("game (USA).nsp", APPLICATION, 0),
    ] {
        let path = write_title(&env, name, title_type, version);
        std::fs::rename(path, folder.join(name)).unwrap();
    }

    import_with(&mut env, &["-s", "System"], &folder).await;

    assert!(games_of(&mut env, "System").await.contains(&names[0]));
    assert_eq!(games_of(&mut env, "System (DLC)").await, [names[2].clone()]);
}

/// A game whose title another one has takes its file's name, and its DLC is
/// named after it, in the same import or later.
#[tokio::test]
async fn test_title_taken() {
    for together in [true, false] {
        let mut env = custom_library().await;
        let names = dat_names(&mut env).await;
        env.import_games_dat("System", "2", &[(&names[0], &[("other.rom", b"o")])])
            .await;
        let folder = env.tmp_directory.join("folder");
        std::fs::create_dir(&folder).unwrap();
        let path = write_title(&env, "dump (USA).nsp", APPLICATION, 0);
        std::fs::rename(path, folder.join("dump (USA).nsp")).unwrap();
        if !together {
            import_with(&mut env, &["-s", "System"], &folder).await;
        }
        let path = write_title(&env, "a dlc.nsp", ADD_ON_CONTENT, 0x10000);
        std::fs::rename(path, folder.join("a dlc.nsp")).unwrap();

        import_with(&mut env, &["-s", "System"], &folder).await;

        let games = games_of(&mut env, "System").await;
        assert!(games.contains(&"dump (USA)".to_owned()), "{games:?}");
        assert_eq!(
            games_of(&mut env, "System (DLC)").await,
            [DLC],
            "together: {together}"
        );
    }
}

/// A title that belongs in a system that wasn't searched, or isn't custom, is
/// refused, naming the system.
#[tokio::test]
async fn test_wrong_system() {
    let mut env = custom_library().await;
    env.import_games_dat("System (DLC)", "1", &[("Other", &[("other.rom", b"o")])])
        .await;
    let path = write_title(&env, "update.nsp", PATCH, 0x20000);
    import_with(&mut env, &["-s", "System"], &path).await;

    for (title_type, version, system, reason) in [
        (
            APPLICATION,
            0,
            "System (Updates)",
            "it belongs in \"System\", which was not searched",
        ),
        (
            ADD_ON_CONTENT,
            0x10000,
            "System",
            "it belongs in \"System (DLC)\", which is not a custom system",
        ),
    ] {
        let path = write_title(&env, "file.nsp", title_type, version);
        let summary = import_with(&mut env, &["-s", system], &path).await;
        assert_eq!(summary.inputs[0].reason.as_deref(), Some(reason));
        assert!(path.exists());
    }
}
