//! NACP (`control.nacp`): an application's names per language, the
//! languages it supports, its age ratings and its display version.

use std::io::Read;

use crate::error::{Error, Result};

/// The languages of a NACP's title entries, in their order there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Language {
    AmericanEnglish,
    BritishEnglish,
    Japanese,
    French,
    German,
    LatinAmericanSpanish,
    Spanish,
    Italian,
    Dutch,
    CanadianFrench,
    Portuguese,
    Russian,
    Korean,
    TraditionalChinese,
    SimplifiedChinese,
    BrazilianPortuguese,
    /// Firmware 21.0.0 on; only a compressed title block has its name.
    Polish,
    Thai,
}

impl Language {
    pub const ALL: [Language; 18] = [
        Language::AmericanEnglish,
        Language::BritishEnglish,
        Language::Japanese,
        Language::French,
        Language::German,
        Language::LatinAmericanSpanish,
        Language::Spanish,
        Language::Italian,
        Language::Dutch,
        Language::CanadianFrench,
        Language::Portuguese,
        Language::Russian,
        Language::Korean,
        Language::TraditionalChinese,
        Language::SimplifiedChinese,
        Language::BrazilianPortuguese,
        Language::Polish,
        Language::Thai,
    ];
}

const TITLE_SIZE: usize = 0x300;
const NAME_SIZE: usize = 0x200;
const SUPPORTED_LANGUAGES: usize = 0x302C;
const RATING_AGE: usize = 0x3040;
const DISPLAY_VERSION: usize = 0x3060;
const DISPLAY_VERSION_SIZE: usize = 0x10;
/// 1 when the title entries are Deflate-compressed: a little-endian u16
/// length, then raw Deflate, of up to 32 entries.
const TITLE_COMPRESSION: usize = 0x3215;
const TITLES_SIZE: usize = 0x3000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Nacp {
    /// The names it has, in the NACP's language order.
    pub names: Vec<(Language, String)>,
    /// The languages it supports, in the NACP's language order.
    pub languages: Vec<Language>,
    /// The age each rating board gave it, in [`Board`] order; `None` where a
    /// board did not rate it.
    pub ratings: [Option<u8>; Board::ALL.len()],
    pub display_version: Option<String>,
}

/// The rating boards of a NACP's age ratings, in their order there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Board {
    Cero,
    GracGcrb,
    Gsrmr,
    Esrb,
    ClassInd,
    Usk,
    Pegi,
    PegiPortugal,
    PegiBbfc,
    Russian,
    Acb,
    Oflc,
    IarcGeneric,
}

impl Board {
    pub const ALL: [Board; 13] = [
        Board::Cero,
        Board::GracGcrb,
        Board::Gsrmr,
        Board::Esrb,
        Board::ClassInd,
        Board::Usk,
        Board::Pegi,
        Board::PegiPortugal,
        Board::PegiBbfc,
        Board::Russian,
        Board::Acb,
        Board::Oflc,
        Board::IarcGeneric,
    ];
}

/// A NUL-terminated UTF-8 string, `None` when empty.
fn string(bytes: &[u8]) -> Option<String> {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    let s = String::from_utf8_lossy(&bytes[..end]).trim().to_string();
    (!s.is_empty()).then_some(s)
}

/// The title entries of a compressed title block.
fn inflate_titles(block: &[u8]) -> Result<Vec<u8>> {
    let size = u16::from_le_bytes([block[0], block[1]]) as usize;
    let deflated = block
        .get(2..2 + size)
        .ok_or_else(|| Error::Corrupt("nacp titles beyond their block".into()))?;
    let mut titles = vec![];
    // 32 entries at most: anything longer is not a title block
    flate2::read::DeflateDecoder::new(deflated)
        .take((32 * TITLE_SIZE) as u64)
        .read_to_end(&mut titles)
        .map_err(|e| Error::Corrupt(format!("nacp titles: {e}")))?;
    Ok(titles)
}

impl Nacp {
    pub fn parse(buf: &[u8]) -> Result<Nacp> {
        if buf.len() <= TITLE_COMPRESSION {
            return Err(Error::Corrupt("nacp too short".into()));
        }
        let inflated;
        let titles = match buf[TITLE_COMPRESSION] {
            1 => {
                inflated = inflate_titles(&buf[..TITLES_SIZE])?;
                &inflated[..]
            }
            _ => &buf[..TITLES_SIZE],
        };
        let names = Language::ALL
            .iter()
            .enumerate()
            .filter_map(|(i, &language)| {
                let at = i * TITLE_SIZE;
                string(titles.get(at..at + NAME_SIZE)?).map(|name| (language, name))
            })
            .collect();
        let flags = u32::from_le_bytes(
            buf[SUPPORTED_LANGUAGES..SUPPORTED_LANGUAGES + 4]
                .try_into()
                .unwrap(),
        );
        let languages = Language::ALL
            .iter()
            .enumerate()
            .filter(|(i, _)| flags & (1 << i) != 0)
            .map(|(_, &language)| language)
            .collect();
        // -1, 0xFF, where a board did not rate it
        let ratings = std::array::from_fn(|i| Some(buf[RATING_AGE + i]).filter(|&age| age != 0xFF));
        Ok(Nacp {
            names,
            languages,
            ratings,
            display_version: string(&buf[DISPLAY_VERSION..DISPLAY_VERSION + DISPLAY_VERSION_SIZE]),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 32 title entries, "Game" in American English, "Gra" in Polish and
    /// "เกม" in Thai, compressed by Python's zlib as raw Deflate
    /// (`zlib.compressobj(9, zlib.DEFLATED, -15)`).
    const DEFLATED_TITLES: &str = "edd041110010100040ede4f0f0f49180285ad0e6a2a861c66e84cda5d50400000000000000000000003c2df722816fc519b167eca5020000000000000000000078dc05";

    #[test]
    fn compressed_titles_are_read() {
        let deflated = hex::decode(DEFLATED_TITLES).unwrap();
        let mut nacp = vec![0u8; 0x4000];
        nacp[..2].copy_from_slice(&(deflated.len() as u16).to_le_bytes());
        nacp[2..2 + deflated.len()].copy_from_slice(&deflated);
        nacp[TITLE_COMPRESSION] = 1;
        nacp[SUPPORTED_LANGUAGES..SUPPORTED_LANGUAGES + 4]
            .copy_from_slice(&(1u32 | 1 << 16 | 1 << 17).to_le_bytes());
        let parsed = Nacp::parse(&nacp).unwrap();
        assert_eq!(
            parsed.names,
            vec![
                (Language::AmericanEnglish, "Game".to_string()),
                (Language::Polish, "Gra".to_string()),
                (Language::Thai, "เกม".to_string()),
            ]
        );
        assert_eq!(
            parsed.languages,
            vec![Language::AmericanEnglish, Language::Polish, Language::Thai]
        );
    }

    #[test]
    fn a_nacp_short_of_its_compression_flag_is_corrupt() {
        assert!(matches!(
            Nacp::parse(&[0; TITLE_COMPRESSION]),
            Err(Error::Corrupt(_))
        ));
        assert!(Nacp::parse(&[0; TITLE_COMPRESSION + 1]).is_ok());
    }
}
