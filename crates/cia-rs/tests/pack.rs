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

#[test]
fn a_generic_ticket_grants_contents_past_the_first_1024() {
    let dir = tempfile::tempdir().unwrap();
    let cdn = dir.path().join("cdn");
    std::fs::create_dir(&cdn).unwrap();
    let (first, second) = ([1u8; 16], [2u8; 16]);
    let records = [
        common::rec(0x10, 0, &first),
        common::rec(0x11, 0x400, &second),
    ];
    // a TMD with its CP and CA certificates, as their types and sizes go
    let cert = |size: usize, sig_type: u32| {
        let mut cert = vec![0u8; size];
        cert[..4].copy_from_slice(&sig_type.to_be_bytes());
        cert
    };
    let tmd = common::tmd(0x0004_0000_0012_3400, 3, &records);
    std::fs::write(
        cdn.join("tmd"),
        [tmd, cert(0x300, 0x0001_0004), cert(0x400, 0x0001_0003)].concat(),
    )
    .unwrap();
    std::fs::write(cdn.join("00000010"), first).unwrap();
    std::fs::write(cdn.join("00000011"), second).unwrap();
    let mut title = Title::from_cdn_folder(&cdn).unwrap();
    title.ticket = Some(Ticket::Generic {
        title_key: [0x42; 16],
        common_key_index: 0,
        xs_cert: cert(0x300, 0x0001_0004),
    });
    let output = dir.path().join("out.cia");
    pack(&title, &output, &mut |_| {}).unwrap();

    // two rights fields, the second starting at content 1024, all granted
    let cia = std::fs::read(&output).unwrap();
    let ticket_size = u32::from_le_bytes(cia[0x0C..0x10].try_into().unwrap()) as usize;
    assert_eq!(ticket_size, 0x2A4 + 0x28 + 2 * 0x84);
    let index = 0x2A40 + 0x2A4;
    assert_eq!(&cia[index + 0x18..index + 0x1C], 2u32.to_be_bytes());
    let second_field = index + 0x28 + 0x84;
    assert_eq!(
        &cia[second_field + 2..second_field + 4],
        0x400u16.to_be_bytes()
    );
    assert!(
        cia[second_field + 4..second_field + 0x84]
            .iter()
            .all(|&b| b == 0xFF)
    );
    // and both contents, read back from where the CIA says they are
    let parsed = cia_rs::Cia::parse(&output, &mut |_| {}).unwrap();
    assert_eq!(parsed.contents().len(), 2);
}

#[cfg(unix)]
#[test]
fn a_symlink_planted_as_the_part_file_is_not_followed() {
    let dir = tempfile::tempdir().unwrap();
    let cdn = cdn_folder(dir.path());
    let victim = dir.path().join("victim");
    std::fs::write(&victim, b"keep me").unwrap();
    let output = dir.path().join("out.cia");
    std::os::unix::fs::symlink(&victim, dir.path().join("out.cia.part")).unwrap();

    let title = Title::from_cdn_folder(&cdn).unwrap();
    pack(&title, &output, &mut |_| {}).unwrap();

    assert_eq!(std::fs::read(&victim).unwrap(), b"keep me");
    assert!(!std::fs::symlink_metadata(&output).unwrap().is_symlink());
    assert!(!dir.path().join("out.cia.part").exists());
}
