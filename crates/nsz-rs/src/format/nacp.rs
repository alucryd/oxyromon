//! NACP (`control.nacp`): an application's names per language and its
//! display version.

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
const DISPLAY_VERSION: usize = 0x3060;
const DISPLAY_VERSION_SIZE: usize = 0x10;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Nacp {
    /// The names it has, in the NACP's language order.
    pub names: Vec<(Language, String)>,
    pub display_version: Option<String>,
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
        Ok(Nacp {
            names,
            display_version: string(&buf[DISPLAY_VERSION..DISPLAY_VERSION + DISPLAY_VERSION_SIZE]),
        })
    }

    /// The name in `language`, if it has one.
    pub fn name(&self, language: Language) -> Option<&str> {
        self.names
            .iter()
            .find(|(l, _)| *l == language)
            .map(|(_, name)| name.as_str())
    }
}
