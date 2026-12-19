//! Optional authoring tools. Only conversion needs the original patch
//! decoders. Reading a recipe uses the standalone FLUX reader in `delta`.

use crate::delta::{
    encode::{self, Origin, Plan},
    output_limit,
};
use crate::{Error, Result};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

/// Convert one xdelta3, BPS or IPS patch. `scratch` is a private temporary
/// directory for the original decoder's target. Install the delta only
/// after reading it back and comparing it with that target. Return the
/// target path in `scratch` so it can feed another conversion.
pub fn convert(
    source: &Path,
    patch: &Path,
    output: &Path,
    scratch: &Path,
    progress: &mut dyn FnMut(u64),
) -> Result<PathBuf> {
    let input = File::open(source)?;
    let len = input.metadata()?.len();
    let limit = output_limit(len);
    let reference = scratch.join("reference");
    let mut plan = Plan::default();
    let mut magic = [0; 3];
    File::open(patch)?.read_exact(&mut magic)?;
    if magic == [0xd6, 0xc3, 0xc4] {
        use xdelta_rs::Origin as X;
        xdelta_rs::decode_traced(
            Some(source),
            patch,
            &reference,
            limit,
            progress,
            &mut |at, len, op| match op {
                X::Source(offset) => plan.write(at, len, Origin::Source(offset)),
                X::Target(from) => plan.copy(at, from, len),
                X::Literal => plan.write(at, len, Origin::Literal),
                X::Fill(b) => plan.write(at, len, Origin::Fill(b)),
            },
        )
        .map_err(|e| Error::Corrupt(e.to_string()))?;
    } else {
        use xps_rs::Origin as X;
        xps_rs::apply_traced(
            source,
            patch,
            &reference,
            limit,
            progress,
            &mut |at, len, op| match op {
                X::Source(offset) => plan.write(at, len, Origin::Source(offset)),
                X::Target(from) => plan.copy(at, from, len),
                X::Literal => plan.write(at, len, Origin::Literal),
                X::Fill(b) => plan.write(at, len, Origin::Fill(b)),
            },
        )
        .map_err(|e| match e {
            xps_rs::Error::WrongSource(message) => Error::WrongSource(message),
            _ => Error::Corrupt(e.to_string()),
        })?;
    }
    encode::finish(plan, input, File::open(&reference)?, output)?;
    Ok(reference)
}
