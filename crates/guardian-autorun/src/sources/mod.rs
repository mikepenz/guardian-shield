//! Every kind of file that can make something run, each in a module of its own. A source says which files it reads and
//! what in them runs. To add one, write its file and name it in `ALL`.

mod claude;
mod frontmatter;
mod mcp;
mod vscode;

use crate::{
    entry::{Command, Entry, Trigger},
    json::Node,
};
use std::path::Path;

/// A file of a project.
pub struct File<'a> {
    pub path: &'a Path,
    /// The folder of the project, where its commands run.
    pub folder: &'a Path,
    pub text: &'a str,
}

impl File<'_> {
    /// An entry that is written at `at`.
    fn entry(&self, source: &'static str, trigger: Trigger, at: Node, title: String, command: Command) -> Entry {
        let (line, written) = (at.line(), at.written());
        Entry { source, trigger, file: self.path.to_owned(), line, title, command, written, folder: self.folder.to_owned() }
    }

    fn named(&self, end: &str) -> bool {
        self.path.file_name().is_some_and(|n| n.to_string_lossy().to_ascii_lowercase().ends_with(end))
    }
}

pub trait Source: Sync {
    fn id(&self) -> &'static str;
    /// Below a folder of a project. A `*` stands for any part of a name.
    fn places(&self) -> &'static [&'static str];
    /// `None` if the file does not read as what it should be.
    fn read(&self, file: &File) -> Option<Vec<Entry>>;
}

pub const ALL: &[&dyn Source] = &[&vscode::VsCode, &claude::Claude, &mcp::Mcp];
