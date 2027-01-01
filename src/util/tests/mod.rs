//! Per-file tests for this module. The re-export keeps each
//! file's `use super::*;` pointing at the subcommand's namespace.
pub use super::*;

mod test_compute_alpha_subfolder;
mod test_copy_file;
#[cfg(unix)]
mod test_non_utf8_filename;
#[cfg(unix)]
mod test_remove_empty_directories_read_only_parent;
#[cfg(unix)]
mod test_remove_empty_directories_symlink;
#[cfg(unix)]
mod test_rename_file_symlink;
#[cfg(unix)]
mod test_replace_via_sibling_keeps_permissions;
mod test_safe_relative_name;
mod test_swap;
mod test_system_directory_custom_name;
mod test_system_directory_group_non_redump;
mod test_system_directory_group_subsystems;
mod test_system_directory_no_group_subsystems;
mod test_trash_path;
