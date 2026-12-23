use super::*;

#[tokio::test]
async fn test() {
    // given a JB folder without its update, which another system lists as a
    // ROM of its own and has imported
    let mut env = TestEnv::new().await;
    let (disc, update) = setup(&mut env).await;
    import_jbfolder(&mut env, &disc).await;
    let dat = env.tmp_directory.join("Firmware.dat");
    let entry = crate::test_support::rom_entry("firmware.pup", disc.file(ps3::UPDATE_PATH));
    std::fs::write(
        &dat,
        format!(
            r#"<?xml version="1.0"?>
<datafile>
	<header>
		<name>Firmware</name>
		<description>Firmware</description>
		<version>20261127</version>
	</header>
	<game name="firmware">
		<description>firmware</description>
{entry}
	</game>
</datafile>
"#
        ),
    )
    .unwrap();
    env.run(&["import-dats", dat.to_str().unwrap()])
        .await
        .unwrap();
    env.run(&["import-roms", "-s", "Firmware", update.to_str().unwrap()])
        .await
        .unwrap();
    let firmware = env.rom_directory.join("Firmware");
    assert!(firmware.join("firmware.pup").is_file());

    // when that system's folder is imported again, then the JB folder does
    // not take its file
    for flags in [&["-f"][..], &["-f", "-t"], &["-f", "-d"]] {
        env.assert_import_keeps_library(flags, &firmware).await;
    }
}
