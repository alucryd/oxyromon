//! Per-file tests for this module. The re-export keeps each
//! file's `use super::*;` pointing at the subcommand's namespace.
pub use super::*;

mod test_archive_romfile_headered_zip;
mod test_archive_romfile_streams_zip;
mod test_copy_files_between_archives_counts_bytes;
mod test_extract_rejects_unsafe_paths;
mod test_hash_cache_avoids_reextraction;
mod test_hash_zip_entries_corrupt;
mod test_hash_zip_entries_methods_and_subset;
mod test_resolve_rom_entry_edge_cases;
mod test_resolve_rom_entry_errors_and_hash_multi;
mod test_resolve_rom_entry_name_collision;
mod test_resolve_rom_entry_same_crc_sha1;
mod test_resolve_rom_entry_streams_zip;
mod test_rewrite;

fn make_rom(name: &str, data: &[u8]) -> Rom {
    let (size, crc, md5, sha1) = crate::test_support::rom_hashes(data);
    Rom {
        id: 1,
        name: name.to_string(),
        bios: false,
        disk: false,
        size: size as i64,
        crc: Some(crc),
        md5: Some(md5),
        sha1: Some(sha1),
        rom_status: None,
        game_id: 1,
        romfile_id: None,
        parent_id: None,
        original: false,
    }
}
