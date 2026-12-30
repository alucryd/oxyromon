use super::common::{CommonRomfile, FromPath, to_hex};
use super::crc32::Crc32;
use super::mimetype::{
    IMG_EXTENSION, ISO_EXTENSION, NSP_EXTENSION, NSZ_EXTENSION, NUP_EXTENSION, PSV_EXTENSION,
    VCI_EXTENSION, WUA_EXTENSION, WUX_EXTENSION, XCI_EXTENSION, has_extension,
};
use super::model::*;
use super::nsz::{AsNsz, ToNsp, load_keys};
use super::nup;
use super::progress::*;
use super::psv;
use super::util::*;
use anyhow::{Context, Result};
use clap::value_parser;
use clap::{Arg, ArgMatches, Command};
use indicatif::ProgressBar;
use jiff::ZonedDateTime;
use md5::Md5;
use nsz_rs::describe::{Kind, Title, describe};
use nsz_rs::format::nacp::{Board, Language};
use nsz_rs::keys::Keys;
use quick_xml::se;
use serde::Serialize;
use sha1::{Digest, Sha1};
use shiratsu_naming::naming::TokenizedName;
use shiratsu_naming::naming::nointro::{NoIntroName, NoIntroToken};
use sqlx::sqlite::SqliteConnection;
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::path::PathBuf;
use std::str;
use tokio::io::AsyncWriteExt;
use walkdir::WalkDir;

pub const DOCTYPE: &[&str] = &[
    "<?xml version=\"1.0\"?>\n",
    "<!DOCTYPE datafile PUBLIC \"-//Logiqx//DTD ROM Management Datafile//EN\" \"http://www.logiqx.com/Dats/datafile.dtd\">\n",
];

pub fn subcommand() -> Command {
    Command::new("create-dats")
        .about("Create DAT files from directories")
        .arg(
            Arg::new("DIRECTORIES")
                .help("Set the directories to process")
                .required(true)
                .num_args(1..)
                .index(1)
                .value_parser(value_parser!(PathBuf)),
        )
        .arg(
            Arg::new("NAME")
                .short('n')
                .long("name")
                .help("Customize the DAT name")
                .required(false)
                .num_args(1),
        )
        .arg(
            Arg::new("DESCRIPTION")
                .short('d')
                .long("description")
                .help("Customize the DAT description")
                .required(false)
                .num_args(1),
        )
        .arg(
            Arg::new("VERSION")
                .short('v')
                .long("version")
                .help("Customize the DAT version")
                .required(false)
                .num_args(1),
        )
        .arg(
            Arg::new("AUTHOR")
                .short('a')
                .long("author")
                .help("Customize the DAT author")
                .required(false)
                .num_args(1),
        )
        .arg(
            Arg::new("URL")
                .short('u')
                .long("url")
                .help("Customize the DAT URL")
                .required(false)
                .num_args(1),
        )
        .arg(
            Arg::new("OUTPUT")
                .short('o')
                .long("output")
                .help("Customize the output directory")
                .required(false)
                .num_args(1)
                .value_parser(value_parser!(PathBuf)),
        )
}

pub async fn main(
    connection: &mut SqliteConnection,
    matches: &ArgMatches,
    progress_bar: &ProgressBar,
) -> Result<()> {
    let directories = matches
        .get_many::<PathBuf>("DIRECTORIES")
        .unwrap()
        .cloned()
        .collect::<Vec<PathBuf>>();
    for directory in directories {
        print_header(
            progress_bar,
            &format!(
                "Processing \"{}\"",
                directory.file_name().unwrap().to_string_lossy()
            ),
        );
        create_dat(
            connection,
            progress_bar,
            directory,
            matches.get_one::<PathBuf>("OUTPUT"),
            matches.get_one::<String>("NAME"),
            matches.get_one::<String>("DESCRIPTION"),
            matches.get_one::<String>("VERSION"),
            matches.get_one::<String>("AUTHOR"),
            matches.get_one::<String>("URL"),
            load_keys,
        )
        .await?;
        print_separator(progress_bar);
    }
    Ok(())
}

