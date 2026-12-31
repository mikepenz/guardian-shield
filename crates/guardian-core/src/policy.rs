//! Decides whether a release may be used. The order of the rules is the policy; see the plan.

use crate::{Advisory, DAY, advisory::Severity};
use guardian_registry::Ecosystem;

#[derive(Debug, Clone)]
pub struct Policy {
    /// Seconds a release must have been public. 0 switches the wait off; malware is still blocked.
    pub min_age: i64,
    pub block_critical: bool,
    /// Also those rated high. Only counts together with `block_critical`.
    pub block_high: bool,
    /// Everything passes, malware included. Only a person can switch this on.
    pub off: bool,
    /// Packages may not travel without encryption, where anyone on the way could change them.
    pub require_https: bool,
    /// Signatures of publishers count when they use SHA-1 or a key below 2048 bits.
    pub old_signatures: bool,
    /// The ecosystems whose packages have to be signed.
    pub signed: Vec<String>,
    /// The ecosystems whose new versions do not wait.
    pub hasty: Vec<String>,
    /// The ecosystems whose tools may go straight to the registry, unchecked, while tools are told to ask the server on
    /// this Mac. For those that cannot be told.
    pub direct: Vec<String>,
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
            block_critical: true,
            block_high: false,
            off: false,
            require_https: true,
            old_signatures: false,
            signed: Vec::new(),
            hasty: Vec::new(),
            direct: Vec::new(),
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
        let malware = known(true).next();
        let worst = if malware.is_some() { None } else { known(false).max_by_key(|a| a.severity) };
        self.decide(
            eco,
            version,
            date,
            now,
            (malware, worst),
            || self.denied.iter().any(|d| d.covers(eco.id(), package)),
            || self.trusted.iter().any(|t| t.covers(eco.id(), package)),
            |all, version| self.approvals.iter().any(|a| a.is_pause() == all && a.covers(eco.id(), package, version, now)),
        )
    }

    /// Everything that decides about the versions of one package, found once. For a listing with a thousand versions this
    /// costs a thousandth of asking for each of them. Gives the same answers as [`Self::evaluate`].
    pub fn rules<'a>(&'a self, eco: &'a dyn Ecosystem, package: &str, advisories: &'a [Advisory]) -> Rules<'a> {
        let approvals = self.approvals.iter().filter(|a| a.is_for(eco.id(), package)).collect();
        Rules {
            policy: self,
            eco,
            denied: self.denied.iter().any(|d| d.covers(eco.id(), package)),
            trusted: self.trusted.iter().any(|t| t.covers(eco.id(), package)),
            approvals,
            malware: advisories.iter().filter(|a| a.malware).collect(),
            other: advisories.iter().filter(|a| !a.malware).collect(),
        }
    }

    /// The order of the rules. What each of them finds out is given, since it is found in the cheapest way by each caller.
    #[allow(clippy::too_many_arguments)]
    fn decide<'a>(
        &self,
        eco: &dyn Ecosystem,
        version: &str,
        date: Date,
        now: i64,
        (malware, worst): (Option<&'a Advisory>, Option<&'a Advisory>),
        denied: impl FnOnce() -> bool,
        trusted: impl FnOnce() -> bool,
        approved: impl Fn(bool, &str) -> bool,
    ) -> Verdict {
        if let Some(a) = malware {
            return Verdict::Block(Reason::Malware { advisory: a.id.clone() });
        }
        if denied() {
            return Verdict::Block(Reason::Denied);
        }
        let allowed = worst.map_or(Verdict::Allow, |a| Verdict::Warn { advisory: a.id.clone() });
        if approved(false, version) {
            return allowed;
        }
        // Without a wait there is nothing to compare a date with.
        if self.min_age > 0 && !self.hasty.iter().any(|e| e == eco.id()) && !approved(true, version) && !trusted() {
            match date {
                Date::At(t) | Date::Before(t) if t <= now - self.min_age => {}
                Date::At(t) => return Verdict::Block(Reason::TooNew { published: t, allowed_at: t + self.min_age }),
                Date::Before(_) | Date::Unknown => return Verdict::Block(Reason::UnknownDate),
            }
        }
        match worst {
            Some(a) if self.block_critical && a.severity >= self.blocked_from() => {
                Verdict::Block(Reason::Vulnerable { advisory: a.id.clone() })
            }
            _ => allowed,
        }
    }

    /// The lowest rating that is refused, if any is.
    fn blocked_from(&self) -> Severity {
        if self.block_high { Severity::High } else { Severity::Critical }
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

/// What [`Policy::rules`] found out about one package.
pub struct Rules<'a> {
    policy: &'a Policy,
    eco: &'a dyn Ecosystem,
    denied: bool,
    trusted: bool,
    /// Only those that can cover a version of this package, pauses included.
    approvals: Vec<&'a Approval>,
    malware: Vec<&'a Advisory>,
    other: Vec<&'a Advisory>,
}

