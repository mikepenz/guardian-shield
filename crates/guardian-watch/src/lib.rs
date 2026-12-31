//! What it means when a program opens a file that holds secrets. Nothing here refuses anything: it sorts what was seen
//! into what is usual, what a person may want to see, and what they should be told about.

pub mod accept;
pub mod decider;
mod readers;

use serde::Deserialize;

/// One opening, as the helper (`macos/Watch`) writes it.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Opening {
    /// The place of the list that was opened. A folder ends in `/`.
    pub place: String,
    /// The real file, with the home folder as `~`.
    pub file: String,
    pub access: String,
    pub program: String,
    pub signing: String,
    pub team: String,
    /// A program of macOS itself.
    pub apple: bool,
    /// The developer and identifier were checked against Apple's certificate. Without this they are only what it says.
    pub signed: bool,
    /// Signed, and nobody else can put code into it.
    pub sealed: bool,
    /// The fingerprint of its code.
    pub cdhash: String,
    /// It was started with a library of somebody's choice to load.
    pub injected: bool,
    /// It works inside a folder of installed packages, as a script of an install does.
    pub in_package: bool,
    /// The programs above it, the nearest first.
    pub parents: Vec<String>,
}

impl Opening {
    pub fn wrote(&self) -> bool {
        self.access == "write"
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    /// What the program is there for. Counted, and nothing else.
    Expected,
    /// Not what we know. A person can look at it, and a model may raise it.
    Unusual,
    /// Told to the person. Nothing lowers it again.
    Alert,
}

/// Where a program lies, which says more about it than its path and names nobody's project.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Folder {
    System,
    Installed,
    Temporary,
    Packages,
    Home,
    Other,
}

impl Folder {
    pub fn of(path: &str) -> Self {
        let starts = |all: &[&str]| all.iter().any(|p| path.starts_with(p));
        if path.contains("/node_modules/") || path.contains("/site-packages/") {
            Self::Packages
        } else if starts(&["/tmp/", "/private/tmp/", "/private/var/folders/", "/var/folders/", "~/Downloads/"]) {
            Self::Temporary
        } else if starts(&["/usr/bin/", "/bin/", "/usr/sbin/", "/sbin/", "/usr/libexec/", "/System/", "/Library/Apple/"]) {
            Self::System
        } else if starts(&["/Applications/", "/opt/homebrew/", "/usr/local/", "/Library/", "~/Applications/"]) {
            Self::Installed
        } else if path.starts_with("~/") {
            Self::Home
        } else {
            Self::Other
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::System => "part of macOS",
            Self::Installed => "installed software",
            Self::Temporary => "a temporary or download folder",
            Self::Packages => "a folder of installed packages",
            Self::Home => "the home folder of the person",
            Self::Other => "another folder",
        }
    }
}

