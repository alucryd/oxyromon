use super::common::*;
use super::mimetype::*;
use super::progress::*;
use anyhow::{Result, bail};
use indicatif::ProgressBar;
use std::path::Path;

pub struct XdeltaRomfile {
    pub romfile: CommonRomfile,
}

impl Patch for XdeltaRomfile {
    async fn patch(&self, progress_bar: &ProgressBar, source: &Path, output: &Path) -> Result<()> {
        print_action(
            progress_bar,
            &format!(
                "Applying \"{}\"",
                self.romfile.path.file_name().unwrap().to_string_lossy()
            ),
        );
        let (source, patch, output) = (
            source.to_path_buf(),
            self.romfile.path.clone(),
            output.to_path_buf(),
        );
        let limit = patch_output_limit(&source)?;
        run_blocking(progress_bar, patch.metadata()?.len(), move |progress| {
            xdelta_rs::decode_limited(Some(&source), &patch, &output, limit, progress)
        })
        .await?;
        Ok(())
    }
}

pub trait AsXdelta {
    fn as_xdelta(self) -> Result<XdeltaRomfile>;
}

impl AsXdelta for CommonRomfile {
    fn as_xdelta(self) -> Result<XdeltaRomfile> {
        // a ROM's later patches are numbered: .xdelta1, .xdelta2
        if self
            .path
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or_default()
            .to_lowercase()
            .trim_end_matches(|c: char| c.is_ascii_digit())
            != XDELTA_EXTENSION
        {
            bail!("Not a valid xdelta");
        }
        Ok(XdeltaRomfile { romfile: self })
    }
}

/// Reported by `info`.
pub async fn get_version() -> Result<String> {
    Ok(String::from("built-in"))
}

#[cfg(test)]
mod tests;
