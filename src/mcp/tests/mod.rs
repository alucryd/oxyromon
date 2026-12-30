//! Per-file tests for this module. The re-export keeps each
//! file's `use super::*;` pointing at the subcommand's namespace.
pub use super::*;

mod test_check_result;
mod test_check_setting;
#[cfg(feature = "server")]
mod test_download_report;
mod test_system_store;
mod test_write_lock;
