//! The secrets that the files hold, for finding copies of them elsewhere. They stay in memory only as long as that
//! look lasts.

use crate::{Finding, Kind};
use std::path::PathBuf;

/// Has no `Debug` or `Serialize`, so that the value cannot be printed or sent.
pub struct Known {
    pub value: String,
    pub id: String,
    pub title: String,
    pub file: PathBuf,
    pub line: usize,
    pub key: String,
    pub kind: Kind,
    pub hint: String,
}

impl Known {
    pub fn new(finding: &Finding, value: String) -> Self {
        Self {
            value,
            id: finding.id.clone(),
            title: finding.title.clone(),
            file: finding.file.clone(),
            line: finding.line,
            key: finding.key.clone(),
            kind: finding.kind,
            hint: finding.hint.clone(),
        }
    }
}
