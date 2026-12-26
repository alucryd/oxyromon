//! GDI, what Dreamcast optical drive emulators such as GDEMU load, made from
//! Redump's CUE/BIN by the gdi-rs crate, a port of gdidrop, and its sheet,
//! read to put a GDI set's tracks in order.

use super::common::*;
use super::mimetype::*;
use super::model::Rom;
use super::progress::*;
use anyhow::{Context, Result, bail};
use indicatif::ProgressBar;
use std::collections::BTreeMap;
use std::path::Path;

/// Splits a sheet's line in its fields, quoted or not, as chd-rs does.
fn split_gdi_line(line: &str) -> Vec<String> {
    let mut fields = vec![String::new()];
    let mut open_quote = None;
    for c in line.chars() {
        if open_quote == Some(c) {
            open_quote = None;
        } else if open_quote.is_none() && matches!(c, '"' | '\'') {
            open_quote = Some(c);
        } else if open_quote.is_none() && c.is_ascii_whitespace() {
            fields.push(String::new());
        } else if let Some(field) = fields.last_mut() {
            field.push(c);
        }
    }
    fields.retain(|field| !field.is_empty());
    fields
}

/// A track as its sheet lists it.
pub struct GdiTrack {
    pub first_sector: u64,
    pub sector_size: u64,
    pub name: String,
}

/// The tracks `sheet` lists, in the order of their numbers, or none when it
/// cannot be read as a GDI sheet.
fn read_gdi_tracks(sheet: &str) -> Option<Vec<GdiTrack>> {
    let mut tracks = BTreeMap::new();
    // the first line is the number of tracks
    for line in sheet.lines().skip(1) {
        let mut fields = split_gdi_line(line);
        if fields.is_empty() {
            continue;
        }
        // number, first sector, type, sector size, name, offset
        if fields.len() != 6 {
            return None;
        }
        let number: usize = fields[0].parse().ok()?;
        let track = GdiTrack {
            first_sector: fields[1].parse().ok()?,
            sector_size: fields[3].parse().ok()?,
            name: fields.swap_remove(4),
        };
        tracks.insert(number, track);
    }
    Some(tracks.into_values().collect())
}

/// Finds the ROM of each track `sheet` lists among `roms`, named alike or else
/// alike but for ASCII case. Returns them in its order, each after its track, and
/// the ROMs left over, or none when it lists another track.
#[allow(clippy::type_complexity)]
pub fn find_gdi_track_roms<'a>(
    roms: &[&'a Rom],
    sheet: &str,
) -> Option<(Vec<(GdiTrack, &'a Rom)>, Vec<&'a Rom>)> {
    let mut left = roms.to_vec();
    let mut track_roms = Vec::with_capacity(roms.len());
    for track in read_gdi_tracks(sheet)? {
        let index = left
            .iter()
            .position(|rom| rom.name == track.name)
            .or_else(|| {
                left.iter()
                    .position(|rom| rom.name.eq_ignore_ascii_case(&track.name))
            })?;
        track_roms.push((track, left.remove(index)));
    }
    Some((track_roms, left))
}

/// Puts `roms`, those of a CHD's tracks, in the order `sheet` lists them. Returns
/// none unless it lists them all and no other.
pub fn order_gdi_track_roms<'a>(roms: &[&'a Rom], sheet: &str) -> Option<Vec<&'a Rom>> {
    let (track_roms, left) = find_gdi_track_roms(roms, sheet)?;
    left.is_empty()
        .then(|| track_roms.into_iter().map(|(_, rom)| rom).collect())
}

#[derive(Clone)]
pub struct GdiRomfile {
    pub gdi_romfile: CommonRomfile,
    pub track_romfiles: Vec<CommonRomfile>,
}

pub trait AsGdi {
    fn as_gdi(self, track_romfiles: Vec<CommonRomfile>) -> Result<GdiRomfile>;
}

pub trait ToGdi {
    async fn to_gdi<P: AsRef<Path>>(
        &self,
        progress_bar: &ProgressBar,
        destination_directory: &P,
    ) -> Result<GdiRomfile>;
}

// === GDI TRAIT IMPLEMENTATIONS ===

impl AsGdi for CommonRomfile {
    fn as_gdi(self, track_romfiles: Vec<CommonRomfile>) -> Result<GdiRomfile> {
        if self
            .path
            .extension()
            .unwrap()
            .to_str()
            .unwrap()
            .to_lowercase()
            != GDI_EXTENSION
        {
            bail!("Not a valid gdi");
        }
        // Validate track files (can be .bin, .raw, or other valid extensions)
        for track_romfile in &track_romfiles {
            let extension = track_romfile
                .path
                .extension()
                .unwrap()
                .to_str()
                .unwrap()
                .to_lowercase();
            if extension != BIN_EXTENSION && extension != RAW_EXTENSION {
                bail!("Not a valid track file extension: {}", extension);
            }
        }
        Ok(GdiRomfile {
            gdi_romfile: self,
            track_romfiles,
        })
    }
}

impl ToGdi for CueBinRomfile {
    async fn to_gdi<P: AsRef<Path>>(
        &self,
        progress_bar: &ProgressBar,
        destination_directory: &P,
    ) -> Result<GdiRomfile> {
        start_action(progress_bar, Some("Converting CUE/BIN to GDI"));

        let cue = self.cue_romfile.path.clone();
        let destination = destination_directory.as_ref().to_path_buf();
        // The CUE's BINs, which the conversion reports reading.
        let length = gdi_rs::input_size(&cue)?;
        let gdi = run_blocking(progress_bar, length, move |progress| {
            gdi_rs::convert(&cue, &destination, progress)
        })
        .await
        .with_context(|| {
            format!(
                "Failed to convert \"{}\" to GDI",
                self.cue_romfile.path.display()
            )
        })?;

        stop_action(progress_bar);

        Ok(GdiRomfile {
            gdi_romfile: CommonRomfile::from_path(&gdi.gdi)?,
            track_romfiles: gdi
                .tracks
                .iter()
                .map(CommonRomfile::from_path)
                .collect::<Result<Vec<CommonRomfile>>>()?,
        })
    }
}

#[cfg(test)]
mod tests;
