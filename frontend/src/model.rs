//! Data types mirroring the GraphQL API responses (see `src/query.rs` on the
//! backend). Only the fields actually requested by the frontend are modeled.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub struct System {
    pub id: i64,
    pub name: String,
    pub description: String,
    pub completion: i64,
    pub merging: i64,
    pub arcade: bool,
    /// An import that names it adds the files it does not know.
    pub custom: bool,
    /// Games in the system that are complete (not trashed).
    pub games_complete: i64,
    /// Games in the system that are not trashed.
    pub games_total: i64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Hash)]
pub struct Game {
    pub id: i64,
    pub name: String,
    /// Null when the backend would only be repeating `name`.
    pub description: Option<String>,
    pub completion: i64,
    pub sorting: i64,
    /// Lowercased `name`, filled in once when the games are fetched. Not part
    /// of the API response; it exists so the name filter does not have to
    /// reallocate a lowercase copy of every game name on every keystroke.
    #[serde(skip)]
    pub name_lower: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Hash)]
pub struct Romfile {
    pub id: i64,
    pub path: String,
    /// The whole path, which only the selected game's files are asked for.
    #[serde(default, rename = "serverPath")]
    pub server_path: Option<String>,
    pub size: i64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Hash)]
pub struct Rom {
    pub id: i64,
    pub name: String,
    pub size: i64,
    pub crc: Option<String>,
    pub md5: Option<String>,
    pub sha1: Option<String>,
    pub romfile: Option<Romfile>,
    /// Only the games list's own query fills this in; a fetch that leaves it
    /// out (the game info modal's) reads it as false.
    #[serde(default)]
    pub ignored: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Setting {
    pub key: String,
    pub value: Option<String>,
    /// The system whose own value it is, none for the global one.
    pub system_id: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Dependency {
    pub name: String,
    pub version: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    pub version: String,
    pub dependencies: Vec<Dependency>,
    pub system_count: i64,
    pub game_count: i64,
    pub rom_count: i64,
}

/// The whole library's figures, for the statistics card; one system's are
/// in its info modal.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LibraryStats {
    pub systems: i64,
    pub games: i64,
    pub games_complete: i64,
    pub games_incomplete: i64,
    pub games_ignored: i64,
    pub roms: i64,
    pub romfiles: i64,
    pub patches: i64,
    pub total_original_size: i64,
    pub one_region_original_size: i64,
    pub total_actual_size: i64,
    pub one_region_actual_size: i64,
    pub store_dedup_saved: Option<i64>,
    pub store_parity_cost: Option<i64>,
}

/// A system's games as [`LibraryStats`] counts them.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SystemGameCounts {
    pub system_id: i64,
    pub complete: i64,
    pub incomplete: i64,
    pub wanted: i64,
    pub ignored: i64,
}

/// One system, with the figures its info modal shows and no other list
/// needs: the DAT it was imported from, and the four sizes. Mirrors the
/// response shape of `fetch_system_details`: the system's own facts are
/// nested under `system`, the four sizes are root siblings, and the store
/// answers under the server's own key, `systemStore`.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SystemDetails {
    pub system: SystemFacts,
    pub total_original_size: i64,
    pub one_region_original_size: i64,
    pub total_actual_size: i64,
    pub one_region_actual_size: i64,
    #[serde(rename = "systemStore")]
    pub store: Option<StoreInfo>,
}

/// The system part of the info modal's payload: what the row menu's query
/// selects under `system`, and nothing the lists already carry. `name` and
/// `version` are the DAT it was imported from — the system row keeps both;
/// the GraphQL `header` field is the header rule, which most DATs have none of.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SystemFacts {
    pub name: String,
    pub version: String,
    pub games_complete: i64,
    pub games_total: i64,
    pub completion: i64,
}

/// The ORE store beneath a system: its path and weight, what it saves and
/// costs as a whole, this system's part of both, and every system that
/// shares it.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StoreInfo {
    pub path: String,
    pub size: i64,
    pub dedup_saved: i64,
    pub parity_cost: i64,
    pub system_dedup_saved: i64,
    pub system_parity_cost: i64,
    pub systems: Vec<String>,
}

/// What one game weighs: what its DAT declares, what it weighs on disk,
/// and — its files being OREs — what it owns, shares, and would weigh
/// detached.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GameSizes {
    pub original_size: i64,
    pub actual_size: i64,
    pub ore_own: Option<i64>,
    pub ore_share: Option<i64>,
    pub ore_standalone: Option<i64>,
}

