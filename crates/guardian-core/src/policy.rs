//! Decides whether a release may be used. The order of the rules is the policy; see the plan.

use crate::{Advisory, DAY, advisory::Severity};
use guardian_registry::Ecosystem;

#[derive(Debug, Clone)]
pub struct Policy {
    /// Seconds a release must have been public. 0 switches the wait off; malware is still blocked.
    pub min_age: i64,
    pub block_critical: bool,
    /// Everything passes, malware included. Only a person can switch this on.
    pub off: bool,
    /// Packages may not travel without encryption, where anyone on the way could change them.
    pub require_https: bool,
    /// The ecosystems whose packages have to be signed.
    pub signed: Vec<String>,
    /// The ecosystems whose new versions do not wait.
    pub hasty: Vec<String>,
    pub trusted: Vec<Trust>,
    /// Never allowed, whatever else says so.
    pub denied: Vec<Trust>,
    /// Fine without a signature. Everything else about them is checked as usual.
    pub unsigned: Vec<Trust>,
    pub approvals: Vec<Approval>,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            min_age: 7 * DAY,
            block_critical: false,
            off: false,
            require_https: true,
            signed: Vec::new(),
            hasty: Vec::new(),
            trusted: Vec::new(),
            denied: Vec::new(),
            unsigned: Vec::new(),
            approvals: Vec::new(),
        }
    }
}

/// A publisher that skips the wait: `androidx.*`, `@babel/*` or an exact package name.
#[derive(Debug, Clone, PartialEq)]
pub struct Trust {
    pub eco: String,
    pub pattern: String,
}

/// `None` means any. An approval never lets known malware through.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Approval {
    pub eco: Option<String>,
    pub package: Option<String>,
    pub version: Option<String>,
    pub expires: Option<i64>,
    /// When the version was published, if it was allowed because it was too new. Then the approval is not needed for good.
    pub published: Option<i64>,
}

