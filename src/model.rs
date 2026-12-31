use anyhow::Result;
#[cfg(feature = "server")]
use async_graphql::{Enum, SimpleObject};
use num_derive::FromPrimitive;
use regex::Regex;
use serde::{Deserialize, Deserializer, Serialize};
use sqlx::{FromRow, Type};
use std::sync::LazyLock;

#[derive(Clone, Copy, FromPrimitive, Type, Eq, PartialEq)]
#[cfg_attr(feature = "server", derive(Enum))]
#[repr(i8)]
pub enum Merging {
    Split = 0,
    NonMerged = 1,
    FullNonMerged = 2,
    Merged = 3,
    FullMerged = 4,
}

#[derive(Clone, FromRow)]
#[cfg_attr(feature = "server", derive(SimpleObject))]
#[cfg_attr(feature = "server", graphql(complex))]
// Some fields are only read by the GraphQL layer.
#[cfg_attr(not(feature = "server"), allow(dead_code))]
pub struct System {
    pub id: i64,
    pub name: String,
    pub custom_name: Option<String>,
    pub custom_extension: Option<String>,
    pub description: String,
    pub version: String,
    pub url: Option<String>,
    pub completion: i64,
    pub arcade: bool,
    pub merging: i64,
    /// Games in the system that are complete (not trashed).
    pub games_complete: i64,
    /// Games in the system that are not trashed.
    pub games_total: i64,
}

#[cfg_attr(feature = "server", derive(Clone, SimpleObject))]
#[cfg_attr(not(feature = "server"), allow(dead_code))]
pub struct Header {
    pub id: i64,
    pub name: String,
    pub version: String,
    pub size: i64,
    pub system_id: i64,
}

#[cfg_attr(feature = "server", derive(Clone, SimpleObject))]
#[cfg_attr(not(feature = "server"), allow(dead_code))]
pub struct Rule {
    pub id: i64,
    pub start_byte: i64,
    pub hex_value: String,
    pub header_id: i64,
}

#[derive(FromPrimitive, Type, Clone, Copy)]
#[cfg_attr(feature = "server", derive(Enum, Eq, PartialEq))]
#[repr(i8)]
pub enum Sorting {
    AllRegions = 0,
    OneRegion = 1,
    Ignored = 2,
}

#[derive(FromPrimitive, Type)]
#[cfg_attr(feature = "server", derive(Clone, Copy, Enum, Eq, PartialEq))]
#[repr(i8)]
pub enum Completion {
    None = 0,
    Partial = 1,
    Full = 2,
}

#[derive(Clone, FromRow)]
#[cfg_attr(feature = "server", derive(SimpleObject))]
#[cfg_attr(feature = "server", graphql(complex))]
#[cfg_attr(not(feature = "server"), allow(dead_code))]
pub struct Game {
    pub id: i64,
    pub name: String,
    // Resolved by hand in `query.rs`, which omits it when it would only repeat
    // `name`. For a console DAT that is nearly every game, and the duplicate
    // accounts for a third of the response for a large system.
    #[cfg_attr(feature = "server", graphql(skip))]
    pub description: String,
    pub comment: Option<String>,
    pub external_id: Option<String>,
    pub device: bool,
    pub bios: bool,
    pub jbfolder: bool,
    pub regions: String,
    pub sorting: i64,
    pub completion: i64,
    pub system_id: i64,
    pub parent_id: Option<i64>,
    pub bios_id: Option<i64>,
    pub playlist_id: Option<i64>,
    // The DAT's categories, joined with `|`, for `DISCARD_CATEGORIES`.
    #[cfg_attr(feature = "server", graphql(skip))]
    pub categories: Option<String>,
    #[cfg_attr(feature = "server", graphql(skip))]
    #[sqlx(try_from = "String")]
    pub serials: Serials,
    #[cfg_attr(feature = "server", graphql(skip))]
    pub version: Option<String>,
    // Whether the game came from an `import-dats --into` supplement instead of
    // an official DAT: an official import never deletes it, unless it now
    // lists a game with the same ROM set, which replaces it.
    pub custom: bool,
}

/// A game's serials, as `clean_serials` made them, stored in
/// `games.serials` joined with `|`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Serials(pub Vec<String>);

impl From<String> for Serials {
    fn from(joined: String) -> Self {
        Serials(
            joined
                .split('|')
                .filter(|serial| !serial.is_empty())
                .map(String::from)
                .collect(),
        )
    }
}

