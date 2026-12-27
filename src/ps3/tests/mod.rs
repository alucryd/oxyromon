pub use super::*;
use crate::test_support::TestEnv;
use ::test_support::ps3;
use md5::{Digest, Md5};
use sha1::Sha1;

mod test_iso_to_jbfolder;
mod test_iso_to_ore;
mod test_iso_to_ore_unreadable_ird;
mod test_jbfolder_missing_update;
#[cfg(unix)]
mod test_jbfolder_of_another_system;
mod test_jbfolder_onto_another_file;
mod test_jbfolder_same_content;
mod test_jbfolder_to_iso;
mod test_jbfolder_to_ore;
mod test_jbfolder_unknown;
mod test_jbfolder_wrong_file;
mod test_psn_missing_license_to_ore;
mod test_psn_partly_in_trash_to_ore;
mod test_psn_to_ore;
mod test_psn_to_ore_store;
mod test_pup_force_library;
mod test_pup_of_another_system;
mod test_pup_shared;

pub const GAME: &str = "Test Game (USA)";
/// The PSN entry: the synthetic package under the name its DAT gives it,
/// and its licence under the content ID's name.
pub const PSN_GAME: &str = "Test Package (USA)";
pub const PKG_NAME: &str = "UP0001-BLUS00001.pkg";
pub const RAP_NAME: &str = "BLES00-VEC000000_00-VECTORTESTPKG000.rap";

/// A PS3 system whose one game is the synthetic disc, its DAT written from
/// it, and its IRD imported: the disc, and where its update was left.
pub async fn setup(env: &mut TestEnv) -> (ps3::Disc, PathBuf) {
    let disc = ps3::disc();
    let dat = env.tmp_directory.join("PS3.dat");
    std::fs::write(
        &dat,
        format!(
            r#"<?xml version="1.0"?>
<datafile>
	<header>
		<name>Sony - PlayStation 3</name>
		<description>Sony - PlayStation 3</description>
		<version>20261127</version>
	</header>
	<game name="{GAME}">
		<description>{GAME}</description>
		<rom name="{GAME}.iso" size="{}" crc="{:08x}" md5="{}" sha1="{}"/>
	</game>
</datafile>
"#,
            disc.iso.len(),
            crc32fast::hash(&disc.iso),
            to_hex(&Md5::digest(&disc.iso)),
            to_hex(&Sha1::digest(&disc.iso)),
        ),
    )
    .unwrap();
    env.run(&["import-dats", dat.to_str().unwrap()])
        .await
        .unwrap();

    let ird = env.tmp_directory.join(format!("{GAME}.ird"));
    std::fs::write(&ird, &disc.ird).unwrap();
    env.run(&[
        "import-irds",
        "-s",
        "Sony - PlayStation 3",
        ird.to_str().unwrap(),
    ])
    .await
    .unwrap();

    let update = env.tmp_directory.join("PS3UPDAT.PUP");
    std::fs::write(&update, disc.file(ps3::UPDATE_PATH)).unwrap();
    (disc, update)
}

/// Import the disc's JB folder, without its update, as most go.
pub async fn import_jbfolder(env: &mut TestEnv, disc: &ps3::Disc) {
    let jb = env.tmp_directory.join(GAME);
    disc.write_jb(&jb);
    env.import_roms(&[&jb]).await;
}

/// A PS3 system whose one game is the synthetic PSN entry, its DAT
/// written from it: the package by its CDN name, and its licence by
/// content ID when `license` says the DAT lists one. An entry whose DAT
/// lists none is complete on its package alone. The files, staged for
/// import.
pub async fn psn_setup(env: &mut TestEnv, license: bool) -> Vec<PathBuf> {
    let package = ps3::package(0x8000);
    let rap = ps3::RAP.to_vec();
    let mut listed = vec![(PKG_NAME, &package.bytes)];
    if license {
        listed.push((RAP_NAME, &rap));
    }
    let listed = listed
        .iter()
        .map(|(name, bytes)| {
            format!(
                r#"<rom name="{name}" size="{}" crc="{:08x}" md5="{}" sha1="{}"/>"#,
                bytes.len(),
                crc32fast::hash(bytes),
                to_hex(&Md5::digest(bytes)),
                to_hex(&Sha1::digest(bytes)),
            )
        })
        .collect::<Vec<_>>()
        .join("\n\t\t");
    let dat = env.tmp_directory.join("PSN.dat");
    std::fs::write(
        &dat,
        format!(
            r#"<?xml version="1.0"?>
<datafile>
	<header>
		<name>Sony - PlayStation 3</name>
		<description>Sony - PlayStation 3</description>
		<version>20261128</version>
	</header>
	<game name="{PSN_GAME}">
		<description>{PSN_GAME}</description>
		{listed}
	</game>
</datafile>
"#,
        ),
    )
    .unwrap();
    env.run(&["import-dats", dat.to_str().unwrap()])
        .await
        .unwrap();

    let pkg = env.tmp_directory.join(PKG_NAME);
    std::fs::write(&pkg, &package.bytes).unwrap();
    let mut staged = vec![pkg];
    if license {
        let rap_path = env.tmp_directory.join(RAP_NAME);
        std::fs::write(&rap_path, rap).unwrap();
        staged.push(rap_path);
    }
    staged
}

pub async fn game(env: &mut TestEnv) -> Game {
    find_games(&mut env.connection).await.remove(0)
}

/// The game's ROMs with a file, by name, with that file's path.
pub async fn romfiles_by_rom(env: &mut TestEnv) -> HashMap<String, PathBuf> {
    let game = game(env).await;
    let mut out = HashMap::new();
    for rom in find_roms_with_romfile_by_game_id(&mut env.connection, game.id).await {
        let romfile = find_romfile_by_id(&mut env.connection, rom.romfile_id.unwrap()).await;
        out.insert(rom.name, env.romfile_path(&romfile));
    }
    out
}
