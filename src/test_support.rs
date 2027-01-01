use super::chd::AsChd;
use super::check_roms;
use super::common::{CommonRomfile, FromPath, create_or_update_romfile};
use super::compact_roms;
use super::config;
use super::config::{
    TestDatabase, add_to_list, set_bool, set_directory, set_rom_directory, set_string,
    set_tmp_directory,
};
use super::convert_roms;
use super::create_dats;
use super::database::{
    create_romfile, delete_romfile_by_id, establish_connection, find_games, find_romfiles,
    find_romfiles_by_system_id, find_roms_by_game_id_no_parents,
    find_roms_with_romfile_by_system_id, find_systems, update_rom_romfile, update_romfile,
};
use super::download_dats;
use super::export_roms;
use super::generate_playlists;
use super::import_clone_lists;
use super::import_dats;
use super::import_irds;
use super::import_keys;
use super::import_metadata;
use super::import_patches;
use super::import_roms;
use super::model::{Romfile, RomfileType, System};
use super::purge_games;
use super::purge_irds;
use super::purge_roms;
use super::purge_systems;
use super::rebuild_roms;
use super::sort_roms;
use super::util::{compute_system_completion, get_system_directory};
use super::xso::XsoType;
use anyhow::Result;
use indicatif::{ProgressBar, ProgressDrawTarget, TermLike};
use sqlx::Connection;
#[cfg(feature = "server")]
use sqlx::SqlitePool;
use sqlx::pool::PoolConnection;
use sqlx::sqlite::{Sqlite, SqliteConnection};
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};
use tempfile::TempDir;
use tokio::io::AsyncWriteExt;

/// The dat nearly every matrix cell imports.
pub const DAT: &str = "Test System (20200721).dat";
/// The dat for the GameCube/Wii cells.
pub const RVZ_DAT: &str = "Test System (20230618) (RVZ).dat";
/// The dat for the Wii U cells.
pub const WUD_DAT: &str = "Test System (20261025) (WUD).dat";
/// The dat for the Wii U title cells.
pub const CDN_DAT: &str = "Test System (20261025) (CDN).dat";
/// The dat for the Amiga cells.
pub const AMIGA_DAT: &str = "Commodore - Amiga (20261125).dat";
/// The dat for the Switch cells.
pub const NSP_DAT: &str = "Test System (20261209) (NSP).dat";
/// The dat for the hard disk cells.
pub const HD_DAT: &str = "Test System (20261209) (HD).dat";
/// The dat for the LaserDisc cells: the AVI a CHD made from the fixture
/// extracts to.
pub const LD_DAT: &str = "Test System (20261209) (LD).dat";

/// One `#[tokio::test]` per matrix cell, each handing its case to `$runner`.
macro_rules! test_cases {
    ($runner:ident; $($name:ident : $case:expr),+ $(,)?) => {
        $(
            #[tokio::test]
            async fn $name() {
                $runner(&$case).await;
            }
        )+
    };
}
pub(crate) use test_cases;

/// The fixtures' directory: the checked-in files every test reads from,
/// resolved from the crate root so a test never depends on the cwd.
fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests")
}

/// A terminal keeping all that is written to it. A progress bar drawing to it
/// keeps the lines printed above it, which a hidden bar drops, for a test to
/// read back.
#[derive(Clone, Debug, Default)]
pub struct RecordingTerm {
    contents: Arc<Mutex<String>>,
    hook: Arc<Mutex<Option<TermHook>>>,
}

struct TermHook {
    text: String,
    action: Box<dyn FnOnce() + Send>,
}

impl fmt::Debug for TermHook {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("TermHook").field(&self.text).finish()
    }
}

impl RecordingTerm {
    /// A progress bar drawing to a new recording terminal, and the terminal.
    pub fn progress_bar() -> (ProgressBar, Self) {
        let term = Self::default();
        let target = ProgressDrawTarget::term_like(Box::new(term.clone()));
        (ProgressBar::with_draw_target(None, target), term)
    }

    /// Everything written so far.
    pub fn contents(&self) -> String {
        self.contents.lock().unwrap().clone()
    }

    /// Runs `action` once, as a line that has `text` is printed and before what
    /// printed it goes on: what another process does meanwhile.
    pub fn on_text(&self, text: &str, action: impl FnOnce() + Send + 'static) {
        *self.hook.lock().unwrap() = Some(TermHook {
            text: text.to_owned(),
            action: Box::new(action),
        });
    }

    fn record(&self, s: &str) {
        self.contents.lock().unwrap().push_str(s);
        let hook = self
            .hook
            .lock()
            .unwrap()
            .take_if(|hook| s.contains(&hook.text));
        if let Some(hook) = hook {
            (hook.action)();
        }
    }
}

impl TermLike for RecordingTerm {
    fn width(&self) -> u16 {
        200
    }

    fn move_cursor_up(&self, _: usize) -> io::Result<()> {
        Ok(())
    }

    fn move_cursor_down(&self, _: usize) -> io::Result<()> {
        Ok(())
    }

    fn move_cursor_right(&self, _: usize) -> io::Result<()> {
        Ok(())
    }

    fn move_cursor_left(&self, _: usize) -> io::Result<()> {
        Ok(())
    }

    fn write_line(&self, s: &str) -> io::Result<()> {
        self.record(&format!("{s}\n"));
        Ok(())
    }

    fn write_str(&self, s: &str) -> io::Result<()> {
        self.record(s);
        Ok(())
    }

    fn clear_line(&self) -> io::Result<()> {
        Ok(())
    }

    fn flush(&self) -> io::Result<()> {
        Ok(())
    }
}

/// Every file and folder under `directory`, with its size and modification
/// time: what a test compares to show a step left the files alone.
pub fn snapshot(directory: &Path) -> Vec<(PathBuf, u64, SystemTime)> {
    let mut entries = Vec::new();
    let mut directories = vec![directory.to_path_buf()];
    while let Some(directory) = directories.pop() {
        for entry in std::fs::read_dir(&directory).unwrap() {
            let entry = entry.unwrap();
            let metadata = entry.metadata().unwrap();
            if metadata.is_dir() {
                directories.push(entry.path());
            }
            entries.push((entry.path(), metadata.len(), metadata.modified().unwrap()));
        }
    }
    entries.sort();
    entries
}

/// The CHD SHA-1 a CHD's header records, which a MAME `<disk>` lists.
pub async fn chd_sha1(path: &Path) -> String {
    CommonRomfile::from_path(&path)
        .unwrap()
        .as_chd()
        .await
        .unwrap()
        .chd_sha1
}

pub fn dir_entry_names(directory: &Path) -> HashSet<String> {
    std::fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect()
}

fn copy_tree_owned(from: PathBuf, to: PathBuf) -> Pin<Box<dyn Future<Output = ()> + Send>> {
    Box::pin(async move {
        if tokio::fs::symlink_metadata(&from).await.unwrap().is_dir() {
            tokio::fs::create_dir_all(&to).await.unwrap();
            let mut entries = tokio::fs::read_dir(&from).await.unwrap();
            while let Some(entry) = entries.next_entry().await.unwrap() {
                copy_tree_owned(entry.path(), to.join(entry.file_name())).await;
            }
        } else {
            tokio::fs::copy(&from, &to).await.unwrap();
        }
    })
}

/// Parameters describing one synthetic 3-track GD-ROM game for tests.
pub struct SyntheticGdiSpec<'a> {
    pub game_name: &'a str,
    pub data_ext: &'a str,
    /// The tracks' names, in the sheet's order, when not `track01` and so on.
    pub track_names: Option<[&'a str; 3]>,
    pub data_sector_size: u16,
    /// The bytes of its sheet, when not those that its tracks give.
    pub sheet: Option<&'a [u8]>,
    /// Files of these names and bytes, beside its sheet and tracks.
    pub other_files: &'a [(&'a str, &'a [u8])],
    pub seed: u8,
}