impl std::ops::Deref for Serials {
    type Target = Vec<String>;
    fn deref(&self) -> &Vec<String> {
        &self.0
    }
}

/// A Sony serial, four letters and five digits whatever separates them, as
/// the console names the game: `BLES-01763GH`, `BCUS: 90660` and
/// `BLES -01772/ ANTHO#` are `BLES01763`, `BCUS90660` and `BLES01772`.
static SONY_SERIAL_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([A-Z]{4})[^A-Z0-9]*([0-9]{5})").unwrap());

/// A DAT's serials as they compare: each of a comma-separated list, uppercase,
/// each once. A Sony serial is its letters and digits alone, as an IRD names
/// it, and any other is without what follows a `/` or `#` (a region, an
/// edition, or anything else) and without separators.
pub fn clean_serials(serials: &str) -> Vec<String> {
    let mut cleaned: Vec<String> = Vec::new();
    for serial in serials.split(',') {
        let serial = serial.trim().to_uppercase();
        let serial: String = match SONY_SERIAL_REGEX.captures(&serial) {
            Some(captures) => format!("{}{}", &captures[1], &captures[2]),
            None => serial
                .split(['/', '#'])
                .next()
                .unwrap_or_default()
                .chars()
                .filter(|c| c.is_alphanumeric())
                .collect(),
        };
        if !serial.is_empty() && !cleaned.contains(&serial) {
            cleaned.push(serial);
        }
    }
    cleaned
}

fn deserialize_serials<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(clean_serials(&String::deserialize(deserializer)?))
}

#[cfg(feature = "server")]
#[derive(Clone, SimpleObject)]
pub struct Dependency {
    pub name: String,
    pub version: Option<String>,
}

#[cfg(feature = "server")]
#[derive(Clone, FromRow, SimpleObject)]
pub struct GameInformation {
    pub title: String,
    pub regions: Vec<String>,
    pub languages: Vec<String>,
    pub release: Option<String>,
    pub flags: Vec<String>,
}

/// The ORE store a system's thin OREs live in, as the web's system info
/// modal shows it: what the store weighs and saves as a whole, what part
/// of that this system's games account for — the same ledger as the
/// per-system `storeDedupSaved` and `storeParityCost` — and every system
/// sharing it, which `GROUP_SUBSYSTEMS` makes more than one.
#[cfg(feature = "server")]
#[derive(Clone, SimpleObject)]
pub struct StoreInfo {
    /// Absolute path of the store directory.
    pub path: String,
    /// Bytes of files in it: segments, index, everything.
    pub size: i64,
    /// What its dedup keeps from being stored twice.
    pub dedup_saved: i64,
    /// What its parity footers add.
    pub parity_cost: i64,
    /// This system's part of `dedup_saved`.
    pub system_dedup_saved: i64,
    /// This system's part of `parity_cost`.
    pub system_parity_cost: i64,
    /// Every system whose thin OREs share this store, this one named too.
    pub systems: Vec<String>,
}

/// The whole library at a glance, as the web's statistics card shows it.
/// Games and their completion leave out the ones sorting ignored, as the
/// systems' own counts do; `games_ignored` counts those.
#[derive(Clone, Default)]
#[cfg_attr(feature = "server", derive(SimpleObject))]
#[cfg_attr(not(feature = "server"), allow(dead_code))]
pub struct LibraryStats {
    pub systems: i64,
    pub games: i64,
    pub games_complete: i64,
    pub games_incomplete: i64,
    pub games_ignored: i64,
    pub roms: i64,
    /// Distinct files holding at least one ROM.
    pub romfiles: i64,
    /// Patches imported, for every ROM.
    pub patches: i64,
    pub total_original_size: i64,
    pub one_region_original_size: i64,
    pub total_actual_size: i64,
    pub one_region_actual_size: i64,
    /// What every store's dedup saves; null when no system has a store.
    pub store_dedup_saved: Option<i64>,
    /// What every store's parity costs; null as above.
    pub store_parity_cost: Option<i64>,
}

/// A system's games as [`LibraryStats`] counts them.
#[cfg(feature = "server")]
#[derive(Clone, Debug, PartialEq, SimpleObject)]
pub struct SystemGameCounts {
    pub system_id: i64,
    pub complete: i64,
    pub incomplete: i64,
    pub wanted: i64,
    /// Those a sort discards, in no other count.
    pub ignored: i64,
}

