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
    pub trusted: Vec<Trust>,
    pub approvals: Vec<Approval>,
}

impl Default for Policy {
    fn default() -> Self {
        Self { min_age: 7 * DAY, block_critical: false, off: false, trusted: Vec::new(), approvals: Vec::new() }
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
    Warn { advisory: String },
    Block(Reason),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Reason {
    Malware { advisory: String },
    TooNew { published: i64, allowed_at: i64 },
    UnknownDate,
    Vulnerable { advisory: String },
    BadSignature,
    Unrecognized,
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
        let worst = known(false).max_by_key(|a| a.severity);
        let allowed = worst.map_or(Verdict::Allow, |a| Verdict::Warn { advisory: a.id.clone() });
        if self.approvals.iter().any(|a| a.covers(eco.id(), package, version, now)) {
            return allowed;
        }
        // Without a wait there is nothing to compare a date with.
        if self.min_age > 0 && !self.trusted.iter().any(|t| t.covers(eco.id(), package)) {
            match date {
                Date::At(t) | Date::Before(t) if t <= now - self.min_age => {}
                Date::At(t) => return Verdict::Block(Reason::TooNew { published: t, allowed_at: t + self.min_age }),
                Date::Before(_) | Date::Unknown => return Verdict::Block(Reason::UnknownDate),
            }
        }
        match worst {
            Some(a) if self.block_critical && a.severity == Severity::Critical => Verdict::Block(Reason::Vulnerable { advisory: a.id.clone() }),
            _ => allowed,
        }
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
                    package.starts_with(prefix) || (prefix.ends_with('.') && package.strip_prefix(prefix.trim_end_matches('.')).is_some_and(|r| r.starts_with(':')))
                }
                Some(_) => false,
                None => self.pattern == package,
            }
    }
}

impl Approval {
    fn covers(&self, eco: &str, package: &str, version: &str, now: i64) -> bool {
        let is = |want: &Option<String>, have: &str| want.as_deref().is_none_or(|w| w == have);
        self.expires.is_none_or(|e| e > now) && is(&self.eco, eco) && is(&self.package, package) && is(&self.version, version)
    }
}

impl Reason {
    /// One line for the terminal of whoever ran the install.
    pub fn explain(&self, name: &str, package: &str, version: &str, now: i64) -> String {
        let what = format!("{package} {version}");
        match self {
            Self::Malware { advisory } => format!("{what} is known malware ({advisory}). Do not install it."),
            Self::TooNew { published, allowed_at } => {
                let (age, left) = (span(now - published), span(allowed_at - now));
                format!("{what} was published {age} ago. New {name} versions wait, this one for another {left}. Approve it in Guardian Shield or use an older version.")
            }
            Self::UnknownDate => format!("{what} has no known publish date, so its age cannot be checked. Approve it in Guardian Shield."),
            Self::Vulnerable { advisory } => format!("{what} has a critical known problem ({advisory}). Use a fixed version."),
            Self::BadSignature => format!("{what} does not match the signature or checksum of its registry. Do not install it."),
            Self::Unrecognized => "This download address does not name a package version that can be checked.".into(),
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
        Advisory { id: "X".into(), malware, severity, ranges: vec![(String::new(), End::Open)], versions: vec![], summary: String::new(), cves: vec![] }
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
        p.approvals.push(Approval { eco: None, package: None, version: None, expires: Some(NOW + 1) });
        assert!(run(&p, new, &[advisory(true, Severity::Unknown)]).is_block());
        p.block_critical = true;
        assert!(!run(&p, new, &[advisory(false, Severity::Critical)]).is_block());
        p.approvals[0].expires = Some(NOW);
        assert!(run(&p, new, &[advisory(false, Severity::Critical)]).is_block());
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
