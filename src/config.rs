use super::archive::{
    SEVENZIP_COMPRESSION_LEVEL_RANGE, SevenzipCompressionAlgorithm, ZIP_COMPRESSION_LEVEL_RANGE,
    ZSTD_COMPRESSION_LEVEL_RANGE, ZipCompressionAlgorithm,
};
use super::chd::{
    CHD_HUNK_SIZE_RANGE, ChdCdCompressionAlgorithm, ChdDvdCompressionAlgorithm,
    ChdHdCompressionAlgorithm, ChdLdCompressionAlgorithm,
};
use super::database::*;
use super::model::Setting;
use super::ore::{ORE_STORE_PARITY_RANGE, OreCompressionAlgorithm, OreProfile, OreStoreBatch};
use super::progress::*;
use super::prompt::{prompt_for_system_like, prompt_for_systems_like};
use super::rvz::{RVZ_BLOCK_SIZE_RANGE, RVZ_COMPRESSION_LEVEL_RANGE, RvzCompressionAlgorithm};
use super::util::*;
use anyhow::{Context, Result, bail};
use cfg_if::cfg_if;
use clap::{Arg, ArgAction, ArgMatches, Command};
use indicatif::ProgressBar;
use shiratsu_naming::region::Region;
use sqlx::sqlite::SqliteConnection;
use std::env;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use strum::{Display, EnumIter, EnumString, VariantNames};

#[derive(Clone, Copy, Display, PartialEq, EnumIter, EnumString, VariantNames)]
#[strum(serialize_all = "lowercase")]
pub enum HashAlgorithm {
    Crc,
    Md5,
    Sha1,
}

#[derive(PartialEq, EnumString, VariantNames)]
#[strum(serialize_all = "lowercase")]
pub enum SubfolderScheme {
    None,
    Alpha,
}

#[derive(PartialEq, EnumString, VariantNames)]
#[strum(serialize_all = "lowercase")]
pub enum GameSubfolders {
    Never,
    Multiple,
    Always,
}

#[derive(PartialEq, EnumString, VariantNames)]
#[strum(serialize_all = "lowercase")]
pub enum PreferredVersion {
    None,
    New,
    Old,
}

#[derive(PartialEq, EnumString, VariantNames)]
#[strum(serialize_all = "lowercase")]
pub enum PreferredRegion {
    None,
    Broad,
    Narrow,
}

#[derive(PartialEq, EnumString, VariantNames)]
#[strum(serialize_all = "lowercase")]
pub enum ArcadeRomType {
    Bios,
    Clone,
    Parent,
}

/// One criterion of the 1G1R election, ranked by `ELECTION_ORDER` in the
/// order it lists them.
#[derive(Clone, Copy, PartialEq, Eq, EnumString, VariantNames)]
#[strum(serialize_all = "snake_case")]
pub enum ElectionCriterion {
    Region,
    Language,
    RefreshRate,
}

/// Whether an import adds the files a system does not know to it.
pub const CUSTOM_SYSTEM: &str = "CUSTOM_SYSTEM";

pub(crate) const BOOLEANS: &[&str] = &[
    "ARCADE_CLONE_STUBS",
    "CHD_PARENTS",
    CUSTOM_SYSTEM,
    "GROUP_SUBSYSTEMS",
    "INFER_CLONES",
    "ORE_STORE",
    "PREFER_PARENTS",
    "REGIONS_ONE_STRICT",
    "SEVENZIP_SOLID_COMPRESSION",
];
pub(crate) fn choice_options(key: &str) -> Option<&[&str]> {
    match key {
        "GAME_SUBFOLDERS" => Some(GameSubfolders::VARIANTS),
        "ORE_COMPRESSION_ALGORITHM" => Some(OreCompressionAlgorithm::VARIANTS),
        "ORE_PROFILE" => Some(OreProfile::VARIANTS),
        "ORE_STORE_BATCH" => Some(OreStoreBatch::VARIANTS),
        "PREFER_FORMAT" => Some(crate::convert_roms::ALL_FORMATS),
        "PREFER_REGIONS" => Some(PreferredRegion::VARIANTS),
        "PREFER_VERSIONS" => Some(PreferredVersion::VARIANTS),
        "REGIONS_ALL_SUBFOLDERS" => Some(SubfolderScheme::VARIANTS),
        "REGIONS_ONE_SUBFOLDERS" => Some(SubfolderScheme::VARIANTS),
        "RVZ_COMPRESSION_ALGORITHM" => Some(RvzCompressionAlgorithm::VARIANTS),
        "SEVENZIP_COMPRESSION_ALGORITHM" => Some(SevenzipCompressionAlgorithm::VARIANTS),
        "ZIP_COMPRESSION_ALGORITHM" => Some(ZipCompressionAlgorithm::VARIANTS),
        _ => None,
    }
}

