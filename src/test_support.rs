use super::chd::AsChd;
use super::check_roms;
use super::common::{CommonRomfile, FromPath};
use super::compact_roms;
use super::config;
use super::config::{
    TestDatabase, add_to_list, set_bool, set_directory, set_rom_directory, set_string,
    set_tmp_directory,
};
use super::convert_roms;
use super::create_dats;
use super::database::{
    establish_connection, find_romfiles, find_romfiles_by_system_id,
    find_roms_with_romfile_by_system_id, find_systems, update_romfile,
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
use super::model::{Romfile, System};
use super::purge_games;
use super::purge_irds;
use super::purge_roms;
use super::purge_systems;
use super::rebuild_roms;
use super::sort_roms;
use super::util::get_system_directory;
use anyhow::Result;
use indicatif::{ProgressBar, ProgressDrawTarget, TermLike};
#[cfg(feature = "server")]
use sqlx::SqlitePool;
use sqlx::pool::PoolConnection;
use sqlx::sqlite::Sqlite;
use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;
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
pub struct RecordingTerm(Arc<Mutex<String>>);

impl RecordingTerm {
    /// A progress bar drawing to a new recording terminal, and the terminal.
    pub fn progress_bar() -> (ProgressBar, Self) {
        let term = Self::default();
        let target = ProgressDrawTarget::term_like(Box::new(term.clone()));
        (ProgressBar::with_draw_target(None, target), term)
    }

    /// Everything written so far.
    pub fn contents(&self) -> String {
        self.0.lock().unwrap().clone()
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
        let mut contents = self.0.lock().unwrap();
        contents.push_str(s);
        contents.push('\n');
        Ok(())
    }

    fn write_str(&self, s: &str) -> io::Result<()> {
        self.0.lock().unwrap().push_str(s);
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
    pub gdi_name: &'a str,
    pub data_ext: &'a str,
    /// The tracks' names, in the sheet's order, when not `track01` and so on.
    pub track_names: Option<[&'a str; 3]>,
    pub data_sector_size: u16,
    pub companion_name: Option<&'a str>,
    pub seed: u8,
    pub shared_audio_seed: Option<u8>,
    pub shared_companion_seed: Option<u8>,
    pub reverse_dat_order: bool,
}

impl Default for SyntheticGdiSpec<'_> {
    fn default() -> Self {
        Self {
            game_name: "",
            gdi_name: "disc.gdi",
            data_ext: "bin",
            track_names: None,
            data_sector_size: 2352,
            companion_name: None,
            seed: 0,
            shared_audio_seed: None,
            shared_companion_seed: None,
            reverse_dat_order: false,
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
    #[cfg(unix)]
    pub async fn import_dat_replacing(&mut self, dat: &str, replacements: &[(&str, &str)]) {
        let mut xml = tokio::fs::read_to_string(fixtures().join(dat))
            .await
            .unwrap();
        for (from, to) in replacements {
            xml = xml.replace(from, to);
        }
        let path = self.tmp_directory.join(dat);
        tokio::fs::write(&path, xml).await.unwrap();
        self.run(&["import-dats", path.to_str().unwrap()])
            .await
            .unwrap();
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
        )
        .await
        .unwrap();
        assert!(
            matches!(result, import_roms::RomImport::Done(Some(_))),
            "Failed to match \"{}\"",
            name
        );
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
        .await;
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
        const COMPANION_SIZE: usize = 256;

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

            let track1_data = synthetic_bytes(data_size, spec.seed, 1);
            let audio_seed = spec.shared_audio_seed.unwrap_or(spec.seed);
            let track2_data = synthetic_bytes(audio_size, audio_seed, 2);
            let track3_data = synthetic_bytes(data_size, spec.seed, 3);

            let mut files = vec![
                (spec.gdi_name.to_owned(), gdi_content.clone()),
                (track1_name, track1_data),
                (track2_name, track2_data),
                (track3_name, track3_data),
            ];
            if let Some(companion_name) = spec.companion_name {
                let companion_seed = spec.shared_companion_seed.unwrap_or(spec.seed);
                files.push((
                    companion_name.to_owned(),
                    synthetic_bytes(COMPANION_SIZE, companion_seed, 4),
                ));
            }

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

            let mut dat_files = files;
            if spec.reverse_dat_order {
                dat_files.reverse();
            }
            dat_games.push((spec.game_name, dat_files));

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

    /// An environment with a loose GDI game of ISO data tracks,
    /// `Dreamcast Game (USA)`, its sheet named `gdi_name`, and a disc,
    /// `z disc.iso`, that its system's ROMs, taken by name, put after it.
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
        env
    }

    /// The environment of [`TestEnv::with_loose_gdi_game_and_disc`] before
    /// its GDI game is imported, and the folder to import it from.
    async fn with_disc_and_staged_gdi_game(gdi_name: &str) -> (Self, PathBuf) {
        let mut env = Self::new().await;
        let set = env.create_synthetic_gdi_set(
            "Test System",
            &[SyntheticGdiSpec {
                game_name: "Dreamcast Game (USA)",
                gdi_name,
                data_ext: "iso",
                data_sector_size: 2048,
                seed: 82,
                ..Default::default()
            }],
        );
        let disc_path = env.tmp_directory.join("z disc.iso");
        let disc = std::fs::read(fixtures().join("Test Game (USA).iso")).unwrap();
        std::fs::write(&disc_path, &disc).unwrap();
        let dat = std::fs::read_to_string(&set.dat_path).unwrap().replace(
            "</datafile>",
            &format!(
                "<game name=\"Test Game (USA)\"><description>Test Game (USA)</description>{}</game></datafile>",
                rom_entry("z disc.iso", &disc)
            ),
        );
        std::fs::write(&set.dat_path, dat).unwrap();
        env.run(&["import-dats", set.dat_path.to_str().unwrap()])
            .await
            .unwrap();
        env.import_roms(&[&disc_path]).await;
        (env, set.games[0].folder.clone())
    }

    /// An environment with two GDI games, `Bad Game (USA)`, of which only the
    /// `IP.BIN` is imported, in an archive of `format`, the `PREFER_FORMAT`,
    /// and `Good Game (USA)`, in a CHD. Returns the folder to import the first
    /// one's sheet and CHD from too.
    pub async fn with_gdi_companion_in_archive(format: &str) -> (Self, PathBuf) {
        use super::gdi::AsGdi;

        let mut env = Self::new().await;
        // other names than the second game's, for their sheets to differ
        let track_names = ["bad01.bin", "bad02.raw", "bad03.bin"];
        let set = env.create_synthetic_gdi_set(
            "Sega - Dreamcast",
            &[
                SyntheticGdiSpec {
                    game_name: "Bad Game (USA)",
                    track_names: Some(track_names),
                    companion_name: Some("IP.BIN"),
                    seed: 73,
                    ..Default::default()
                },
                SyntheticGdiSpec {
                    game_name: "Good Game (USA)",
                    companion_name: Some("IP.BIN"),
                    seed: 74,
                    ..Default::default()
                },
            ],
        );
        env.run(&["import-dats", set.dat_path.to_str().unwrap()])
            .await
            .unwrap();
        env.import_roms(&[&set.games[1].zip_path]).await;
        env.run(&["convert-roms", "-f", "CHD", "-a"]).await.unwrap();

        let folder = set.games[0].folder.clone();
        let track_paths = track_names.map(|name| folder.join(name));
        let track_romfiles = track_paths
            .iter()
            .map(|path| CommonRomfile::from_path(path).unwrap())
            .collect();
        CommonRomfile::from_path(&folder.join("disc.gdi"))
            .unwrap()
            .as_gdi(track_romfiles)
            .unwrap()
            .to_chd_named(
                &env.progress_bar,
                &folder,
                "Bad Game (USA)",
                &[],
                &None,
                None,
            )
            .await
            .unwrap();
        for path in &track_paths {
            std::fs::remove_file(path).unwrap();
        }
        env.run(&["config", "--set", "PREFER_FORMAT", format])
            .await
            .unwrap();
        env.import_roms(&[&folder.join("IP.BIN")]).await;
        (env, folder)
    }

    /// Imports a game of two ISOs, the disc fixtures, `Two Images (A).iso`
    /// loose and `Two Images (B).iso` in a CHD; returns its system.
    pub async fn import_iso_and_chd_game(&mut self) -> System {
        use super::chd::ToChd;
        use super::common::AsIso;

        let staging = self.tmp_directory.join("staging");
        std::fs::create_dir_all(&staging).unwrap();
        let mut images = Vec::new();
        let mut paths = Vec::new();
        for (name, fixture) in [
            ("Two Images (A).iso", "Test Game (USA, Europe) (Disc 1).iso"),
            ("Two Images (B).iso", "Test Game (USA, Europe) (Disc 2).iso"),
        ] {
            let data = std::fs::read(fixtures().join(fixture)).unwrap();
            let path = staging.join(name);
            std::fs::write(&path, &data).unwrap();
            images.push((name, data));
            paths.push(path);
        }
        let roms: Vec<(&str, &[u8])> = images
            .iter()
            .map(|(name, data)| (*name, data.as_slice()))
            .collect();
        let dat_path = staging.join("Test System.dat");
        std::fs::write(
            &dat_path,
            logiqx_dat("Test System", &[("Two Images", roms.as_slice())]),
        )
        .unwrap();
        self.run(&["import-dats", dat_path.to_str().unwrap()])
            .await
            .unwrap();

        let chd = CommonRomfile::from_path(&paths[1])
            .unwrap()
            .as_iso()
            .unwrap()
            .to_chd(&self.progress_bar, &self.tmp_directory, &[], &None, None)
            .await
            .unwrap();
        std::fs::remove_file(&paths[1]).unwrap();
        self.import_roms(&[&paths[0], &chd.romfile.path]).await;
        self.system().await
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

/// A CHD's `bytes` with a hunk that no longer decompresses.
pub fn damage_hunk(mut bytes: Vec<u8>) -> Vec<u8> {
    let middle = bytes.len() / 2;
    for byte in &mut bytes[middle..middle + 16] {
        *byte ^= 0xFF;
    }
    bytes
}

/// A CHD's `bytes` cut to its header, as an interrupted copy leaves it.
pub fn damage_header(mut bytes: Vec<u8>) -> Vec<u8> {
    bytes.truncate(64);
    bytes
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
         \t\t<url>https://example.invalid</url>\n\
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
