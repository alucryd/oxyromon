//! What became of the files a command handled, those that need a look by what
//! happened to them: the shape the web UI and MCP show for any command.

use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub(crate) struct Finding {
    pub path: String,
    pub reason: String,
}

#[cfg(feature = "mcp")]
#[derive(Serialize)]
pub(crate) struct Section {
    status: &'static str,
    label: &'static str,
    next_step: &'static str,
    count: usize,
    files: Vec<Finding>,
}

#[cfg(feature = "mcp")]
impl Section {
    /// Only the first `LISTED` files are kept, all being counted: each open page
    /// is sent this.
    pub fn new<'a>(
        status: &'static str,
        label: &'static str,
        next_step: &'static str,
        files: impl Iterator<Item = &'a Finding> + Clone,
    ) -> Self {
        const LISTED: usize = 100;
        Self {
            status,
            label,
            next_step,
            count: files.clone().count(),
            files: files.take(LISTED).cloned().collect(),
        }
    }
}
