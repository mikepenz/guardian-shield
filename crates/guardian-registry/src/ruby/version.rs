//! Versions the way `Gem::Version` orders them: runs of digits and of letters, where a letter marks a preview that
//! comes before the release.

use std::cmp::Ordering;

/// A version as it stands in the name of a gem file, without a hyphen.
pub(super) fn is_release(text: &str) -> bool {
    let mut parts = text.split('.');
    parts.next().is_some_and(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
        && parts.all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_alphanumeric()))
}

/// The order of the variants counts: letters come before numbers.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Segment<'a> {
    Letters(&'a str),
    /// Without leading zeros, so the length decides first. Any size works.
    Number(usize, &'a str),
}

const ZERO: Segment<'static> = Segment::Number(0, "");

/// Zeros at the end do not count, and neither do those right before the first letter: `1.0.a` is `1.a`.
fn canonical(version: &str) -> String {
    let mut text = version.replace('-', ".pre.");
    let filler = |c: char| c == '.' || c == '0';
    let after = |text: &str, i: usize, what: fn(&u8) -> bool| i > 0 && what(&text.as_bytes()[i - 1]);
    let tail = text.trim_end_matches(filler).len();
    if let Some(i) = (tail..text.len()).find(|i| after(&text, *i, |b| *b == b'.' || b.is_ascii_alphabetic())) {
        text.truncate(i);
    }
    let run = (0..text.len()).find_map(|i| {
        let end = i + text[i..].find(|c| !filler(c))?;
        let starts = i == 0 || after(&text, i, |b| *b == b'.');
        (starts && end > i && text.as_bytes()[end].is_ascii_alphabetic()).then_some(i..end)
    });
    if let Some(run) = run {
        text.replace_range(run, "");
    }
    text
}

fn segments(text: &str) -> impl Iterator<Item = Segment<'_>> {
    let mut rest = text;
    std::iter::from_fn(move || {
        rest = rest.trim_start_matches(|c: char| !c.is_ascii_alphanumeric());
        let digits = rest.bytes().next()?.is_ascii_digit();
        let same = |c: char| if digits { c.is_ascii_digit() } else { c.is_ascii_alphabetic() };
        let (run, after) = rest.split_at(rest.find(|c| !same(c)).unwrap_or(rest.len()));
        rest = after;
        let number = run.trim_start_matches('0');
        Some(if digits { Segment::Number(number.len(), number) } else { Segment::Letters(run) })
    })
}

fn correct(version: &str) -> bool {
    version.starts_with(|c: char| c.is_ascii_digit())
        && version.split(['.', '-']).all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_alphanumeric()))
}

/// Text that is not a version sorts first.
pub(super) fn compare(a: &str, b: &str) -> Ordering {
    match (correct(a), correct(b)) {
        (true, true) => {}
        (true, false) => return Ordering::Greater,
        (false, true) => return Ordering::Less,
        (false, false) => return a.cmp(b),
    }
    let (a, b) = (canonical(a), canonical(b));
    let (mut a, mut b) = (segments(&a), segments(&b));
    loop {
        match (a.next(), b.next()) {
            (None, None) => return Ordering::Equal,
            (Some(x), Some(y)) if x == y => {}
            (Some(x), Some(y)) => return x.cmp(&y),
            // What is left over counts from its first part that is not zero: letters make it less, a number more.
            (Some(x), None) => return left(x, a),
            (None, Some(y)) => return left(y, b).reverse(),
        }
    }
}

fn left<'a>(first: Segment<'a>, rest: impl Iterator<Item = Segment<'a>>) -> Ordering {
    match std::iter::once(first).chain(rest).find(|s| *s != ZERO) {
        None => Ordering::Equal,
        Some(Segment::Letters(_)) => Ordering::Less,
        Some(Segment::Number(..)) => Ordering::Greater,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As `Gem::Version` of RubyGems 4.1.0 sorts them.
    #[test]
    fn order() {
        let chain = "0=0.0<1.0.0.A<1.0.0.Z<1.0.a=1.0.0.a=1.0.0.0.a=1.a=1.a.0<1.0.a.0.1<1.0.0.a1=1.0.0.a.1=1.a.1<1.0.0.alpha\
            <1.b.0.0=1.0.0.b.0.0<1.0.0.beta<1.0.0.beta2<1.0.0.beta10<1.0.0.pre<1.0.0.pre.1<1.0.0.rc<1.0.0.rc1=1.0.0.rc.1\
            <1=1.0=1.0.0=01.0=1.00<1.0.0.0.1<1.0.1<1.1.a<1.2.0.1<1.9.0<1.10.0<2<9999999999999999999999";
        let groups: Vec<Vec<&str>> = chain.split('<').map(|g| g.split('=').collect()).collect();
        for (i, group) in groups.iter().enumerate() {
            for (j, other) in groups.iter().enumerate() {
                for a in group {
                    for b in other {
                        assert_eq!(compare(a, b), i.cmp(&j), "{a} {b}");
                    }
                }
            }
        }
        assert_eq!(compare("1.0.0-rc.1", "1.0.0.pre.rc.1"), Ordering::Equal);
        assert_eq!(compare("", "0"), Ordering::Less);
    }
}