/// What one game weighs, as the web's game info modal shows it: the two
/// figures every game has, and the three a thin ORE in a store adds.
#[cfg(feature = "server")]
#[derive(Clone, SimpleObject)]
pub struct GameSizes {
    /// What its DAT declares: the sum of its ROMs' sizes.
    pub original_size: i64,
    /// What it weighs on disk: its files, a thin ORE's its share of
    /// its store.
    pub actual_size: i64,
    /// What deleting it frees once the store is compacted; null when
    /// none of its files is a thin ORE.
    pub ore_own: Option<i64>,
    /// Its share of its stores' chunks; null as above.
    pub ore_share: Option<i64>,
    /// What it would weigh detached; null as above.
    pub ore_standalone: Option<i64>,
}

#[derive(Clone, FromRow)]
#[cfg_attr(feature = "server", derive(SimpleObject))]
#[cfg_attr(feature = "server", graphql(complex))]
#[cfg_attr(not(feature = "server"), allow(dead_code))]
pub struct Rom {
    pub id: i64,
    pub name: String,
    pub bios: bool,
    pub disk: bool,
    pub size: i64,
    pub crc: Option<String>,
    pub md5: Option<String>,
    pub sha1: Option<String>,
    pub rom_status: Option<String>,
    pub game_id: i64,
    pub romfile_id: Option<i64>,
    pub parent_id: Option<i64>,
    pub original: bool,
}

#[derive(FromRow)]
#[cfg_attr(feature = "server", derive(Clone, SimpleObject))]
#[cfg_attr(not(feature = "server"), allow(dead_code))]
pub struct Patch {
    pub id: i64,
    pub name: String,
    pub index: i64,
    pub rom_id: i64,
    pub romfile_id: i64,
}

#[derive(FromPrimitive, Type)]
#[cfg_attr(feature = "server", derive(Clone, Copy, Enum, Eq, PartialEq))]
#[repr(i8)]
pub enum RomfileType {
    Romfile = 0,
    Playlist = 1,
    Patch = 2,
    /// An empty ZIP named after a merged arcade clone, beside its parent's.
    Stub = 3,
}

#[derive(FromRow, PartialEq, Eq)]
#[cfg_attr(feature = "server", derive(Clone, SimpleObject))]
#[cfg_attr(feature = "server", graphql(complex))]
pub struct Romfile {
    pub id: i64,
    pub path: String,
    pub size: i64,
    pub parent_id: Option<i64>,
    pub romfile_type: i64,
    pub system_id: Option<i64>,
}

#[derive(FromRow)]
#[cfg_attr(feature = "server", derive(Clone, SimpleObject))]
#[cfg_attr(not(feature = "server"), allow(dead_code))]
pub struct Setting {
    pub id: i64,
    pub key: String,
    pub value: Option<String>,
    pub system_id: Option<i64>,
}

/// A system `REGIONS_ONE` and `REGIONS_ALL` sort, unlike an arcade one.
#[cfg(feature = "server")]
pub struct SortableSystem {
    pub id: i64,
    pub name: String,
    /// Whether it has a complete game.
    pub owned: bool,
    /// Whether its DAT groups the releases of a title.
    pub grouped: bool,
}

/// How a clone list title's search term finds games
#[derive(Clone, Copy, FromPrimitive, Eq, PartialEq)]
#[repr(i8)]
pub enum CloneListNameType {
    /// The title `INFER_CLONES` groups games by
    Short = 0,
    /// The full name
    Full = 1,
    /// A regex searched in the name, ignoring case
    Regex = 2,
}

/// A title of a clone list group, or one of its filters: when the game's
/// regions and languages include all those listed and its name matches the
/// pattern, the filter's group and priority apply instead of the title's
#[derive(FromRow)]
pub struct CloneListTitle {
    pub id: i64,
    pub group_name: String,
    pub search_term: String,
    pub name_type: i64,
    pub priority: i64,
    pub match_regions: Option<String>,
    pub match_languages: Option<String>,
    pub match_string: Option<String>,
}

#[derive(Deserialize)]
pub struct ProfileXml {
    #[serde(alias = "datfile")]
    pub systems: Vec<SystemXml>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename = "datafile")]