/// What we know about when something was published.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Date {
    At(i64),
    /// Not exactly known, but no later than this.
    Before(i64),
    Unknown,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Verdict {
    Allow,
    /// Allowed, with a known problem to show.
    Warn {
        advisory: String,
    },
    Block(Reason),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Reason {
    Malware {
        advisory: String,
    },
    TooNew {
        published: i64,
        allowed_at: i64,
    },
    UnknownDate,
    Vulnerable {
        advisory: String,
    },
    BadSignature,
    Unrecognized,
    /// It was asked for over HTTP.
    Insecure,
    /// Nobody signed it, and the person wants only signed ones.
    Unsigned,
    /// Signed, but by someone who never signed for this publisher before. Holds the fingerprint of the key.
    OtherSigner {
        key: String,
    },
    /// The person never wants it.
    Denied,
}

impl Verdict {
    pub fn is_block(&self) -> bool {
        matches!(self, Self::Block(_))
    }
}

impl Policy {
    pub fn evaluate(&self, eco: &dyn Ecosystem, package: &str, version: &str, date: Date, advisories: &[Advisory], now: i64) -> Verdict {
        if self.off {
            return Verdict::Allow;
        }
        let known = |malware: bool| advisories.iter().filter(move |a| a.malware == malware && a.affects(eco, version));
        if let Some(a) = known(true).next() {
            return Verdict::Block(Reason::Malware { advisory: a.id.clone() });
        }
        if self.denied.iter().any(|d| d.covers(eco.id(), package)) {
            return Verdict::Block(Reason::Denied);
        }
        let worst = known(false).max_by_key(|a| a.severity);
        let allowed = worst.map_or(Verdict::Allow, |a| Verdict::Warn { advisory: a.id.clone() });
        let approved = |all: bool| self.approvals.iter().any(|a| a.is_pause() == all && a.covers(eco.id(), package, version, now));
        if approved(false) {
            return allowed;
        }
        // Without a wait there is nothing to compare a date with.
        if self.min_age > 0
            && !self.hasty.iter().any(|e| e == eco.id())
            && !approved(true)
            && !self.trusted.iter().any(|t| t.covers(eco.id(), package))
        {
            match date {
                Date::At(t) | Date::Before(t) if t <= now - self.min_age => {}
                Date::At(t) => return Verdict::Block(Reason::TooNew { published: t, allowed_at: t + self.min_age }),
                Date::Before(_) | Date::Unknown => return Verdict::Block(Reason::UnknownDate),
            }
        }
        match worst {
            Some(a) if self.block_critical && a.severity == Severity::Critical => {
                Verdict::Block(Reason::Vulnerable { advisory: a.id.clone() })
            }
            _ => allowed,
        }
    }

    /// Whether a version without a signature is refused. Trust and an approval of this package are enough to use one. A
    /// pause is not, since that only ends the wait. A signature that is wrong is never fine.
    pub fn needs_signature(&self, eco: &str, package: &str, version: &str, now: i64) -> bool {
        self.looks_at_signatures(eco)
            && !self.unsigned.iter().any(|t| t.covers(eco, package))
            && !self.trusted.iter().any(|t| t.covers(eco, package))
            && !self.is_approved(eco, package, version, now)
    }

    /// Whether a person allowed exactly this version.
    pub fn is_approved(&self, eco: &str, package: &str, version: &str, now: i64) -> bool {
        self.approvals.iter().any(|a| !a.is_pause() && a.covers(eco, package, version, now))
    }

    pub fn looks_at_signatures(&self, eco: &str) -> bool {
        !self.off && self.signed.iter().any(|e| e == eco)
    }

    /// The next moment an approval runs out, so results that used it are not kept longer.
    pub fn next_expiry(&self, now: i64) -> Option<i64> {
        self.approvals.iter().filter_map(|a| a.expires).filter(|e| *e > now).min()
    }
}

impl Trust {
    fn covers(&self, eco: &str, package: &str) -> bool {
        self.eco == eco
            && match self.pattern.strip_suffix('*') {
                // `androidx.*` covers `androidx.core:core` and `androidx:x`, but not `androidxevil:x`.
                Some(prefix) if prefix.ends_with(['.', '/', ':']) => {
                    package.starts_with(prefix)
                        || (prefix.ends_with('.') && package.strip_prefix(prefix.trim_end_matches('.')).is_some_and(|r| r.starts_with(':')))
                }
                Some(_) => false,
                None => self.pattern == package,
            }
    }
}

impl Trust {
    /// Whether this can stand for something: a whole name, or all names below a part that ends with `.`, `/` or `:`.
    pub fn is_pattern(pattern: &str) -> bool {
        let name = pattern.strip_suffix('*').unwrap_or(pattern);
        let cut = name.len() == pattern.len() || name.ends_with(['.', '/', ':']);
        cut && !name.trim_matches(['.', '/', ':', '@']).is_empty()
            && !name.contains(|c: char| c == '*' || c.is_whitespace() || c.is_control())
    }
}

impl Approval {
    /// When a version that was allowed early would come through on its own.
    pub fn old_enough_at(&self, min_age: i64) -> Option<i64> {
        self.published.filter(|_| min_age > 0).map(|p| p + min_age)
    }
    /// For everything. That only ends the wait, since nobody looked at a single package.
    fn is_pause(&self) -> bool {
        self.eco.is_none() && self.package.is_none() && self.version.is_none()
    }
    fn covers(&self, eco: &str, package: &str, version: &str, now: i64) -> bool {
        let is = |want: &Option<String>, have: &str| want.as_deref().is_none_or(|w| w == have);
        self.expires.is_none_or(|e| e > now) && is(&self.eco, eco) && is(&self.package, package) && is(&self.version, version)
    }
}

impl Reason {
    /// One line for the terminal of whoever ran the install.
    pub fn explain(&self, name: &str, package: &str, version: &str, now: i64) -> String {
        let what = format!("{package} {version}");
        let what = what.trim();
        match self {
            Self::Malware { advisory } => format!("{what} is known malware ({advisory}). Do not install it."),
            Self::TooNew { published, allowed_at } => {
                let (age, left) = (span(now - published), span(allowed_at - now));
                format!(
                    "{what} was published {age} ago. New {name} versions wait, this one for another {left}. Approve it in Guardian Shield or use an older version."
                )
            }
            Self::UnknownDate => format!("{what} has no known publish date, so its age cannot be checked. Approve it in Guardian Shield."),
            Self::Vulnerable { advisory } => format!("{what} has a critical known problem ({advisory}). Use a fixed version."),
            Self::BadSignature => format!("{what} does not match the signature or checksum of its registry. Do not install it."),
            Self::Unrecognized => "This download address does not name a package version that can be checked.".into(),
            Self::Unsigned => format!(
                "{what} has no signature that could be checked, and your settings allow only signed {name} packages. Approve it in Guardian Shield or use another version."
            ),
            Self::OtherSigner { key } => format!(
                "{what} is signed with another key than before ({key}). That can be a new person in the team, or someone who took over. Look into it, then approve it in Guardian Shield or use another version."
            ),
            Self::Denied => {
                format!("{what} is on your list of packages that are never allowed. Remove it from that list in Guardian Shield to use it.")
            }
            Self::Insecure => format!(
                "{what} was requested over http://, where anyone on the way could change it. Use an https:// address for this repository, or allow it in Guardian Shield."
            ),
        }
    }
    pub fn id(&self) -> &'static str {
        match self {
            Self::Malware { .. } => "malware",
            Self::TooNew { .. } => "too-new",
            Self::UnknownDate => "unknown-date",
            Self::Vulnerable { .. } => "vulnerable",
            Self::BadSignature => "bad-signature",
            Self::Unrecognized => "unrecognized",
            Self::Insecure => "insecure",
            Self::Unsigned => "unsigned",
            Self::OtherSigner { .. } => "other-signer",
            Self::Denied => "denied",
        }
    }
}

