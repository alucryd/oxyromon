use super::plan::{PurgePlan, Reason, plan};
use super::*;

const SELECTION: Selection = Selection {
    missing: true,
    orphan: true,
    trash: true,
    foreign: true,
};

/// A library with a file to purge for each reason but the update partitions:
/// one missing, one orphan, one trashed and one it does not know.
async fn library() -> TestEnv {
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let names = [
        "Test Game (Asia).rom",
        "Test Game (Japan).rom",
        "Test Game (USA, Europe).rom",
    ];
    for name in names {
        let path = env.fixture(name).await;
        env.import_roms(&[&path]).await;
    }
    let system = env.system().await;
    let directory = env.system_directory(&system).await;
    std::fs::remove_file(directory.join(names[0])).unwrap();
    for rom in env.roms_with_romfiles(&system).await {
        if rom.name == names[1] {
            update_rom_romfile(&mut env.connection, rom.id, None).await;
        }
    }
    let copy = env.fixture(names[2]).await;
    env.run(&["import-roms", "--trash", copy.to_str().unwrap()])
        .await
        .unwrap();
    std::fs::write(env.rom_directory.join("save.sav"), "a save").unwrap();
    env
}

async fn review(env: &mut TestEnv) -> PurgePlan {
    plan(&mut env.connection, &env.progress_bar, SELECTION)
        .await
        .unwrap()
}

async fn apply(env: &mut TestEnv, plan: &PurgePlan) -> Result<()> {
    let reviewed = format!("--reviewed={}", plan.fingerprint);
    env.run(&["purge-roms", "-m", "-o", "-t", "-f", "-y", &reviewed])
        .await
}

fn paths(plan: &PurgePlan, reason: Reason) -> Vec<PathBuf> {
    let candidates = plan.candidates.iter();
    candidates
        .filter(|candidate| candidate.reason == reason)
        .map(|candidate| PathBuf::from(&candidate.path))
        .collect()
}

/// The plan lists every file and record that goes, and nothing else goes.
#[tokio::test]
async fn test_mixed_selection() {
    // given
    let mut env = library().await;

    // when
    let plan = review(&mut env).await;

    // then it lists them, and only looking changes nothing
    let reasons = [
        Reason::Missing,
        Reason::Orphan,
        Reason::Trashed,
        Reason::Foreign,
    ];
    for reason in reasons {
        assert_eq!(paths(&plan, reason).len(), 1, "{reason:?}: {plan:?}");
    }
    assert_eq!(plan.candidates.len(), 4);
    assert_eq!(review(&mut env).await.fingerprint, plan.fingerprint);
    let root = env.rom_directory.display().to_string();
    for candidate in &plan.candidates {
        assert_eq!(candidate.root, root);
        let is_missing = candidate.reason == Reason::Missing;
        assert_eq!(Path::new(&candidate.path).is_file(), !is_missing);
        assert_eq!(candidate.size > 0, !is_missing);
    }

    // when
    apply(&mut env, &plan).await.unwrap();

    // then
    for candidate in &plan.candidates {
        assert!(!Path::new(&candidate.path).exists());
    }
    let kept = env.single_romfile().await;
    assert!(env.romfile_path(&kept).is_file());
    assert!(review(&mut env).await.candidates.is_empty());
}

/// A file added, changed or used since the review stops the whole purge.
#[tokio::test]
async fn test_stale_plan() {
    let mut env = library().await;
    let save = env.rom_directory.join("save.sav");
    let rows = env.romfiles().await.len();

    // a new file
    let plan = review(&mut env).await;
    let added = env.rom_directory.join("new.sav");
    std::fs::write(&added, "another").unwrap();
    let error = apply(&mut env, &plan).await.unwrap_err();
    assert!(error.to_string().contains("Nothing was purged"), "{error}");
    std::fs::remove_file(&added).unwrap();

    // a changed one
    let plan = review(&mut env).await;
    std::fs::write(&save, "played since").unwrap();
    apply(&mut env, &plan).await.unwrap_err();

    // an orphan its game took back
    let plan = review(&mut env).await;
    let orphan = find_orphan_romfiles(&mut env.connection).await.remove(0);
    let roms = find_roms(&mut env.connection).await;
    let rom = roms
        .iter()
        .find(|rom| orphan.path.ends_with(&rom.name))
        .unwrap();
    update_rom_romfile(&mut env.connection, rom.id, Some(orphan.id)).await;
    apply(&mut env, &plan).await.unwrap_err();

    assert!(save.is_file());
    assert!(env.romfile_path(&orphan).is_file());
    assert_eq!(env.romfiles().await.len(), rows);
}

