//! GameCube builder, version 1. Its file table uses byte offsets.

use crate::{Layout, Recipe, Result, Sources};

pub const VERSION: u32 = 1;

pub fn layout(
    recipe: &Recipe,
    sources: &mut Sources,
    lens: &[u64],
    progress: &mut dyn FnMut(u64),
) -> Result<Layout> {
    crate::fst::layout(
        recipe,
        sources,
        lens,
        progress,
        crate::fst::Format::GameCube,
    )
}