fn choice_list_options(key: &str) -> Option<&[&str]> {
    match key {
        "CHD_CD_COMPRESSION_ALGORITHMS" => Some(ChdCdCompressionAlgorithm::VARIANTS),
        "CHD_DVD_COMPRESSION_ALGORITHMS" => Some(ChdDvdCompressionAlgorithm::VARIANTS),
        "CHD_HD_COMPRESSION_ALGORITHMS" => Some(ChdHdCompressionAlgorithm::VARIANTS),
        "CHD_LD_COMPRESSION_ALGORITHMS" => Some(ChdLdCompressionAlgorithm::VARIANTS),
        "ELECTION_ORDER" => Some(ElectionCriterion::VARIANTS),
        "REGIONS_ALL_ARCADE" => Some(ArcadeRomType::VARIANTS),
        "REGIONS_ONE_ARCADE" => Some(ArcadeRomType::VARIANTS),
        _ => None,
    }
}

pub(crate) fn integer_range(key: &str) -> Option<&[usize; 2]> {
    match key {
        "CHD_CD_HUNK_SIZE" | "CHD_DVD_HUNK_SIZE" | "CHD_HD_HUNK_SIZE" | "CHD_LD_HUNK_SIZE" => {
            Some(&CHD_HUNK_SIZE_RANGE)
        }
        "ORE_STORE_PARITY" => Some(&ORE_STORE_PARITY_RANGE),
        "RVZ_BLOCK_SIZE" => Some(&RVZ_BLOCK_SIZE_RANGE),
        "RVZ_COMPRESSION_LEVEL" => Some(&RVZ_COMPRESSION_LEVEL_RANGE),
        "SEVENZIP_COMPRESSION_LEVEL" => Some(&SEVENZIP_COMPRESSION_LEVEL_RANGE),
        "SEVENZIP_ZSTD_COMPRESSION_LEVEL" | "ZIP_ZSTD_COMPRESSION_LEVEL" => {
            Some(&ZSTD_COMPRESSION_LEVEL_RANGE)
        }
        "ZIP_COMPRESSION_LEVEL" => Some(&ZIP_COMPRESSION_LEVEL_RANGE),
        _ => None,
    }
}
const LISTS: &[&str] = &[
    "DISCARD_CATEGORIES",
    "DISCARD_FLAGS",
    "DISCARD_RELEASES",
    "LANGUAGES_ALL",
    "LANGUAGES_ONE",
    "PREFER_FLAGS",
    "REGIONS_ALL",
    "REGIONS_ONE",
];
/// The lists whose entries are region codes
const REGION_LISTS: &[&str] = &["REGIONS_ALL", "REGIONS_ONE"];
pub(crate) const PATHS: &[&str] = &["ROM_DIRECTORY", "TMP_DIRECTORY"];

pub(crate) const NULLABLES: &[&str] = &[
    "CHD_CD_HUNK_SIZE",
    "CHD_CD_COMPRESSION_ALGORITHMS",
    "CHD_DVD_HUNK_SIZE",
    "CHD_DVD_COMPRESSION_ALGORITHMS",
    "CHD_HD_HUNK_SIZE",
    "CHD_HD_COMPRESSION_ALGORITHMS",
    "CHD_LD_HUNK_SIZE",
    "CHD_LD_COMPRESSION_ALGORITHMS",
    "DISCARD_CATEGORIES",
    "DISCARD_FLAGS",
    "DISCARD_RELEASES",
    "LANGUAGES_ALL",
    "LANGUAGES_ONE",
    "PREFER_FLAGS",
    "PREFER_FORMAT",
    "REGIONS_ALL",
    "REGIONS_ALL_ARCADE",
    "REGIONS_ONE",
    "REGIONS_ONE_ARCADE",
    "SEVENZIP_COMPRESSION_LEVEL",
    "SEVENZIP_ZSTD_COMPRESSION_LEVEL",
    "ZIP_COMPRESSION_LEVEL",
    "ZIP_ZSTD_COMPRESSION_LEVEL",
];

