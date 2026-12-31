//! Per-file tests for this module. The re-export keeps each
//! file's `use super::*;` pointing at the subcommand's namespace.
pub use super::*;

mod test_dat;
mod test_non_utf8_filename;
mod test_nup;
mod test_switch;
mod test_switch_application_versions;
mod test_switch_base_name;
mod test_switch_duplicate_update;
mod test_switch_name;
mod test_switch_no_keys;
mod test_switch_nsz;
mod test_switch_ratings;
mod test_switch_region;
mod test_switch_several_titles;
mod test_switch_xci;
mod test_unique_names;
mod test_vita;
mod test_vita_title;
mod test_wua;
mod test_wux_and_nus;
