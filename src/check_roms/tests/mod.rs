use crate::create_dats::create_dat;
use crate::test_support::TestEnv;
use ::test_support::switch;

mod test_arcade_unsafe_unclaimed_member_fails;
mod test_arcade_warns_unregistered_member;
mod test_check_by_name;
mod test_cso;
mod test_iso_chd;
mod test_merged_crc_collision_and_single_game;
mod test_missing_same_crc_clone_member_fails;
mod test_multiple_tracks_chd;
mod test_multiple_tracks_ore;
mod test_non_arcade_rejects_extra_duplicate_member;
mod test_nup;
mod test_nup_corrupt_inside;
mod test_nup_uppercase_corrupt_inside;
mod test_nus;
mod test_ore;
mod test_original;
mod test_original_crc_mismatch;
mod test_original_size_mismatch;
mod test_original_with_header;
mod test_per_system_rom_directory_inside;
mod test_per_system_rom_directory_outside;
mod test_per_system_rom_directory_unreachable;
mod test_rvz;
mod test_sevenzip;
mod test_sevenzip_with_header;
mod test_unsafe_archive_member_path_fails;
mod test_wua;
mod test_wua_without_its_update;
mod test_wux;
mod test_zip;
mod test_zso;

/// A DAT made from `bytes` as the NUP `file_name`, imported, then the NUP imported and
/// checked: whether it stayed out of the trash.
pub async fn check_nup(file_name: &str, bytes: Vec<u8>) -> bool {
    let mut env = TestEnv::new().await;
    let system_directory = env.tmp_directory.join("Test System");
    std::fs::create_dir(&system_directory).unwrap();
    let path = system_directory.join(file_name);
    std::fs::write(&path, bytes).unwrap();
    create_dat(
        &mut env.connection,
        &env.progress_bar,
        &system_directory,
        Some(&env.tmp_directory),
        None,
        None,
        Some(&String::from("42")),
        None,
        None,
        || Ok(switch::keys()),
    )
    .await
    .unwrap();
    let dat = env.tmp_directory.join("Test System (42).dat");
    env.run(&["import-dats", dat.to_str().unwrap()])
        .await
        .unwrap();
    env.import_roms(&[&path]).await;

    env.run(&["check-roms", "-a"]).await.unwrap();

    !env.single_romfile().await.path.contains("/Trash/")
}
