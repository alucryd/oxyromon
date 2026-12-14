use super::common::*;
use super::progress::*;
use anyhow::{Result, bail};
use indicatif::ProgressBar;
use std::path::Path;

/// An IPS or BPS patch; which one is told by xps-rs from its magic, when it
/// applies it.
pub struct XpsRomfile {
    pub romfile: CommonRomfile,
}

impl Patch for XpsRomfile {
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
        let warning = run_blocking(progress_bar, patch.metadata()?.len(), move |progress| {
            xps_rs::apply_limited(&source, &patch, &output, limit, progress)
        })
        .await?;
        if let Some(warning) = warning {
            print_warning(progress_bar, &format!("Patched, but {warning}"));
        }
        Ok(())
    }
}

pub trait AsXps {
    fn as_xps(self) -> Result<XpsRomfile>;
}

impl AsXps for CommonRomfile {
    fn as_xps(self) -> Result<XpsRomfile> {
        let extension = self
            .path
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or_default()
            .to_lowercase();
        // a ROM's later patches are numbered: .ips1, .ips2
        if !matches!(
            extension.trim_end_matches(|c: char| c.is_ascii_digit()),
            "bps" | "ips"
        ) {
            bail!("Not a valid xps");
        }
        Ok(XpsRomfile { romfile: self })
    }
}

/// Reported by `info`.
pub async fn get_version() -> Result<String> {
    Ok(String::from("built-in"))
}

#[cfg(test)]
mod tests;
