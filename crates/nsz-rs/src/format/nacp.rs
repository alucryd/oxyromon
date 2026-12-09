//! NACP (`control.nacp`): an application's names per language, the
//! languages it supports, its age ratings and its display version.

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
}

impl Language {
    pub const ALL: [Language; 16] = [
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
    ];
}

const TITLE_SIZE: usize = 0x300;
const NAME_SIZE: usize = 0x200;
const SUPPORTED_LANGUAGES: usize = 0x302C;
const RATING_AGE: usize = 0x3040;
const DISPLAY_VERSION: usize = 0x3060;
const DISPLAY_VERSION_SIZE: usize = 0x10;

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

impl Nacp {
    pub fn parse(buf: &[u8]) -> Result<Nacp> {
        if buf.len() < DISPLAY_VERSION + DISPLAY_VERSION_SIZE {
            return Err(Error::Corrupt("nacp too short".into()));
        }
        let names = Language::ALL
            .iter()
            .enumerate()
            .filter_map(|(i, &language)| {
                let at = i * TITLE_SIZE;
                string(&buf[at..at + NAME_SIZE]).map(|name| (language, name))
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