const SORTED_LISTS: &[&str] = &[
    "CHD_CD_COMPRESSION_ALGORITHMS",
    "CHD_DVD_COMPRESSION_ALGORITHMS",
    "CHD_HD_COMPRESSION_ALGORITHMS",
    "CHD_LD_COMPRESSION_ALGORITHMS",
    "ELECTION_ORDER",
    "LANGUAGES_ONE",
    "REGIONS_ONE",
];
const LIST_SEPARATOR: &str = "|";

pub static PS3_DISC_SFB: &str = "PS3_DISC.SFB";

pub fn subcommand() -> Command {
    Command::new("config")
        .about("Query and modify the oxyromon settings")
        .arg(
            Arg::new("SYSTEM")
                .short('n')
                .long("system")
                .help(super::SYSTEM_HELP)
                .required(false)
                .num_args(1)
                .value_name("NAME"),
        )
        .arg(
            Arg::new("LIST")
                .short('l')
                .long("list")
                .help("Print the whole configuration")
                .required(false)
                .action(ArgAction::SetTrue)
                .conflicts_with_all(["GET", "SET", "UNSET", "ADD", "REMOVE"]),
        )
        .arg(
            Arg::new("GET")
                .short('g')
                .long("get")
                .help("Print a single setting")
                .required(false)
                .num_args(1)
                .value_name("KEY")
                .conflicts_with_all(["LIST", "SET", "UNSET", "ADD", "REMOVE"]),
        )
        .arg(
            Arg::new("SET")
                .short('s')
                .long("set")
                .help("Set a single setting")
                .required(false)
                .num_args(2)
                .value_names(["KEY", "VALUE"])
                .conflicts_with_all(["LIST", "GET", "UNSET", "ADD", "REMOVE"]),
        )
        .arg(
            Arg::new("UNSET")
                .short('u')
                .long("unset")
                .help("Unset a single setting")
                .required(false)
                .num_args(1)
                .value_name("KEY")
                .conflicts_with_all(["LIST", "GET", "SET", "ADD", "REMOVE"]),
        )
        .arg(
            Arg::new("ADD")
                .short('a')
                .long("add")
                .help("Add an entry to a list")
                .required(false)
                .num_args(2)
                .value_names(["KEY", "VALUE"])
                .conflicts_with_all(["LIST", "GET", "SET", "UNSET", "REMOVE"]),
        )
        .arg(
            Arg::new("REMOVE")
                .short('r')
                .long("remove")
                .help("Remove an entry from a list")
                .required(false)
                .num_args(2)
                .value_names(["KEY", "VALUE"])
                .conflicts_with_all(["LIST", "GET", "SET", "UNSET", "ADD"]),
        )
        .arg(
            Arg::new("INHERIT")
                .short('i')
                .long("inherit")
                .help("Make a system follow the global value of a setting again")
                .required(false)
                .num_args(1)
                .value_name("KEY")
                .requires("SYSTEM")
                .conflicts_with_all(["LIST", "GET", "SET", "UNSET", "ADD", "REMOVE"]),
        )
}

pub async fn main(
    connection: &mut SqliteConnection,
    matches: &ArgMatches,
    progress_bar: &ProgressBar,
) -> Result<()> {
    let is_editing = matches.contains_id("SET")
        || matches.contains_id("UNSET")
        || matches.contains_id("ADD")
        || matches.contains_id("REMOVE")
        || matches.contains_id("INHERIT");

    let system_ids: Vec<Option<i64>> = match matches.get_one::<String>("SYSTEM") {
        None => vec![None],
        Some(system_name) => {
            if is_editing {
                let systems = prompt_for_systems_like(connection, system_name).await?;
                systems.into_iter().map(|s| Some(s.id)).collect()
            } else {
                vec![Some(
                    prompt_for_system_like(connection, None, system_name)
                        .await?
                        .id,
                )]
            }
        }
    };

    let value = |id| matches.get_one::<String>(id);
    let pair = |id| Some(matches.get_many::<String>(id)?.collect::<Vec<_>>());

    for system_id in system_ids {
        if matches.get_flag("LIST") {
            list_settings(connection, progress_bar, system_id).await;
        } else if let Some(key) = value("GET") {
            print_setting(connection, progress_bar, key, system_id).await;
        } else if let Some([key, value]) = pair("SET").as_deref() {
            set_setting(connection, progress_bar, key, value, system_id).await?;
        } else if let Some(key) = value("UNSET") {
            unset_setting(connection, key, system_id).await?;
        } else if let Some([key, value]) = pair("ADD").as_deref() {
            add_to_list(connection, progress_bar, key, value, system_id).await?;
        } else if let Some([key, value]) = pair("REMOVE").as_deref() {
            remove_from_list(connection, progress_bar, key, value, system_id).await?;
        } else if let Some(key) = value("INHERIT") {
            inherit_setting(connection, key, system_id).await?;
        }
    }

    Ok(())
}

