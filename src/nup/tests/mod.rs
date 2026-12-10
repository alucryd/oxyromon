//! Per-file tests for this module. The re-export keeps each
//! file's `use super::*;` pointing at the module's namespace.
pub use super::*;
use ::test_support::nup::{self, Package as Fixture};

mod test_name_after_its_first_package;
mod test_name_after_the_base_version;
mod test_name_after_the_newest_update;
mod test_no_title_no_name;

/// The packages of a container built from `fixtures`.
pub fn packages(fixtures: &[Fixture]) -> Vec<Package> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("game.nup");
    std::fs::write(&path, nup::build(fixtures, false)).unwrap();
    Nup::open(&path).unwrap().packages().to_vec()
}