pub struct DatfileXml {
    /// absent from MAME's -listxml output, which `parse_dat` fills in
    #[serde(rename = "header", default)]
    pub system: SystemXml,
    /// only set by MAME's -listxml output, on its `<mame>` root
    #[serde(rename = "@build", default, skip_serializing)]
    pub build: Option<String>,
    #[serde(rename = "game", default)]
    pub games: Vec<GameXml>,
    #[serde(rename = "machine", default)]
    pub machines: Vec<GameXml>,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(rename = "header")]
pub struct SystemXml {
    pub name: String,
    pub description: String,
    pub version: String,
    pub date: Option<String>,
    pub author: Option<String>,
    #[serde(rename = "clrmamepro", default)]
    pub clrmamepros: Vec<ClrMameProXml>,
    pub url: Option<String>,
    /// `create-dats` signs its DATs with one.
    #[serde(rename = "comment", default)]
    pub comments: Vec<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename = "clrmamepro")]
pub struct ClrMameProXml {
    #[serde(rename = "@header")]
    pub header: Option<String>,
}

fn string_to_bool<'de, D>(deserializer: D) -> Result<bool, D::Error>
where
    D: Deserializer<'de>,
{
    let s = String::deserialize(deserializer)?;
    Ok(s == "yes")
}

#[derive(Deserialize, Serialize)]
#[serde(rename = "game")]
pub struct GameXml {
    #[serde(rename = "@name")]
    pub name: String,
    pub description: String,
    #[serde(skip_serializing)]
    pub comment: Option<String>,
    // No-Intro's schema allows any number, Redump DATs give one
    #[serde(rename = "category", default, skip_serializing)]
    pub categories: Vec<String>,
    // Redump's, comma-separated, cleaned as they are read
    // written by create-dats for the Switch titles it reads, at most one
    #[serde(
        rename = "serial",
        default,
        deserialize_with = "deserialize_serials",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub serials: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(rename = "@cloneof", skip_serializing_if = "Option::is_none")]
    pub cloneof: Option<String>,
    #[serde(rename = "@romof", skip_serializing)]
    pub romof: Option<String>,
    #[serde(
        rename = "@isdevice",
        deserialize_with = "string_to_bool",
        default,
        skip_serializing
    )]
    pub isdevice: bool,
    #[serde(
        rename = "@isbios",
        deserialize_with = "string_to_bool",
        default,
        skip_serializing
    )]
    pub isbios: bool,
    #[serde(rename = "rom", default)]
    pub roms: Vec<RomXml>,
    #[serde(rename = "disk", default)]
    pub disks: Vec<RomXml>,
}

fn empty_string_to_zero<'de, D>(deserializer: D) -> Result<i64, D::Error>
where
    D: Deserializer<'de>,
{
    let s = String::deserialize(deserializer)?;
    s.parse::<i64>().or_else(|_| Ok(0))
}

/// A ROM's name with `/` for its separators: a Windows tool's DAT, such as
/// No-Intro's NoNpDrm one, writes `PCSG00102\eboot.bin` for a file in a
/// folder, which Unix would take for one name.
fn deserialize_rom_name<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(String::deserialize(deserializer)?.replace('\\', "/"))
}

#[derive(Deserialize, Serialize)]
#[serde(rename = "rom")]
pub struct RomXml {
    #[serde(rename = "@name", deserialize_with = "deserialize_rom_name")]
    pub name: String,
    #[serde(rename = "@merge", skip_serializing)]
    pub merge: Option<String>,
    #[serde(rename = "@size", default, deserialize_with = "empty_string_to_zero")]
    pub size: i64,
    #[serde(rename = "@crc")]
    pub crc: Option<String>,
    #[serde(rename = "@md5")]
    pub md5: Option<String>,
    #[serde(rename = "@sha1")]
    pub sha1: Option<String>,
    #[serde(rename = "@status", skip_serializing)]
    pub status: Option<String>,
}

#[derive(Deserialize)]
pub struct DetectorXml {
    pub name: String,
    pub version: String,
    pub rule: RuleXml,
}

#[derive(Deserialize)]
pub struct RuleXml {
    #[serde(rename = "@start_offset")]
    pub start_offset: String,
    pub data: Vec<DataXml>,
}

#[derive(Deserialize)]
pub struct DataXml {
    #[serde(rename = "@offset")]
    pub offset: String,
    #[serde(rename = "@value")]
    pub value: String,
}