pub async fn get_setting(
    connection: &mut SqliteConnection,
    key: &str,
    system_id: Option<i64>,
) -> Option<Setting> {
    if let Some(id) = system_id
        && let Some(setting) = find_setting_by_key(connection, key, Some(id)).await
    {
        return Some(setting);
    }
    find_setting_by_key(connection, key, None).await
}

pub async fn list_settings(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system_id: Option<i64>,
) {
    let settings = if let Some(id) = system_id {
        let mut merged: std::collections::HashMap<String, Setting> =
            find_settings(connection, None)
                .await
                .into_iter()
                .map(|s| (s.key.clone(), s))
                .collect();
        for setting in find_settings(connection, Some(id)).await {
            merged.insert(setting.key.clone(), setting);
        }
        let mut result: Vec<Setting> = merged.into_values().collect();
        result.sort_by(|a, b| a.key.cmp(&b.key));
        result
    } else {
        find_settings(connection, None).await
    };
    for setting in settings {
        print_info(
            progress_bar,
            &format!("{} = {}", setting.key, setting.value.unwrap_or_default()),
        );
    }
}

async fn print_setting(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    key: &str,
    system_id: Option<i64>,
) {
    let setting = get_setting(connection, key, system_id).await.unwrap();
    print_info(
        progress_bar,
        &format!("{} = {}", setting.key, setting.value.unwrap_or_default()),
    );
}

pub async fn set_setting(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    key: &str,
    value: &str,
    system_id: Option<i64>,
) -> Result<()> {
    if PATHS.contains(&key) {
        if !Path::new(value).is_dir() {
            bail!(
                "\"{value}\" is not an existing directory. Create it first, then set {key} again. \
                 {key} was not changed."
            );
        }
        let p = get_canonicalized_path(&value.to_owned()).await?;
        // the database stores text: the path must be valid UTF-8
        p.to_str()
            .with_context(|| format!("\"{}\" is not valid UTF-8", p.display()))?;
        create_directory(progress_bar, &p, false).await?;
        set_directory(connection, key, &p, system_id).await;
    } else if BOOLEANS.contains(&key) {
        let b: bool = FromStr::from_str(value).context("Failed to parse bool")?;
        check_custom_system(connection, key, system_id).await?;
        set_bool(connection, key, b, system_id).await;
    } else if let Some(options) = choice_options(key) {
        if !options.contains(&value) {
            bail!("Valid choices: {:?}", options);
        }
        if key == "PREFER_FORMAT"
            && let Some(system_id) = system_id
            && let Some(system) = find_system_by_id_opt(connection, system_id).await
            && !crate::convert_roms::format_supported_for_system(&system, value)
        {
            bail!(
                "Only {:?} are supported for arcade systems",
                crate::convert_roms::ARCADE_FORMATS
            );
        }
        set_string(connection, key, value, system_id).await;
    } else if let Some(range) = integer_range(key) {
        let i: usize = FromStr::from_str(value).context("Failed to parse integer")?;
        if range[0] <= i && i <= range[1] {
            set_integer(connection, key, i, system_id).await;
        } else {
            bail!("Valid range: {:?}", range);
        }
    } else if LISTS.contains(&key) {
        bail!("Lists can't be set directly, use --add or --remove instead");
    } else {
        bail!("Unknown setting: {}", key);
    }
    Ok(())
}

