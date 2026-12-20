use super::*;

fn vector(name: &str) -> ore_rs::Details {
    Reader::inspect(
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("crates/ore-rs/spec/vectors")
            .join(name),
    )
    .unwrap()
    .details()
}

/// As a system wants it by default: standalone, the stream profile, the
/// codec left to ORE, and no keys imported.
fn wanted() -> Wanted {
    Wanted {
        thin: false,
        profile: "stream".into(),
        codec: None,
        switch_keys: false,
        ctr_keys: false,
    }
}

#[test]
fn nothing_when_it_is_as_the_system_wants() {
    assert!(outdated(&vector("rom-zstd.ore"), &wanted()).is_empty());
    assert!(outdated(&vector("files.ore"), &wanted()).is_empty());
    assert!(outdated(&vector("3ds-title.ore"), &wanted()).is_empty());
}

#[test]
fn settings_the_system_changed_since() {
    let wanted = Wanted {
        thin: true,
        profile: "archive".into(),
        codec: Some("lzma2"),
        ..wanted()
    };
    assert_eq!(
        outdated(&vector("rom-zstd.ore"), &wanted),
        [
            "Standalone, but the system keeps a store",
            "Written with the stream profile, the system asks for archive",
            "Compressed with zstd, the system asks for lzma2",
        ]
    );
}

#[tokio::test]
async fn a_title_written_without_keys_once_they_are_imported() {
    // a 3DS title's CIA to ORE, no 3DS keys imported: its writer still
    // records ctr-decrypt, of no bytes
    let mut env = crate::test_support::TestEnv::with_dat("Test System (20231024) (CIA).dat").await;
    let cia = env.fixture("Test Game (USA, Europe).cia").await;
    env.import_roms(&[&cia]).await;
    env.run(&["convert-roms", "-f", "ORE", "-a"]).await.unwrap();
    let romfiles = env.romfiles().await;
    let path = romfiles[0]
        .as_common(&mut env.connection)
        .await
        .unwrap()
        .path;
    let details = Reader::inspect(&path).unwrap().details();
    assert_eq!(details.media, "title");
    assert!(details.ledger.iter().any(|step| step.id == "ctr-decrypt"));

    assert!(outdated(&details, &wanted()).is_empty());
    let wanted = Wanted {
        ctr_keys: true,
        ..wanted()
    };
    assert_eq!(
        outdated(&details, &wanted),
        ["Stored encrypted, and its keys are imported now"]
    );
}

#[test]
fn switch_nca_stored_encrypted_once_its_keys_are_imported() {
    let mut details = vector("switch.ore");
    details.decrypt_policy = Some("stored-encrypted".into());
    let wanted = Wanted {
        switch_keys: true,
        ..wanted()
    };
    // its files are not listed while encrypted: one reason, not two
    assert!(!details.file_index);
    assert_eq!(
        outdated(&details, &wanted),
        ["Stored encrypted, and its keys are imported now"]
    );
}

#[test]
fn a_card_written_before_its_files_were_listed() {
    let mut details = vector("files.ore");
    details.file_index = false;
    assert_eq!(
        outdated(&details, &wanted()),
        ["No file index, which rebuilding may add"]
    );
    // a cartridge has no files to list
    assert!(outdated(&vector("rom-zstd.ore"), &wanted()).is_empty());
}
