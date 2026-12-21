//! GDI, what Dreamcast optical drive emulators such as GDEMU load, made from
//! Redump's CUE/BIN by the gdi-rs crate, a port of gdidrop, and its sheet,
//! read to put a GDI set's tracks in order.

use super::common::*;
use super::mimetype::*;
use super::model::Rom;
use super::progress::*;
use anyhow::{Context, Result, bail};
use indicatif::ProgressBar;
use std::fs;
use std::path::Path;

/// Maximum tracks in a GDI sheet, matching `chd-rs` (`MAX_TRACKS + 1`).
const MAX_GDI_TRACKS: usize = 100;

pub struct GdiRomPartition<'a> {
    pub gdi_rom: &'a Rom,
    pub track_roms: Vec<&'a Rom>,
    pub extra_roms: Vec<&'a Rom>,
}

pub fn is_gdi_name(name: &str) -> bool {
    Path::new(name)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case(GDI_EXTENSION))
}

fn is_gdi_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

/// Reads one token at `i` as `chd-rs`'s `tokenize` does, but fails on an unclosed quote.
fn next_gdi_token(line: &[u8], mut i: usize) -> Result<(String, usize)> {
    let mut token = Vec::new();
    let mut single_quote = false;
    let mut double_quote = false;
    while let Some(&byte) = line.get(i) {
        if !is_gdi_space(byte) {
            break;
        }
        i += 1;
    }
    while let Some(&byte) = line.get(i) {
        if !single_quote && byte == b'"' {
            double_quote = !double_quote;
        } else if !double_quote && byte == b'\'' {
            single_quote = !single_quote;
        } else if !single_quote && !double_quote && is_gdi_space(byte) {
            break;
        } else {
            token.push(byte);
        }
        i += 1;
    }
    if double_quote || single_quote {
        bail!("GDI line has unclosed quotation mark");
    }
    let text = String::from_utf8(token).context("GDI token is not valid UTF-8")?;
    Ok((text, i))
}

struct GdiTrack {
    name: String,
    track_type: String,
    sector_size: String,
}

/// Reads a `.gdi` sheet's tracks, ordered `1..=count`.
fn read_gdi_tracks(content: &str) -> Result<Vec<GdiTrack>> {
    let mut lines = content.lines();
    let Some(first) = lines.next() else {
        bail!("GDI doesn't have track count (blank file?)");
    };
    let (count_token, _) = next_gdi_token(first.as_bytes(), 0)?;
    if count_token.is_empty() {
        bail!("GDI doesn't have track count (blank file?)");
    }
    let track_count: usize = count_token
        .parse()
        .with_context(|| format!("Invalid GDI track count: \"{count_token}\""))?;
    if track_count == 0 {
        bail!("GDI header specifies no tracks");
    }
    if track_count > MAX_GDI_TRACKS {
        bail!("GDI expects too many tracks: {track_count} (maximum is {MAX_GDI_TRACKS})");
    }

    let mut tracks: Vec<Option<GdiTrack>> = Vec::new();
    tracks.resize_with(track_count, || None);
    for line in lines {
        if line.trim().is_empty() {
            continue;
        }
        let bytes = line.as_bytes();
        let mut fields = Vec::with_capacity(6);
        let mut i = 0;
        loop {
            let (token, next_i) = next_gdi_token(bytes, i)?;
            if next_i == i {
                break;
            }
            i = next_i;
            if !token.is_empty() {
                fields.push(token);
            }
        }
        if fields.len() != 6 {
            bail!(
                "GDI track entry should have 6 fields, found {}",
                fields.len()
            );
        }
        let track_num: usize = fields[0]
            .parse()
            .with_context(|| format!("Invalid GDI track number: \"{}\"", fields[0]))?;
        if track_num == 0 || track_num > track_count {
            bail!("Track {track_num} is out of expected range of 1 to {track_count}");
        }
        let slot = &mut tracks[track_num - 1];
        if slot.is_some() {
            bail!("Duplicate GDI track {track_num}");
        }
        *slot = Some(GdiTrack {
            name: std::mem::take(&mut fields[4]),
            track_type: std::mem::take(&mut fields[2]),
            sector_size: std::mem::take(&mut fields[3]),
        });
    }

    tracks
        .into_iter()
        .enumerate()
        .map(|(i, track)| track.with_context(|| format!("GDI is missing track {}", i + 1)))
        .collect()
}