/// Report a path whose name is not valid UTF-8: the DAT stores names as text,
/// so a lossy stand-in would describe a different file. It is left as it is.
fn skip_non_utf8(progress_bar: &ProgressBar, path: &Path) {
    print_warning(
        progress_bar,
        &format!("Skipping \"{}\", name is not valid UTF-8", path.display()),
    );
}

#[allow(clippy::too_many_arguments)]
pub async fn create_dat<P: AsRef<Path>, Q: AsRef<Path>>(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    input_directory: P,
    output_directory: Option<Q>,
    name: Option<&String>,
    description: Option<&String>,
    version: Option<&String>,
    author: Option<&String>,
    url: Option<&String>,
    load_switch_keys: fn() -> nsz_rs::Result<Keys>,
) -> Result<()> {
    // a directory name that is not valid UTF-8 cannot be written to the DAT:
    // a lossy stand-in would describe a different system
    let Some(system_name) = input_directory.as_ref().file_name().and_then(OsStr::to_str) else {
        skip_non_utf8(progress_bar, input_directory.as_ref());
        return Ok(());
    };
    let system_name = system_name.to_string();
    let system_date = ZonedDateTime::now().strftime("%Y%m%d-%H%M%S").to_string();
    let system_version = version.map(String::to_owned).unwrap_or(system_date.clone());
    let system_xml = SystemXml {
        name: name.map(String::to_owned).unwrap_or(system_name.clone()),
        description: description
            .map(String::to_owned)
            .unwrap_or(system_name.clone()),
        version: system_version.clone(),
        date: Some(system_date.clone()),
        author: author.map(String::to_owned),
        url: url.map(String::to_owned),
        clrmamepros: vec![],
    };

    // One game per file, except that a WUX or a legacy lossless WUA is listed as
    // the disc it holds, an ISO as Redump lists it, and a NUS title's folder, an
    // update or DLC as Nintendo's servers deliver it, as one game whose ROMs
    // are its files, as No-Intro lists them. A Switch NSP, NSZ or XCI is named
    // after the title it holds once they are all read, an NSZ listed as its
    // NSP, an XCI after the game on its card. A NUP is one game, named after
    // the game it bundles with its updates and DLC. A PS Vita card's PSV or
    // VCI dump with a header is listed as the image it holds, an IMG.
    let mut games_xml: Vec<GameXml> = vec![];
    let mut switch_games: Vec<(String, RomXml, Option<Title>)> = vec![];
    // loaded on the first NSP, None once they failed to
    let mut switch_keys: Option<Option<Keys>> = None;
    let mut walker = WalkDir::new(&input_directory)
        .sort_by_file_name()
        .into_iter();
    while let Some(entry) = walker.next() {
        let Ok(entry) = entry else { continue };
        let path = entry.path();
        // a legacy lossless WUA's store holds no games of its own
        if path.is_dir() && entry.file_name() == wux_rs::STORE_DIR {
            walker.skip_current_dir();
            continue;
        }
        if path.is_dir() && entry.depth() > 0 && wux_rs::tmd_path(path).is_some() {
            walker.skip_current_dir();
            games_xml.extend(title_game_xml(progress_bar, path)?);
        } else if path.is_file() {
            // the same for a file's name and the game name taken from it
            let file_name = path.file_name().and_then(OsStr::to_str);
            let game_name = path.file_stem().and_then(OsStr::to_str);
            let (Some(file_name), Some(game_name)) = (file_name, game_name) else {
                skip_non_utf8(progress_bar, path);
                continue;
            };
            let file_name = file_name.to_string();
            let game_name = game_name.to_string();
            print_subheader(progress_bar, &format!("Processing \"{}\"", file_name));
            let is = |extension| has_extension(path, extension);
            let disc_name = format!("{game_name}.{ISO_EXTENSION}");
            // What a lossless WUA keeps of its disc needs no reading.
            let wua = match is(WUA_EXTENSION) {
                true => {
                    let wua = path.to_path_buf();
                    run_blocking(progress_bar, 0, move |_| wux_rs::disc_info(&wua))
                        .await
                        .with_context(|| format!("Failed to read \"{}\"", path.display()))?
                }
                false => None,
            };
            if is(NUP_EXTENSION) {
                let game =
                    nup_game_xml(progress_bar, path, game_name, file_name, &games_xml).await?;
                games_xml.push(game);
                continue;
            }
            if is(NSP_EXTENSION) || is(NSZ_EXTENSION) || is(XCI_EXTENSION) {
                let keys = switch_keys.get_or_insert_with(|| match load_switch_keys() {
                    Ok(keys) => Some(keys),
                    Err(error) => {
                        print_warning(
                            progress_bar,
                            &format!(
                                "Failed to load the Switch keys, Switch files are named after their files: {error}"
                            ),
                        );
                        None
                    }
                });
                let game = switch_game(
                    connection,
                    progress_bar,
                    path,
                    keys.as_ref(),
                    game_name,
                    file_name,
                )
                .await?;
                switch_games.push(game);
                continue;
            }
            if is(PSV_EXTENSION) || is(VCI_EXTENSION) {
                games_xml.push(vita_game_xml(progress_bar, path, game_name).await?);
                continue;
            }
            let rom = match wua {
                Some(info) => disc_rom_xml(disc_name, &info),
                None if is(WUX_EXTENSION) => rom_xml(progress_bar, path, disc_name)?,
                None => rom_xml(progress_bar, path, file_name)?,
            };
            games_xml.push(game_xml(game_name, vec![rom]));
        }
    }

    let [mut switch_base, switch_updates, switch_dlcs] =
        switch_games_xml(progress_bar, switch_games);
    games_xml.append(&mut switch_base);
    unique_names(progress_bar, &mut games_xml);

    let output_directory = match output_directory {
        Some(directory) => {
            if !directory.as_ref().is_dir() {
                create_directory(progress_bar, &directory.as_ref(), true).await?;
            }
            get_canonicalized_path(&directory.as_ref()).await?
        }
        None => input_directory.as_ref().parent().unwrap().to_path_buf(),
    };

    // a Switch folder's updates and DLC go in DATs of their own, systems of
    // their own once imported
    for (suffix, games) in [(" (Updates)", switch_updates), (" (DLC)", switch_dlcs)] {
        if games.is_empty() {
            continue;
        }
        let system_xml = SystemXml {
            name: format!("{}{suffix}", system_xml.name),
            description: format!("{}{suffix}", system_xml.description),
            version: system_xml.version.clone(),
            date: system_xml.date.clone(),
            author: system_xml.author.clone(),
            url: system_xml.url.clone(),
            clrmamepros: vec![],
        };
        let file_name = format!("{system_name}{suffix} ({system_version}).dat");
        write_dat(
            progress_bar,
            &output_directory.join(file_name),
            system_xml,
            games,
        )
        .await?;
    }
    let file_name = format!("{system_name} ({system_version}).dat");
    write_dat(
        progress_bar,
        &output_directory.join(file_name),
        system_xml,
        games_xml,
    )
    .await
}