/// Refuses [`CUSTOM_SYSTEM`] for all systems at once, or for an arcade one,
/// whose games are sets of ROMs that no file tells apart.
pub async fn check_custom_system(
    connection: &mut SqliteConnection,
    key: &str,
    system_id: Option<i64>,
) -> Result<()> {
    if key != CUSTOM_SYSTEM {
        return Ok(());
    }
    let Some(system_id) = system_id else {
        bail!("{CUSTOM_SYSTEM} is set for one system at a time, choose it with --system");
    };
    if find_system_by_id_opt(connection, system_id)
        .await
        .is_some_and(|system| system.arcade)
    {
        bail!("An arcade system cannot be custom");
    }
    Ok(())
}

pub async fn unset_setting(
    connection: &mut SqliteConnection,
    key: &str,
    system_id: Option<i64>,
) -> Result<()> {
    if NULLABLES.contains(&key) {
        if let Some(setting) = find_setting_by_key(connection, key, system_id).await {
            update_setting(connection, setting.id, None).await;
        };
    } else {
        bail!("Setting \"{}\" cannot be unset", key);
    }
    Ok(())
}

/// Drops a system's own value of a setting: the global one applies again.
pub async fn inherit_setting(
    connection: &mut SqliteConnection,
    key: &str,
    system_id: Option<i64>,
) -> Result<()> {
    if system_id.is_none() {
        bail!("Only a system can follow the global settings");
    }
    match find_setting_by_key(connection, key, system_id).await {
        Some(setting) => delete_setting(connection, setting.id).await,
        None if find_setting_by_key(connection, key, None).await.is_none() => {
            bail!("Unknown setting: {}", key)
        }
        None => (),
    }
    Ok(())
}

pub async fn get_bool(
    connection: &mut SqliteConnection,
    key: &str,
    system_id: Option<i64>,
) -> bool {
    get_setting(connection, key, system_id)
        .await
        .unwrap()
        .value
        .unwrap()
        .parse()
        .unwrap()
}

async fn upsert_setting(
    connection: &mut SqliteConnection,
    key: &str,
    value: Option<String>,
    system_id: Option<i64>,
) {
    match find_setting_by_key(connection, key, system_id).await {
        Some(setting) => update_setting(connection, setting.id, value).await,
        None => create_setting(connection, key, value, system_id).await,
    };
}

pub async fn set_bool(
    connection: &mut SqliteConnection,
    key: &str,
    value: bool,
    system_id: Option<i64>,
) {
    upsert_setting(connection, key, Some(value.to_string()), system_id).await;
}

pub async fn get_integer(
    connection: &mut SqliteConnection,
    key: &str,
    system_id: Option<i64>,
) -> Option<usize> {
    get_setting(connection, key, system_id)
        .await
        .unwrap()
        .value
        .map(|value| value.parse().unwrap())
}

pub async fn set_integer(
    connection: &mut SqliteConnection,
    key: &str,
    value: usize,
    system_id: Option<i64>,
) {
    upsert_setting(connection, key, Some(value.to_string()), system_id).await;
}

pub async fn get_list(
    connection: &mut SqliteConnection,
    key: &str,
    system_id: Option<i64>,
) -> Vec<String> {
    match get_setting(connection, key, system_id).await {
        Some(setting) => match setting.value {
            Some(value) => value.split(LIST_SEPARATOR).map(|s| s.to_owned()).collect(),
            None => vec![],
        },
        None => vec![],
    }
}

/// The regions of an entry of a [`REGION_LISTS`] setting.
pub(crate) fn parse_regions(value: &str) -> Result<Vec<Region>> {
    Region::try_from_tosec_region(value).with_context(|| {
        format!(
            "\"{value}\" is not a two-letter region code, such as US; add regions one at a time"
        )
    })
}

pub(crate) fn is_list(key: &str) -> bool {
    LISTS.contains(&key) || choice_list_options(key).is_some()
}

fn check_list_entry(key: &str, value: &str) -> Result<()> {
    if let Some(options) = choice_list_options(key) {
        if !options.contains(&value) {
            bail!("\"{value}\" is not a valid choice for \"{key}\"; valid: {options:?}");
        }
    } else if !LISTS.contains(&key) {
        bail!("Only list settings support --add");
    }
    if REGION_LISTS.contains(&key) {
        parse_regions(value)?;
    }
    Ok(())
}