/// A Retool clone list, of which `import-clone-lists` reads the groups' titles
/// and supersets
#[derive(Deserialize)]
pub struct CloneListJson {
    pub description: CloneListDescriptionJson,
    #[serde(default)]
    pub variants: Vec<CloneListVariantJson>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloneListDescriptionJson {
    pub name: String,
    pub last_updated: String,
}

#[derive(Deserialize)]
pub struct CloneListVariantJson {
    pub group: String,
    #[serde(default)]
    pub titles: Vec<CloneListVariantTitleJson>,
    #[serde(default)]
    pub supersets: Vec<CloneListVariantTitleJson>,
    #[serde(default)]
    pub compilations: Vec<serde_json::Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloneListVariantTitleJson {
    pub search_term: String,
    pub name_type: Option<String>,
    pub priority: Option<i64>,
    #[serde(default)]
    pub filters: Vec<CloneListFilterJson>,
}

#[derive(Deserialize)]
pub struct CloneListFilterJson {
    pub conditions: CloneListConditionsJson,
    pub results: CloneListResultsJson,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloneListConditionsJson {
    pub match_regions: Option<Vec<String>>,
    pub match_languages: Option<Vec<String>>,
    pub match_string: Option<String>,
    pub region_order: Option<serde_json::Value>,
}

#[derive(Deserialize)]
pub struct CloneListResultsJson {
    pub group: Option<String>,
    pub priority: Option<i64>,
}

/// An annotated release, one row per SHA1: `import-metadata`'s entry as
/// stored, read back by the tests that check an import
#[cfg_attr(not(test), allow(dead_code))]
#[derive(Debug, FromRow, PartialEq)]
pub struct AnnotationRelease {
    pub sha1: String,
    pub name: String,
    pub languages: String,
    pub refresh_rate: Option<String>,
}

/// An oxyromon-metadata annotation file, of which `import-metadata` reads the
/// per-release languages and refresh rates the DAT names don't carry
#[derive(Deserialize)]
pub struct AnnotationsJson {
    pub version: String,
    // The system and group are in the file name; the file repeats them for
    // its human readers, and the import warns when they disagree
    #[serde(default)]
    pub system: Option<String>,
    #[serde(default)]
    pub group: Option<String>,
    /// Whether the system has a video standard, where refresh rate matters
    #[serde(default)]
    pub video_standard: bool,
    // required: a file without it would wipe the stored annotations
    pub releases: Vec<AnnotationReleaseJson>,
}

/// One annotated release: `import-metadata` writes a row per SHA1, a release
/// matching a game that holds all of its SHA1s
#[derive(Deserialize)]
pub struct AnnotationReleaseJson {
    pub name: String,
    #[serde(default)]
    pub sha1: Vec<String>,
    #[serde(default)]
    pub languages: Vec<String>,
    pub refresh_rate: Option<String>,
}

/// What an ORE records about itself, `ore_rs::Details`, and what rebuilding
/// it today would change, for the web UI and MCP.
#[cfg(feature = "mcp")]
#[derive(Serialize)]
#[cfg_attr(feature = "server", derive(Clone, SimpleObject))]
pub struct OreDetails {
    pub tool: String,
    pub media: String,
    pub platform: String,
    pub file_name: Option<String>,
    pub profile: String,
    pub codec: String,
    pub level: i64,
    pub group_size: i64,
    pub chunker: String,
    pub size: i64,
    pub file_size: i64,
    pub records: i64,
    pub store: Option<String>,
    pub file_index: bool,
    pub decrypt_policy: Option<String>,
    pub ticket: Option<String>,
    pub areas: Vec<OreArea>,
    pub ledger: Vec<OreStep>,
    pub identity: Vec<OreHash>,
    /// Why rebuilding it would give a different ORE; empty when it would not.
    pub outdated: Vec<String>,
}

#[cfg(feature = "mcp")]
#[derive(Serialize)]
#[cfg_attr(feature = "server", derive(Clone, SimpleObject))]
pub struct OreArea {
    pub kind: String,
    pub count: i64,
    pub bytes: i64,
    pub codec: Option<String>,
    pub keyreq: Option<String>,
}

#[cfg(feature = "mcp")]
#[derive(Serialize)]
#[cfg_attr(feature = "server", derive(Clone, SimpleObject))]
pub struct OreStep {
    pub id: String,
    pub bytes: Option<i64>,
    pub verified: bool,
}

#[cfg(feature = "mcp")]
#[derive(Serialize)]
#[cfg_attr(feature = "server", derive(Clone, SimpleObject))]
pub struct OreHash {
    pub view: String,
    pub algo: String,
    pub value: String,
}