/// A row whose file can't be looked for is neither reviewed nor forgotten: the
/// file may well be there.
#[cfg(unix)]
#[tokio::test]
async fn test_unreadable_directory_is_not_missing() {
    use std::os::unix::fs::PermissionsExt;
    let mut env = library().await;
    let system = env.system().await;
    let directory = env.system_directory(&system).await;
    let rows = env.romfiles().await.len();
    let plan = review(&mut env).await;
    let mut gone = find_missing_romfiles(&mut env.connection, &env.progress_bar)
        .await
        .unwrap();
    let (romfile, missing) = gone.remove(0);
    let id = Some(romfile.id);
    let reviewed = plan.reviewed();
    assert!(reviewed.allows(id, &missing));
    std::fs::set_permissions(&directory, PermissionsExt::from_mode(0o000)).unwrap();
    // root reads it all the same
    if std::fs::read_dir(&directory).is_ok() {
        return;
    }

    let is_allowed = reviewed.allows(id, &missing);
    let found = find_missing_romfiles(&mut env.connection, &env.progress_bar).await;
    let mut purge = Purge::new(true, Some(reviewed));
    let purged = purge_missing_romfiles(&mut env.connection, &env.progress_bar, &mut purge).await;
    std::fs::set_permissions(&directory, PermissionsExt::from_mode(0o755)).unwrap();

    assert!(!is_allowed);
    assert!(found.unwrap().is_empty());
    purged.unwrap();
    assert_eq!(env.romfiles().await.len(), rows);
}

/// A review is of a row and its file: another row of the same path is not in it.
#[tokio::test]
async fn test_another_row_of_the_same_path() {
    let mut env = library().await;
    let plan = review(&mut env).await;
    let orphan = find_orphan_romfiles(&mut env.connection).await.remove(0);
    let path = env.romfile_path(&orphan);
    let reviewed = plan.reviewed();

    assert!(reviewed.allows(Some(orphan.id), &path));
    assert!(!reviewed.allows(Some(orphan.id + 1000), &path));
    assert!(!reviewed.allows(None, &path));
}

/// Two names that aren't UTF-8 don't read alike.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn test_names_that_are_not_utf8() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    let mut env = library().await;
    for name in [b"a\xfe.sav", b"a\xff.sav"] {
        let path = env.rom_directory.join(OsStr::from_bytes(name));
        std::fs::write(path, "a save").unwrap();
    }

    let plan = review(&mut env).await;

    let names = paths(&plan, Reason::Foreign);
    assert_eq!(names.iter().collect::<HashSet<_>>().len(), 3, "{names:?}");
    apply(&mut env, &plan).await.unwrap();
    assert!(review(&mut env).await.candidates.is_empty());
}

/// A file merely named as an update partition store is not one.
#[tokio::test]
async fn test_file_named_as_the_update_store() {
    let mut env = library().await;
    let file = env.rom_directory.join(STORE_DIR);
    std::fs::write(&file, "not a store").unwrap();

    let plan = review(&mut env).await;

    assert!(paths(&plan, Reason::UpdatePartition).is_empty());
    assert!(paths(&plan, Reason::Foreign).contains(&file));
}

/// A file that changes once the purge has begun is kept, and only it.
#[tokio::test]
async fn test_changed_during_purge() {
    let mut env = library().await;
    let plan = review(&mut env).await;
    let save = env.rom_directory.join("save.sav");
    let reviewed = plan.reviewed();
    std::fs::write(&save, "played since").unwrap();
    let mut purge = Purge::new(true, Some(reviewed));

    purge_foreign_romfiles(&mut env.connection, &env.progress_bar, &mut purge)
        .await
        .unwrap();

    assert!(save.is_file());
}

/// A file that can't be deleted doesn't keep the others, and is named.
#[cfg(unix)]
#[tokio::test]
async fn test_partial_failure() {
    use std::os::unix::fs::PermissionsExt;
    let mut env = library().await;
    let locked = env.rom_directory.join("locked");
    std::fs::create_dir(&locked).unwrap();
    let stuck = locked.join("stuck.sav");
    std::fs::write(&stuck, "a save").unwrap();
    std::fs::set_permissions(&locked, PermissionsExt::from_mode(0o555)).unwrap();
    // root deletes it all the same
    if std::fs::write(locked.join("probe"), "").is_ok() {
        return;
    }
    let plan = review(&mut env).await;

    let error = apply(&mut env, &plan).await.unwrap_err().to_string();

    assert!(error.contains("1 file(s) could not be deleted"), "{error}");
    assert!(error.contains("stuck.sav"), "{error}");
    let left = review(&mut env).await;
    assert_eq!(paths(&left, Reason::Foreign), [stuck]);
    assert_eq!(left.candidates.len(), 1);
    std::fs::set_permissions(&locked, PermissionsExt::from_mode(0o755)).unwrap();
}