/// Parses a `.gdi` sheet `chd-rs` can make a CHD of, and returns its track
/// filenames ordered `1..=count`.
pub fn parse_gdi_tracks(content: &str) -> Result<Vec<String>> {
    read_gdi_tracks(content)?
        .into_iter()
        .map(|track| {
            let track_type = track.track_type.parse::<u32>().ok();
            let sector_size = track.sector_size.parse::<u32>().ok();
            match (track_type, sector_size) {
                (Some(4), Some(2048 | 2352)) | (Some(0), Some(1..)) => Ok(track.name),
                _ => bail!(
                    "Unsupported GDI track type {} with sector size {}",
                    track.track_type,
                    track.sector_size
                ),
            }
        })
        .collect()
}

/// Reads a `.gdi` file from disk and returns its ordered track filenames,
/// whatever their sectors: a set is told by its files even when no CHD can be
/// made of it.
pub fn parse_gdi_track_names(path: &Path) -> Result<Vec<String>> {
    let content = fs::read_to_string(path)
        .with_context(|| format!("Failed to read GDI \"{}\"", path.display()))?;
    let tracks = read_gdi_tracks(&content)
        .with_context(|| format!("Failed to parse GDI \"{}\"", path.display()))?;
    Ok(tracks.into_iter().map(|track| track.name).collect())
}

/// Partitions `roms` into the single `.gdi` sheet, ordered tracks, and extras.
pub fn partition_gdi_roms<'a>(
    roms: &[&'a Rom],
    track_names: &[String],
) -> Result<GdiRomPartition<'a>> {
    let mut gdi_index = None;
    for (i, rom) in roms.iter().enumerate() {
        if is_gdi_name(&rom.name) {
            if gdi_index.is_some() {
                bail!("Multiple GDI ROMs found in game");
            }
            gdi_index = Some(i);
        }
    }
    let gdi_index = gdi_index.context("No GDI ROM found in game")?;
    let others: Vec<&Rom> = roms
        .iter()
        .enumerate()
        .filter_map(|(i, &rom)| (i != gdi_index).then_some(rom))
        .collect();
    let (track_roms, extra_roms) = match_gdi_tracks(&others, track_names)?;

    Ok(GdiRomPartition {
        gdi_rom: roms[gdi_index],
        track_roms,
        extra_roms,
    })
}

/// Takes the ROM of each of `track_names` from `roms`, in order, named alike or
/// else alike but for ASCII case; returns them and the ROMs left over.
fn match_gdi_tracks<'a>(
    roms: &[&'a Rom],
    track_names: &[String],
) -> Result<(Vec<&'a Rom>, Vec<&'a Rom>)> {
    let mut used = vec![false; roms.len()];
    let mut track_roms = Vec::with_capacity(track_names.len());
    for track_name in track_names {
        let matched = roms
            .iter()
            .enumerate()
            .position(|(i, rom)| !used[i] && rom.name == *track_name)
            .or_else(|| {
                roms.iter()
                    .enumerate()
                    .position(|(i, rom)| !used[i] && rom.name.eq_ignore_ascii_case(track_name))
            });
        let Some(index) = matched else {
            bail!("GDI track \"{track_name}\" not found in game ROMs");
        };
        used[index] = true;
        track_roms.push(roms[index]);
    }

    let extra_roms = roms
        .iter()
        .enumerate()
        .filter_map(|(i, &rom)| (!used[i]).then_some(rom))
        .collect();

    Ok((track_roms, extra_roms))
}

pub fn order_gdi_track_roms<'a>(chd_roms: &[&'a Rom], gdi_path: &Path) -> Result<Vec<&'a Rom>> {
    let track_names = parse_gdi_track_names(gdi_path)?;
    let (track_roms, extra_roms) = match_gdi_tracks(chd_roms, &track_names)?;
    if !extra_roms.is_empty() {
        bail!(
            "CHD track count mismatch: expected {}, found {} extra ROM(s)",
            track_roms.len(),
            extra_roms.len()
        );
    }
    Ok(track_roms)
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
        let is_gdi = self
            .path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case(GDI_EXTENSION));
        if !is_gdi {
            bail!("Not a valid gdi");
        }
        for track_romfile in &track_romfiles {
            let extension = track_romfile.path.extension().and_then(|ext| ext.to_str());
            match extension {
                Some(ext)
                    if ext.eq_ignore_ascii_case(BIN_EXTENSION)
                        || ext.eq_ignore_ascii_case(RAW_EXTENSION)
                        || ext.eq_ignore_ascii_case(ISO_EXTENSION) => {}
                Some(ext) => bail!("Not a valid track file extension: {}", ext.to_lowercase()),
                None => bail!(
                    "Track file has no valid extension: {}",
                    track_romfile.path.display()
                ),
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
