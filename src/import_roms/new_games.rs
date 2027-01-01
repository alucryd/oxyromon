//! Adds the files that nothing matches to the custom systems searched, as new
//! games, listed as `create-dats` would.

use super::outcome::{note_new_game, note_not_added};
use super::*;
use crate::create_dats::{
    FileGame, SWITCH_SUFFIXES, SwitchBaseName, file_game_xml, parse_switch_base_name,
    switch_base_names, switch_game_xml, switch_list, title_game_xml,
};
use crate::import_dats::create_or_update_games;
use nsz_rs::describe::{Kind, Title};
use nsz_rs::keys::Keys;
use tempfile::TempDir;

/// What nothing matches of a path given to the import.
pub(super) struct Unknown {
    /// Files and NUS titles' folders.
    pub paths: Vec<PathBuf>,
    /// The archive they were extracted from, and the folder they are in, kept
    /// alive with the temporary one.
    pub extracted: Option<(PathBuf, PathBuf, TempDir)>,
}

/// Formats `import-roms` looks into, whose files `create-dats` lists as they
/// are: a game made of one would match nothing.
const CONTAINERS: &[&str] = &[
    CHD_EXTENSION,
    CIA_EXTENSION,
    CSO_EXTENSION,
    ORE_EXTENSION,
    RVZ_EXTENSION,
    ZSO_EXTENSION,
];

/// The systems of a search that adds the files it does not know: all those
/// searched, when each is custom. One that isn't may just lack the DAT that
/// knows the file.
pub(super) async fn custom_systems(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    systems: &[Option<System>],
) -> Vec<System> {
    let mut custom = vec![];
    for system in systems.iter().flatten() {
        if get_bool(connection, CUSTOM_SYSTEM, Some(system.id)).await {
            custom.push(system.clone());
        }
    }
    if !custom.is_empty() && custom.len() < systems.len() {
        print_info(
            progress_bar,
            "Some of these systems are not custom, unknown files are not added",
        );
        custom.clear();
    }
    custom
}

/// Adds what `unknown` holds to `systems`, and gives the systems and games it
/// belongs to. What can't be added is reported and left where it is.
pub(super) async fn add_games(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    systems: &[System],
    unknown: Vec<Unknown>,
    options: PathOptions,
    load_switch_keys: fn() -> nsz_rs::Result<Keys>,
) -> (HashSet<i64>, HashSet<i64>) {
    let mut system_ids = HashSet::new();
    let mut game_ids = HashSet::new();
    print_header(progress_bar, "Adding new games");

    // all are read first: an update given before its game is named after it
    let mut games = vec![];
    let mut switch_keys = None;
    for path in unknown.iter().flat_map(|unknown| &unknown.paths) {
        match list_game(
            connection,
            progress_bar,
            path,
            options.as_is,
            &mut switch_keys,
            load_switch_keys,
        )
        .await
        {
            Ok(Ok(game)) => games.push((path, game)),
            Ok(Err(reason)) => refuse(connection, progress_bar, path, reason).await,
            Err(error) => {
                print_error(progress_bar, &format!("{error:#}"));
                refuse(connection, progress_bar, path, "it could not be read").await;
            }
        }
    }
    // and added after it, which may have to take another name
    games.sort_by_key(|(_, game)| match game {
        FileGame::Switch(game) => game.title.as_ref().map_or(0, switch_list) > 0,
        FileGame::Game(_) => false,
    });
    let mut names = switch_base_names(games.iter().filter_map(|(_, game)| match game {
        FileGame::Switch(game) => Some(game),
        FileGame::Game(_) => None,
    }));

    for (path, game) in games {
        match add_game(
            connection,
            progress_bar,
            systems,
            path,
            game,
            &mut names,
            options,
        )
        .await
        {
            Ok(Ok((new_system_ids, new_game_ids))) => {
                system_ids.extend(new_system_ids);
                game_ids.extend(new_game_ids);
            }
            Ok(Err(reason)) => refuse(connection, progress_bar, path, &reason).await,
            Err(error) => {
                print_error(progress_bar, &format!("{error:#}"));
                finish_input(connection, path, &Err::<(), _>(error)).await;
            }
        }
    }

    for (archive, folder, _) in unknown
        .iter()
        .filter_map(|unknown| unknown.extracted.as_ref())
    {
        gather_extracted(archive, folder);
    }
    print_separator(progress_bar);
    (system_ids, game_ids)
}

/// Reports that the file at `path` is not added.
async fn refuse(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    path: &Path,
    reason: &str,
) {
    print_warning(
        progress_bar,
        &format!(
            "\"{}\" is not added as a new game: {reason}",
            path.file_name().unwrap_or_default().to_string_lossy()
        ),
    );
    note_failure(reason);
    finish_input(connection, path, &Ok(())).await;
}

