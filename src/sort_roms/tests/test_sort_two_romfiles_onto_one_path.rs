use super::*;
use crate::database::update_romfile;

const DISKS: [&str; 2] = [
    "Test Game (Europe) (Disk 1).ipf",
    "Test Game (Europe) (Disk 2).ipf",
];

/// Sorts into 1G1R a game of two disks, a romfile each, both of which sort under the
/// game's name, as zips do: one gets the place, and the other stays. That goes for
/// two with the same bytes as well: an archive keeps the ROMs it has.
async fn check(have_same_bytes: &bool) {
    // given
    let mut env = TestEnv::with_dat("Commodore - Amiga (20261125).dat").await;
    env.import_disk_ores("amiga", &DISKS).await;
    let system = env.system().await;
    let directory = env.system_directory(&system).await.join("1G1R");
    for romfile in env.romfiles().await {
        let ore = env.rom_directory.join(&romfile.path);
        let zip = ore.with_extension("zip");
        std::fs::rename(&ore, &zip).unwrap();
        if *have_same_bytes {
            std::fs::write(&zip, b"zip").unwrap();
        }
        let stored = env.stored_path(&zip);
        update_romfile(
            &mut env.connection,
            romfile.id,
            &stored,
            romfile.size as u64,
            romfile.system_id,
        )
        .await
        .unwrap();
    }
    let (_, roms) = env.rows().await;
    let before = env.romfiles().await;
    assert_eq!(before.len(), 2);
    let bytes =
        |env: &TestEnv, romfile: &Romfile| std::fs::read(env.romfile_path(romfile)).unwrap();
    let contents: Vec<Vec<u8>> = before.iter().map(|romfile| bytes(&env, romfile)).collect();
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when, twice
    env.add_to_list("REGIONS_ONE", "EU", system.id).await;
    for _ in 0..2 {
        env.run(&["sort-roms", "-a", "-y"]).await.unwrap();

        // then
        assert_eq!(env.rows().await.1, roms);
        let after = env.romfiles().await;
        for (romfile, contents) in before.iter().zip(&contents) {
            let romfile = after.iter().find(|other| other.id == romfile.id).unwrap();
            assert_eq!(&bytes(&env, romfile), contents);
        }
        let moved = after
            .iter()
            .filter(|romfile| env.romfile_path(romfile).starts_with(&directory))
            .count();
        assert_eq!(moved, 1);
    }
    let output = term.contents();
    assert_eq!(
        output.matches("is already taken, leaving").count(),
        2,
        "{output}"
    );
}

crate::test_support::test_cases! { check;
    test: false,
    test_same_bytes: true,
}
