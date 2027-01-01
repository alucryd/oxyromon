//! Per-file tests for this module. The re-export keeps each
//! file's `use super::*;` pointing at the subcommand's namespace.
pub use super::*;
use crate::test_support::TestEnv;
use ::test_support::vita;
use md5::{Digest, Md5};
use sha1::Sha1;
use std::path::{Path, PathBuf};

mod test_app_title_id;
mod test_bind_key;
mod test_blackfin;
mod test_blackfin_to_ore;
mod test_custom_extension;
mod test_img;
mod test_listed_whole;
mod test_listed_whole_import;
mod test_listed_whole_renamed;
mod test_listed_whole_to_ore;
mod test_psv;
mod test_psv_to_ore;
mod test_sfo_title;
mod test_title_id_region;
mod test_vci;
mod test_vci_to_nonpdrm;
mod test_vci_to_ore;
mod test_vci_to_psv;

pub const GAME: &str = "Test Game (USA)";

/// A Vita system named `system` whose one game lists `bytes` as
/// `<GAME>.<extension>`, as No-Intro's PSVgameSD DAT lists an image and its
/// BlackFin DAT a whole card.
pub async fn setup(env: &mut TestEnv, system: &str, extension: &str, bytes: &[u8]) {
    setup_with(env, system, extension, bytes, &[]).await
}

/// [`setup`], `import-dats` given `args` too.
pub async fn setup_with(
    env: &mut TestEnv,
    system: &str,
    extension: &str,
    bytes: &[u8],
    args: &[&str],
) {
    let dat = env.tmp_directory.join(format!("{system}.dat"));
    std::fs::write(
        &dat,
        format!(
            r#"<?xml version="1.0"?>
<datafile>
	<header>
		<name>{system}</name>
		<description>{system}</description>
		<version>20261205</version>
	</header>
	<game name="{GAME}">
		<description>{GAME}</description>
		<rom name="{GAME}.{extension}" size="{}" crc="{:08x}" md5="{}" sha1="{}"/>
	</game>
</datafile>
"#,
            bytes.len(),
            crc32fast::hash(bytes),
            to_hex(&Md5::digest(bytes)),
            to_hex(&Sha1::digest(bytes)),
        ),
    )
    .unwrap();
    let mut argv = vec!["import-dats"];
    argv.extend_from_slice(args);
    argv.push(dat.to_str().unwrap());
    env.run(&argv).await.unwrap();
}

/// `bytes` staged for import as `name`.
pub fn stage(env: &TestEnv, name: &str, bytes: &[u8]) -> PathBuf {
    let path = env.tmp_directory.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

/// Import, check and sort `dump`, and return where it ended up, which must
/// hold `bytes` still.
pub async fn import_check_and_sort(env: &mut TestEnv, dump: &Path, bytes: &[u8]) -> PathBuf {
    env.import_roms(&[dump]).await;
    let romfiles = env.romfiles().await;
    assert_eq!(romfiles.len(), 1, "the dump matched its game");
    env.run(&["check-roms", "-a"]).await.unwrap();
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();
    let system = env.system().await;
    let romfiles = env.romfiles_of(&system).await;
    assert_eq!(romfiles.len(), 1, "check-roms kept it");
    let path = env.rom_directory.join(&romfiles[0].path);
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    path
}
