//! Per-file tests for this module. The re-export keeps each
//! file's `use super::*;` pointing at the subcommand's namespace.
pub use super::*;

use crate::gdi::{AsGdi, GdiRomfile, parse_gdi_track_names};
use crate::test_support::{SyntheticGdiSpec, TestEnv};

fn load_gdi(folder: &Path, gdi_name: &str) -> GdiRomfile {
    let gdi_path = folder.join(gdi_name);
    let track_names = parse_gdi_track_names(&gdi_path).unwrap();
    let track_romfiles = track_names
        .iter()
        .map(|name| CommonRomfile::from_path(&folder.join(name)).unwrap())
        .collect();
    CommonRomfile::from_path(&gdi_path)
        .unwrap()
        .as_gdi(track_romfiles)
        .unwrap()
}

/// The folder of a GDI set of three tracks, its sheet named `disc.gdi`.
fn gdi_set(env: &TestEnv) -> PathBuf {
    let set = env.create_synthetic_gdi_set(
        "Test Dreamcast",
        &[SyntheticGdiSpec {
            game_name: "Game",
            seed: 11,
            ..Default::default()
        }],
    );
    set.games[0].folder.clone()
}

mod test_gdi_bin_to_chd_and_back;
mod test_gdi_chd_check_with_sheet;
mod test_gdi_chd_check_with_zipped_sheet;
mod test_gdi_chd_check_without_sheet;
mod test_gdi_chd_failed_extraction_leaves_nothing;
mod test_gdi_iso_to_chd_and_back;
mod test_gdi_missing_track_to_chd;
mod test_hd;
mod test_ld;
mod test_multiple_tracks_chd_check_with_fewer_roms;