/// The update partitions only the WUAs purged use are in the plan with them.
#[tokio::test]
async fn test_update_partitions_of_a_trashed_wua() {
    let mut env = TestEnv::with_dat("Test System (20261025) (WUD).dat").await;
    let system = env.system().await;
    let directory = env.system_directory(&system).await;
    std::fs::create_dir_all(&directory).unwrap();
    let wua = directory.join("Test Game (USA).wua");
    let store = directory.join(STORE_DIR);
    let keys = wux_rs::load_keys(&env.fixture_source("Test Game (USA).keys.txt")).unwrap();
    wux_rs::to_wua(
        &[&env.fixture_source("Test Game (USA).wux")],
        &wua,
        &keys,
        Some(&store),
        &mut |_| {},
    )
    .unwrap();
    env.import_roms(&[&wua]).await;
    assert!(
        review(&mut env).await.candidates.is_empty(),
        "a game uses it all"
    );
    for rom in env.roms_with_romfiles(&system).await {
        update_rom_romfile(&mut env.connection, rom.id, None).await;
    }

    let plan = review(&mut env).await;
    assert_eq!(paths(&plan, Reason::Orphan), std::slice::from_ref(&wua));
    let partitions = paths(&plan, Reason::UpdatePartition);
    assert!(!partitions.is_empty());

    apply(&mut env, &plan).await.unwrap();
    assert!(!wua.exists() && !store.exists());
}

/// A store that goes with its last game is in the plan, and one that is not
/// in it stays.
#[tokio::test]
async fn test_store_of_the_last_game() {
    // given a store with one game, and a file oxyromon doesn't know using it
    let mut env = TestEnv::with_dat("Test System (20261114) (Game Boy).dat").await;
    let romfile_path = env.fixture("Test Game (USA, Europe).gb.7z").await;
    env.import_roms(&[&romfile_path]).await;
    let system = env.system().await;
    let directory = env.system_directory(&system).await;
    let store = directory.join(ore_rs::STORE_DIR);
    set_bool(&mut env.connection, "ORE_STORE", true, Some(system.id)).await;
    env.run(&["convert-roms", "-f", "ORE", "-a"]).await.unwrap();
    let game = directory.join("Test Game (USA, Europe).ore");
    let copy = directory.join("copy.ore");
    std::fs::copy(&game, &copy).unwrap();
    std::fs::remove_file(&game).unwrap();
    let missing = Selection {
        missing: true,
        orphan: false,
        trash: false,
        foreign: false,
    };

    // when only the game goes, the copy keeps the store
    let used = plan(&mut env.connection, &env.progress_bar, missing)
        .await
        .unwrap();
    assert!(paths(&used, Reason::Store).is_empty());

    // as does a folder that can't be read, which may hold another game
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let folder = directory.join("unreadable");
        std::fs::create_dir(&folder).unwrap();
        let set_mode = |mode| {
            let permissions = std::fs::Permissions::from_mode(mode);
            std::fs::set_permissions(&folder, permissions).unwrap();
        };
        set_mode(0o000);
        let is_unreadable = std::fs::read_dir(&folder).is_err();
        let last = review(&mut env).await;
        set_mode(0o755);
        // root reads it all the same
        assert_eq!(paths(&last, Reason::Store).is_empty(), is_unreadable);
        std::fs::remove_dir(&folder).unwrap();
    }

    // when both go, so does the store
    let last = review(&mut env).await;
    assert_eq!(paths(&last, Reason::Store), std::slice::from_ref(&store));
    let candidate = last.candidates.iter().find(|c| c.reason == Reason::Store);
    assert_eq!(
        candidate.unwrap().size as u64,
        ore_rs::store_size(&store).unwrap()
    );

    // the copy gone since the review of the first plan, the store stays
    let purge = Purge::new(true, Some(used.reviewed()));
    let aside = env.tmp_directory.join("copy.ore");
    std::fs::rename(&copy, &aside).unwrap();
    let stores = HashSet::from([store.clone()]);
    recount_stores(&env.progress_bar, &purge, stores)
        .await
        .unwrap();
    assert!(store.is_dir());
    std::fs::rename(&aside, &copy).unwrap();

    // nor does one that another run deleted fail the purge
    let purge = Purge::new(true, Some(review(&mut env).await.reviewed()));
    let stores = HashSet::from([directory.join("gone").join(ore_rs::STORE_DIR)]);
    recount_stores(&env.progress_bar, &purge, stores)
        .await
        .unwrap();

    let last = review(&mut env).await;
    apply(&mut env, &last).await.unwrap();
    assert!(!store.exists() && !copy.exists());
    assert!(env.romfiles().await.is_empty());
}