impl Rules<'_> {
    pub fn evaluate(&self, version: &str, date: Date, now: i64) -> Verdict {
        if self.policy.off {
            return Verdict::Allow;
        }
        let eco = self.eco;
        // The same for every advisory, so it is asked once.
        let valid = eco.is_version(version);
        let (mut malware, mut worst) = (None, None::<&Advisory>);
        if valid {
            malware = self.malware.iter().copied().find(|a| a.covers(eco, version));
            if malware.is_none() {
                for a in self.other.iter().copied().filter(|a| a.covers(eco, version)) {
                    // The last of the equally severe ones, as `max_by_key` gives.
                    if worst.is_none_or(|w| a.severity >= w.severity) {
                        worst = Some(a);
                    }
                }
            }
        }
        self.policy.decide(
            eco,
            version,
            date,
            now,
            (malware, worst),
            || self.denied,
            || self.trusted,
            |all, version| self.approvals.iter().any(|a| a.is_pause() == all && a.allows(version, now)),
        )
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
    /// Whether it can be about this package, whatever the version.
    fn is_for(&self, eco: &str, package: &str) -> bool {
        let is = |want: &Option<String>, have: &str| want.as_deref().is_none_or(|w| w == have);
        is(&self.eco, eco) && is(&self.package, package)
    }
    /// Whether it is in force for this version, if it is about the package.
    fn allows(&self, version: &str, now: i64) -> bool {
        self.expires.is_none_or(|e| e > now) && self.version.as_deref().is_none_or(|w| w == version)
    }
    fn covers(&self, eco: &str, package: &str, version: &str, now: i64) -> bool {
        self.is_for(eco, package) && self.allows(version, now)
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
            Self::Vulnerable { advisory } => format!(
                "{what} has a serious known problem ({advisory}). Use a fixed version, or approve it in Guardian Shield if the problem does not affect you."
            ),
            Self::BadSignature => format!("{what} does not match the signature or checksum of its registry. Do not install it."),
            Self::Unrecognized => "This download address does not name a package version that can be checked.".into(),
            Self::Unsigned => format!(
                "{what} has no signature that counts, and your settings allow only signed {name} packages. Approve it in Guardian Shield or use another version."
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
            aliases: vec![],
            published: String::new(),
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
    fn serious_problems_are_refused_until_a_person_allows_them() {
        let npm = by_id("npm").unwrap();
        let mut p = Policy::default();
        let run = |p: &Policy, adv: Advisory| p.evaluate(npm, "a", "1.0.0", Date::At(0), &[adv], NOW).is_block();
        let (critical, high) = (advisory(false, Severity::Critical), advisory(false, Severity::High));
        assert!(run(&p, critical.clone()) && !run(&p, high.clone()), "as it comes");
        p.block_high = true;
        assert!(run(&p, critical.clone()) && run(&p, high.clone()));
        assert!(!run(&p, advisory(false, Severity::Medium)) && !run(&p, advisory(false, Severity::Unknown)));
        // Neither a trusted publisher nor another version's approval lets one through.
        p.trusted.push(Trust { eco: "npm".into(), pattern: "a".into() });
        let approval =
            Approval { eco: Some("npm".into()), package: Some("a".into()), version: Some("2.0.0".into()), ..Approval::default() };
        p.approvals.push(approval);
        assert!(run(&p, critical.clone()) && run(&p, high.clone()));
        p.approvals[0].version = Some("1.0.0".into());
        assert!(!run(&p, critical.clone()) && !run(&p, high.clone()));
        assert!(run(&p, advisory(true, Severity::Unknown)), "malware stays refused");
        // Without the block for critical ones, nothing is refused for its rating.
        p.approvals.clear();
        p.block_critical = false;
        assert!(!run(&p, critical) && !run(&p, high));
    }

    /// The per-package way must never decide differently than asking for each version.
    #[test]
    fn rules_for_a_package_give_the_same_answers() {
        let mut seed = 0x2545_f491_4f6c_dd1d_u64;
        let mut next = move |n: usize| {
            seed ^= seed >> 12;
            seed ^= seed << 25;
            seed ^= seed >> 27;
            (seed.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 33) as usize % n
        };
        let ecos = ["npm", "maven", "swift"].map(|id| guardian_registry::by_id(id).unwrap());
        let packages = ["@a/b", "@b/c", "x", "androidx.core:core", "github.com/a/b"];
        let versions = ["1.0.0", "1.2.0", "2.0.0-rc.1", "3.1.4", "not a version", "0.0.1"];
        let sevs = [Severity::Unknown, Severity::Low, Severity::High, Severity::Critical];
        for round in 0..3000 {
            let eco = ecos[next(3)];
            let pick = |next: &mut dyn FnMut(usize) -> usize, of: &[&str]| of[next(of.len())].to_owned();
            let some = |next: &mut dyn FnMut(usize) -> usize, of: &[&str]| (next(2) == 0).then(|| of[next(of.len())].to_owned());
            let mut p = Policy {
                min_age: [0, DAY, 7 * DAY][next(3)],
                block_critical: next(2) == 0,
                block_high: next(2) == 0,
                off: next(20) == 0,
                ..Policy::default()
            };
            if next(3) == 0 {
                p.hasty.push(eco.id().into());
            }
            for _ in 0..next(3) {
                p.trusted.push(Trust {
                    eco: pick(&mut next, &["npm", "maven", "swift"]),
                    pattern: pick(&mut next, &["@a/*", "x", "androidx.*", "github.com/a/*"]),
                });
            }
            for _ in 0..next(2) {
                p.denied.push(Trust {
                    eco: pick(&mut next, &["npm", "maven", "swift"]),
                    pattern: pick(&mut next, &["@b/c", "x", "androidx.*"]),
                });
            }
            for _ in 0..next(5) {
                p.approvals.push(Approval {
                    eco: some(&mut next, &["npm", "maven", "swift"]),
                    package: some(&mut next, &packages),
                    version: some(&mut next, &versions),
                    expires: [None, Some(NOW - 1), Some(NOW + 1)][next(3)],
                    published: None,
                });
            }
            let advisories: Vec<Advisory> = (0..next(5))
                .map(|i| Advisory {
                    id: format!("A{i}"),
                    malware: next(4) == 0,
                    severity: sevs[next(4)],
                    ranges: match next(3) {
                        0 => vec![(String::new(), End::Open)],
                        1 => vec![("1.0.0".into(), End::Fixed("2.0.0".into()))],
                        _ => vec![],
                    },
                    versions: if next(2) == 0 { vec![pick(&mut next, &versions)] } else { vec![] },
                    summary: String::new(),
                    cves: vec![],
                    aliases: vec![],
                    published: String::new(),
                })
                .collect();
            let package = packages[next(packages.len())];
            let rules = p.rules(eco, package, &advisories);
            for version in versions {
                for date in [Date::At(NOW - 30 * DAY), Date::At(NOW - DAY), Date::Before(NOW - 30 * DAY), Date::Before(NOW), Date::Unknown]
                {
                    assert_eq!(
                        rules.evaluate(version, date, NOW),
                        p.evaluate(eco, package, version, date, &advisories, NOW),
                        "round {round}: {} {package} {version} {date:?} {p:?} {advisories:?}",
                        eco.id()
                    );
                }
            }
        }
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