/// Replaces all the entries of a list, in the order given where it matters.
#[cfg(feature = "mcp")]
pub async fn replace_list(
    connection: &mut SqliteConnection,
    key: &str,
    values: &[&str],
    system_id: Option<i64>,
) -> Result<()> {
    let mut list: Vec<String> = vec![];
    for value in values {
        check_list_entry(key, value)?;
        if !list.iter().any(|entry| entry == value) {
            list.push(value.to_string());
        }
    }
    if !SORTED_LISTS.contains(&key) {
        list.sort();
    }
    set_list(connection, key, &list, system_id).await;
    Ok(())
}

pub async fn add_to_list(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    key: &str,
    value: &str,
    system_id: Option<i64>,
) -> Result<()> {
    check_list_entry(key, value)?;

    let mut list = get_list(connection, key, system_id).await;
    if !list.contains(&String::from(value)) {
        list.push(value.to_owned());
        if !SORTED_LISTS.contains(&key) {
            list.sort();
        }
        set_list(connection, key, &list, system_id).await;
    } else {
        print_skip(progress_bar, "Value already in list");
    }
    Ok(())
}

pub async fn remove_from_list(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    key: &str,
    value: &str,
    system_id: Option<i64>,
) -> Result<()> {
    if is_list(key) {
        let mut list = get_list(connection, key, system_id).await;
        if list.contains(&String::from(value)) {
            list.remove(list.iter().position(|v| v == value).unwrap());
            set_list(connection, key, &list, system_id).await;
        } else {
            print_warning(progress_bar, "Value not found in list");
        }
    } else {
        bail!("Only list settings support --remove");
    }
    Ok(())
}

async fn set_list(
    connection: &mut SqliteConnection,
    key: &str,
    value: &[String],
    system_id: Option<i64>,
) {
    let value = if value.is_empty() {
        None
    } else {
        Some(value.join(LIST_SEPARATOR))
    };
    upsert_setting(connection, key, value, system_id).await;
}

pub async fn get_directory(
    connection: &mut SqliteConnection,
    key: &str,
    system_id: Option<i64>,
) -> Option<PathBuf> {
    match get_setting(connection, key, system_id).await {
        Some(p) => get_canonicalized_path(&p.value.unwrap()).await.ok(),
        None => None,
    }
}

pub async fn set_directory<P: AsRef<Path>>(
    connection: &mut SqliteConnection,
    key: &str,
    value: &P,
    system_id: Option<i64>,
) {
    // the database stores text: a path that is not valid UTF-8 cannot be
    // stored, and a lossy stand-in would point somewhere else
    let Some(value) = value.as_ref().to_str() else {
        log::warn!(
            "Refusing to store \"{key}\": \"{}\" is not valid UTF-8",
            value.as_ref().display()
        );
        return;
    };
    upsert_setting(connection, key, Some(value.to_owned()), system_id).await;
}

pub async fn get_string(
    connection: &mut SqliteConnection,
    key: &str,
    system_id: Option<i64>,
) -> Option<String> {
    get_setting(connection, key, system_id).await.unwrap().value
}

pub async fn set_string(
    connection: &mut SqliteConnection,
    key: &str,
    value: &str,
    system_id: Option<i64>,
) {
    upsert_setting(connection, key, Some(value.to_string()), system_id).await;
}

#[cfg(test)]
thread_local! {
    /// A test's own data directory, the environment being the whole
    /// process's: for the thread the test runs on only.
    pub static TEST_DATA_DIRECTORY: std::cell::RefCell<Option<PathBuf>> =
        const { std::cell::RefCell::new(None) };
}

/// Where oxyromon keeps its database and the keys it imports:
/// `OXYROMON_DATA_DIRECTORY`, or the platform's data directory.
pub fn get_data_directory() -> Result<PathBuf> {
    #[cfg(test)]
    if let Some(data_directory) = TEST_DATA_DIRECTORY.with_borrow(Clone::clone) {
        return Ok(data_directory);
    }
    match env::var("OXYROMON_DATA_DIRECTORY") {
        Ok(data_directory) => Ok(PathBuf::from(data_directory)),
        Err(_) => Ok(dirs::data_dir()
            .context("No data directory to keep oxyromon's database in")?
            .join("oxyromon")),
    }
}

