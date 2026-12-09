//! What an NSP, NSZ, XCI or XCZ holds: each title's id, version and kind from
//! its CNMT, and an application's or a patch's names and display version from
//! the NACP in its control NCA. An NSZ leaves both NCAs uncompressed, and
//! reading one that is not costs a decompression of a few MiB at most. A game
//! card's titles are its secure partition's.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use crate::error::Result;
use crate::format::cnmt::{self, TITLE_ADD_ON_CONTENT, TITLE_APPLICATION, TITLE_PATCH};
use crate::format::nacp::{Board, Language, Nacp};
use crate::format::{nca, romfs, xci};
use crate::keys::Keys;
use crate::pipeline::{
    collect_title_keys, first_section, nca_stem, read_cnmt, read_member, read_pfs0,
};

/// Upper bound on a control NCA read for its NACP: its icons are its bulk,
/// a few MiB at most.
const MAX_CONTROL_NCA_SIZE: i64 = 0x400_0000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Application,
    Patch,
    AddOnContent,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Title {
    pub title_id: u64,
    /// The application a patch or add-on belongs to; an application's own id.
    pub application_id: u64,
    pub version: u32,
    pub kind: Kind,
    /// Its names, in the NACP's language order; none for an add-on, which
    /// has no NACP.
    pub names: Vec<(Language, String)>,
    /// The languages it supports; none for an add-on.
    pub languages: Vec<Language>,
    /// The age each rating board gave it, in [`Board`] order; all `None` for
    /// an add-on.
    pub ratings: [Option<u8>; Board::ALL.len()],
    pub display_version: Option<String>,
}

impl Title {
    /// American English, else British English, else the first name it has.
    pub fn name(&self) -> Option<&str> {
        [Language::AmericanEnglish, Language::BritishEnglish]
            .iter()
            .find_map(|language| {
                self.names
                    .iter()
                    .find(|(l, _)| l == language)
                    .map(|(_, name)| name.as_str())
            })
            .or_else(|| self.names.first().map(|(_, name)| name.as_str()))
    }
}

/// Every title an NSP, NSZ, XCI or XCZ holds, one per CNMT, in container
/// order. Titles of other kinds than applications, patches and add-ons are
/// left out.
pub fn describe(path: &Path, keys: &Keys) -> Result<Vec<Title>> {
    let mut file = File::open(path)?;
    let mut head = vec![];
    (&mut file)
        .take(xci::KEY_AREA_SIZE + xci::HEAD_OFFSET + 4)
        .read_to_end(&mut head)?;
    file.seek(SeekFrom::Start(0))?;
    let entries = match xci::is_xci(&head) {
        true => xci::secure_entries(&mut file)?,
        false => read_pfs0(&mut file)?.0,
    };
    let title_keys = collect_title_keys(&mut file, &entries)?;
    let mut titles = Vec::new();
    for entry in entries
        .iter()
        .filter(|e| nca_stem(&e.name).is_some_and(|stem| stem.ends_with(".cnmt")))
    {
        let cnmt = read_cnmt(&mut file, entry, keys, &title_keys)?;
        let kind = match cnmt.title_type {
            TITLE_APPLICATION => Kind::Application,
            TITLE_PATCH => Kind::Patch,
            TITLE_ADD_ON_CONTENT => Kind::AddOnContent,
            _ => continue,
        };
        let mut nacp = None;
        if let Some(control) = cnmt
            .content_entries
            .iter()
            .find(|c| c.content_type == cnmt::CONTENT_CONTROL)
        {
            let id = hex::encode(control.nca_id);
            if let Some(member) = entries
                .iter()
                .find(|e| nca_stem(&e.name) == Some(id.as_str()))
            {
                let bytes = read_member(&mut file, member, MAX_CONTROL_NCA_SIZE)?;
                let (hdr, section) = first_section(
                    &bytes,
                    &member.name,
                    nca::CONTENT_CONTROL,
                    keys,
                    &title_keys,
                )?;
                let offset = romfs::data_offset(&hdr[nca::fs_header_offset(0)..]) as usize;
                let image = section.get(offset..).unwrap_or_default();
                if let Some(bytes) = romfs::root_file(image, "control.nacp")? {
                    nacp = Some(Nacp::parse(bytes)?);
                }
            }
        }
        let (names, languages, ratings, display_version) = match nacp {
            Some(nacp) => (
                nacp.names,
                nacp.languages,
                nacp.ratings,
                nacp.display_version,
            ),
            None => (vec![], vec![], [None; Board::ALL.len()], None),
        };
        titles.push(Title {
            title_id: u64::from_str_radix(&cnmt.title_id, 16).unwrap_or_default(),
            application_id: cnmt.application_id,
            version: cnmt.version,
            kind,
            names,
            languages,
            ratings,
            display_version,
        });
    }
    Ok(titles)
}
