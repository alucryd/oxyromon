use super::*;
use crate::test_support::RecordingTerm;

/// Files of the same content are told apart by their names: the exact one,
/// or, unattended, the closest.
#[tokio::test]
async fn test() {
    // given a game listing the same content under three names
    let mut env = TestEnv::new().await;
    let (disc, _) = setup(&mut env).await;
    const EBOOT: &str = "PS3_GAME/USRDIR/EBOOT.BIN";
    let roms = find_roms(&mut env.connection).await;
    let eboot = roms.iter().find(|rom| rom.name == EBOOT).unwrap();
    for name in ["DATA.BIN", "OTHER.BIN"] {
        create_rom(
            &mut env.connection,
            name,
            eboot.size,
            eboot.md5.as_ref().unwrap(),
            eboot.game_id,
            eboot.parent_id,
            false,
        )
        .await;
    }
    // and a folder with one of them as listed, one renamed and one missing,
    // a file the game doesn't list, and a second copy of one it does
    let jb = env.tmp_directory.join(GAME);
    disc.write_jb(&jb);
    std::fs::write(jb.join("DATA1.BIN"), disc.file(EBOOT)).unwrap();
    std::fs::write(jb.join("NOTES.TXT"), "notes").unwrap();
    std::fs::copy(jb.join("PS3_GAME/PARAM.SFO"), jb.join("COPY.SFO")).unwrap();
    // and its update, which most go without
    let update = jb.join(ps3::UPDATE_PATH);
    std::fs::create_dir_all(update.parent().unwrap()).unwrap();
    std::fs::write(&update, disc.file(ps3::UPDATE_PATH)).unwrap();

    // when
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    env.run(&[
        "import-roms",
        "-s",
        "Sony - PlayStation 3",
        "-u",
        "skip",
        jb.to_str().unwrap(),
    ])
    .await
    .unwrap();

    // then each goes to its ROM, and the missing one is still missing
    let romfiles = romfiles_by_rom(&mut env).await;
    assert!(romfiles[EBOOT].ends_with(EBOOT));
    assert!(romfiles["DATA.BIN"].ends_with("DATA.BIN"));
    assert!(!romfiles.contains_key("OTHER.BIN"));
    assert!(romfiles.contains_key("PS3_GAME/PARAM.SFO"));
    assert!(std::fs::read(&romfiles[ps3::UPDATE_PATH]).unwrap() == disc.file(ps3::UPDATE_PATH));
    // and the unknown file is left where it was
    assert!(jb.join("NOTES.TXT").is_file());
    let output = term.contents();
    for line in ["No match", "Already imported"] {
        assert!(output.contains(line), "{line} not in {output}");
    }
}