/// What an ORE records about itself, and what rebuilding it with today's
/// keys and settings would change, for the ROM info modal.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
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
    pub outdated: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct OreArea {
    pub kind: String,
    pub count: i64,
    pub bytes: i64,
    pub codec: Option<String>,
    pub keyreq: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct OreStep {
    pub id: String,
    pub bytes: Option<i64>,
    pub verified: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct OreHash {
    pub view: String,
    pub algo: String,
    pub value: String,
}

/// One entry in the server’s current job list.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Hash)]
pub struct ActiveJob {
    pub id: u64,
    pub label: String,
    pub running: bool,
}

/// The categories of files and records to purge.
#[derive(Clone, Copy, Default, PartialEq, Serialize)]
pub struct PurgeSelection {
    pub missing: bool,
    pub orphan: bool,
    pub trash: bool,
    pub foreign: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PurgeReason {
    Missing,
    Trashed,
    Orphan,
    UpdatePartition,
    Store,
    Foreign,
}

impl PurgeReason {
    pub fn label(self) -> &'static str {
        match self {
            PurgeReason::Missing => "Records to forget: the file is gone",
            PurgeReason::Trashed => "In a Trash folder",
            PurgeReason::Orphan => "Used by no game",
            PurgeReason::UpdatePartition => "Wii U update partitions no game will use",
            PurgeReason::Store => "ORE stores no game will use, with all they hold",
            PurgeReason::Foreign => "Not tracked by oxyROMon",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PurgeCandidate {
    pub reason: PurgeReason,
    pub root: String,
    pub path: String,
    pub size: i64,
}

/// What a purge would do, sorted by reason.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PurgePlan {
    pub fingerprint: String,
    pub candidates: Vec<PurgeCandidate>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SortDestination {
    OneRegion,
    System,
    Trash,
}

impl SortDestination {
    /// What may need a second look first.
    pub const ALL: [Self; 3] = [Self::Trash, Self::OneRegion, Self::System];

    pub fn label(self) -> &'static str {
        match self {
            Self::OneRegion => "To the 1G1R folder",
            Self::System => "To the system folder",
            Self::Trash => "To Trash",
        }
    }
}

/// Another release a planned file is of.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SharedRelease {
    pub name: String,
    pub why: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlannedMove {
    pub release: String,
    pub from: String,
    pub to: String,
    pub destination: SortDestination,
    pub copy: bool,
    pub restored: bool,
    pub why: String,
    pub shared_with: Vec<SharedRelease>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemSortPlan {
    pub name: String,
    pub unchanged: i64,
    pub changed_games: usize,
    pub clone_stubs: bool,
    pub moves: Vec<PlannedMove>,
}

/// What a sort would do.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SortPlan {
    pub fingerprint: String,
    pub systems: Vec<SystemSortPlan>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ExampleRelease {
    pub id: i64,
    pub name: String,
    pub owned: bool,
    pub destination: SortDestination,
    pub why: String,
}

/// Where the preferences file each release of one title.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SortExample {
    pub system: String,
    pub releases: Vec<ExampleRelease>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SortPreview {
    pub example: Option<SortExample>,
    /// The systems whose releases 1G1R has nothing to group by.
    pub ungrouped: Vec<String>,
}

/// The regions 1G1R picks from, best first, and those kept whole.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SortRegions {
    pub one: Vec<String>,
    pub all: Vec<String>,
}

/// Notification shown in the bell dropdown / toast.
#[derive(Clone, Debug, PartialEq)]
pub struct Notification {
    pub id: u64,
    pub message: String,
    pub kind: NotificationKind,
    /// When it arrived, ISO 8601. Stored as an instant rather than a formatted
    /// string so the bell can show it as "3 minutes ago" and keep that current.
    pub time: String,
    /// What became of each file, for a ROM import.
    pub import: Option<ImportReport>,
    /// What became of each file, for a check.
    pub report: Option<FileReport>,
}

/// What converting a system would find.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ConversionPlan {
    pub directory: String,
    /// Games left out as they miss files.
    pub incomplete: i64,
    /// The size of the largest game's files.
    pub largest: i64,
    pub current: Vec<FormatCount>,
    pub targets: Vec<ConversionTarget>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct FormatCount {
    pub format: String,
    pub games: i64,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ConversionTarget {
    pub format: String,
    pub convertible: i64,
    pub already: i64,
    pub unsupported: i64,
}

/// What a check or a conversion found, the files that did not simply pass by what became of
/// them. The server lists at most 100 of each, and counts them all.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct FileReport {
    pub sections: Vec<FileReportSection>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct FileReportSection {
    pub label: String,
    pub next_step: String,
    pub count: usize,
    pub files: Vec<ReportedFile>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ReportedFile {
    pub path: String,
    pub reason: String,
}

/// What a ROM import did. The server lists at most 100 files, of 100 members
/// each, and 100 games, and counts them all.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ImportReport {
    pub file_count: usize,
    pub member_count: usize,
    pub game_count: usize,
    pub unmatched: usize,
    /// Of the files inside archives.
    pub unmatched_members: usize,
    pub files: Vec<ImportedFile>,
    pub games: Vec<ImportedGame>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ImportedFile {
    pub name: String,
    pub outcome: ImportOutcome,
    pub reason: Option<String>,
    #[serde(default)]
    pub member_count: usize,
    #[serde(default)]
    pub members: Vec<ImportedFile>,
}

impl ImportReport {
    /// Whether a DAT may be missing. The manual beside the ROM of an archive
    /// that was added is no reason to look for one.
    pub fn is_missing_dat(&self) -> bool {
        self.unmatched > 0 || (self.games.is_empty() && self.unmatched_members > 0)
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ImportedGame {
    pub id: i64,
    pub system_id: i64,
    pub name: String,
    pub complete: bool,
    /// Added to a custom system, rather than matched.
    pub new: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportOutcome {
    Added,
    Present,
    Unmatched,
    NeedsChoice,
    Failed,
}

impl ImportOutcome {
    pub fn label(self) -> &'static str {
        match self {
            ImportOutcome::Added => "Added",
            ImportOutcome::Present => "Already present",
            ImportOutcome::Unmatched => "No match",
            ImportOutcome::NeedsChoice => "Several matches",
            ImportOutcome::Failed => "Failed",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotificationKind {
    Info,
    Success,
    Warning,
    Error,
}

impl NotificationKind {
    /// The Web Awesome colour variant that carries this meaning.
    pub fn variant(self) -> &'static str {
        match self {
            NotificationKind::Info => "brand",
            NotificationKind::Success => "success",
            NotificationKind::Warning => "warning",
            NotificationKind::Error => "danger",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            NotificationKind::Info => "circle-info",
            NotificationKind::Success => "circle-check",
            NotificationKind::Warning => "triangle-exclamation",
            NotificationKind::Error => "circle-exclamation",
        }
    }
}

#[derive(Deserialize)]
pub struct Identification {
    pub identify: Vec<String>,
}
