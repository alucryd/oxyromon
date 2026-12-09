//! Per-file tests for this module. The re-export keeps each
//! file's `use super::*;` pointing at the subcommand's namespace.
pub use super::*;

mod test_import_metadata;
mod test_import_metadata_directory;
mod test_import_metadata_missing_releases;
mod test_import_metadata_partial_match;
mod test_import_metadata_refresh_rate_outranks;
mod test_import_metadata_release_group;
mod test_import_metadata_skips_version;
mod test_import_metadata_unknown_system;
