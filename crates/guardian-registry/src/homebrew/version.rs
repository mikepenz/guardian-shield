//! The order of Homebrew's versions. They are whatever the authors of a program chose, such as `1.1.1w`, `9.8p1`,
//! `1.0rc2` or `2026-12-03`, with `_1` at the end when only the formula changed.

use std::cmp::Ordering;

/// From old to new. What comes before [`Part::End`] leads up to the version without it.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Part {
    Alpha(u64),
    Beta(u64),
    Pre(u64),
    Candidate(u64),
    End,
    Word(String),
    Patch(u64),
    Number(u64),
}

pub(super) fn compare(a: &str, b: &str) -> Ordering {
    let ((a, changed_a), (b, changed_b)) = (split(a), split(b));
    parts(a).cmp(&parts(b)).then(changed_a.cmp(&changed_b))
}

/// The version, and how often its formula changed since.
fn split(version: &str) -> (&str, u64) {
    let changed = |(v, n): (_, &str)| Some((v, n.bytes().all(|b| b.is_ascii_digit()).then(|| n.parse().ok())??));
    version.rsplit_once('_').and_then(changed).unwrap_or((version, 0))
}

fn parts(version: &str) -> Vec<Part> {
    let mut out = Vec::new();
    let mut rest = version;
    while let Some(first) = rest.bytes().next() {
        if first.is_ascii_digit() {
            out.push(Part::Number(number(&mut rest)));
        } else if first.is_ascii_alphabetic() {
            // `1.0` and `1` are the same, and so are `1.0rc1` and `1rc1`.
            without_zeros(&mut out);
            let word = take(&mut rest, |b| b.is_ascii_alphabetic()).to_ascii_lowercase();
            let counted = rest.starts_with(|c: char| c.is_ascii_digit());
            let mut count = || if counted { number(&mut rest) } else { 0 };
            out.push(match word.as_str() {
                "alpha" => Part::Alpha(count()),
                "beta" => Part::Beta(count()),
                "pre" => Part::Pre(count()),
                "rc" => Part::Candidate(count()),
                "a" if counted => Part::Alpha(count()),
                "b" if counted => Part::Beta(count()),
                "p" | "post" => Part::Patch(count()),
                _ => Part::Word(word),
            });
        } else {
            rest = rest.trim_start_matches(|c: char| !c.is_ascii_alphanumeric());
        }
    }
    without_zeros(&mut out);
    out.push(Part::End);
    out
}

fn without_zeros(parts: &mut Vec<Part>) {
    while parts.last() == Some(&Part::Number(0)) {
        parts.pop();
    }
}

fn take<'a>(rest: &mut &'a str, wanted: impl Fn(u8) -> bool) -> &'a str {
    let (taken, left) = rest.split_at(rest.bytes().position(|b| !wanted(b)).unwrap_or(rest.len()));
    *rest = left;
    taken
}

/// Longer numbers than fit are parts of checksums, which have no order anyway.
fn number(rest: &mut &str) -> u64 {
    take(rest, |b| b.is_ascii_digit()).parse().unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_old_to_new() {
        for line in [
            "1.0alpha1 1.0-beta1 1.0b2 1.0pre4 1.0rc1 3.3.0-rc.7 3.3.0",
            "1.0-rc6 1.0 1.0a 1.0.1 1.0.10",
            "1.1.1 1.1.1a 1.1.1v 1.1.1w 1.1.1w_1 1.1.1.2",
            "9.8 9.8p1 9.9p1 9.9p2 10.0p1 10.0p2_1",
            "4.1.1 4.1.1_1 4.1.1_2 4.1.1_10 4.1.2",
            "2.19.4 2.19.4.post3 2.19.4.post3_1 2.19.5",
            "2026-07-06 2026-12-03 2026-12-24",
            "2026.2.6-2 2026.2.6-3 2026.2.19-2",
            "18.6b4 18.6 19.10b0_3 19.10",
            "0.42 0.42d 0.42d_2 0.43",
        ] {
            let all: Vec<_> = line.split(' ').collect();
            for (i, a) in all.iter().enumerate() {
                for (j, b) in all.iter().enumerate() {
                    assert_eq!(compare(a, b), i.cmp(&j), "{a} {b}");
                }
            }
        }
        for (a, b) in [("1.0", "1"), ("1.0.0", "1.0"), ("1.0rc1", "1rc1"), ("1.0-rc1", "1.0RC1")] {
            assert_eq!(compare(a, b), Ordering::Equal, "{a} {b}");
        }
        compare("99999999999999999999999.é_", "_");
    }
}