/// How much an opening matters, and why in words for a person. `source` is the id of the secret scan for this place.
pub fn judge(o: &Opening, source: &str) -> (Level, &'static str) {
    if readers::is_no_secret(&o.file) {
        return (Level::Expected, "not a secret");
    }
    if o.injected && !o.sealed && readers::is_secret(source) {
        return (Level::Alert, "code of another program was loaded into it");
    }
    if readers::is_ours(o) {
        return (Level::Expected, "Guardian Shield itself");
    }
    if readers::is_housekeeping(o) {
        return (Level::Expected, "macOS looks after the files");
    }
    if !o.in_package && readers::is_its_own(o) {
        return (Level::Expected, "a folder of its own");
    }
    let folder = Folder::of(&o.program);
    // Whatever it calls itself: a program from there is not the tool it claims to be.
    let doubtful = matches!(folder, Folder::Temporary | Folder::Packages);
    if !doubtful && !o.in_package && readers::reads_its_own(o, source) {
        return (Level::Expected, "a program that uses this file");
    }
    if readers::is_secret(source) {
        if doubtful {
            return (Level::Alert, "a program from a temporary or package folder opened it");
        }
        if o.in_package {
            return (Level::Alert, "opened from inside an installed package, as an install script would");
        }
    }
    (Level::Unusual, "not a program that is known to use this file")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opening(program: &str, file: &str) -> Opening {
        Opening { program: program.into(), file: file.into(), access: "read".into(), ..Default::default() }
    }

    #[test]
    fn a_tool_may_read_what_it_is_there_for() {
        for (program, source) in [("/usr/bin/ssh", "ssh"), ("/opt/homebrew/bin/aws", "aws"), ("/usr/local/bin/node", "npm")] {
            assert_eq!(judge(&opening(program, "~/x"), source).0, Level::Expected, "{program}");
        }
        assert_eq!(judge(&opening("/usr/bin/ssh", "~/.aws/credentials"), "aws").0, Level::Unusual);
        assert_eq!(judge(&opening("/bin/cat", "~/.aws/credentials"), "aws").0, Level::Unusual);
    }

    #[test]
    fn a_name_alone_does_not_make_a_tool() {
        for program in ["/private/tmp/x/ssh", "~/Development/p/node_modules/.bin/ssh", "~/Downloads/ssh"] {
            assert_eq!(judge(&opening(program, "~/.ssh/id_ed25519"), "ssh").0, Level::Alert, "{program}");
        }
    }

    #[test]
    fn an_install_script_that_reads_secrets_is_told_about() {
        let o = Opening { in_package: true, ..opening("/opt/homebrew/bin/node", "~/.aws/credentials") };
        assert_eq!(judge(&o, "aws").0, Level::Alert);
        // Its own settings too, since the script is not npm.
        let o = Opening { in_package: true, ..opening("/opt/homebrew/bin/node", "~/.npmrc") };
        assert_eq!(judge(&o, "npm").0, Level::Alert);
        // A shell profile holds no secret by itself.
        let o = Opening { in_package: true, ..opening("/opt/homebrew/bin/node", "~/.zshrc") };
        assert_eq!(judge(&o, "shell").0, Level::Unusual);
    }

    #[test]
    fn only_the_proven_program_has_a_folder_of_its_own() {
        let o = Opening {
            team: "2BUA8C4S2C".into(),
            signing: "com.1password.1password".into(),
            signed: true,
            sealed: true,
            ..opening("/Applications/1Password.app/Contents/MacOS/1Password", "~/.ssh/1Password")
        };
        assert_eq!(judge(&o, "ssh").0, Level::Expected);
        let key = Opening { file: "~/.ssh/id_ed25519".into(), ..o.clone() };
        assert_eq!(judge(&key, "ssh").0, Level::Unusual);
        let fake = Opening { signed: false, sealed: false, ..o };
        assert_eq!(judge(&fake, "ssh").0, Level::Unusual);
    }

    #[test]
    fn foreign_code_in_a_tool_is_told_about() {
        let o = Opening { injected: true, ..opening("/opt/homebrew/bin/gh", "~/.config/gh/hosts.yml") };
        assert_eq!(judge(&o, "github-cli").0, Level::Alert);
    }

    #[test]
    fn what_is_no_secret_and_what_is_ours_is_not_told() {
        assert_eq!(judge(&opening("/bin/cat", "~/.ssh/known_hosts"), "ssh").0, Level::Expected);
        assert_eq!(judge(&opening("/bin/cat", "~/.ssh/id_rsa.pub"), "ssh").0, Level::Expected);
        let team = "6H5PB3KS9X".into();
        let ours = Opening { team, signing: "com.mikepenz.guardianshield".into(), signed: true, ..opening("/x", "~/.netrc") };
        assert_eq!(judge(&ours, "netrc").0, Level::Expected);
        let named = Opening { signed: false, ..ours.clone() };
        assert_eq!(judge(&named, "netrc").0, Level::Unusual, "it only says that it is ours");
        let copy = Opening { team: "SOMEONEELSE".into(), ..ours };
        assert_eq!(judge(&copy, "netrc").0, Level::Unusual);
    }
}