/// The file or NUS title's folder at `path` as `create-dats` lists it, or why
/// it can't be a game.
async fn list_game(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    path: &Path,
    as_is: bool,
    switch_keys: &mut Option<Option<Keys>>,
    load_switch_keys: fn() -> nsz_rs::Result<Keys>,
) -> Result<Result<FileGame, &'static str>> {
    let game = if path.is_dir() {
        if wux_rs::tmd_path(path).is_none() {
            return Ok(Err("a folder is only added when it holds a Wii U title"));
        }
        title_game_xml(progress_bar, path)?.map(FileGame::Game)
    } else {
        let (_, extension) = romfile_format(path).await?;
        let extension = extension.as_str();
        if !as_is && (ARCHIVE_EXTENSIONS.contains(&extension) || CONTAINERS.contains(&extension)) {
            return Ok(Err(
                "only what it holds can be added as a new game, extract it first",
            ));
        }
        file_game_xml(
            connection,
            progress_bar,
            path,
            switch_keys,
            load_switch_keys,
            &[],
        )
        .await?
    };
    Ok(game.ok_or("its name is not valid UTF-8"))
}

/// The system a new game goes in.
enum Place {
    System(System),
    /// The `(Updates)` or `(DLC)` system of this one, yet to be created.
    New(System, &'static str),
}

/// Where a file goes among the custom `systems` searched, `title` being what a
/// Switch one holds: an update or DLC goes in a system of its own. An error
/// tells why none fits.
async fn place(
    connection: &mut SqliteConnection,
    systems: &[System],
    title: Option<&Title>,
) -> Result<Place, String> {
    let bases: HashSet<&str> = systems
        .iter()
        .map(|system| base_name(&system.name))
        .collect();
    let Some(base) = bases.iter().next().filter(|_| bases.len() == 1) else {
        return Err("several custom systems were searched, choose the one to add it to".to_owned());
    };
    let suffix = SWITCH_SUFFIXES[title.map_or(0, switch_list)];
    let name = format!("{base}{suffix}");
    let find = |name: &str| systems.iter().find(|system| system.name == name).cloned();
    if let Some(system) = find(&name) {
        return Ok(Place::System(system));
    }
    match (title, find(base), systems) {
        // nothing tells what the file is: it goes where it is asked to
        (None, _, [system]) => Ok(Place::System(system.clone())),
        (Some(_), Some(base), _) => match find_system_by_name(connection, &name).await {
            None => Ok(Place::New(base, suffix)),
            Some(system) if get_bool(connection, CUSTOM_SYSTEM, Some(system.id)).await => {
                Ok(Place::System(system))
            }
            Some(_) => Err(format!(
                "it belongs in \"{name}\", which is not a custom system"
            )),
        },
        _ => Err(format!("it belongs in \"{name}\", which was not searched")),
    }
}

/// The name of the system that `name` holds the updates or DLC of, or `name`.
fn base_name(name: &str) -> &str {
    SWITCH_SUFFIXES[1..]
        .iter()
        .find_map(|suffix| name.strip_suffix(suffix))
        .unwrap_or(name)
}

/// The name the library has for the game an update or DLC is for.
async fn find_base_game_name(
    connection: &mut SqliteConnection,
    system: &System,
    application_id: u64,
) -> Option<SwitchBaseName> {
    let base = find_system_by_name(connection, base_name(&system.name)).await?;
    let serial = format!("{application_id:016X}");
    find_games_by_system_id(connection, base.id)
        .await
        .iter()
        .find(|game| game.serials.0.contains(&serial))
        .map(|game| parse_switch_base_name(&game.name))
}

/// Adds `game`, the file or folder at `path`, and imports it. The game goes
/// again when its file can't be stored. An inner error tells why it was not
/// added at all.
#[allow(clippy::too_many_arguments)]
async fn add_game(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    systems: &[System],
    path: &Path,
    game: FileGame,
    names: &mut HashMap<u64, SwitchBaseName>,
    options: PathOptions,
) -> Result<Result<(HashSet<i64>, HashSet<i64>), String>> {
    // given twice, and already moved
    if !path.exists() {
        return Ok(Ok(Default::default()));
    }
    let title = match &game {
        FileGame::Switch(game) => game.title.as_ref(),
        FileGame::Game(_) => None,
    };
    let place = match place(connection, systems, title).await {
        Ok(place) => place,
        Err(reason) => return Ok(Err(reason)),
    };
    let base_game = title
        .filter(|title| title.kind != Kind::Application)
        .map(|title| title.application_id);
    let mut game = match game {
        FileGame::Game(game) => game,
        FileGame::Switch(game) => {
            let (Place::System(system) | Place::New(system, _)) = &place;
            if let Some(id) = base_game
                && let Some(name) = find_base_game_name(connection, system, id).await
            {
                names.insert(id, name);
            }
            switch_game_xml(game, names).0
        }
    };

    // committed before the file is read again, which can take minutes: nothing
    // else could write meanwhile
    let mut transaction = begin_immediate_transaction(connection).await;
    let (system, is_new_system) = match place {
        Place::System(system) => (system, false),
        Place::New(base, suffix) => {
            let system = create_subsystem(&mut transaction, &base, suffix).await;
            (system, true)
        }
    };
    let is_known = has_roms(&mut transaction, &system, &game).await;
    if !is_known {
        if has_game(&mut transaction, &system, &game.name).await {
            // a folder's name has no extension to leave out
            let stem = match path.is_dir() {
                true => path.file_name(),
                false => path.file_stem(),
            };
            let stem = stem.unwrap_or_default().to_string_lossy();
            if has_game(&mut transaction, &system, &stem).await {
                return Ok(Err(format!(
                    "\"{}\" already names another game of the system",
                    game.name
                )));
            }
            print_warning(
                progress_bar,
                &format!("\"{}\" is taken, it is named after its file", game.name),
            );
            // its serial still tells later updates and DLC what they are for
            game.name = stem.into_owned();
        }
        print_action(
            progress_bar,
            &format!("Adding \"{}\" to \"{}\"", game.name, system.name),
        );
        create_or_update_games(
            &mut transaction,
            std::slice::from_ref(&game),
            system.id,
            false,
            progress_bar,
            &mut vec![],
            true,
        )
        .await?;
    }
    commit_transaction(transaction).await;

    let ids = import_into(connection, progress_bar, &system, path, options).await;
    if !is_known {
        let game_id = match find_game_by_name_and_system_id(connection, &game.name, system.id).await
        {
            Some(game) => game.id,
            None => bail!("\"{}\" was deleted while it was imported", game.name),
        };
        let roms = find_roms_by_game_id_no_parents(connection, game_id).await;
        if roms.iter().any(|rom| rom.romfile_id.is_some()) {
            note_new_game(game_id);
        } else {
            note_not_added();
            let mut transaction = begin_immediate_transaction(connection).await;
            match is_new_system {
                true => delete_system_by_id(&mut transaction, system.id).await,
                false => {
                    delete_game_by_name_and_system_id(&mut transaction, &game.name, system.id).await
                }
            }
            commit_transaction(transaction).await;
        }
    }
    let ids = ids?;
    finish_input(connection, path, &Ok(())).await;
    Ok(Ok(ids))
}

/// Imports the file or NUS title's folder at `path`, which `system` has a game
/// for now.
async fn import_into(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &System,
    path: &Path,
    options: PathOptions,
) -> Result<(HashSet<i64>, HashSet<i64>)> {
    if path.is_dir() {
        let ids = import_nus(
            connection,
            progress_bar,
            &Some(system),
            &path,
            options.unattended_mode,
        )
        .await?;
        return Ok(ids.map_or_else(Default::default, |[system_id, game_id]| {
            (HashSet::from([system_id]), HashSet::from([game_id]))
        }));
    }
    // these are listed as what they hold, even with --as-is
    let is_listed_inside = [
        NSZ_EXTENSION,
        PSV_EXTENSION,
        VCI_EXTENSION,
        WUA_EXTENSION,
        WUX_EXTENSION,
    ]
    .iter()
    .any(|extension| has_extension(path, extension));
    let header = find_header_by_system_id(connection, system.id).await;
    import_rom_with_options(
        connection,
        progress_bar,
        &Some(system),
        &header,
        &path,
        false,
        false,
        options.force,
        options.unattended_mode,
        options.as_is && !is_listed_inside,
        None,
        false,
        None,
    )
    .await
}

/// The custom system for the updates or DLC, as `suffix` says, of `base`.
async fn create_subsystem(
    connection: &mut SqliteConnection,
    base: &System,
    suffix: &str,
) -> System {
    let system_xml = SystemXml {
        name: format!("{}{suffix}", base.name),
        description: format!("{}{suffix}", base.description),
        version: base.version.clone(),
        url: base.url.clone(),
        ..Default::default()
    };
    let custom_name = base
        .custom_name
        .as_ref()
        .map(|name| format!("{name}{suffix}"));
    let id =
        create_system_from_xml(connection, &system_xml, custom_name.as_ref(), None, false).await;
    set_bool(connection, CUSTOM_SYSTEM, true, Some(id)).await;
    find_system_by_id(connection, id).await
}

/// Whether `system` lists all the ROMs of `game`, as when two copies of a new
/// file are given.
async fn has_roms(connection: &mut SqliteConnection, system: &System, game: &GameXml) -> bool {
    for rom in &game.roms {
        let (size, sha1) = (rom.size as u64, rom.sha1.as_deref().unwrap_or_default());
        let id = Some(system.id);
        if count_roms_with_romfile_by_size_and_sha1(connection, size, sha1, id).await == 0
            && find_roms_without_romfile_by_size_and_sha1(connection, size, sha1, id, &[], None)
                .await
                .is_empty()
        {
            return false;
        }
    }
    true
}

async fn has_game(connection: &mut SqliteConnection, system: &System, name: &str) -> bool {
    find_game_by_name_and_system_id(connection, name, system.id)
        .await
        .is_some()
}
