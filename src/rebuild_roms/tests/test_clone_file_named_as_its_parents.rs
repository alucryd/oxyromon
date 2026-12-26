// A clone may take a parent's ROM under another name, while a file of its own
// has the parent's name, as FBNeo's "bounty2" does, or while it takes the same
// ROM under the parent's name too, as "contra1" does.

use super::*;
use crate::test_support::{TestEnv, rom_hashes, write_zip};
use std::collections::BTreeMap;
use std::io::Read;
use zip::{CompressionMethod, ZipArchive};

const PARENT_A: &[u8] = b"the parent's a.bin";
const PARENT_B: &[u8] = b"the parent's b.bin, longer";
const CLONE_OWN: &[u8] = b"the first clone's own a.bin";
const CLONE_TWICE: &[u8] = b"the second clone's own c.bin";

type Files = BTreeMap<String, Vec<u8>>;

fn files(files: &[(&str, &[u8])]) -> Files {
    files
        .iter()
        .map(|(name, content)| (name.to_string(), content.to_vec()))
        .collect()
}

fn read_directory(path: &Path) -> Files {
    std::fs::read_dir(path)
        .unwrap()
        .map(|entry| {
            let entry = entry.unwrap();
            (
                entry.file_name().into_string().unwrap(),
                std::fs::read(entry.path()).unwrap(),
            )
        })
        .collect()
}

fn read_zip(path: &Path) -> Files {
    let mut archive = ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    (0..archive.len())
        .map(|index| {
            let mut entry = archive.by_index(index).unwrap();
            let mut content = vec![];
            entry.read_to_end(&mut content).unwrap();
            (entry.name().unwrap().into_owned(), content)
        })
        .collect()
}

fn rom(name: &str, merge: Option<&str>, content: &[u8]) -> String {
    let (size, crc, md5, sha1) = rom_hashes(content);
    let merge = merge.map_or(String::new(), |merge| format!(r#" merge="{merge}""#));
    format!(r#"<rom name="{name}"{merge} size="{size}" crc="{crc}" md5="{md5}" sha1="{sha1}"/>"#)
}

fn dat() -> String {
    format!(
        r#"<?xml version="1.0"?>
<datafile>
	<header>
		<name>Test System (Arcade)</name>
		<description>Test System (Arcade)</description>
		<version>20261226</version>
	</header>
	<machine name="parent">
		<description>Parent</description>
		{}
		{}
	</machine>
	<machine name="own" cloneof="parent" romof="parent">
		<description>Clone with its own a.bin</description>
		{}
		{}
		{}
	</machine>
	<machine name="twice" cloneof="parent" romof="parent">
		<description>Clone with its parent's a.bin twice</description>
		{}
		{}
		{}
		{}
	</machine>
</datafile>
"#,
        rom("a.bin", None, PARENT_A),
        rom("b.bin", None, PARENT_B),
        rom("a.bin", None, CLONE_OWN),
        rom("a_parent.bin", Some("a.bin"), PARENT_A),
        rom("b.bin", Some("b.bin"), PARENT_B),
        rom("a.bin", Some("a.bin"), PARENT_A),
        rom("a2.bin", Some("a.bin"), PARENT_A),
        rom("b.bin", Some("b.bin"), PARENT_B),
        rom("c.bin", None, CLONE_TWICE),
    )
}

/// Imports the parent and the clones' own files, the parent as a ZIP and the
/// clones loose or the other way around, and rebuilds the set.
async fn rebuild(merging: &str, zipped_parent: bool) {
    // given
    let mut env = TestEnv::new().await;
    let dat_path = env.tmp_directory.join("Test System.dat");
    std::fs::write(&dat_path, dat()).unwrap();
    env.run(&["import-dats", "--arcade", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;

    let staging = env.tmp_directory.join("staging");
    let mut paths = vec![];
    for (game, roms, zipped) in [
        (
            "parent",
            vec![("a.bin", PARENT_A), ("b.bin", PARENT_B)],
            zipped_parent,
        ),
        ("own", vec![("a.bin", CLONE_OWN)], !zipped_parent),
        ("twice", vec![("c.bin", CLONE_TWICE)], !zipped_parent),
    ] {
        std::fs::create_dir_all(staging.join(game)).unwrap();
        if zipped {
            let path = staging.join(format!("{game}.zip"));
            write_zip(&path, &roms, CompressionMethod::Deflated);
            paths.push(path);
        } else {
            for (name, content) in roms {
                let path = staging.join(game).join(name);
                std::fs::write(&path, content).unwrap();
                paths.push(path);
            }
        }
    }
    let mut args = vec!["import-roms", "-u", "first", "-s", &system.name];
    args.extend(paths.iter().map(|path| path.to_str().unwrap()));
    env.run(&args).await.unwrap();

    // when
    env.run(&["rebuild-roms", "--all", "-m", merging])
        .await
        .unwrap();

    // then each clone has every file, under its own name and with its own bytes
    let system_directory = get_system_directory(&mut env.connection, &system)
        .await
        .unwrap();
    let read = |game: &str| {
        if zipped_parent {
            read_directory(&system_directory.join(game))
        } else {
            read_zip(&system_directory.join(format!("{game}.zip")))
        }
    };
    assert_eq!(
        read("own"),
        files(&[
            ("a.bin", CLONE_OWN),
            ("a_parent.bin", PARENT_A),
            ("b.bin", PARENT_B),
        ])
    );
    assert_eq!(
        read("twice"),
        files(&[
            ("a.bin", PARENT_A),
            ("a2.bin", PARENT_A),
            ("b.bin", PARENT_B),
            ("c.bin", CLONE_TWICE),
        ])
    );

    // and check-roms finds nothing wrong with them
    env.run(&["check-roms", "-a"]).await.unwrap();
    for game in find_games_by_system_id(&mut env.connection, system.id).await {
        assert_eq!(game.completion, Completion::Full as i64, "{}", game.name);
    }
}

#[tokio::test]
async fn test_loose_clones_non_merged() {
    rebuild("NON_MERGED", true).await;
}

#[tokio::test]
async fn test_loose_clones_full_non_merged() {
    rebuild("FULL_NON_MERGED", true).await;
}

#[tokio::test]
async fn test_zipped_clones_non_merged() {
    rebuild("NON_MERGED", false).await;
}

#[tokio::test]
async fn test_zipped_clones_full_non_merged() {
    rebuild("FULL_NON_MERGED", false).await;
}