impl Default for SyntheticGdiSpec<'_> {
    fn default() -> Self {
        Self {
            game_name: "",
            data_ext: "bin",
            track_names: None,
            data_sector_size: 2352,
            sheet: None,
            other_files: &[],
            seed: 0,
        }
    }
}

/// Files and metadata produced for one game by [`TestEnv::create_synthetic_gdi_set`].
pub struct SyntheticGdiGame {
    pub folder: PathBuf,
    pub zip_path: PathBuf,
    pub gdi_content: Vec<u8>,
    pub file_hashes: HashMap<String, (u64, String)>,
}

/// A Logiqx DAT and staged loose/zipped fixtures from [`TestEnv::create_synthetic_gdi_set`].
pub struct SyntheticGdiSet {
    pub dat_path: PathBuf,
    pub games: Vec<SyntheticGdiGame>,
}

/// `len` bytes of noise, a different stream for each `seed` and `salt`.
pub fn synthetic_bytes(len: usize, seed: u8, salt: u8) -> Vec<u8> {
    let mut state = ((u32::from(seed) << 8) | u32::from(salt)) ^ 0xA5A5_5A5A;
    if state == 0 {
        state = 1;
    }
    let mut out = vec![0u8; len];
    for (i, byte) in out.iter_mut().enumerate() {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        *byte = (state >> 16) as u8 ^ (i as u8).wrapping_mul(31);
    }
    out
}

/// The ROMs of a CD, by name: its two `tracks`, then its cue `sheets`, no two alike.
pub fn synthetic_cd<'a>(tracks: [&'a str; 2], sheets: [&'a str; 2]) -> Vec<(&'a str, Vec<u8>)> {
    let mut roms = vec![
        (tracks[0], synthetic_bytes(300 * 2352, 1, 1)),
        (tracks[1], synthetic_bytes(300 * 2352, 1, 2)),
    ];
    for sheet in sheets {
        let mut text = format!("REM {sheet}\n");
        for (index, track) in tracks.iter().enumerate() {
            text += &format!(
                "FILE \"{track}\" BINARY\n  TRACK {:02} AUDIO\n    INDEX 01 00:00:00\n",
                index + 1
            );
        }
        roms.push((sheet, text.into_bytes()));
    }
    roms
}

/// Writes the CD of the cue sheet at `cue`, its tracks beside it, to an ORE at
/// `ore`.
pub fn write_cd_ore(cue: &Path, ore: &Path) {
    ore_rs::compress(cue, ore, &ore_rs::Options::default(), &[], &mut |_| {}).unwrap();
}

/// One romfile for each way a system whose `ROM_DIRECTORY` lies inside the
/// global one can store a row after an upgrade from a release whose romfiles
/// did not record their system, as [`TestEnv::legacy_rows`] builds them.
pub struct LegacyRows {
    /// The system's `ROM_DIRECTORY`, beneath the global one.
    pub system_rom_directory: PathBuf,
    /// Stored relative to the system's directory, as import writes it, the
    /// file there.
    pub system_relative: Romfile,
    /// Stored relative to the global directory, as sort, convert or check
    /// wrote it after the system had a directory of its own: the path begins
    /// with the system's directory, and the file is in the system's directory.
    pub global_relative: Romfile,
    /// Stored relative to the global directory, as written before the system
    /// had a directory of its own, and not moved since: the file is still in
    /// the global directory.
    pub unmoved: Romfile,
}

/// A `<machine>` of [`TestEnv::import_mame_disk_dat`], or a `<game>` of
/// [`TestEnv::import_game_disk_dat`]: its name, the parent it is a clone of,
/// and its `<disk>`s as `(name, CHD SHA-1)`.
pub type MameMachine<'a> = (&'a str, Option<&'a str>, &'a [(&'a str, &'a str)]);

/// A `<game>` of [`TestEnv::import_games_dat`]: its name, and its ROMs as
/// `(name, bytes)`.
pub type GameRoms<'a> = (&'a str, &'a [(&'a str, &'a [u8])]);

/// A test's whole world: its own database, its own ROM and temporary
/// directories under one scratch root outside the fixtures, its hidden
/// progress bar, and the settings pointing at them.
///
/// The scratch root lives under the system temp directory, never inside
/// `tests/`, so a killed run leaves no junk beside the fixtures.
pub struct TestEnv {
    pub connection: PoolConnection<Sqlite>,
    /// A handle to the same pool the connection came from: for the rare
    /// test that hands one to a `main` of its own, such as the server's.
    #[cfg(feature = "server")]
    pub pool: SqlitePool,
    pub rom_directory: PathBuf,
    pub tmp_directory: PathBuf,
    pub progress_bar: ProgressBar,
    root: TempDir,
    // Dropped last, after the connection closed on its database.
    _db: TestDatabase,
}

/// Runs one subcommand's `main` on the args, `subcommand()` included.
macro_rules! run_subcommand {
    ($env:expr, $module:ident, $args:expr) => {{
        let env: &mut TestEnv = $env;
        let matches = $module::subcommand().get_matches_from($args);
        $module::main(&mut env.connection, &matches, &env.progress_bar).await
    }};
}

impl TestEnv {
    /// A bare environment: database, directories and settings, no dat.
    pub async fn new() -> Self {
        let root = TempDir::new().unwrap();
        let rom_directory = root.path().join("roms");
        let tmp_directory = root.path().join("tmp");
        std::fs::create_dir(&rom_directory).unwrap();
        std::fs::create_dir(&tmp_directory).unwrap();

        let db = TestDatabase::new();
        let pool = establish_connection(db.path().to_str().unwrap()).await;
        let mut connection = pool.acquire().await.unwrap();
        let rom_directory = set_rom_directory(&mut connection, rom_directory).await;
        let tmp_directory = set_tmp_directory(&mut connection, tmp_directory).await;

        Self {
            connection,
            #[cfg(feature = "server")]
            pool,
            rom_directory,
            tmp_directory,
            progress_bar: ProgressBar::hidden(),
            root,
            _db: db,
        }
    }

    /// An environment with one dat imported: the setup nearly every test
    /// starts with.
    pub async fn with_dat(dat: &str) -> Self {
        let mut env = Self::new().await;
        env.import_dats(&[dat]).await;
        env
    }

    /// Imports each named fixture dat into the database.
    pub async fn import_dats(&mut self, dats: &[&str]) {
        for dat in dats {
            let path = fixtures().join(dat);
            self.run(&["import-dats", path.to_str().unwrap()])
                .await
                .unwrap();
        }
    }

