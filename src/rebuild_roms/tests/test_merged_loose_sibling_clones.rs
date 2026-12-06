// Two clones list the same ROM as their own, with no merge attribute, as
// HBMAME's hack families do. A ClrMamePro merged ZIP stores it once, under the
// first clone, so the second is imported incomplete and left loose. The second
// also has a file whose name its parent uses with other contents.

use super::merged_set::entry_names;
use super::*;
use crate::config::set_bool;
use crate::test_support::TestEnv;
use std::fs::File;
use std::io::Write;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

const DAT: &str = r#"<?xml version="1.0"?>
<datafile>
	<header>
		<name>Test System (MAME Siblings)</name>
		<description>Test System (MAME Siblings)</description>
		<version>20200721</version>
	</header>
	<machine name="Test Parent">
		<description>Test Parent</description>
		<rom name="Test Program.rom" size="256" crc="cc721e14" sha1="4b3e49f0f22c7ce5f1eb7c30a2bbd6fb4fdc6f3d" />
		<rom name="Test Common.rom" size="256" crc="310212e8" sha1="5fcce2e41101d4e0f22a9279e65839145fa61846" />
	</machine>
	<machine name="Test Clone 1" cloneof="Test Parent" romof="Test Parent">
		<description>Test Clone 1</description>
		<rom name="Test Clones.rom" size="256" crc="e2565a1f" sha1="91a6396e9069879aa6e6cc18efc15429d219d4e0" />
	</machine>
	<machine name="Test Clone 2" cloneof="Test Parent" romof="Test Parent">
		<description>Test Clone 2</description>
		<rom name="Test Clones.rom" size="256" crc="e2565a1f" sha1="91a6396e9069879aa6e6cc18efc15429d219d4e0" />
		<rom name="Test Program.rom" size="256" crc="8df2464e" sha1="668978723ef37f0f76738a9ac037ab38b3dc6864" />
	</machine>
</datafile>
"#;

#[tokio::test]
async fn test_converted() {
    merge(true).await;
}

#[tokio::test]
async fn test_loose() {
    merge(false).await;
}

async fn merge(convert: bool) {
    // given the merged ZIP imported, as loose files, then maybe converted to ZIP
    let mut env = TestEnv::new().await;
    let dat_path = env.tmp_directory.join("Test System.dat");
    std::fs::write(&dat_path, DAT).unwrap();
    env.run(&["import-dats", dat_path.to_str().unwrap()])
        .await
        .unwrap();

    let zip_path = env.tmp_directory.join("Test Parent.zip");
    let mut writer = ZipWriter::new(File::create(&zip_path).unwrap());
    for (name, fixture) in [
        ("Test Program.rom", "Test Game (USA, Europe).rom"),
        ("Test Common.rom", "Test Game (Japan).rom"),
        (
            "Test Clone 1/Test Clones.rom",
            "Test Game (USA, Europe) (Beta).rom",
        ),
        (
            "Test Clone 2/Test Program.rom",
            "Test Game (USA) (Rev 1).rom",
        ),
    ] {
        writer
            .start_file(name, SimpleFileOptions::default())
            .unwrap();
        writer
            .write_all(&std::fs::read(env.fixture_source(fixture)).unwrap())
            .unwrap();
    }
    writer.finish().unwrap();
    env.run(&["import-roms", "-u", "skip", zip_path.to_str().unwrap()])
        .await
        .unwrap();
    if convert {
        env.run(&["convert-roms", "-a", "-f", "ZIP"]).await.unwrap();
    }

    let system = find_arcade_systems(&mut env.connection).await.remove(0);
    set_bool(
        &mut env.connection,
        "ARCADE_CLONE_STUBS",
        true,
        Some(system.id),
    )
    .await;
    let system_directory = get_system_directory(&mut env.connection, &system)
        .await
        .unwrap();
    assert!(system_directory.join("Test Clone 2").is_dir());

    // when
    env.run(&["rebuild-roms", "--all", "-m", "MERGED", "-f"])
        .await
        .unwrap();
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();

    // then every file is in the parent's ZIP once, the second clone's own too
    assert_eq!(
        entry_names(&system_directory.join("Test Parent.zip")),
        [
            "Test Clone 2/Test Program.rom",
            "Test Clones.rom",
            "Test Common.rom",
            "Test Program.rom"
        ]
    );
    assert!(!system_directory.join("Test Parent").exists());
    assert!(!system_directory.join("Test Clone 1").exists());
    assert!(!system_directory.join("Test Clone 2").exists());
    for game in find_games_by_system_id(&mut env.connection, system.id).await {
        assert_eq!(game.completion, Completion::Full as i64, "{}", game.name);
    }

    // and both clones have their stub
    for clone in ["Test Clone 1.zip", "Test Clone 2.zip"] {
        assert!(
            entry_names(&system_directory.join(clone)).is_empty(),
            "{clone}"
        );
    }
}