fn span(seconds: i64) -> String {
    let (n, unit) = match seconds.max(0) {
        s if s >= 2 * DAY => (s / DAY, "days"),
        s if s >= 2 * 3600 => (s / 3600, "hours"),
        s => ((s / 60).max(1), if s < 120 { "minute" } else { "minutes" }),
    };
    format!("{n} {unit}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::advisory::End;
    use guardian_registry::by_id;

    const NOW: i64 = 1_800_000_000;

    fn advisory(malware: bool, severity: Severity) -> Advisory {
        Advisory {
            id: "X".into(),
            malware,
            severity,
            ranges: vec![(String::new(), End::Open)],
            versions: vec![],
            summary: String::new(),
            cves: vec![],
        }
    }

    #[test]
    fn order_of_the_rules() {
        let npm = by_id("npm").unwrap();
        let mut p = Policy::default();
        let new = Date::At(NOW - DAY);
        let run = |p: &Policy, date, adv: &[Advisory]| p.evaluate(npm, "@a/b", "1.0.0", date, adv, NOW);
        assert_eq!(run(&p, Date::At(NOW - 7 * DAY), &[]), Verdict::Allow);
        assert_eq!(run(&p, new, &[]), Verdict::Block(Reason::TooNew { published: NOW - DAY, allowed_at: NOW + 6 * DAY }));
        assert_eq!(run(&p, Date::Before(NOW - 8 * DAY), &[]), Verdict::Allow);
        assert_eq!(run(&p, Date::Before(NOW - DAY), &[]), Verdict::Block(Reason::UnknownDate));
        assert_eq!(run(&p, Date::At(0), &[advisory(false, Severity::High)]), Verdict::Warn { advisory: "X".into() });
        p.trusted.push(Trust { eco: "npm".into(), pattern: "@a/*".into() });
        assert_eq!(run(&p, new, &[]), Verdict::Allow);
        // Neither trust nor an approval lets malware through.
        p.approvals.push(Approval { eco: None, package: None, version: None, expires: Some(NOW + 1), published: None });
        assert!(run(&p, new, &[advisory(true, Severity::Unknown)]).is_block());
        p.block_critical = true;
        // A pause ends the wait. Only an approval of this package lets a critical problem through.
        p.trusted.clear();
        assert_eq!(run(&p, new, &[]), Verdict::Allow);
        assert!(run(&p, new, &[advisory(false, Severity::Critical)]).is_block());
        p.approvals.push(Approval { eco: Some("npm".into()), package: Some("@a/b".into()), version: None, expires: None, published: None });
        assert!(!run(&p, new, &[advisory(false, Severity::Critical)]).is_block());
        p.approvals.pop();
        p.approvals[0].expires = Some(NOW);
        assert!(run(&p, new, &[advisory(false, Severity::Critical)]).is_block());
    }

    #[test]
    fn only_a_look_at_the_package_replaces_a_signature() {
        let mut p = Policy::default();
        let needs = |p: &Policy, eco: &str| p.needs_signature(eco, "@a/b", "1.0.0", NOW);
        assert!(!needs(&p, "npm"));
        p.signed = vec!["npm".into()];
        assert!(needs(&p, "npm") && !needs(&p, "pypi"));
        p.approvals = vec![Approval::default()];
        assert!(needs(&p, "npm"), "a pause");
        p.approvals.push(Approval {
            eco: Some("npm".into()),
            package: Some("@a/b".into()),
            version: Some("1.0.0".into()),
            expires: None,
            published: None,
        });
        assert!(!needs(&p, "npm"));
        p.approvals.clear();
        p.trusted = vec![Trust { eco: "npm".into(), pattern: "@a/*".into() }];
        assert!(!needs(&p, "npm"));
        p.trusted.clear();
        p.unsigned = vec![Trust { eco: "npm".into(), pattern: "@a/*".into() }];
        assert!(!needs(&p, "npm"));
        p.unsigned.clear();
        p.off = true;
        assert!(!needs(&p, "npm"));
    }

    #[test]
    fn denied_is_denied() {
        let npm = guardian_registry::by_id("npm").unwrap();
        let all = || vec![Trust { eco: "npm".into(), pattern: "@a/*".into() }];
        let approvals = vec![
            Approval {
                eco: Some("npm".into()),
                package: Some("@a/b".into()),
                version: Some("1.0.0".into()),
                expires: None,
                published: None,
            },
            Approval::default(),
        ];
        let p = Policy { min_age: 0, denied: all(), trusted: all(), approvals, ..Policy::default() };
        assert_eq!(p.evaluate(npm, "@a/b", "1.0.0", Date::At(0), &[], NOW), Verdict::Block(Reason::Denied));
        assert_eq!(p.evaluate(npm, "@b/b", "1.0.0", Date::At(0), &[], NOW), Verdict::Allow);
    }

    #[test]
    fn trust_does_not_match_lookalikes() {
        let t = |p: &str| Trust { eco: "maven".into(), pattern: p.into() };
        assert!(t("androidx.*").covers("maven", "androidx.core:core"));
        assert!(t("com.google.*").covers("maven", "com.google:x"));
        assert!(!t("androidx.*").covers("maven", "androidxevil:x"));
        assert!(!t("androidx*").covers("maven", "androidx.core:core"));
        assert!(!t("androidx.*").covers("npm", "androidx.core:core"));
        assert!(!t("@a").covers("maven", "@a/b"));
    }
}
