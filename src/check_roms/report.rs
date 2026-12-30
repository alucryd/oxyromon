//! What a check found, told alike by the CLI, the web UI and MCP.

use crate::progress::{print_error, print_header, print_info, print_success, print_warning};
use crate::report::Finding;
#[cfg(feature = "mcp")]
use crate::report::Section;
use indicatif::ProgressBar;

/// What became of a file, or of a store, that did not simply pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq, strum::IntoStaticStr)]
#[strum(serialize_all = "snake_case")]
pub(crate) enum Status {
    /// The check could not be done, or found a store or a recipe past repair:
    /// the command fails once everything else is checked.
    Error,
    /// It failed its check and is where it was: an error unless only reporting.
    Failed,
    /// It failed its check and is now in Trash.
    Moved,
    /// A store's damaged blocks were rebuilt from its parity.
    Repaired,
    /// A disk its CHD does not hold, which the game is now missing.
    Unlinked,
    /// Nothing was read that tells whether it is good.
    Skipped,
}

impl Status {
    const ALL: [Self; 6] = [
        Self::Error,
        Self::Failed,
        Self::Moved,
        Self::Repaired,
        Self::Unlinked,
        Self::Skipped,
    ];

    fn label(self, report_only: bool) -> &'static str {
        match self {
            Self::Error => "Needs attention",
            Self::Failed => "Failed, left in place",
            Self::Moved => "Failed, moved to Trash",
            Self::Repaired => "Repaired",
            Self::Unlinked if report_only => "Not in its CHD",
            Self::Unlinked => "Not in its CHD, now missing",
            Self::Skipped => "Skipped, not verified",
        }
    }

    fn next_step(self, report_only: bool) -> &'static str {
        match self {
            Self::Error => "Restore these from a backup, or import the games again.",
            Self::Failed if report_only => {
                "A check without report-only moves these to Trash, so that a good copy can be imported, and repairs what a store's parity covers."
            }
            Self::Failed => {
                "Delete these, forget them with purge-roms --missing, then import a good copy."
            }
            Self::Moved => {
                "Import a good copy. These stay on disk until you empty Trash. import-roms --force on an archive takes back the good ROMs in it."
            }
            Self::Repaired => {
                "The games are whole again. Check the health of the disk they are on."
            }
            Self::Unlinked => "Import the CHD that holds this disk.",
            Self::Skipped => {
                "Restore a missing file, or forget it with purge-roms --missing. For the others, fix the reason given and check again."
            }
        }
    }
}

#[derive(Default)]
pub(crate) struct Report {
    pub report_only: bool,
    pub passed: usize,
    pub findings: Vec<(Status, Finding)>,
}

impl Report {
    pub(crate) fn add(&mut self, status: Status, path: impl Into<String>, reason: String) {
        let path = path.into();
        self.findings.push((status, Finding { path, reason }));
    }

    pub(super) fn of(&self, status: Status) -> impl Iterator<Item = &Finding> + Clone {
        self.findings
            .iter()
            .filter(move |(found, _)| *found == status)
            .map(|(_, finding)| finding)
    }

    fn count(&self, status: Status) -> usize {
        self.of(status).count()
    }

    /// What fails the command: what needs attention, and the damage a check
    /// meant to clear away is still in place.
    pub(super) fn errors(&self) -> impl Iterator<Item = &Finding> {
        self.findings
            .iter()
            .filter(|(status, _)| {
                *status == Status::Error || (*status == Status::Failed && !self.report_only)
            })
            .map(|(_, finding)| finding)
    }

    #[cfg(feature = "mcp")]
    pub(crate) fn has_errors(&self) -> bool {
        self.errors().next().is_some()
    }

    /// The counts, those of zero left out but for the files that passed.
    pub(crate) fn message(&self) -> String {
        let failed = self.count(Status::Failed) + self.count(Status::Moved);
        let mut message = format!("{} passed", self.passed);
        for (count, what) in [
            (failed, "failed"),
            (self.count(Status::Moved), "moved to Trash"),
            (self.count(Status::Repaired), "repaired"),
            (
                self.count(Status::Unlinked),
                "not in the CHD linked to them",
            ),
            (self.count(Status::Skipped), "skipped"),
            (self.count(Status::Error), "needing attention"),
        ] {
            if count > 0 {
                message.push_str(&format!(", {count} {what}"));
            }
        }
        if self.report_only {
            message.push_str(". Nothing was changed");
        }
        message
    }

    pub(super) fn print(&self, progress_bar: &ProgressBar) {
        print_header(progress_bar, "Summary");
        if self.findings.is_empty() {
            print_success(progress_bar, &self.message());
            return;
        }
        print_warning(progress_bar, &self.message());
        for status in Status::ALL {
            if self.count(status) == 0 {
                continue;
            }
            print_info(progress_bar, status.label(self.report_only));
            for Finding { path, reason } in self.of(status) {
                match status {
                    Status::Error | Status::Failed | Status::Moved => {
                        print_error(progress_bar, &format!("\"{path}\": {reason}"))
                    }
                    _ => print_warning(progress_bar, &format!("\"{path}\": {reason}")),
                }
            }
            print_info(progress_bar, status.next_step(self.report_only));
        }
    }

    /// What `--strict` refuses, if anything: all there is must have been read
    /// and be good. A store repaired is good again.
    pub(super) fn strict_error(&self) -> Option<String> {
        let bad = self
            .findings
            .iter()
            .any(|(status, _)| *status != Status::Repaired);
        if bad {
            Some(format!("Not every file is verified: {}", self.message()))
        } else {
            (self.passed == 0).then(|| "No file was checked".to_owned())
        }
    }

    /// The counts, and the files by what became of them.
    #[cfg(feature = "mcp")]
    pub(crate) fn to_json(&self) -> serde_json::Value {
        let sections: Vec<Section> = Status::ALL
            .into_iter()
            .filter(|status| self.count(*status) > 0)
            .map(|status| {
                Section::new(
                    status.into(),
                    status.label(self.report_only),
                    status.next_step(self.report_only),
                    self.of(status),
                )
            })
            .collect();
        serde_json::json!({
            "message": self.message(),
            "report_only": self.report_only,
            "passed": self.passed,
            "sections": sections,
        })
    }

    /// The result event of the web UI's job.
    #[cfg(feature = "server")]
    pub(crate) fn event(&self, label: &str) -> serde_json::Value {
        serde_json::json!({
            "success": !self.has_errors(),
            "warning": !self.findings.is_empty(),
            "message": format!("{label}: {}", self.message()),
            "report": self.to_json(),
        })
    }
}
