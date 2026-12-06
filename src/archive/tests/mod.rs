//! Per-file tests for this module. The re-export keeps each
//! file's `use super::*;` pointing at the subcommand's namespace.
pub use super::*;

mod test_rewrite;
mod test_zip_streaming_and_disambiguation;