/// A NUS title's folder as one game whose ROMs are its files. None when its name
/// is not valid UTF-8.
fn title_game_xml(progress_bar: &ProgressBar, path: &Path) -> Result<Option<GameXml>> {
    // a name that is not valid UTF-8 cannot be written to the DAT:
    // a lossy stand-in would describe a different title
    let Some(game_name) = path.file_name().and_then(OsStr::to_str) else {
        skip_non_utf8(progress_bar, path);
        return Ok(None);
    };
    let game_name = game_name.to_string();
    print_subheader(progress_bar, &format!("Processing \"{}\"", game_name));
    let mut files: Vec<PathBuf> = std::fs::read_dir(path)?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.is_file())
        .collect();
    files.sort();
    let mut roms = Vec::with_capacity(files.len());
    for file in files {
        let Some(rom_name) = file.file_name().and_then(OsStr::to_str) else {
            skip_non_utf8(progress_bar, &file);
            continue;
        };
        let rom_name = rom_name.to_string();
        roms.push(rom_xml(progress_bar, &file, rom_name)?);
    }
    Ok(Some(game_xml(game_name, roms)))
}

/// A NUP as one game, named after the game it bundles, or after its file when
/// it cannot be read or `games_xml` lists a game of that name already.
async fn nup_game_xml(
    progress_bar: &ProgressBar,
    path: &Path,
    game_name: String,
    file_name: String,
    games_xml: &[GameXml],
) -> Result<GameXml> {
    let nup_path = path.to_path_buf();
    let named = match run_blocking(progress_bar, 0, move |_| {
        nup_rs::Nup::open(&nup_path).map(|nup| nup.packages().to_vec())
    })
    .await
    {
        Ok(packages) => nup::game_name(&packages),
        Err(error) => {
            print_warning(
                progress_bar,
                &format!(
                    "Failed to read \"{}\", it is named after its file: {error:#}",
                    path.display()
                ),
            );
            None
        }
    };
    let rom = rom_xml(progress_bar, path, file_name)?;
    // two dumps of one game and version would share a name
    Ok(match named {
        Some((name, ..)) if games_xml.iter().any(|game| game.name == name) => {
            print_warning(
                progress_bar,
                &format!(
                    "\"{}\" holds a game already listed, it is named after its file",
                    rom.name
                ),
            );
            game_xml(game_name, vec![rom])
        }
        Some((name, description, serial, version)) => {
            let mut game = game_xml(name, vec![rom]);
            game.description = description;
            game.serials = vec![serial];
            game.version = version;
            game
        }
        None => game_xml(game_name, vec![rom]),
    })
}

