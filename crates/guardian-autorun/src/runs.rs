//! The files that a command runs or names, and the scripts of `package.json` that it runs by their names.

use crate::{
    entry::{Command, Entry},
    files::{self, Loaded, Project},
    json::Json,
    shell::{self, Call, Pipeline, Simple},
};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// Files that are looked at for one entry.
const MOST: usize = 16;

pub enum Content {
    /// The start of the file, and the size of all of it.
    File { bytes: Vec<u8>, size: u64 },
    /// A script of a `package.json`, which is a command line.
    Script(String),
    /// Outside of the project, so not read.
    Outside,
}

impl Content {
    pub fn is_outside(&self) -> bool {
        matches!(self, Self::Outside)
    }
}

pub struct Run {
    /// As the command writes it.
    pub named: String,
    pub path: PathBuf,
    /// It is run, and not only named.
    pub run: bool,
    /// By an interpreter, which takes any file for code.
    pub interpreted: bool,
    /// Which one, if by a shell.
    pub by_shell: bool,
    pub content: Content,
}

/// The commands of an entry, with those inside them.
pub fn commands(entry: &Entry) -> Vec<Pipeline> {
    match &entry.command {
        Command::Shell(text) => shell::all(text),
        Command::Program(words) => shell::within(vec![vec![Simple { words: words.clone(), ..Simple::default() }]]),
        Command::Address(_) | Command::Value(_) => Vec::new(),
    }
}

struct Finder<'a> {
    project: &'a Project,
    /// What relative paths start at.
    folder: &'a Path,
    home: &'a Path,
    found: Vec<Run>,
}

impl Finder<'_> {
    /// Where a word points to, if it can be told without a shell.
    fn path(&self, word: &str) -> Option<PathBuf> {
        #[rustfmt::skip]
        const HERE: &[&str] = &[
            "$CLAUDE_PROJECT_DIR", "${CLAUDE_PROJECT_DIR}", "$CURSOR_PROJECT_DIR", "${CURSOR_PROJECT_DIR}", "$GEMINI_PROJECT_DIR",
            "${GEMINI_PROJECT_DIR}", "$ZED_WORKTREE_ROOT", "${ZED_WORKTREE_ROOT}", "${workspaceFolder}", "${workspaceRoot}",
            "${localWorkspaceFolder}", "$PROJECT_DIR$", "$ProjectFileDir$", "${PWD}", "$PWD",
        ];
        const TOP: &[&str] = &["$(git rev-parse --show-toplevel)", "`git rev-parse --show-toplevel`"];
        const HOME: &[&str] = &["~", "${HOME}", "$HOME", "${userHome}"];
        if word.is_empty() || word.len() > 1024 {
            return None;
        }
        let below = |starts: &[&str], base: &Path| {
            starts.iter().find_map(|s| word.strip_prefix(s)?.strip_prefix('/').map(|rest| (base.to_owned(), rest)))
        };
        let (base, rest) = below(HERE, &self.project.folder)
            .or_else(|| below(TOP, &self.project.within))
            .or_else(|| below(HOME, self.home))
            .unwrap_or_else(|| (self.folder.to_owned(), word));
        if rest.contains(['$', '*', '?', '`', '\n']) {
            return None;
        }
        // A whole path takes the place of the base.
        Some(base.join(rest))
    }

    fn add(&mut self, word: &str, run: bool, interpreted: bool, by_shell: bool) {
        if self.found.len() == MOST {
            return;
        }
        let Some(path) = self.path(word) else { return };
        if let Some(there) = self.found.iter_mut().find(|r| r.path == path) {
            there.run |= run;
            there.interpreted |= interpreted;
            there.by_shell |= by_shell;
            return;
        }
        // The person's own commands may name keys and other files that nothing runs, which are then not read.
        if !run && !interpreted && self.project.within == Path::new("/") {
            return;
        }
        // Folders and what is not there are left out without opening them.
        if !fs::metadata(&path).is_ok_and(|m| !m.is_dir()) {
            return;
        }
        let content = match files::load(&path, files::SCRIPT, &self.project.within) {
            Ok(Some(Loaded { bytes, size })) => Content::File { bytes, size },
            Err(files::Refused::Outside) => Content::Outside,
            Ok(None) | Err(_) => return,
        };
        self.found.push(Run { named: word.to_owned(), path, run, interpreted, by_shell, content });
    }

    fn simple(&mut self, simple: &Simple) {
        let Some(call) = shell::call(simple) else { return };
        if call.program.contains('/') {
            self.add(call.program, true, false, false);
        }
        let shell = call.reads == Some(shell::Reads::Shell);
        for script in &call.scripts {
            self.add(script, true, call.reads.is_some(), shell);
        }
        for word in &simple.words {
            if let Some(options) = word.strip_prefix("NODE_OPTIONS=") {
                self.preloaded(options);
            }
            let word = word.split_once('=').map_or(word.as_str(), |(_, value)| value);
            if word.contains(['/', '.']) {
                self.add(word, false, false, false);
            }
        }
    }

    /// `--require x` in the options of node, which runs `x`.
    fn preloaded(&mut self, options: &str) {
        let mut words = options.split_whitespace();
        while let Some(word) = words.next() {
            let script = match word {
                "-r" | "--require" | "--import" => words.next(),
                _ => word.strip_prefix("--require=").or_else(|| word.strip_prefix("--import=")),
            };
            if let Some(script) = script {
                self.add(script, true, true, false);
            }
        }
    }

    /// The scripts of `package.json` that `npm run x` and its like run.
    fn package_scripts(&mut self, call: &Call) {
        if !matches!(call.name, "npm" | "pnpm" | "yarn" | "bun") {
            return;
        }
        let mut args = call.args.iter().map(String::as_str).filter(|a| !a.starts_with('-'));
        let script = match args.next() {
            Some("run" | "run-script") => args.next(),
            Some(first @ ("test" | "start")) => Some(first),
            // yarn and bun run a script by its name alone.
            first => first.filter(|_| matches!(call.name, "yarn" | "bun")),
        };
        let Some(script) = script else { return };
        let file = self.folder.join("package.json");
        let Ok(Some(text)) = files::settings(&file, &self.project.within) else { return };
        let json = Json::new(&text);
        let Some(scripts) = json.root().and_then(|r| r.get("scripts")) else { return };
        // npm runs the two around it as well.
        for name in [format!("pre{script}"), script.to_owned(), format!("post{script}")] {
            if let Some(command) = scripts.get(&name).and_then(|s| s.string()) {
                for simple in shell::all(&command).iter().flatten() {
                    self.simple(simple);
                }
                let named = format!("package.json scripts.{name}");
                let content = Content::Script(command);
                self.found.push(Run { named, path: file.clone(), run: true, interpreted: false, by_shell: true, content });
            }
        }
    }
}

pub fn of(entry: &Entry, commands: &[Pipeline], project: &Project, home: &Path) -> Vec<Run> {
    let mut finder = Finder { project, folder: &entry.folder, home, found: Vec::new() };
    for simple in commands.iter().flatten() {
        finder.simple(simple);
        if let Some(call) = shell::call(simple) {
            finder.package_scripts(&call);
        }
    }
    finder.found
}
