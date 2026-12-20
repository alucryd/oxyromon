// SPDX-License-Identifier: MIT OR Apache-2.0
//! What an ORE records about itself, for a person to read: how it was
//! written, what it holds and how it stores it.

use crate::Reader;
use crate::format::*;
use serde::Serialize;

/// What an ORE records about itself, from its header and metadata alone:
/// [`Reader::inspect`] gives enough, without its store.
#[derive(Debug, Clone)]
pub struct Details {
    /// The writer, `ore-rs` and its version.
    pub tool: String,
    /// What the ORE holds: `cartridge`, `rom`, `cd`, `gd-rom`, `disc`,
    /// `game-card`, `title` or `psn-package`.
    pub media: String,
    /// The platform it was written as: `gamecube`, `3ds`, `snes`…
    pub platform: String,
    /// The file it was written from, for what holds one.
    pub file_name: Option<String>,
    /// `stream` or `archive`.
    pub profile: String,
    /// The ORE's own codec, `zstd` or `lzma2`, and its level.
    pub codec: String,
    pub level: u32,
    /// The bytes a group decodes to.
    pub group_size: u64,
    pub chunker: String,
    /// The bytes it gives back, and the ORE file's own.
    pub size: u64,
    pub file_size: u64,
    /// Index records: chunks, zeros and generated runs.
    pub records: u32,
    /// The store a thin ORE's chunks lie in, as hex; none when standalone.
    pub store: Option<String>,
    /// Whether it carries a file index, so its files are read by name.
    pub file_index: bool,
    /// `stored-encrypted` or `stored-decrypted`, when the writer said.
    pub decrypt_policy: Option<String>,
    /// A title's ticket's name, when it kept one.
    pub ticket: Option<String>,
    /// Its areas by kind, in the order first met.
    pub areas: Vec<AreaSummary>,
    /// What the writer did, in order.
    pub ledger: Vec<LedgerStep>,
    /// The hashes it records of what it holds.
    pub identity: Vec<IdentityHash>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AreaSummary {
    /// `raw`, `cd-data`, `wiiu`, `ncch`, `vita-pfs`…: how it is stored.
    pub kind: String,
    pub count: u64,
    /// Bytes of what it gives back.
    pub bytes: u64,
    /// A codec its groups take other than the ORE's own.
    pub codec: Option<String>,
    /// A key it needs and does not carry.
    pub keyreq: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LedgerStep {
    /// `zero`, `mincdc-dedup`, `wiiu-decrypt`, `ctr-hashes`…
    pub id: String,
    pub bytes: Option<u64>,
    pub verified: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentityHash {
    /// What it covers: `logical`, or a file's name.
    pub view: String,
    pub algo: String,
    /// Lower-case hex.
    pub value: String,
}

/// A unit enum's name as its metadata spells it.
fn name<T: Serialize>(value: &T) -> String {
    from_cbor(&to_cbor(value)).unwrap_or_default()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

impl Reader {
    /// What it records about itself, as [`Details`] says.
    pub fn details(&self) -> Details {
        let meta = &self.meta;
        let mut areas: Vec<AreaSummary> = Vec::new();
        for area in &meta.media.areas {
            let (kind, codec) = (name(&area.kind), area.codec.as_ref().map(name));
            match areas.iter_mut().find(|summary| {
                summary.kind == kind && summary.codec == codec && summary.keyreq == area.keyreq
            }) {
                Some(summary) => {
                    summary.count += 1;
                    summary.bytes += area.len;
                }
                None => areas.push(AreaSummary {
                    kind,
                    count: 1,
                    bytes: area.len,
                    codec,
                    keyreq: area.keyreq.clone(),
                }),
            }
        }
        Details {
            tool: meta.provenance.tool.clone(),
            media: match meta.media.class {
                MEDIA_ROM_FLAT => "rom".into(),
                MEDIA_ROM_CARTRIDGE => "cartridge".into(),
                MEDIA_CD_2352 | MEDIA_CD_MIXED => "cd".into(),
                MEDIA_GD_ROM => "gd-rom".into(),
                MEDIA_DVD_2048 => "disc".into(),
                MEDIA_GAMECARD => "game-card".into(),
                MEDIA_CDN_TITLE => "title".into(),
                MEDIA_PSN_PACKAGE => "psn-package".into(),
                class => format!("class {class}"),
            },
            platform: meta.media.platform.clone(),
            file_name: self.file_name().map(String::from),
            profile: match self.profile() {
                Ok(Profile::Stream) => "stream".into(),
                Ok(Profile::Archive) => "archive".into(),
                Err(_) => format!("profile {}", self.header.profile),
            },
            codec: name(&meta.provenance.params.codec),
            level: meta.provenance.params.level,
            group_size: meta.provenance.params.group,
            chunker: meta.provenance.params.chunker.name.clone(),
            size: self.size(),
            file_size: self.file_size,
            records: self.header.chunk_count,
            store: self.store_uuid().map(|uuid| hex(&uuid)),
            file_index: self.has_file_index(),
            decrypt_policy: meta.provenance.decrypt_policy.as_ref().map(name),
            ticket: meta.media.ticket.as_ref().map(|ticket| ticket.name.clone()),
            areas,
            ledger: meta
                .ledger
                .iter()
                .map(|step| LedgerStep {
                    id: step.id.clone(),
                    bytes: step.bytes,
                    verified: step.verified,
                })
                .collect(),
            identity: self
                .identity()
                .map(|(view, algo, value)| IdentityHash {
                    view: view.into(),
                    algo: algo.into(),
                    value: hex(value),
                })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn details(name: &str) -> Details {
        Reader::inspect(
            &Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("spec/vectors")
                .join(name),
        )
        .unwrap()
        .details()
    }

    #[test]
    fn a_cartridge_rom() {
        let details = details("rom-zstd.ore");
        assert_eq!(details.tool, concat!("ore-rs ", env!("CARGO_PKG_VERSION")));
        assert_eq!(
            (details.media.as_str(), details.platform.as_str()),
            ("cartridge", "gb")
        );
        assert_eq!(details.file_name.as_deref(), Some("Vector.gb"));
        assert_eq!(
            (
                details.profile.as_str(),
                details.codec.as_str(),
                details.level
            ),
            ("stream", "zstd", 19)
        );
        assert_eq!(details.size, 524288);
        assert!(details.store.is_none() && !details.file_index);
        assert_eq!(
            details.areas,
            [AreaSummary {
                kind: "raw".into(),
                count: 1,
                bytes: 524288,
                codec: None,
                keyreq: None,
            }]
        );
        assert_eq!(details.identity[3].algo, "crc-32");
        assert_eq!(details.identity[3].value, "d58fcf0e");
    }

    #[test]
    fn a_decrypted_title_groups_its_areas_by_kind() {
        let details = details("3ds-title.ore");
        assert_eq!(details.media, "title");
        assert_eq!(details.ticket.as_deref(), Some("cetk"));
        let kinds: Vec<(&str, u64)> = details
            .areas
            .iter()
            .map(|area| (area.kind.as_str(), area.count))
            .collect();
        assert_eq!(kinds, [("ncch", 2), ("raw", 1)]);
        assert_eq!(details.ledger[0].id, "ctr-decrypt");
        assert_eq!(details.identity[1].view, "00000000");
    }

    #[test]
    fn a_file_index_and_a_decrypt_policy() {
        assert!(details("files.ore").file_index);
        let details = details("switch.ore");
        assert_eq!(details.decrypt_policy.as_deref(), Some("stored-decrypted"));
    }
}