/// An NSP, NSZ or XCI, an NSZ listed as its NSP, with the title it holds when
/// `keys` read it.
async fn switch_game(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    path: &Path,
    keys: Option<&Keys>,
    game_name: String,
    file_name: String,
) -> Result<(String, RomXml, Option<Title>)> {
    let title = match keys {
        Some(keys) => {
            switch_title(progress_bar, path, keys, has_extension(path, XCI_EXTENSION)).await
        }
        None => None,
    };
    let rom = match has_extension(path, NSZ_EXTENSION) {
        true => {
            let tmp_directory = create_tmp_directory(connection).await?;
            let nsp = CommonRomfile::from_path(&path)?
                .as_nsz()?
                .to_nsp(progress_bar, &tmp_directory.path())
                .await?;
            rom_xml(
                progress_bar,
                &nsp.romfile.path,
                format!("{game_name}.{NSP_EXTENSION}"),
            )?
        }
        false => rom_xml(progress_bar, path, file_name)?,
    };
    Ok((game_name, rom, title))
}

/// Write a DAT of `games` for `system_xml` at `path`.
async fn write_dat(
    progress_bar: &ProgressBar,
    path: &Path,
    system_xml: SystemXml,
    games: Vec<GameXml>,
) -> Result<()> {
    let datfile_xml = DatfileXml {
        system: system_xml,
        build: None,
        games,
        machines: vec![],
    };

    let mut buffer = String::new();
    let mut serializer = se::Serializer::new(&mut buffer);
    serializer.indent(' ', 2);
    datfile_xml
        .serialize(serializer)
        .context("Failed to serialize DAT file")?;

    let mut dat_file = create_file(progress_bar, &path, false).await?;

    for doctype in DOCTYPE {
        dat_file
            .write_all(doctype.as_bytes())
            .await
            .context("Failed to write DAT file")?;
    }
    dat_file
        .write_all(buffer.as_bytes())
        .await
        .context("Failed to write DAT file")?;
    // tokio writes in the background: wait for it, or the DAT may be cut short
    dat_file.flush().await.context("Failed to write DAT file")?;

    Ok(())
}

