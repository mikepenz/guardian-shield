use super::{Hit, Place, Source};
use crate::{
    Finding, Kind, named, parse,
    plan::{Step, Vault, variable},
    values,
};
use std::path::{Path, PathBuf};

pub struct Shell;

/// What direnv loads on entering a folder.
fn is_envrc(name: &str) -> bool {
    matches!(name, ".envrc" | ".envrc.local")
}

/// `set -gx NAME value` of fish: the line, the name, the value and whether it is exported.
fn fish_sets(text: &str) -> impl Iterator<Item = (usize, &str, &str, bool)> {
    text.lines().enumerate().filter_map(|(n, line)| {
        let mut words = line.trim().strip_prefix("set ")?.split_whitespace().peekable();
        let mut exported = false;
        while let Some(flag) = words.next_if(|w| w.starts_with('-')) {
            // Erasing and asking set nothing.
            if matches!(flag, "--erase" | "--query") || (!flag.starts_with("--") && flag.contains(['e', 'q'])) {
                return None;
            }
            exported |= flag == "--export" || (!flag.starts_with("--") && flag.contains('x'));
        }
        let (name, value) = (words.next()?, words.next()?);
        let literal = value.starts_with('\'');
        let value = value.trim_matches(['"', '\'']);
        (literal || !value.contains(['$', '('])).then_some((n + 1, name, value, exported))
    })
}

/// A file named after `source` or `.`, if it is below the home folder and its name needs no shell to be worked out.
fn resolve(home: &Path, word: &str) -> Option<PathBuf> {
    let word = word.trim_end_matches(';').trim_matches(['"', '\'']);
    let rest = ["~/", "$HOME/", "${HOME}/"].iter().find_map(|start| word.strip_prefix(start))?;
    let plain = !rest.contains(['$', '*', '?', '`', '(']) && !rest.split('/').any(|part| part == "..");
    plain.then(|| home.join(rest))
}

impl Source for Shell {
    fn id(&self) -> &'static str {
        "shell"
    }
    fn title(&self) -> &'static str {
        "Shell"
    }
    fn places(&self) -> &'static [Place] {
        &[
            Place::File(".zshrc"),
            Place::File(".zshenv"),
            Place::File(".zprofile"),
            Place::File(".zlogin"),
            Place::File(".bashrc"),
            Place::File(".bash_profile"),
            Place::File(".bash_login"),
            Place::File(".bash_aliases"),
            Place::File(".profile"),
            Place::File(".config/fish/config.fish"),
            Place::FilesIn(".config/fish/conf.d"),
            Place::File(".config/direnv/direnvrc"),
            Place::InProjects(is_envrc),
        ]
    }
    fn find(&self, text: &str) -> Result<Vec<Hit>, &'static str> {
        // Without an export, a name such as `key` is usually a helper of a script, so it has to say more than that.
        let judge = |line, name: &str, value: &str, exported: bool| {
            values::judge(name, value)
                .filter(|(kind, _)| exported || *kind != Kind::Secret || named::name::says(name).is_some())
                .map(|(kind, secret)| Hit::new(line, name, kind, secret))
        };
        let assigned = parse::assignments(text, true).into_iter().filter(|a| !a.is_expanded());
        let mut hits: Vec<Hit> = assigned.filter_map(|a| judge(a.line, a.name, &a.value, a.exported)).collect();
        hits.extend(fish_sets(text).filter_map(|(line, name, value, exported)| judge(line, name, value, exported)));
        Ok(hits)
    }
    fn includes(&self, home: &Path, text: &str) -> Vec<PathBuf> {
        let mut files = Vec::new();
        for line in text.lines().filter(|l| !l.trim_start().starts_with('#')) {
            let words: Vec<&str> = line.split_whitespace().collect();
            for (before, pair) in std::iter::once(&"").chain(&words).zip(words.windows(2)) {
                let starts = matches!(*before, "" | "&&" | "||" | "then" | ";");
                if starts && matches!(pair[0], "source" | ".") {
                    files.extend(resolve(home, pair[1]));
                }
            }
        }
        files
    }
    fn steps(&self, finding: &Finding, vault: Vault) -> Vec<Step> {
        let name = if values::is_variable_name(&finding.key) { finding.key.clone() } else { variable(&[&finding.key]) };
        let mut steps = vault.keep_as_variables(finding.project(), &[&name], "YOUR_COMMAND");
        steps.push(Step::say(format!(
            "Delete the line that sets it from {} and open a new terminal. Only the commands started as above get the secret.",
            finding.file.display()
        )));
        steps
    }
    fn rotate(&self, _: &Finding) -> Step {
        Step::say("Where the secret was issued, make a new one, put it into the item and revoke the old one.")
    }
}