pub async fn get_rom_directory(connection: &mut SqliteConnection) -> PathBuf {
    let setting = get_setting(connection, "ROM_DIRECTORY", None)
        .await
        .and_then(|setting| setting.value);
    match setting {
        // a directory that is gone, as an unmounted disk's is, stays the setting:
        // the library is there again once the disk is back
        Some(setting) => get_canonicalized_path(&setting)
            .await
            .unwrap_or_else(|_| PathBuf::from(setting)),
        None => {
            let rom_directory = match env::var("OXYROMON_ROM_DIRECTORY") {
                Ok(rom_directory) => PathBuf::from(rom_directory),
                Err(_) => dirs::home_dir().unwrap().join("Emulation"),
            };
            set_directory(connection, "ROM_DIRECTORY", &rom_directory, None).await;
            rom_directory
        }
    }
}

/// The `ROM_DIRECTORY` of the system `system_id`, its own or else the global one,
/// or the global one for no system, when it is not a directory or is an empty one,
/// as an unmounted disk's is: its files are away, not missing.
pub async fn unreachable_rom_directory(
    connection: &mut SqliteConnection,
    system_id: Option<i64>,
) -> Option<PathBuf> {
    let setting = match system_id {
        Some(_) => find_setting_by_key(connection, "ROM_DIRECTORY", system_id).await,
        None => None,
    };
    let directory = match setting.and_then(|setting| setting.value) {
        Some(directory) => PathBuf::from(directory),
        None => get_rom_directory(connection).await,
    };
    // one that can't be read is no better than one that is gone
    let has_entries = match tokio::fs::read_dir(&directory).await {
        Ok(mut entries) => matches!(entries.next_entry().await, Ok(Some(_))),
        Err(_) => false,
    };
    (!has_entries).then_some(directory)
}

/// The `ROM_DIRECTORY` of the system `system_id`, or the global one when it
/// has none, or for no system.
pub async fn get_system_rom_directory(
    connection: &mut SqliteConnection,
    system_id: Option<i64>,
) -> PathBuf {
    match get_directory(connection, "ROM_DIRECTORY", system_id).await {
        Some(rom_directory) => rom_directory,
        None => get_rom_directory(connection).await,
    }
}

pub async fn get_tmp_directory(connection: &mut SqliteConnection) -> PathBuf {
    match get_setting(connection, "TMP_DIRECTORY", None).await {
        Some(setting) => {
            let setting = setting.value.unwrap();
            match get_canonicalized_path(&setting).await {
                Ok(tmp_directory) => tmp_directory,
                // a configured directory that went out of use, its drive
                // unmounted or the folder deleted, does not license sending
                // a disc-sized upload into the system directory, which is
                // RAM on many machines: keep the setting as the user left
                // it, so the write fails at the path they chose, and
                // succeeds again once the drive returns
                Err(_) => {
                    log::warn!("\"TMP_DIRECTORY\" set to \"{setting}\" cannot be used");
                    PathBuf::from(setting)
                }
            }
        }
        None => {
            let tmp_directory = match env::var("OXYROMON_TMP_DIRECTORY") {
                Ok(tmp_directory) => PathBuf::from(tmp_directory),
                Err(_) => env::temp_dir(),
            };
            set_directory(connection, "TMP_DIRECTORY", &tmp_directory, None).await;
            tmp_directory
        }
    }
}

cfg_if! {
    if #[cfg(test)] {
        /// A test's database, deleted with the journals SQLite leaves beside
        /// it: the pool is never closed, so its WAL outlives the connection.
        pub struct TestDatabase(tempfile::NamedTempFile);

        impl TestDatabase {
            pub fn new() -> Self {
                Self(tempfile::NamedTempFile::new().unwrap())
            }

            pub fn path(&self) -> &Path {
                self.0.path()
            }
        }

        impl Drop for TestDatabase {
            fn drop(&mut self) {
                for suffix in ["-wal", "-shm"] {
                    let mut journal = self.0.path().as_os_str().to_owned();
                    journal.push(suffix);
                    let _ = std::fs::remove_file(journal);
                }
            }
        }

        pub async fn set_rom_directory(connection: &mut SqliteConnection, rom_directory: PathBuf) -> PathBuf {
            set_directory(connection, "ROM_DIRECTORY", &rom_directory, None).await;
            rom_directory
        }

        pub async fn set_tmp_directory(connection: &mut SqliteConnection, tmp_directory: PathBuf) -> PathBuf {
            set_directory(connection, "TMP_DIRECTORY", &tmp_directory, None).await;
            tmp_directory
        }
    }
}

#[cfg(test)]
mod tests;
