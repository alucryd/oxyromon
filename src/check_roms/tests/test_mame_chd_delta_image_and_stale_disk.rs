use super::{DeltaSet, import_parent_and_delta_hd};
use crate::database::{
    find_roms_by_romfile_id, find_roms_without_romfile_by_size_and_sha1, update_rom_romfile,
};
use crate::test_support::{chd_sha1, rom_entry, rom_hashes};

#[tokio::test]
async fn test() {
    // given a split set, the clone's delta CHD linked to another system's game
    // too, which lists the image it holds, and an update of the MAME DAT giving
    // the clone's disk another SHA-1
    let (mut env, parent_path, clone_path) =
        import_parent_and_delta_hd(DeltaSet::Split, true).await;
    let image = std::fs::read(env.tmp_directory.join("child.raw")).unwrap();
    let dat = env.tmp_directory.join("Test System (Images).dat");
    std::fs::write(
        &dat,
        format!(
            r#"<?xml version="1.0"?>
<datafile>
	<header>
		<name>Test System (Images)</name>
		<description>Test System (Images)</description>
		<version>20250101</version>
	</header>
	<game name="Clone Game">
		<description>Clone Game</description>
{}	</game>
</datafile>
"#,
            rom_entry("Clone Game.img", &image)
        ),
    )
    .unwrap();
    env.run(&["import-dats", dat.to_str().unwrap()])
        .await
        .unwrap();
    let romfiles = env.romfiles().await;
    let delta = romfiles
        .iter()
        .find(|romfile| romfile.path.ends_with("clonedisk.chd"))
        .unwrap();
    let (size, _, _, sha1) = rom_hashes(&image);
    let image_rom = find_roms_without_romfile_by_size_and_sha1(
        &mut env.connection,
        size as u64,
        &sha1,
        None,
        &[],
        None,
    )
    .await
    .remove(0);
    update_rom_romfile(&mut env.connection, image_rom.id, Some(delta.id)).await;
    let parent_sha1 = chd_sha1(&parent_path).await;
    env.update_mame_disk_dat(
        "Test System (MAME)",
        &[
            ("parent", None, &[("parentdisk", &parent_sha1)]),
            ("clone", Some("parent"), &[("clonedisk", &"0".repeat(40))]),
        ],
    )
    .await;
    let linked: Vec<String> = find_roms_by_romfile_id(&mut env.connection, delta.id)
        .await
        .into_iter()
        .map(|rom| rom.name)
        .collect();
    assert_eq!(linked, ["Clone Game.img", "clonedisk"]);

    // when the MAME system alone is checked
    env.run(&["check-roms", "-s", "Test System (MAME)"])
        .await
        .unwrap();

    // then the delta is read rather than failed on its header, and stays where
    // it is, still the image, the disk it no longer holds let go of
    assert!(clone_path.is_file());
    let romfiles = env.romfiles().await;
    assert!(romfiles.iter().any(|romfile| romfile.path == delta.path));
    let linked: Vec<String> = find_roms_by_romfile_id(&mut env.connection, delta.id)
        .await
        .into_iter()
        .map(|rom| rom.name)
        .collect();
    assert_eq!(linked, ["Clone Game.img"]);
}
