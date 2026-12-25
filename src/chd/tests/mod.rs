//! Per-file tests for this module. The re-export keeps each
//! file's `use super::*;` pointing at the subcommand's namespace.
pub use super::*;

use crate::test_support::{SyntheticGdiSpec, TestEnv, create_cd_chd};

/// The CHD of the GDI set in `folder`, its sheet named `disc.gdi`.
async fn gdi_chd(env: &TestEnv, folder: &Path) -> ChdRomfile {
    let chd_path = env.tmp_directory.join("Game v1.0.chd");
    create_cd_chd(&folder.join("disc.gdi"), &chd_path).await;
    CommonRomfile::from_path(&chd_path)
        .unwrap()
        .as_chd()
        .await
        .unwrap()
}

mod test_extracted_track_paths;
mod test_gdi_chd_check_with_sheet;
mod test_gdi_chd_check_without_sheet;
mod test_gdi_chd_to_tracks;
mod test_hd;
mod test_ld;
mod test_multiple_tracks_chd_check_with_fewer_roms;
