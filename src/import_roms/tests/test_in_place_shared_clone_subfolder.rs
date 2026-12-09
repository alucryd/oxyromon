use super::merged_fixture::*;
use super::*;
use crate::test_support::{TestEnv, rom_hashes};

/// When a parent's `prog.rom` differs from a `prog.rom` shared by two clones,
/// a single `<clone_a>/prog.rom` entry matches both clones, passes `check-roms`,
/// and splits cleanly back out via `rebuild-roms`.
#[tokio::test]
async fn test() {
    let mut env = TestEnv::new().await;
    let rom_xml = |name: &str, data: &[u8], merge: Option<&str>| {
        let (size, crc, md5, sha1) = rom_hashes(data);
        let merge_attr = merge
            .map(|m| format!(r#" merge="{m}""#))
            .unwrap_or_default();
        format!(
            r#"		<rom name="{name}" size="{size}" crc="{crc}" md5="{md5}" sha1="{sha1}"{merge_attr} status="verified" />"#
        )
    };
    let xml = format!(
        r#"<?xml version="1.0"?>
<!DOCTYPE datafile PUBLIC "-//Logiqx//DTD ROM Management Datafile//EN" "http://www.logiqx.com/Dats/datafile.dtd">
<datafile>
	<header>
		<name>FBNeo Shared Subfolder</name>
		<description>FBNeo Shared Subfolder</description>
		<version>20261209</version>
		<date>20261209</date>
		<author>Test</author>
	</header>
	<machine name="parent">
		<description>Parent</description>
{shared}
{parent_prog}
	</machine>
	<machine name="clone_a" cloneof="parent">
		<description>Clone A</description>
{shared_merge}
{clone_prog}
	</machine>
	<machine name="clone_b" cloneof="parent">
		<description>Clone B</description>
{shared_merge}
{clone_prog}
	</machine>
</datafile>
"#,
        shared = rom_xml("shared.rom", SHARED_ROM, None),
        shared_merge = rom_xml("shared.rom", SHARED_ROM, Some("shared.rom")),
        parent_prog = rom_xml("prog.rom", PARENT_PROG_ROM, None),
        clone_prog = rom_xml("prog.rom", CLONE_SUB_PROG_ROM, None),
    );
    let dat_path = env.tmp_directory.join("shared_subfolder.dat");
    std::fs::write(&dat_path, xml).unwrap();
    env.run(&["import-dats", "--arcade", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;

    let parent_zip = env.rom_directory.join("parent.zip");
    write_zstd_zip(
        &parent_zip,
        &[
            ("shared.rom", SHARED_ROM),
            ("prog.rom", PARENT_PROG_ROM),
            ("clone_a/prog.rom", CLONE_SUB_PROG_ROM),
        ],
    );

    env.run(&[
        "import-roms",
        "--system",
        &system.name,
        "--in-place",
        parent_zip.to_str().unwrap(),
    ])
    .await
    .unwrap();

    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    for name in ["parent", "clone_a", "clone_b"] {
        let game = games.iter().find(|g| g.name == name).unwrap();
        assert_eq!(
            game.completion,
            Completion::Full as i64,
            "game {name} should be complete"
        );
    }

    env.run(&["check-roms", "-s", &system.name]).await.unwrap();
    assert!(
        find_romfiles_by_system_id(&mut env.connection, system.id)
            .await
            .iter()
            .all(|rf| !rf.path.contains("Trash"))
    );

    env.run(&["rebuild-roms", "--all", "-m", "SPLIT"])
        .await
        .unwrap();
    let games_after = find_games_by_system_id(&mut env.connection, system.id).await;
    for name in ["parent", "clone_a", "clone_b"] {
        let game = games_after.iter().find(|g| g.name == name).unwrap();
        assert_eq!(
            game.completion,
            Completion::Full as i64,
            "game {name} should stay complete after split"
        );
    }
}