/// Rename each game whose name an earlier one took, after its first ROM's
/// file name, numbered if that is taken too: importing a DAT with two games
/// of one name would keep one of them.
fn unique_names(progress_bar: &ProgressBar, games: &mut [GameXml]) {
    let mut taken: HashSet<String> = games.iter().map(|game| game.name.clone()).collect();
    let mut seen: HashSet<String> = HashSet::new();
    for game in games.iter_mut() {
        if seen.insert(game.name.clone()) {
            continue;
        }
        let file_name = game
            .roms
            .first()
            .map_or_else(|| game.name.clone(), |rom| rom.name.clone());
        let mut name = file_name.clone();
        let mut n = 2;
        while taken.contains(&name) {
            name = format!("{file_name} ({n})");
            n += 1;
        }
        print_warning(
            progress_bar,
            &format!(
                "\"{}\" is already listed, \"{file_name}\" is named \"{name}\"",
                game.name
            ),
        );
        taken.insert(name.clone());
        seen.insert(name.clone());
        game.name = name.clone();
        game.description = name;
    }
}

fn game_xml(name: String, roms: Vec<RomXml>) -> GameXml {
    GameXml {
        description: name.clone(),
        name,
        roms,
        disks: vec![],
        isbios: false,
        isdevice: false,
        cloneof: None,
        romof: None,
        comment: None,
        categories: vec![],
        serials: vec![],
        version: None,
    }
}

/// The one title an NSP or NSZ holds, or the one game on an XCI's card, which
/// may carry its update too, or None, with a warning, when it holds another
/// number or cannot be read.
async fn switch_title(
    progress_bar: &ProgressBar,
    path: &Path,
    keys: &Keys,
    card: bool,
) -> Option<Title> {
    let (owned_path, keys) = (path.to_path_buf(), keys.clone());
    // describe reads and decrypts the control NCA: keep it off the async workers
    match run_blocking(progress_bar, 0, move |_| describe(&owned_path, &keys))
        .await
        .map(|titles| match card {
            true => titles
                .into_iter()
                .filter(|title| title.kind == Kind::Application)
                .collect(),
            false => titles,
        }) {
        Ok(mut titles) if titles.len() == 1 => titles.pop(),
        Ok(titles) => {
            print_warning(
                progress_bar,
                &format!(
                    "\"{}\" holds {} titles, it is named after its file",
                    path.display(),
                    titles.len()
                ),
            );
            None
        }
        Err(error) => {
            print_warning(
                progress_bar,
                &format!(
                    "Failed to read \"{}\", it is named after its file: {error}",
                    path.display()
                ),
            );
            None
        }
    }
}

/// A No-Intro name's region tag, as ` (USA, Europe)`, or nothing.
fn region_suffix(name: &str) -> String {
    let Ok(tokens) = NoIntroName::try_parse(name) else {
        return String::new();
    };
    tokens
        .iter()
        .find_map(|token| match token {
            NoIntroToken::Region { region_strings, .. } => {
                Some(format!(" ({})", region_strings.join(", ")))
            }
            _ => None,
        })
        .unwrap_or_default()
}

