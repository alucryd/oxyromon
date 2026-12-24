//! Per-file tests for this module. The re-export keeps each
//! file's `use super::*;` pointing at the module's namespace.
pub use super::*;

use crate::model::Rom;

fn rom(id: i64, name: &str) -> Rom {
    Rom {
        id,
        name: name.to_owned(),
        bios: false,
        disk: false,
        size: 0,
        crc: None,
        md5: None,
        sha1: None,
        rom_status: None,
        game_id: 1,
        romfile_id: None,
        parent_id: None,
        original: true,
    }
}

mod test_order_gdi_track_roms;
mod test_read_gdi_track_names;
