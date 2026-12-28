//! Per-file tests for this module. The re-export keeps each
//! file's `use super::*;` pointing at the subcommand's namespace.
pub use super::*;

mod test_alloy;
mod test_alloy_changed;
mod test_alloy_missing_input;
mod test_alloy_onto_another_file;
mod test_alloy_payload;
mod test_alloy_payload_check;
mod test_alloy_payload_invalid;
mod test_alloy_payload_numbered;
#[cfg(target_os = "linux")]
mod test_alloy_payload_other_file_system;
mod test_alloy_payload_replace;
mod test_alloy_payload_replace_failed;
mod test_alloy_payload_replaced_meanwhile;
mod test_alloy_payload_reshape;
mod test_alloy_payload_sort;
mod test_alloy_payload_source_folders;
#[cfg(unix)]
mod test_alloy_payload_undeletable;
mod test_alloy_payload_zip;
mod test_alloy_rebuilt;
mod test_alloy_thin;
mod test_alloy_thin_collision;
mod test_alloy_thin_orphan;
mod test_alloy_thin_wrong_output;
mod test_alloy_unknown_builder;
mod test_alloy_unpinned;
mod test_bps;
mod test_bps_by_rom_id;
mod test_bps_ips;
mod test_delta_chd;
mod test_delta_custom_extension;
mod test_delta_gdi_chd;
mod test_delta_recipe_replacement;
mod test_delta_refresh_keeps_stored;
mod test_delta_replacement;
mod test_delta_retry;
mod test_ips;
mod test_non_utf8_patch_name;
mod test_records_system;
mod test_replacement_failed;
mod test_replacement_leftover;
mod test_xdelta;

pub use crate::alloy::tests::{alloy_env, bundle, payload_recipe, recipe, sha1_hex, write_recipe};

/// Where the alloy's output file is, or would be: its ROM's file's path.
pub async fn built_path(env: &mut crate::test_support::TestEnv) -> Option<std::path::PathBuf> {
    let system = env.system().await;
    let game =
        find_games_by_name_and_system_id(&mut env.connection, "Game (Europe) (Undub)", system.id)
            .await
            .into_iter()
            .next()?;
    let rom = find_roms_by_game_id_no_parents(&mut env.connection, game.id)
        .await
        .into_iter()
        .next()?;
    let romfile = find_romfile_by_id(&mut env.connection, rom.romfile_id?).await;
    Some(env.rom_directory.join(romfile.path))
}

fn check_deltas(
    env: &crate::test_support::TestEnv,
    patches: &[crate::model::Patch],
    romfiles: &[Romfile],
) {
    for patch in patches {
        let delta = romfiles
            .iter()
            .find(|f| f.parent_id == Some(patch.romfile_id))
            .unwrap();
        assert_eq!(delta.romfile_type, RomfileType::Patch as i64);
        assert!(env.rom_directory.join(&delta.path).is_file());
    }
}

fn write_payload(path: &Path) -> PathBuf {
    let root = path.with_extension("");
    std::fs::create_dir_all(root.join("sound")).unwrap();
    let file = root.join("sound/voice.bin");
    std::fs::write(&file, [2; 900]).unwrap();
    file
}