/// A Switch title's region tag, as ` (USA, Europe)`, from the boards that
/// rated it, or nothing: a title is region-free, but its ratings tell where
/// it was sold. Rated in Japan, the USA and Europe, it is the World's.
fn ratings_region(title: &Title) -> String {
    let rated = |boards: &[Board]| {
        boards
            .iter()
            .any(|&board| title.ratings[board as usize].is_some())
    };
    let japan = rated(&[Board::Cero]);
    let usa = rated(&[Board::Esrb]);
    let europe = rated(&[
        Board::Pegi,
        Board::PegiPortugal,
        Board::PegiBbfc,
        Board::Usk,
    ]);
    if japan && usa && europe {
        return " (World)".to_string();
    }
    let markets = [
        (usa, "USA"),
        (europe, "Europe"),
        (japan, "Japan"),
        (rated(&[Board::GracGcrb]), "Korea"),
        (rated(&[Board::Gsrmr]), "Taiwan"),
    ];
    // the boards of smaller markets only when no main one rated it
    let markets = match markets.iter().any(|&(rated, _)| rated) {
        true => markets.to_vec(),
        false => vec![
            (rated(&[Board::Acb, Board::Oflc]), "Australia"),
            (rated(&[Board::ClassInd]), "Brazil"),
            (rated(&[Board::Russian]), "Russia"),
        ],
    };
    let regions: Vec<&str> = markets
        .into_iter()
        .filter_map(|(rated, region)| rated.then_some(region))
        .collect();
    match regions.is_empty() {
        true => String::new(),
        false => format!(" ({})", regions.join(", ")),
    }
}

/// A Switch title's language tag, as ` (En,Fr,De)`, from the languages it
/// supports, in No-Intro's order; nothing for one language or none, which
/// No-Intro leaves to the region.
fn languages_tag(title: &Title) -> String {
    let code = |language: &Language| match language {
        Language::AmericanEnglish | Language::BritishEnglish => "En",
        Language::Japanese => "Ja",
        Language::French | Language::CanadianFrench => "Fr",
        Language::German => "De",
        Language::LatinAmericanSpanish | Language::Spanish => "Es",
        Language::Italian => "It",
        Language::Dutch => "Nl",
        Language::Portuguese | Language::BrazilianPortuguese => "Pt",
        Language::Russian => "Ru",
        Language::Korean => "Ko",
        Language::TraditionalChinese | Language::SimplifiedChinese => "Zh",
        Language::Polish => "Pl",
        Language::Thai => "Th",
    };
    let codes: Vec<&str> = [
        "En", "Ja", "Fr", "De", "Es", "It", "Nl", "Pt", "Ru", "Ko", "Zh", "Pl", "Th",
    ]
    .into_iter()
    .filter(|&c| title.languages.iter().any(|language| code(language) == c))
    .collect();
    match codes.len() {
        0 | 1 => String::new(),
        _ => format!(" ({})", codes.join(",")),
    }
}

/// A Switch title's name made fit for a file name, as No-Intro writes them:
/// "Title: Subtitle" as "Title - Subtitle".
pub fn switch_name(name: &str) -> String {
    name.replace(": ", " - ")
        .replace(':', "-")
        .chars()
        .filter(|c| !matches!(c, '/' | '\\' | '*' | '?' | '"' | '<' | '>' | '|') && !c.is_control())
        .collect::<String>()
        .trim()
        .to_string()
}