    /// Writes a MAME DAT for the system `name` into the temporary directory
    /// and imports it: for disks whose CHD SHA-1 is only known once the test
    /// has read or built the CHD.
    pub async fn import_mame_disk_dat(&mut self, name: &str, machines: &[MameMachine<'_>]) {
        self.import_disk_dat(name, "machine", "20250101", machines)
            .await;
    }

    /// [`TestEnv::import_mame_disk_dat`] as a later version of the DAT, which
    /// updates the system `name`.
    pub async fn update_mame_disk_dat(&mut self, name: &str, machines: &[MameMachine<'_>]) {
        self.import_disk_dat(name, "machine", "20250102", machines)
            .await;
    }

    /// [`TestEnv::import_mame_disk_dat`] listing `<game>`s instead, as a
    /// software list's DAT does: a system that is not arcade.
    pub async fn import_game_disk_dat(&mut self, name: &str, games: &[MameMachine<'_>]) {
        self.import_disk_dat(name, "game", "20250101", games).await;
    }

    /// [`TestEnv::import_game_disk_dat`] as a later version of the DAT, which
    /// updates the system `name`.
    pub async fn update_game_disk_dat(&mut self, name: &str, games: &[MameMachine<'_>]) {
        self.import_disk_dat(name, "game", "20250102", games).await;
    }

    async fn import_disk_dat(
        &mut self,
        name: &str,
        element: &str,
        version: &str,
        entries: &[MameMachine<'_>],
    ) {
        let mut xml = logiqx_header(name, version);
        for (entry, cloneof, disks) in entries {
            let cloneof = cloneof
                .map(|parent| format!(" cloneof=\"{parent}\""))
                .unwrap_or_default();
            xml.push_str(&format!(
                "\t<{element} name=\"{entry}\"{cloneof}>\n\t\t<description>{entry}</description>\n"
            ));
            for (disk, sha1) in *disks {
                xml.push_str(&format!(
                    "\t\t<disk name=\"{disk}\" sha1=\"{sha1}\" status=\"verified\" />\n"
                ));
            }
            xml.push_str(&format!("\t</{element}>\n"));
        }
        xml.push_str("</datafile>\n");
        let path = self.tmp_directory.join(format!("{name}.dat"));
        tokio::fs::write(&path, xml).await.unwrap();
        self.run(&["import-dats", path.to_str().unwrap()])
            .await
            .unwrap();
    }

    /// Imports a fixture dat with each of `replacements` made in its text: a
    /// later version of it renaming a game, or another system's listing the
    /// same games.
    pub async fn import_dat_replacing(&mut self, dat: &str, replacements: &[(&str, &str)]) {
        let mut xml = tokio::fs::read_to_string(fixtures().join(dat))
            .await
            .unwrap();
        for (from, to) in replacements {
            assert!(xml.contains(from), "{from} is not in {dat}");
            xml = xml.replace(from, to);
        }
        let path = self.tmp_directory.join(dat);
        tokio::fs::write(&path, xml).await.unwrap();
        self.run(&["import-dats", path.to_str().unwrap()])
            .await
            .unwrap();
    }

    /// An arcade system of two games, their loose files staged in the returned
    /// directory: `game`, of `1.rom` and `2.rom`, and of the hard disk `hdd`
    /// when it `has_disk`, and `other`, of `3.rom`.
    pub async fn with_staged_arcade_games(has_disk: bool) -> (Self, PathBuf) {
        let mut env = Self::new().await;
        let staged = env.tmp_directory.join("staged");
        std::fs::create_dir(&staged).unwrap();
        let games: [DatGame<'_>; 2] = [
            (
                "game",
                &[("1.rom", b"the first ROM"), ("2.rom", b"the second ROM")],
            ),
            ("other", &[("3.rom", b"the other game's ROM")]),
        ];
        for (name, data) in games.iter().flat_map(|(_, roms)| *roms) {
            std::fs::write(staged.join(name), data).unwrap();
        }
        let mut dat = logiqx_dat("Arcade", &games);
        if has_disk {
            let chd_path = staged.join("hdd.chd");
            std::fs::copy(
                fixtures().join("Test Game (USA, Europe) (RDSK).chd"),
                &chd_path,
            )
            .unwrap();
            let disk = format!(
                "\t\t<disk name=\"hdd\" sha1=\"{}\" status=\"verified\" />\n\t</game>",
                chd_sha1(&chd_path).await
            );
            dat = dat.replacen("\t</game>", &disk, 1);
        }
        let dat_path = env.tmp_directory.join("arcade.dat");
        std::fs::write(&dat_path, dat).unwrap();
        env.run(&["import-dats", "--arcade", dat_path.to_str().unwrap()])
            .await
            .unwrap();
        (env, staged)
    }

    /// Imports a DAT of this `version` for the `system`, whose `games` list
    /// ROMs of these names and bytes.
    pub async fn import_games_dat(&mut self, system: &str, version: &str, games: &[GameRoms<'_>]) {
        let games: String = games
            .iter()
            .map(|(game, roms)| {
                let roms: String = roms
                    .iter()
                    .map(|(name, data)| rom_entry(name, data))
                    .collect();
                format!("\t<game name=\"{game}\">\n\t\t<description>{game}</description>\n{roms}\t</game>\n")
            })
            .collect();
        let path = self.tmp_directory.join(format!("{system}.dat"));
        let xml = format!(
            "<?xml version=\"1.0\"?>\n<datafile>\n\t<header>\n\t\t<name>{system}</name>\n\t\t<description>{system}</description>\n\t\t<version>{version}</version>\n\t</header>\n{games}</datafile>\n"
        );
        std::fs::write(&path, xml).unwrap();
        self.run(&["import-dats", path.to_str().unwrap()])
            .await
            .unwrap();
        std::fs::remove_file(&path).unwrap();
    }

    /// The path of a fixture in `tests/`, read in place: for the rare
    /// test that feeds one to a library call instead of importing it.
    pub fn fixture_source(&self, name: &str) -> PathBuf {
        fixtures().join(name)
    }

    /// Copies a fixture file, or a fixture directory with its whole tree,
    /// into the temporary directory under the same name; returns the copy.
    pub async fn fixture(&self, name: &str) -> PathBuf {
        self.fixture_into(&self.tmp_directory, name).await
    }

    /// Copies a fixture into an arbitrary directory under the same name:
    /// the rare test that plants a file straight into the ROM directory
    /// or another corner of its world instead of the temporary one.
    pub async fn fixture_into(&self, directory: &Path, name: &str) -> PathBuf {
        let target = directory.join(name);
        copy_tree_owned(fixtures().join(name), target.clone()).await;
        target
    }

    /// Imports paths with the `import-roms` subcommand.
    pub async fn import_roms(&mut self, paths: &[&Path]) {
        let mut argv: Vec<&str> = vec!["import-roms"];
        argv.extend(paths.iter().map(|path| path.to_str().unwrap()));
        self.run(&argv).await.unwrap();
    }

    /// Imports `path`, files of the library, with `flags` and `-u first`, and
    /// asserts that the library is as it was: every file where it was, every
    /// ROM's row still leading to it, and every game as complete.
    pub async fn assert_import_keeps_library(&mut self, flags: &[&str], path: &Path) {
        let files = snapshot(&self.rom_directory);
        let rows = self.rows().await;
        let completions = self.completions().await;

        let mut argv = vec!["import-roms", "-u", "first"];
        argv.extend(flags);
        argv.push(path.to_str().unwrap());
        self.run(&argv).await.unwrap();

        assert_eq!(snapshot(&self.rom_directory), files, "{flags:?}");
        assert_eq!(self.rows().await, rows, "{flags:?}");
        assert_eq!(self.completions().await, completions, "{flags:?}");
    }

    /// Every game's id and completion.
    async fn completions(&mut self) -> Vec<(i64, i64)> {
        find_games(&mut self.connection)
            .await
            .into_iter()
            .map(|game| (game.id, game.completion))
            .collect()
    }

    /// Every romfile's id and path, and every ROM that has one, by its id, with
    /// that romfile's.
    pub async fn rows(&mut self) -> (Vec<(i64, String)>, Vec<(i64, Option<i64>)>) {
        let romfiles = self.romfiles().await;
        let mut roms = Vec::new();
        for system in find_systems(&mut self.connection).await {
            roms.extend(self.roms_with_romfiles(&system).await);
        }
        (
            romfiles
                .into_iter()
                .map(|romfile| (romfile.id, romfile.path))
                .collect(),
            roms.into_iter()
                .map(|rom| (rom.id, rom.romfile_id))
                .collect(),
        )
    }

    /// Copies a fixture into the temporary directory under another name,
    /// then imports it into `system` with `import_other`, asserting a match.
    pub async fn import_other(&mut self, system: &System, fixture: &str, name: &str) {
        let path = self.tmp_directory.join(name);
        tokio::fs::copy(fixtures().join(fixture), &path)
            .await
            .unwrap();
        let result = import_roms::import_other(
            &mut self.connection,
            &self.progress_bar,
            &Some(system),
            &None,
            &HashSet::new(),
            CommonRomfile::from_path(&path).unwrap(),
            true,
            false,
            import_roms::UnattendedMode::Skip,
            false,
        )
        .await
        .unwrap();
        assert!(result.is_some(), "Failed to match \"{}\"", name);
    }

    /// The system the database holds: every test's dat names one.
    pub async fn system(&mut self) -> System {
        find_systems(&mut self.connection).await.remove(0)
    }

    /// Every romfile in the database.
    pub async fn romfiles(&mut self) -> Vec<Romfile> {
        find_romfiles(&mut self.connection).await
    }

    /// The one romfile the test is about, asserting it is alone.
    pub async fn single_romfile(&mut self) -> Romfile {
        let mut romfiles = self.romfiles().await;
        assert_eq!(romfiles.len(), 1);
        romfiles.remove(0)
    }

    /// The file behind a romfile's path, in the ROM directory.
    pub fn romfile_path(&self, romfile: &Romfile) -> PathBuf {
        self.rom_directory.join(&romfile.path)
    }

    /// Overwrites a file's first bytes, leaving its size alone: what a
    /// CRC mismatch test does to an imported ROM.
    pub async fn corrupt(&self, path: &Path) {
        let mut file = tokio::fs::OpenOptions::new()
            .write(true)
            .open(path)
            .await
            .unwrap();
        file.write_all(b"00000000").await.unwrap();
        file.sync_all().await.unwrap();
    }

    /// Moves a file to its system's `Trash`, its ROMs still in it: what a sort does
    /// to a file it discards, and what an older `check-roms` did to one that
    /// failed its check. Returns its path there.
    pub async fn trash(&mut self, path: &Path) -> PathBuf {
        let stored_path = self.stored_path(path);
        let romfile = find_romfiles(&mut self.connection)
            .await
            .into_iter()
            .find(|romfile| romfile.path == stored_path)
            .unwrap();
        let system = self.system().await;
        let trash = self.system_directory(&system).await.join("Trash");
        std::fs::create_dir_all(&trash).unwrap();
        let trashed_path = trash.join(path.file_name().unwrap());
        std::fs::rename(path, &trashed_path).unwrap();
        let stored_path = self.stored_path(&trashed_path);
        update_romfile(
            &mut self.connection,
            romfile.id,
            &stored_path,
            u64::try_from(romfile.size).unwrap(),
            romfile.system_id,
        )
        .await
        .unwrap();
        trashed_path
    }

    /// Moves every file to the system's directory, where older versions put the loose
    /// files of a GDI set. ROMs whose files have the same name and bytes share one there.
    pub async fn move_out_of_folders(&mut self) {
        let system = self.system().await;
        let directory = self.system_directory(&system).await;
        let roms = self.roms_with_romfiles(&system).await;
        for romfile in self.romfiles().await {
            let path = self.romfile_path(&romfile);
            let new_path = directory.join(path.file_name().unwrap());
            if new_path == path {
                continue;
            }
            if new_path.exists() {
                assert!(std::fs::read(&new_path).unwrap() == std::fs::read(&path).unwrap());
            }
            std::fs::rename(&path, &new_path).unwrap();
            let _ = std::fs::remove_dir(path.parent().unwrap());
            let roms = roms
                .iter()
                .filter(|rom| rom.romfile_id == Some(romfile.id))
                .collect::<Vec<_>>();
            create_or_update_romfile(
                &mut self.connection,
                &self.progress_bar,
                &new_path,
                &roms,
                Some(system.id),
            )
            .await
            .unwrap();
            delete_romfile_by_id(&mut self.connection, romfile.id).await;
        }
    }

    /// Cuts a file to `size` bytes: what a size mismatch test does.
    pub async fn truncate(&self, path: &Path, size: u64) {
        let file = tokio::fs::OpenOptions::new()
            .write(true)
            .open(path)
            .await
            .unwrap();
        file.set_len(size).await.unwrap();
    }

    /// The directory a system's romfiles live under, Trash included.
    pub async fn system_directory(&mut self, system: &System) -> PathBuf {
        get_system_directory(&mut self.connection, system)
            .await
            .unwrap()
    }

    /// The roms of a system that have a romfile: what the convert and
    /// export matrices assert against.
    pub async fn roms_with_romfiles(&mut self, system: &System) -> Vec<super::model::Rom> {
        find_roms_with_romfile_by_system_id(&mut self.connection, system.id).await
    }

    /// Every romfile of a system.
    pub async fn romfiles_of(&mut self, system: &System) -> Vec<Romfile> {
        find_romfiles_by_system_id(&mut self.connection, system.id).await
    }

    /// A system-scoped boolean setting: the knobs `sort-roms` reads back
    /// from the database.
    pub async fn set_bool(&mut self, key: &str, value: bool, system_id: i64) {
        set_bool(&mut self.connection, key, value, Some(system_id)).await;
    }

    /// A system-scoped string setting.
    pub async fn set_string(&mut self, key: &str, value: &str, system_id: i64) {
        set_string(&mut self.connection, key, value, Some(system_id)).await;
    }

    /// One value added to a system-scoped list setting.
    pub async fn add_to_list(&mut self, key: &str, value: &str, system_id: i64) {
        add_to_list(
            &mut self.connection,
            &self.progress_bar,
            key,
            value,
            Some(system_id),
        )
        .await
        .unwrap();
    }

    /// Import the fixtures `disks`, an ORE each of `platform`, as earlier
    /// versions wrote a game of several: the OREs, staged.
    pub async fn import_disk_ores(
        &mut self,
        platform: &'static str,
        disks: &[&str],
    ) -> Vec<PathBuf> {
        let staging = self.tmp_directory.join("staging");
        std::fs::create_dir_all(&staging).unwrap();
        let options = ore_rs::Options {
            platform: Some(platform),
            ..Default::default()
        };
        let ores: Vec<PathBuf> = disks
            .iter()
            .map(|disk| {
                let ore = staging.join(disk).with_extension("ore");
                ore_rs::compress(&self.fixture_source(disk), &ore, &options, &[], &mut |_| {})
                    .unwrap();
                ore
            })
            .collect();
        let paths: Vec<&Path> = ores.iter().map(PathBuf::as_path).collect();
        self.import_roms(&paths).await;
        ores
    }

    /// Assert the ORE at `ore` is one game's ROMs, the fixtures `names`, in
    /// that order, each under its name and byte for byte, of `platform`.
    pub fn assert_set(&self, ore: &Path, platform: &str, names: &[&str]) {
        let reader = ore_rs::Reader::open(ore).unwrap();
        assert!(reader.is_set(), "{} is no set", ore.display());
        assert_eq!(reader.platform(), platform);
        let files = reader.files().unwrap();
        assert_eq!(
            files
                .iter()
                .map(|(name, ..)| name.as_str())
                .collect::<Vec<_>>(),
            names
        );
        for (name, start, len) in files {
            let rom = std::fs::read(self.fixture_source(&name)).unwrap();
            let mut bytes = vec![0; len as usize];
            ore_rs::Reader::open(ore)
                .unwrap()
                .read_at(start, &mut bytes)
                .unwrap();
            assert_eq!(bytes, rom, "{name}");
        }
    }

    /// Gives `system` a `ROM_DIRECTORY` of its own, creating the directory
    /// first: `get_directory` falls back to the global one for a directory
    /// that does not exist.
    pub async fn set_system_rom_directory(&mut self, system: &System, directory: &Path) {
        tokio::fs::create_dir_all(directory).await.unwrap();
        set_directory(
            &mut self.connection,
            "ROM_DIRECTORY",
            &directory,
            Some(system.id),
        )
        .await;
    }

    /// A new directory named `name` beside the ROM directory, under the
    /// scratch root: a system `ROM_DIRECTORY` outside the global one.
    pub fn sibling_directory(&self, name: &str) -> PathBuf {
        let directory = self.root.path().join(name);
        std::fs::create_dir_all(&directory).unwrap();
        directory
    }

    /// Gives the dat's system the `ROM_DIRECTORY` `name` beneath the global
    /// one, imports three ROMs into it, and leaves one row of each way
    /// [`LegacyRows`] describes: `Test Game (USA, Europe) (ISO).iso` stays
    /// system-relative; `Test Game (USA, Europe).rom` becomes
    /// global-relative, its path prefixed with `name` in the database only;
    /// `Test Game (Japan).rom` becomes unmoved, its file moved to the same
    /// path under the global directory. The dat is `Test System (20200721).dat`.
    pub async fn legacy_rows(&mut self, name: &str) -> LegacyRows {
        let system = self.system().await;
        let system_rom_directory = self.rom_directory.join(name);
        self.set_system_rom_directory(&system, &system_rom_directory)
            .await;
        let mut fixtures = vec![];
        for fixture in [
            "Test Game (USA, Europe).iso",
            "Test Game (USA, Europe).rom",
            "Test Game (Japan).rom",
        ] {
            fixtures.push(self.fixture(fixture).await);
        }
        let paths: Vec<&Path> = fixtures.iter().map(PathBuf::as_path).collect();
        self.import_roms(&paths).await;

        let mut romfiles = self.romfiles().await;
        let mut take = |file_name: &str| {
            let index = romfiles
                .iter()
                .position(|romfile| romfile.path.ends_with(file_name))
                .unwrap_or_else(|| panic!("no romfile \"{file_name}\""));
            romfiles.remove(index)
        };
        let system_relative = take("Test Game (USA, Europe) (ISO).iso");
        let global_relative = take("Test Game (USA, Europe).rom");
        let unmoved = take("Test Game (Japan).rom");

        let global_relative = self.store_relative_to_global(global_relative, name).await;
        self.move_to_global_directory(&unmoved, &system_rom_directory)
            .await;

        LegacyRows {
            system_rom_directory,
            system_relative,
            global_relative,
            unmoved,
        }
    }

    /// Rewrites a system-relative row as a global-relative one
    /// ([`LegacyRows::global_relative`]), in the database only: its path prefixed with `name`, the system's
    /// `ROM_DIRECTORY` beneath the global one. Returns the row rewritten.
    pub async fn store_relative_to_global(&mut self, mut romfile: Romfile, name: &str) -> Romfile {
        romfile.path = Path::new(name)
            .join(&romfile.path)
            .to_str()
            .unwrap()
            .to_owned();
        update_romfile(
            &mut self.connection,
            romfile.id,
            &romfile.path,
            u64::try_from(romfile.size).unwrap(),
            romfile.system_id,
        )
        .await
        .unwrap();
        romfile
    }

    /// Makes a system-relative row an unmoved one
    /// ([`LegacyRows::unmoved`]), on disk only: its file moved from `system_rom_directory` to the same path
    /// under the global directory.
    pub async fn move_to_global_directory(&self, romfile: &Romfile, system_rom_directory: &Path) {
        let global_path = self.rom_directory.join(&romfile.path);
        tokio::fs::create_dir_all(global_path.parent().unwrap())
            .await
            .unwrap();
        tokio::fs::rename(system_rom_directory.join(&romfile.path), &global_path)
            .await
            .unwrap();
    }

    /// The relative path a romfile under a system directory is stored as:
    /// the path's tail after the ROM directory, exactly as the database
    /// keeps it.
    pub fn stored_path(&self, path: &Path) -> String {
        path.strip_prefix(&self.rom_directory)
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned()
    }

    /// Builds minimal valid 3-track GD-ROM fixtures (tracks at LBA 0, 450, and
    /// 45000 with 16 sectors each), writes loose files under
    /// `<tmp>/staging/<game>/` and `<tmp>/staging/<game>.zip`, and writes a
    /// Logiqx DAT XML at `<tmp>/staging/<system_name>.dat`.
    pub fn create_synthetic_gdi_set(
        &self,
        system_name: &str,
        specs: &[SyntheticGdiSpec<'_>],
    ) -> SyntheticGdiSet {
        const SECTORS_PER_TRACK: usize = 16;
        const AUDIO_SECTOR_SIZE: usize = 2352;

        let staging = self.tmp_directory.join("staging");
        std::fs::create_dir_all(&staging).unwrap();

        let mut games = Vec::with_capacity(specs.len());
        let mut dat_games = Vec::with_capacity(specs.len());
        for spec in specs {
            assert!(
                matches!(spec.data_sector_size, 2048 | 2352),
                "unsupported synthetic GDI data sector size: {}",
                spec.data_sector_size
            );
            let data_size = SECTORS_PER_TRACK * usize::from(spec.data_sector_size);
            let audio_size = SECTORS_PER_TRACK * AUDIO_SECTOR_SIZE;
            let [track1_name, track2_name, track3_name] = match spec.track_names {
                Some(track_names) => track_names.map(str::to_owned),
                None => [
                    format!("track01.{}", spec.data_ext),
                    "track02.raw".to_owned(),
                    format!("track03.{}", spec.data_ext),
                ],
            };

            let gdi_content = format!(
                "3\n1 0 4 {} {track1_name} 0\n2 450 0 {AUDIO_SECTOR_SIZE} {track2_name} 0\n3 45000 4 {} {track3_name} 0\n",
                spec.data_sector_size, spec.data_sector_size
            )
            .into_bytes();
            let gdi_content = spec.sheet.map_or(gdi_content, <[u8]>::to_vec);

            let track1_data = synthetic_bytes(data_size, spec.seed, 1);
            let track2_data = synthetic_bytes(audio_size, spec.seed, 2);
            let track3_data = synthetic_bytes(data_size, spec.seed, 3);

            let mut files = vec![
                ("disc.gdi".to_owned(), gdi_content.clone()),
                (track1_name, track1_data),
                (track2_name, track2_data),
                (track3_name, track3_data),
            ];
            let other_files = spec.other_files.iter();
            files.extend(other_files.map(|(name, data)| ((*name).to_owned(), data.to_vec())));

            let folder = staging.join(spec.game_name);
            std::fs::create_dir_all(&folder).unwrap();
            let mut file_hashes = HashMap::with_capacity(files.len());
            for (name, data) in &files {
                std::fs::write(folder.join(name), data).unwrap();
                let (size, _, _, sha1) = rom_hashes(data);
                file_hashes.insert(name.clone(), (size as u64, sha1));
            }

            let zip_path = staging.join(format!("{}.zip", spec.game_name));
            let zip_entries: Vec<(&str, &[u8])> = files
                .iter()
                .map(|(name, data)| (name.as_str(), data.as_slice()))
                .collect();
            write_zip(&zip_path, &zip_entries, zip::CompressionMethod::Stored);

            dat_games.push((spec.game_name, files));

            games.push(SyntheticGdiGame {
                folder,
                zip_path,
                gdi_content,
                file_hashes,
            });
        }

        let dat_roms: Vec<Vec<(&str, &[u8])>> = dat_games
            .iter()
            .map(|(_, files)| {
                files
                    .iter()
                    .map(|(name, data)| (name.as_str(), data.as_slice()))
                    .collect()
            })
            .collect();
        let dat_games: Vec<DatGame<'_>> = dat_games
            .iter()
            .zip(&dat_roms)
            .map(|((game_name, _), roms)| (*game_name, roms.as_slice()))
            .collect();
        let dat_path = staging.join(format!("{system_name}.dat"));
        std::fs::write(&dat_path, logiqx_dat(system_name, &dat_games)).unwrap();

        SyntheticGdiSet { dat_path, games }
    }

    /// An environment with a loose GDI game of ISO data tracks, its sheet named
    /// `gdi_name`, and a disc, `z disc.iso`, that its system's ROMs, taken by
    /// name, put after it.
    pub async fn with_loose_gdi_game_and_disc(gdi_name: &str) -> Self {
        let (mut env, folder) = Self::with_disc_and_staged_gdi_game(gdi_name).await;
        env.import_roms(&[&folder]).await;
        env
    }

    /// The environment of [`TestEnv::with_loose_gdi_game_and_disc`], the
    /// game's `track01.iso` in a CHD of its own.
    pub async fn with_gdi_game_partly_in_chd_and_disc() -> Self {
        use super::chd::ToChd;
        use super::common::AsIso;

        let (mut env, folder) = Self::with_disc_and_staged_gdi_game("disc.gdi").await;
        let track_path = folder.join("track01.iso");
        let chd = CommonRomfile::from_path(&track_path)
            .unwrap()
            .as_iso()
            .unwrap()
            .to_chd(&env.progress_bar, &env.tmp_directory, &[], &None, None)
            .await
            .unwrap();
        std::fs::remove_file(&track_path).unwrap();
        env.import_roms(&[&folder, &chd.romfile.path]).await;
        assert!(
            env.romfiles()
                .await
                .iter()
                .any(|romfile| romfile.path.ends_with(".chd"))
        );
        env
    }

    /// The environment of [`TestEnv::with_loose_gdi_game_and_disc`], the
    /// game's `track01.iso` in a CSO or ZSO.
    pub async fn with_gdi_game_partly_in_xso_and_disc(gdi_name: &str, xso_type: XsoType) -> Self {
        use super::common::AsIso;
        use super::xso::ToXso;

        let (mut env, folder) = Self::with_disc_and_staged_gdi_game(gdi_name).await;
        let track_path = folder.join("track01.iso");
        CommonRomfile::from_path(&track_path)
            .unwrap()
            .as_iso()
            .unwrap()
            .to_xso(&env.progress_bar, &folder, xso_type)
            .await
            .unwrap();
        std::fs::remove_file(&track_path).unwrap();
        env.import_roms(&[&folder]).await;
        let extension = xso_type.extension();
        assert!(
            env.romfiles()
                .await
                .iter()
                .any(|romfile| romfile.path.ends_with(extension))
        );
        env
    }

    /// The environment of [`TestEnv::with_loose_gdi_game_and_disc`] before
    /// its GDI game is imported, and the folder to import it from.
    pub async fn with_disc_and_staged_gdi_game(gdi_name: &str) -> (Self, PathBuf) {
        let mut env = Self::new().await;
        let track = |number: u8, sector_size: usize| -> Vec<u8> {
            (0..16 * sector_size)
                .map(|offset| (offset / 97) as u8 ^ number)
                .collect()
        };
        let sheet = "3\n1 0 4 2048 track01.iso 0\n2 450 0 2352 track02.raw 0\n3 45000 4 2048 track03.iso 0\n";
        let gdi_files = [
            (gdi_name, sheet.as_bytes().to_vec()),
            ("track01.iso", track(1, 2048)),
            ("track02.raw", track(2, 2352)),
            ("track03.iso", track(3, 2048)),
        ];
        let folder = env.tmp_directory.join("gdi");
        std::fs::create_dir(&folder).unwrap();
        for (name, data) in &gdi_files {
            std::fs::write(folder.join(name), data).unwrap();
        }
        let disc = std::fs::read(fixtures().join("Test Game (USA).iso")).unwrap();
        let disc_path = env.tmp_directory.join("z disc.iso");
        std::fs::write(&disc_path, &disc).unwrap();

        let gdi_roms: Vec<(&str, &[u8])> = gdi_files
            .iter()
            .map(|(name, data)| (*name, data.as_slice()))
            .collect();
        let disc_roms = [("z disc.iso", disc.as_slice())];
        let dat = logiqx_dat(
            "Test System",
            &[
                ("Dreamcast Game (USA)", &gdi_roms),
                ("Test Game (USA)", &disc_roms),
            ],
        );
        let dat_path = env.tmp_directory.join("Test System.dat");
        std::fs::write(&dat_path, dat).unwrap();
        env.run(&["import-dats", dat_path.to_str().unwrap()])
            .await
            .unwrap();
        env.import_roms(&[&disc_path]).await;
        (env, folder)
    }

    /// Puts the GDI set in `folder`, its sheet named `disc.gdi`, in the library
    /// as the files of `game_name`: the sheet loose in the game's folder, its
    /// tracks in a CHD beside that folder.
    pub async fn store_gdi_game_in_chd(&mut self, folder: &Path, game_name: &str) -> GdiGameInChd {
        let system = self.system().await;
        let game = find_games(&mut self.connection)
            .await
            .into_iter()
            .find(|game| game.name == game_name)
            .unwrap();
        let system_directory = self.system_directory(&system).await;
        let gdi_path = system_directory.join(game_name).join("disc.gdi");
        std::fs::create_dir_all(gdi_path.parent().unwrap()).unwrap();
        std::fs::copy(folder.join("disc.gdi"), &gdi_path).unwrap();
        let chd_path = system_directory.join(format!("{game_name}.chd"));
        create_cd_chd(&folder.join("disc.gdi"), &chd_path).await;

        let mut romfile_ids = Vec::new();
        for path in [&gdi_path, &chd_path] {
            let stored_path = self.stored_path(path);
            let romfile_id = create_romfile(
                &mut self.connection,
                &stored_path,
                path.metadata().unwrap().len(),
                RomfileType::Romfile,
                Some(system.id),
            )
            .await
            .unwrap();
            romfile_ids.push(romfile_id);
        }
        let (gdi_romfile_id, chd_romfile_id) = (romfile_ids[0], romfile_ids[1]);
        for rom in find_roms_by_game_id_no_parents(&mut self.connection, game.id).await {
            let romfile_id = if rom.name == "disc.gdi" {
                gdi_romfile_id
            } else {
                chd_romfile_id
            };
            update_rom_romfile(&mut self.connection, rom.id, Some(romfile_id)).await;
        }
        compute_system_completion(&mut self.connection, &self.progress_bar, &system)
            .await
            .unwrap();
        GdiGameInChd {
            gdi_path,
            chd_path,
            gdi_romfile_id,
            chd_romfile_id,
        }
    }

    /// An environment with a GD-ROM game whose DAT lists a sheet, `disc.gdi`, and
    /// the tracks as Redump cuts them, a pregap at the start of the second. The
    /// sheet is imported, and a CHD made from the game's CUE/BIN. Returns the
    /// folder of that CUE/BIN too, its sheet `disc.cue`.
    pub async fn with_gdi_game_in_cue_bin_chd() -> (Self, PathBuf) {
        const CUE: &str = "REM SINGLE-DENSITY AREA
FILE \"track01.bin\" BINARY
  TRACK 01 MODE1/2352
    INDEX 01 00:00:00
FILE \"track02.bin\" BINARY
  TRACK 02 AUDIO
    INDEX 00 00:00:00
    INDEX 01 00:02:00
REM HIGH-DENSITY AREA
FILE \"track03.bin\" BINARY
  TRACK 03 MODE1/2352
    INDEX 01 00:00:00
";
        const GDI: &str = "3
1 0 4 2352 track01.bin 0
2 450 0 2352 track02.bin 352800
3 45000 4 2352 track03.bin 0
";
        let mut env = Self::new().await;
        let folder = env.tmp_directory.join("staging");
        std::fs::create_dir(&folder).unwrap();
        let tracks = [(1, 450), (2, 400), (3, 500)]
            .map(|(number, sectors)| synthetic_bytes(sectors * 2352, 41, number));
        let files: [(&str, &[u8]); 4] = [
            ("disc.gdi", GDI.as_bytes()),
            ("track01.bin", &tracks[0]),
            ("track02.bin", &tracks[1]),
            ("track03.bin", &tracks[2]),
        ];
        for (name, data) in files {
            std::fs::write(folder.join(name), data).unwrap();
        }
        std::fs::write(folder.join("disc.cue"), CUE).unwrap();
        let system_name = "Sega - Dreamcast";
        let dat_path = env.tmp_directory.join(format!("{system_name}.dat"));
        std::fs::write(&dat_path, logiqx_dat(system_name, &[("Game", &files)])).unwrap();
        env.run(&["import-dats", dat_path.to_str().unwrap()])
            .await
            .unwrap();

        let chd_path = env.tmp_directory.join("Game.chd");
        create_cd_chd(&folder.join("disc.cue"), &chd_path).await;
        env.import_roms(&[&folder.join("disc.gdi"), &chd_path])
            .await;
        let system = env.system().await;
        assert_eq!(env.roms_with_romfiles(&system).await.len(), files.len());
        (env, folder)
    }

    /// An environment with a GDI game of five tracks, its sheet loose and its CHD
    /// made from its GDI, then damaged in the last 75 sectors of the last audio
    /// track. Of the two extractions, only the one to CUE/BIN leaves them out. The
    /// DAT lists that track without them when `is_cut`.
    pub async fn with_damaged_gdi_chd(is_cut: bool) -> (Self, GdiGameInChd) {
        const GDI: &[u8] = b"5
1 0 4 2352 track01.bin 0
2 450 0 2352 track02.raw 0
3 45000 4 2352 track03.bin 0
4 45016 0 2352 track04.raw 0
5 45216 4 2352 track05.bin 0
";
        const SECTOR_SIZE: usize = 2352;
        let mut env = Self::new().await;
        let folder = env.tmp_directory.join("staging");
        std::fs::create_dir(&folder).unwrap();
        let tracks = [(1, 16), (2, 16), (3, 16), (4, 200), (5, 16)]
            .map(|(number, sectors)| synthetic_bytes(sectors * SECTOR_SIZE, 43, number));
        let mut files: [(&str, &[u8]); 6] = [
            ("disc.gdi", GDI),
            ("track01.bin", &tracks[0]),
            ("track02.raw", &tracks[1]),
            ("track03.bin", &tracks[2]),
            ("track04.raw", &tracks[3]),
            ("track05.bin", &tracks[4]),
        ];
        for (name, data) in files {
            std::fs::write(folder.join(name), data).unwrap();
        }
        if is_cut {
            files[4].1 = &tracks[3][..125 * SECTOR_SIZE];
        }
        let dat_path = env.tmp_directory.join("Sega - Dreamcast.dat");
        std::fs::write(
            &dat_path,
            logiqx_dat("Sega - Dreamcast", &[("Game", &files)]),
        )
        .unwrap();
        env.run(&["import-dats", dat_path.to_str().unwrap()])
            .await
            .unwrap();
        let game = env.store_gdi_game_in_chd(&folder, "Game").await;

        // a hunk, 8 sectors here, has a checksum: one changed byte makes all of it
        // unreadable. Noise does not compress, so the CHD holds it as it is, but
        // big-endian. The hunk of sector 160 has none of the first 125.
        let mut noise = tracks[3][160 * SECTOR_SIZE..][..32].to_vec();
        noise
            .as_chunks_mut::<2>()
            .0
            .iter_mut()
            .for_each(|sample| sample.swap(0, 1));
        let mut chd = std::fs::read(&game.chd_path).unwrap();
        let position = chd.windows(32).position(|bytes| bytes == noise).unwrap();
        chd[position] ^= 0xFF;
        std::fs::write(&game.chd_path, chd).unwrap();
        (env, game)
    }

    /// An environment with "Game A", of these `roms`, each in a CHD when its
    /// flag is set and loose otherwise, and after it "Game B", a CD in a CHD
    /// beside its sheet. Each ISO has a CHD of its own, a game's tracks share one.
    pub async fn with_games_in_chds(roms: &[(&str, bool)]) -> Self {
        const SYSTEM: &str = "Sega - Dreamcast";
        const SECTORS: usize = 64;
        let mut env = Self::new().await;
        let staging = env.tmp_directory.join("staging");
        let mut dat_games = Vec::new();
        for (game, roms) in [
            ("Game A", roms),
            ("Game B", &[("Game B.cue", false), ("Game B.bin", true)]),
        ] {
            let folder = staging.join(game);
            std::fs::create_dir_all(&folder).unwrap();
            let sheet: String = roms
                .iter()
                .filter(|(name, in_chd)| *in_chd && name.ends_with(".bin"))
                .enumerate()
                .map(|(index, (name, _))| {
                    let number = index + 1;
                    format!("FILE \"{name}\" BINARY\n  TRACK {number:02} MODE1/2352\n    INDEX 01 00:00:00\n")
                })
                .collect();
            let mut files: Vec<(&str, Vec<u8>)> = Vec::new();
            for (index, &(name, _)) in roms.iter().enumerate() {
                let data = match name.rsplit_once('.').unwrap().1 {
                    "bin" => synthetic_bytes(SECTORS * 2352, game.as_bytes()[5], index as u8),
                    "cue" => format!("REM {name}\n{sheet}").into_bytes(),
                    "iso" => synthetic_bytes(SECTORS * 2048, game.as_bytes()[5], index as u8),
                    _ => name.as_bytes().to_vec(),
                };
                std::fs::write(folder.join(name), &data).unwrap();
                files.push((name, data));
            }
            dat_games.push((game, files));

            let packed = |extension: &str| -> Vec<PathBuf> {
                roms.iter()
                    .filter(|(name, in_chd)| *in_chd && name.ends_with(extension))
                    .map(|(name, _)| folder.join(name))
                    .collect()
            };
            let tracks = packed(".bin");
            if !tracks.is_empty() {
                let sheet_path = folder.join("tracks.cue");
                std::fs::write(&sheet_path, &sheet).unwrap();
                create_cd_chd(&sheet_path, &folder.join(format!("{game}.chd"))).await;
                std::fs::remove_file(&sheet_path).unwrap();
            }
            let images = packed(".iso");
            for path in &images {
                chd_rs::create_dvd(
                    path,
                    &path.with_extension("chd"),
                    4096,
                    [u32::from_be_bytes(*b"zlib"), 0, 0, 0],
                    None,
                    &mut |_| {},
                )
                .unwrap();
            }
            for path in tracks.iter().chain(&images) {
                std::fs::remove_file(path).unwrap();
            }
        }

        let files: Vec<Vec<(&str, &[u8])>> = dat_games
            .iter()
            .map(|(_, files)| {
                let files = files.iter().map(|(name, data)| (*name, data.as_slice()));
                files.collect()
            })
            .collect();
        let games: Vec<GameRoms<'_>> = dat_games
            .iter()
            .zip(&files)
            .map(|((game, _), files)| (*game, files.as_slice()))
            .collect();
        env.import_games_dat(SYSTEM, "1", &games).await;
        env.import_roms(&[&staging]).await;
        let system = env.system().await;
        let imported = env.roms_with_romfiles(&system).await.len();
        assert_eq!(imported, roms.len() + 2);
        env
    }

    /// An environment with "Game A", of the ROMs `game_a`, and after it "Game B", of
    /// ROMs with the bytes of these fixtures, each game in an archive of this
    /// `extension`. That of "Game A" lacks its last ROM, or holds nothing at all if
    /// `is_empty`.
    pub async fn with_archive_without_rom(
        system: &str,
        extension: &str,
        game_a: &[&str],
        game_b: &[(&str, &str)],
        is_empty: bool,
    ) -> Self {
        let mut env = Self::new().await;
        let roms_a: Vec<(&str, &[u8])> =
            game_a.iter().map(|name| (*name, name.as_bytes())).collect();
        let fixtures: Vec<(&str, Vec<u8>)> = game_b
            .iter()
            .map(|(name, fixture)| (*name, std::fs::read(env.fixture_source(fixture)).unwrap()))
            .collect();
        let roms_b: Vec<(&str, &[u8])> = fixtures
            .iter()
            .map(|(name, data)| (*name, data.as_slice()))
            .collect();
        env.import_games_dat(system, "1", &[("Game A", &roms_a), ("Game B", &roms_b)])
            .await;

        let mut entries_a = roms_a;
        *entries_a.last_mut().unwrap() = ("other.txt", b"other");
        if is_empty {
            entries_a.clear();
        }
        let system = env.system().await;
        let directory = env.system_directory(&system).await;
        std::fs::create_dir_all(&directory).unwrap();
        for game in find_games(&mut env.connection).await {
            let entries = if game.name == "Game A" {
                &entries_a
            } else {
                &roms_b
            };
            let path = directory.join(format!("{}.{extension}", game.name));
            if extension == "zip" {
                write_zip(&path, entries, zip::CompressionMethod::Stored);
            } else {
                write_sevenzip(&path, entries);
            }
            let roms = find_roms_by_game_id_no_parents(&mut env.connection, game.id).await;
            let roms: Vec<_> = roms.iter().collect();
            create_or_update_romfile(
                &mut env.connection,
                &env.progress_bar,
                &path,
                &roms,
                Some(system.id),
            )
            .await
            .unwrap();
        }
        compute_system_completion(&mut env.connection, &env.progress_bar, &system)
            .await
            .unwrap();
        env
    }

    /// As [`TestEnv::run`], while another connection commits all through it, as
    /// the server or a second command would.
    pub async fn run_beside_another_writer(&mut self, args: &[&str]) -> Result<()> {
        let database: String = sqlx::query_scalar("SELECT file FROM pragma_database_list")
            .fetch_one(&mut *self.connection)
            .await
            .unwrap();
        let mut other = SqliteConnection::connect(&database).await.unwrap();
        sqlx::query("CREATE TABLE IF NOT EXISTS ticks (tick INTEGER)")
            .execute(&mut other)
            .await
            .unwrap();
        let writer = tokio::spawn(async move {
            loop {
                sqlx::query("INSERT INTO ticks VALUES (1)")
                    .execute(&mut other)
                    .await
                    .unwrap();
                tokio::time::sleep(Duration::from_micros(100)).await;
            }
        });
        let result = self.run(args).await;
        let writing = !writer.is_finished();
        writer.abort();
        assert!(writing, "the other connection stopped writing: {result:?}");
        result
    }

    /// Runs a subcommand's `main` on these args, its first word naming
    /// the dispatch: the real CLI path, prompts included, so a test's
    /// `when` goes through the same doors as a user's command.
    pub async fn run(&mut self, args: &[&str]) -> Result<()> {
        match args.first().copied().unwrap_or_default() {
            "check-roms" => run_subcommand!(self, check_roms, args),
            "compact-roms" => run_subcommand!(self, compact_roms, args),
            "config" => run_subcommand!(self, config, args),
            "convert-roms" => run_subcommand!(self, convert_roms, args),
            "create-dats" => run_subcommand!(self, create_dats, args),
            "download-dats" => run_subcommand!(self, download_dats, args),
            "export-roms" => run_subcommand!(self, export_roms, args),
            "generate-playlists" => run_subcommand!(self, generate_playlists, args),
            "import-clone-lists" => run_subcommand!(self, import_clone_lists, args),
            "import-dats" => run_subcommand!(self, import_dats, args),
            "import-irds" => run_subcommand!(self, import_irds, args),
            "import-keys" => run_subcommand!(self, import_keys, args),
            "import-metadata" => run_subcommand!(self, import_metadata, args),
            "import-patches" => run_subcommand!(self, import_patches, args),
            "import-roms" => run_subcommand!(self, import_roms, args),
            "purge-games" => run_subcommand!(self, purge_games, args),
            "purge-irds" => run_subcommand!(self, purge_irds, args),
            "purge-roms" => run_subcommand!(self, purge_roms, args),
            "purge-systems" => run_subcommand!(self, purge_systems, args),
            "rebuild-roms" => run_subcommand!(self, rebuild_roms, args),
            "sort-roms" => run_subcommand!(self, sort_roms, args),
            other => unimplemented!("TestEnv::run does not dispatch \"{other}\" yet"),
        }
    }
}

/// A GDI game's loose sheet and its CHD, in the library.
pub struct GdiGameInChd {
    pub gdi_path: PathBuf,
    pub chd_path: PathBuf,
    pub gdi_romfile_id: i64,
    pub chd_romfile_id: i64,
}

/// Packs the tracks of the CUE or GDI sheet at `sheet_path` in a CHD at `chd_path`.
pub async fn create_cd_chd(sheet_path: &Path, chd_path: &Path) {
    let (sheet_path, chd_path) = (sheet_path.to_owned(), chd_path.to_owned());
    tokio::task::spawn_blocking(move || {
        chd_rs::create_cd(
            &sheet_path,
            &chd_path,
            8 * chd_rs::CD_FRAME_SIZE,
            [u32::from_be_bytes(*b"cdzl"), 0, 0, 0],
            None,
            &mut |_| {},
        )
    })
    .await
    .unwrap()
    .unwrap();
}

/// Computes `(size, crc32_hex, md5_hex, sha1_hex)` for `data`.
pub fn rom_hashes(data: &[u8]) -> (usize, String, String, String) {
    use digest::Digest;
    let crc = format!("{:08x}", crc32fast::hash(data));
    let md5 = super::common::to_hex(&md5::Md5::digest(data));
    let sha1 = super::common::to_hex(&sha1::Sha1::digest(data));
    (data.len(), crc, md5, sha1)
}

/// A game of a DAT: its name, and its ROMs' names and contents.
pub type DatGame<'a> = (&'a str, &'a [(&'a str, &'a [u8])]);

/// A Logiqx DAT up to its games.
fn logiqx_header(system_name: &str, version: &str) -> String {
    format!(
        "<?xml version=\"1.0\"?>\n\
         <!DOCTYPE datafile PUBLIC \"-//Logiqx//DTD ROM Management Datafile//EN\" \"http://www.logiqx.com/Dats/datafile.dtd\">\n\
         <datafile>\n\
         \t<header>\n\
         \t\t<name>{system_name}</name>\n\
         \t\t<description>{system_name}</description>\n\
         \t\t<version>{version}</version>\n\
         \t\t<date>{version}</date>\n\
         \t\t<author>Test</author>\n\
         \t\t<url>www.example.org</url>\n\
         \t</header>\n"
    )
}

/// A Logiqx DAT of `games`.
pub fn logiqx_dat(system_name: &str, games: &[DatGame<'_>]) -> String {
    let mut dat = logiqx_header(system_name, "20261221");
    for (game_name, roms) in games {
        dat.push_str(&format!(
            "\t<game name=\"{game_name}\">\n\t\t<description>{game_name}</description>\n"
        ));
        for (name, data) in *roms {
            dat.push_str(&rom_entry(name, data));
        }
        dat.push_str("\t</game>\n");
    }
    dat.push_str("</datafile>\n");
    dat
}

/// A DAT's `<rom>` line for `data`, named `name`, with its hashes.
pub fn rom_entry(name: &str, data: &[u8]) -> String {
    let (size, crc, md5, sha1) = rom_hashes(data);
    format!(
        "\t\t<rom name=\"{name}\" size=\"{size}\" crc=\"{crc}\" md5=\"{md5}\" sha1=\"{sha1}\" status=\"verified\" />\n"
    )
}

/// Appends 4 bytes to `prefix` so the IEEE CRC-32 of the result equals `target_crc`.
pub fn with_target_crc32(prefix: &[u8], target_crc: u32) -> Vec<u8> {
    let mut table = [0u32; 256];
    for (i, slot) in table.iter_mut().enumerate() {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
        *slot = c;
    }
    let mut state = !target_crc;
    let mut indices = [0u8; 4];
    for slot in indices.iter_mut().rev() {
        let top = state >> 24;
        let idx = table
            .iter()
            .position(|&entry| (entry >> 24) == top)
            .unwrap();
        *slot = idx as u8;
        state = (state ^ table[idx]) << 8;
    }
    let mut s = !crc32fast::hash(prefix);
    let mut out = prefix.to_vec();
    for idx in indices {
        let byte = (s as u8) ^ idx;
        out.push(byte);
        s = (s >> 8) ^ table[idx as usize];
    }
    assert_eq!(crc32fast::hash(&out), target_crc);
    out
}

/// Writes a 7Z archive at `path` containing `(name, data)` entries.
fn write_sevenzip(path: &Path, entries: &[(&str, &[u8])]) {
    let mut writer = sevenz_rust2::ArchiveWriter::create(path).unwrap();
    for (name, data) in entries {
        let entry = sevenz_rust2::ArchiveEntry::new_file(name);
        writer.push_archive_entry(entry, Some(*data)).unwrap();
    }
    writer.finish().unwrap();
}

/// Writes a ZIP archive at `path` containing `(name, data)` entries with `method`.
pub fn write_zip(path: &Path, entries: &[(&str, &[u8])], method: zip::CompressionMethod) {
    use std::io::Write;
    let file = std::fs::File::create(path).unwrap();
    let mut writer = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default().compression_method(method);
    for (name, data) in entries {
        writer.start_file(*name, options).unwrap();
        writer.write_all(data).unwrap();
    }
    writer.finish().unwrap();
}
