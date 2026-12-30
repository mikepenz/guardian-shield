//! How well the GitHub repositories of a person are set up. Asked through their own `gh`, and only asked: nothing is
//! ever changed. It runs as the person, in the app and in the command line tool, never in the background service.
//!
//! Every check has a file of its own in `checks`, in the folder of its area. To add one, write that file and name it in
//! [`checks::ALL`].

mod checks;
mod gh;
mod program;
mod repo;
#[cfg(test)]
mod testing;
pub mod workflows;

pub use guardian_posture::{Outcome, State};

use gh::Gh;
use repo::{Name, Repo};
use serde::Serialize;
use serde_json::Value;
use std::{
    fmt,
    path::Path,
    sync::atomic::{AtomicUsize, Ordering},
};

/// Why something could not be asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// `gh` is not installed.
    Missing,
    SignedOut,
    /// The sign-in has no administrator rights for the repository, so its settings cannot be read.
    NotAdmin,
    /// Not the name of a repository.
    Name,
    /// GitHub takes no more questions until later.
    RateLimited,
    /// The answer to one question was no. Only that check stays open.
    Refused(String),
    /// `gh` or the network failed.
    Failed(String),
}

impl Problem {
    /// Whether asking anything else is of no use either.
    pub fn ends_all(&self) -> bool {
        matches!(self, Self::Missing | Self::SignedOut | Self::RateLimited)
    }

    /// A short word for the app, which has words of its own for it.
    pub fn code(&self) -> String {
        match self {
            Self::Missing => "gh-missing".into(),
            Self::SignedOut => "gh-signed-out".into(),
            Self::NotAdmin => "gh-not-admin".into(),
            Self::RateLimited => "gh-rate-limited".into(),
            _ => self.to_string(),
        }
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing => f.write_str("GitHub's command line tool `gh` is not installed"),
            Self::SignedOut => f.write_str("`gh` is not signed in to github.com. Run: gh auth login"),
            Self::NotAdmin => f.write_str("only an administrator of the repository can read its settings"),
            Self::Name => f.write_str("that is not the name of a repository, such as owner/name"),
            Self::RateLimited => f.write_str("GitHub takes no more questions for now. Try again in an hour"),
            Self::Refused(why) | Self::Failed(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for Problem {}

/// A repository that the person owns.
#[derive(Serialize, Debug, PartialEq, Eq)]
pub struct Repository {
    /// `owner/name`.
    pub name: String,
    pub private: bool,
    pub fork: bool,
    pub archived: bool,
    /// When something was last pushed, as GitHub writes it.
    pub pushed: String,
}

#[derive(Serialize, Debug)]
pub struct Finding {
    /// Stable key.
    pub id: &'static str,
    pub area: &'static str,
    pub title: &'static str,
    pub why: &'static str,
    /// The page on GitHub where a person can change it.
    pub link: String,
    /// GitHub tells nothing about it, so a person has to look.
    pub manual: bool,
    /// Single things that were found, one line each.
    pub details: Vec<String>,
    /// A command that changes it. The person runs it, we never do. Empty if there is none.
    pub command: String,
    #[serde(flatten)]
    pub outcome: Outcome,
}

#[derive(Serialize, Debug)]
pub struct Report {
    pub repository: String,
    pub private: bool,
    pub findings: Vec<Finding>,
}

/// The sign-in of a person, and the tools they have.
pub struct Client {
    gh: Gh,
    zizmor: Option<Box<workflows::Scan>>,
}

/// About how many questions one repository takes.
pub const QUESTIONS: usize = 30;

/// How many questions about one repository are asked at once.
const AT_ONCE: usize = 4;

impl Client {
    /// With the `gh`, and `zizmor` if there, of the person with this home folder.
    pub fn of(home: &Path) -> Result<Self, Problem> {
        let gh = guardian_posture::program(home, "gh").ok_or(Problem::Missing)?;
        let zizmor = guardian_posture::program(home, "zizmor").map(workflows::zizmor);
        Ok(Self { gh: Gh::at(gh), zizmor })
    }

    /// What the person owns, the last pushed to first.
    pub fn repositories(&self) -> Result<Vec<Repository>, Problem> {
        const PAGE: usize = 100;
        let mut all = Vec::new();
        for page in 1..=30 {
            let answer = self.gh.get(&format!("user/repos?affiliation=owner&sort=pushed&per_page={PAGE}&page={page}"))?;
            let Some(list) = answer.body.as_array().filter(|_| answer.status == 200) else {
                return Err(Problem::Failed(answer.message()));
            };
            all.extend(list.iter().filter_map(|r| {
                Some(Repository {
                    name: Name::read(r["full_name"].as_str()?)?.to_string(),
                    private: r["private"] == true,
                    fork: r["fork"] == true,
                    archived: r["archived"] == true,
                    pushed: r["pushed_at"].as_str().unwrap_or_default().to_owned(),
                })
            }));
            if list.len() < PAGE {
                break;
            }
        }
        Ok(all)
    }

    /// Every check of one repository, named as `owner/name`.
    pub fn audit(&self, repository: &str) -> Result<Report, Problem> {
        let name = Name::read(repository).ok_or(Problem::Name)?;
        let answer = self.gh.get(&format!("repos/{name}"))?;
        if answer.status != 200 {
            return Err(Problem::Refused(answer.message()));
        }
        let info: Value = answer.body;
        if info["permissions"]["admin"] != true {
            return Err(Problem::NotAdmin);
        }
        let repo = Repo::new(&self.gh, self.zizmor.as_deref(), name, info);

        let next = AtomicUsize::new(0);
        let mut found = std::thread::scope(|s| {
            let workers: Vec<_> = (0..AT_ONCE)
                .map(|_| {
                    s.spawn(|| {
                        let mut mine = Vec::new();
                        loop {
                            let at = next.fetch_add(1, Ordering::Relaxed);
                            let Some(check) = checks::ALL.get(at) else { return Ok(mine) };
                            if let Some(finding) = checks::find(&repo, *check)? {
                                mine.push((at, finding));
                            }
                        }
                    })
                })
                .collect();
            let mut all = Vec::new();
            for w in workers {
                all.extend(w.join().map_err(|_| Problem::Failed("a check ended unexpectedly".into()))??);
            }
            Ok::<_, Problem>(all)
        })?;
        found.sort_by_key(|(at, _)| *at);
        Ok(Report { repository: repo.name.to_string(), private: repo.private, findings: found.into_iter().map(|(_, f)| f).collect() })
    }
}

/// Text that someone else wrote, as one line of limited length.
fn shown(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).take(120).collect()
}