/// A PS Vita game's title as a file name: on one line, without the trademark
/// signs No-Intro leaves out, each a space, as `PlayStation®Vita` reads.
pub fn vita_name(title: &str) -> String {
    let title = title.replace(['\r', '\n', '™', '®', '©'], " ");
    switch_name(&title.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// The Switch games, each named `<Name> [<title ID>]` after the title it
/// holds, an update's with `(Update) (v<display version>)` and a DLC's with
/// `(DLC)` and its base game's name: the base games and the files not read,
/// then the updates, then the DLC, each listed in a DAT of its own, as
/// No-Intro lists them, so that 1G1R keeps all of them. A second file of the
/// same title and version keeps its file's name.
fn switch_games_xml(
    progress_bar: &ProgressBar,
    switch_games: Vec<(String, RomXml, Option<Title>)>,
) -> [Vec<GameXml>; 3] {
    // each base game's title name, region and languages, the first file's as
    // below: its file name's region, else its ratings', which its updates
    // and DLC without one of their own follow, a DLC having no NACP at all
    let mut names: HashMap<u64, (String, String, String)> = HashMap::new();
    for (file_name, _, title) in &switch_games {
        if let Some(title) = title.as_ref().filter(|t| t.kind == Kind::Application)
            && let Some(name) = title.name().map(switch_name)
        {
            names.entry(title.title_id).or_insert_with(|| {
                let region = match region_suffix(file_name) {
                    region if region.is_empty() => ratings_region(title),
                    region => region,
                };
                (name, region, languages_tag(title))
            });
        }
    }
    // base games, updates and DLC
    let mut lists: [Vec<GameXml>; 3] = Default::default();
    for (file_name, rom, title) in switch_games {
        let Some(title) = title else {
            lists[0].push(game_xml(file_name, vec![rom]));
            continue;
        };
        let serial = format!("{:016X}", title.title_id);
        let version = title.version.to_string();
        // the title's own name has no region: keep the file name's, else, for
        // an update, its game's, else the one its ratings tell, after the
        // title ID, where a No-Intro name parser still finds it; a base game
        // is its own game, whose cached region may be another dump's
        let game = names.get(&title.application_id);
        let (name, region) = match title
            .name()
            .map(|name| {
                let region = match game {
                    Some((_, region, _)) if title.kind != Kind::Application => region.clone(),
                    _ => ratings_region(&title),
                };
                (switch_name(name), region, languages_tag(&title))
            })
            .or_else(|| game.cloned())
        {
            Some((name, game_region, languages)) => {
                let region = match region_suffix(&file_name) {
                    region if region.is_empty() => game_region,
                    region => region,
                };
                (name, format!("{region}{languages}"))
            }
            None => (file_name.clone(), String::new()),
        };
        let (name, list) = match title.kind {
            Kind::Application => (format!("{name} [{serial}]{region}"), 0),
            Kind::Patch => (
                format!(
                    "{name} [{serial}]{region} (Update) (v{})",
                    title.display_version.clone().unwrap_or(version.clone())
                ),
                1,
            ),
            Kind::AddOnContent => (format!("{name} [{serial}]{region} (DLC)"), 2),
        };
        // two dumps of one title, versions apart or not, would share a name
        if lists.iter().flatten().any(|game| game.name == name) {
            print_warning(
                progress_bar,
                &format!(
                    "\"{}\" holds a title already listed, it is named after its file",
                    rom.name
                ),
            );
            lists[list].push(game_xml(file_name, vec![rom]));
            continue;
        }
        let mut game = game_xml(name, vec![rom]);
        game.version = Some(version);
        game.serials = vec![serial];
        lists[list].push(game);
    }
    lists
}

/// A PS Vita card's dump as one game: a dump with a PSV or VCI header as the
/// image it holds, an IMG as No-Intro's PSVgameSD DAT lists it, a BlackFin
/// dump whole. It is named after its game's title, with `name`'s region tag,
/// else the one its title ID stands for, or after `name`, its file's, when
/// its title is not readable. Its serial is its title ID.
async fn vita_game_xml(progress_bar: &ProgressBar, path: &Path, name: String) -> Result<GameXml> {
    // the card's header, its file system and its hash, all read off the
    // async workers
    let (owned_path, bar, img_name) = (
        path.to_path_buf(),
        progress_bar.clone(),
        format!("{name}.{IMG_EXTENSION}"),
    );
    let ((title_id, title), rom) = tokio::task::spawn_blocking(move || -> Result<_> {
        let read = || format!("Failed to read \"{}\"", owned_path.display());
        let image = psv_rs::Image::open(&owned_path).with_context(read)?;
        let title = psv::title(&owned_path).with_context(read)?;
        let rom_name = match image.header {
            Some(_) => img_name,
            None => owned_path
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned(),
        };
        Ok((title, rom_xml(&bar, &owned_path, rom_name)?))
    })
    .await
    .context("PS Vita reader task failed")??;
    let region = match region_suffix(&name) {
        region if region.is_empty() => title_id
            .as_deref()
            .and_then(psv::title_id_region)
            .map(|region| format!(" ({region})"))
            .unwrap_or_default(),
        region => region,
    };
    let name = match title.as_deref().map(vita_name) {
        Some(title) if !title.is_empty() => format!("{title}{region}"),
        _ if region_suffix(&name).is_empty() => format!("{name}{region}"),
        _ => name,
    };
    let mut game = game_xml(name, vec![rom]);
    game.serials = title_id.into_iter().collect();
    Ok(game)
}

/// A lossless WUA's disc as a ROM named `name`, from what the WUA keeps.
fn disc_rom_xml(name: String, info: &wux_rs::DiscInfo) -> RomXml {
    RomXml {
        name,
        size: info.size as i64,
        crc: Some(format!("{:08x}", info.crc32)),
        md5: Some(to_hex(&info.md5)),
        sha1: Some(to_hex(&info.sha1)),
        merge: None,
        status: None,
    }
}

/// `path` as a ROM named `name`, hashed in one pass; a WUX as the WUD it holds,
/// decompressed as it is read, and a PS Vita card's dump with a PSV or VCI
/// header as the image behind it, as `import-roms` hashes it.
fn rom_xml(progress_bar: &ProgressBar, path: &Path, name: String) -> Result<RomXml> {
    let vita_image = match has_extension(path, PSV_EXTENSION) || has_extension(path, VCI_EXTENSION)
    {
        true => psv_rs::Image::open(path)
            .ok()
            .filter(|image| image.header.is_some()),
        false => None,
    };
    let (mut reader, length): (Box<dyn Read>, u64) = match has_extension(path, WUX_EXTENSION) {
        true => {
            let image = wux_rs::Image::open(path)
                .with_context(|| format!("Failed to open \"{}\"", path.display()))?;
            // the loop reads the disc, decompressed, not the file on disk
            let length = image.size();
            (Box::new(image), length)
        }
        false if let Some(image) = vita_image => {
            let mut file = open_file_sync(&path)?;
            file.seek(SeekFrom::Start(image.offset))
                .with_context(|| format!("Failed to read \"{}\"", path.display()))?;
            (Box::new(file.take(image.card.size)), image.card.size)
        }
        false => {
            let file = open_file_sync(&path)?;
            let length = file
                .metadata()
                .with_context(|| format!("Failed to read the size of \"{}\"", path.display()))?
                .len();
            (Box::new(file), length)
        }
    };
    progress_bar.reset();
    progress_bar.set_style(get_bytes_progress_style());
    progress_bar.set_length(length);
    progress_bar.set_message("Computing CRC, MD5 and SHA1");
    let (mut crc, mut md5, mut sha1) = (Crc32::new(), Md5::new(), Sha1::new());
    let mut buffer = vec![0; 1 << 20];
    let mut size = 0;
    loop {
        let n = reader
            .read(&mut buffer)
            .with_context(|| format!("Failed to read \"{}\"", path.display()))?;
        if n == 0 {
            break;
        }
        Digest::update(&mut crc, &buffer[..n]);
        Digest::update(&mut md5, &buffer[..n]);
        Digest::update(&mut sha1, &buffer[..n]);
        size += n as u64;
        progress_bar.inc(n as u64);
    }
    progress_bar.set_message("");
    Ok(RomXml {
        name,
        size: size as i64,
        crc: Some(to_hex(&crc.finalize())),
        md5: Some(to_hex(&md5.finalize())),
        sha1: Some(to_hex(&sha1.finalize())),
        merge: None,
        status: None,
    })
}

#[cfg(test)]
mod tests;
