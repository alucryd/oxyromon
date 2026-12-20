//! Packing: the fixture CIA, laid out as the CDN serves it, packs back into
//! itself but for the meta section it is packed without.

mod common;

use std::path::Path;

use cia_rs::{Ticket, Title, UnpackOptions, pack, unpack};
use common::fixture;

/// The fixture's title as a CDN folder: the TMD with its CP and CA
/// certificates appended, the ticket with its XS and CA ones, and the
/// contents named by ID. Returns the folder.
fn cdn_folder(dir: &Path) -> std::path::PathBuf {
    let parts = dir.join("parts");
    unpack(&fixture(), &parts, &UnpackOptions::default(), &mut |_| {}).unwrap();
    let certs = std::fs::read(parts.join("certs")).unwrap();
    let (ca, xs, cp) = (&certs[..0x400], &certs[0x400..0x700], &certs[0x700..]);
    let cdn = dir.join("cdn");
    std::fs::create_dir(&cdn).unwrap();
    let tmd = std::fs::read(parts.join("tmd")).unwrap();
    std::fs::write(cdn.join("tmd.2145"), [&tmd[..], cp, ca].concat()).unwrap();
    let ticket = std::fs::read(parts.join("tik")).unwrap();
    std::fs::write(cdn.join("cetk"), [&ticket[..], xs, ca].concat()).unwrap();
    std::fs::rename(parts.join("content.0000.7926fc67"), cdn.join("7926fc67")).unwrap();
    cdn
}

#[test]
fn a_cdn_folder_packs_back_into_its_cia() {
    let dir = tempfile::tempdir().unwrap();
    let cdn = cdn_folder(dir.path());
    // an older TMD is passed over for the newest
    std::fs::write(cdn.join("tmd.1024"), b"stale").unwrap();
    let output = dir.path().join("out.cia");
    let title = Title::from_cdn_folder(&cdn).unwrap();
    let mut consumed = 0;
    pack(&title, &output, &mut |n| consumed += n).unwrap();

    let packed = std::fs::read(&output).unwrap();
    let mut expected = std::fs::read(fixture()).unwrap();
    // the fixture's contents end where its meta section starts
    expected.truncate(0x11_F900);
    expected[0x14..0x18].fill(0);
    assert!(packed == expected);
    assert_eq!(consumed, 4660 + 2640 + 1_163_264);
    assert!(!dir.path().join("out.cia.part").exists());
}

#[test]
fn a_missing_content_fails_and_leaves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let cdn = cdn_folder(dir.path());
    std::fs::remove_file(cdn.join("7926fc67")).unwrap();
    let output = dir.path().join("out.cia");
    let title = Title::from_cdn_folder(&cdn).unwrap();
    let error = pack(&title, &output, &mut |_| {}).unwrap_err();
    assert!(error.to_string().contains("no content 7926fc67"), "{error}");
    assert!(!output.exists());
}

#[test]
fn a_ticket_without_certificates_fails() {
    let dir = tempfile::tempdir().unwrap();
    let cdn = cdn_folder(dir.path());
    let ticket = std::fs::read(cdn.join("cetk")).unwrap();
    std::fs::write(cdn.join("cetk"), &ticket[..0x350]).unwrap();
    let title = Title::from_cdn_folder(&cdn).unwrap();
    let error = pack(&title, &dir.path().join("out.cia"), &mut |_| {}).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("ticket carries no certificate chain"),
        "{error}"
    );
}

#[test]
fn a_folder_without_a_ticket_packs_with_a_generic_one() {
    let dir = tempfile::tempdir().unwrap();
    let cdn = cdn_folder(dir.path());
    let cetk = std::fs::read(cdn.join("cetk")).unwrap();
    std::fs::remove_file(cdn.join("cetk")).unwrap();
    let mut title = Title::from_cdn_folder(&cdn).unwrap();
    assert!(title.ticket.is_none());
    let output = dir.path().join("out.cia");
    let error = pack(&title, &output, &mut |_| {}).unwrap_err();
    assert!(error.to_string().contains("no ticket"), "{error}");

    // the real ticket's title key and common key index, its XS certificate
    title.ticket = Some(Ticket::Generic {
        title_key: cetk[0x1BF..0x1CF].try_into().unwrap(),
        common_key_index: cetk[0x1F1],
        xs_cert: cetk[0x350..0x650].to_vec(),
    });
    pack(&title, &output, &mut |_| {}).unwrap();

    // the CIA but for the ticket's signature, ID, and the rights granting
    // every content rather than the one the title has
    let packed = std::fs::read(&output).unwrap();
    let mut expected = std::fs::read(fixture()).unwrap();
    expected.truncate(0x11_F900);
    expected[0x14..0x18].fill(0);
    assert_eq!(packed.len(), expected.len());
    let ticket = 0x2A40;
    let differing: Vec<usize> = (0..packed.len())
        .filter(|&at| packed[at] != expected[at])
        .collect();
    assert!(
        differing.iter().all(|&at| {
            (ticket + 0x004..ticket + 0x104).contains(&at)
                || (ticket + 0x1D0..ticket + 0x1D8).contains(&at)
                || (ticket + 0x2D0..ticket + 0x350).contains(&at)
        }),
        "{:x?}",
        differing.iter().map(|at| at - ticket).collect::<Vec<_>>()
    );
    assert!(
        packed[ticket + 0x2D0..ticket + 0x350]
            .iter()
            .all(|&b| b == 0xFF)
    );
}

#[test]
fn a_content_named_otherwise_is_found_by_its_size() {
    let dir = tempfile::tempdir().unwrap();
    let cdn = cdn_folder(dir.path());
    // as the DAT names it
    std::fs::rename(cdn.join("7926fc67"), cdn.join("00000000")).unwrap();
    let title = Title::from_cdn_folder(&cdn).unwrap();
    assert_eq!(title.contents[&0x7926_FC67], cdn.join("00000000"));

    // a second file of its size leaves it out
    std::fs::copy(cdn.join("00000000"), cdn.join("00000001")).unwrap();
    let title = Title::from_cdn_folder(&cdn).unwrap();
    assert!(title.contents.is_empty());
}
