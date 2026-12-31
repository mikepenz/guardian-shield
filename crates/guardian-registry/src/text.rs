//! Small text helpers shared by the ecosystem modules.

use std::cmp::Ordering;

/// A prefilter for a search of one JSON value among many: whether `raw` can hold `wanted` as a string. Reading
/// everything else is a waste. One that has an escape in it is always passed, since it can spell the text another way,
/// so this never leaves out what a full read would have found.
pub struct Mention<'a>(memchr::memmem::Finder<'a>);

impl<'a> Mention<'a> {
    pub fn of(wanted: &'a str) -> Self {
        Self(memchr::memmem::Finder::new(wanted))
    }
    pub fn in_(&self, raw: &[u8]) -> bool {
        memchr::memchr(b'\\', raw).is_some() || self.0.find(raw).is_some()
    }
}

/// Unix seconds of `2024-11-06T22:37:10[.868Z]`. Registries always answer in UTC.
pub fn rfc3339(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() < 19 || b[4] != b'-' || b[7] != b'-' || b[13] != b':' || b[16] != b':' || s.contains('+') {
        return None;
    }
    unix([s.get(0..4)?, s.get(5..7)?, s.get(8..10)?, s.get(11..13)?, s.get(14..16)?, s.get(17..19)?])
}

/// Unix seconds of `20241106223710`.
pub fn compact_date(s: &str) -> Option<i64> {
    if s.len() != 14 || !s.is_ascii() {
        return None;
    }
    unix([&s[0..4], &s[4..6], &s[6..8], &s[8..10], &s[10..12], &s[12..14]])
}

fn unix(parts: [&str; 6]) -> Option<i64> {
    let mut n = [0i64; 6];
    for (n, p) in n.iter_mut().zip(parts) {
        *n = p.bytes().all(|b| b.is_ascii_digit()).then(|| p.parse().ok())??;
    }
    let [y, m, d, h, min, s] = n;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || h > 23 || min > 59 || s > 60 {
        return None;
    }
    // Days since 1970 in the proleptic Gregorian calendar, with years starting in March.
    let (y, m) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let days = 365 * y + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + d - 719_469;
    Some(days * 86_400 + h * 3600 + min * 60 + s)
}

pub fn percent_decode(s: &str) -> Option<String> {
    if !s.contains('%') {
        return Some(s.to_owned());
    }
    let (b, mut out, mut i) = (s.as_bytes(), Vec::with_capacity(s.len()), 0);
    while i < b.len() {
        if b[i] == b'%' {
            out.push(u8::from_str_radix(s.get(i + 1..i + 3)?, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

pub fn hex(s: &str) -> Option<Vec<u8>> {
    (s.len().is_multiple_of(2) && s.is_ascii())
        .then(|| (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect())?
}

/// Semantic versions. Text that is not one sorts first.
pub fn semver(a: &str, b: &str) -> Ordering {
    match (semver::Version::parse(a), semver::Version::parse(b)) {
        // Build metadata does not count, unlike in the crate's own order.
        (Ok(a), Ok(b)) => a.cmp_precedence(&b),
        (Ok(_), Err(_)) => Ordering::Greater,
        (Err(_), Ok(_)) => Ordering::Less,
        _ => a.cmp(b),
    }
}

/// Unix seconds of a time in UTC that is written with its offset, `…+00:00`, or with `Z`.
pub fn utc(s: &str) -> Option<i64> {
    rfc3339(s.strip_suffix("+00:00").unwrap_or(s))
}

/// The parts of a version written as numbers with dots, with what may follow `-`. Also short forms such as `0.46`.
pub struct Dotted<'a> {
    pub numbers: Vec<&'a str>,
    pub pre: Option<&'a str>,
}

impl<'a> Dotted<'a> {
    /// A `v` in front and what follows `+` do not count.
    pub fn parse(text: &'a str) -> Option<Self> {
        let text = text.strip_prefix('v').unwrap_or(text);
        let text = text.split('+').next().unwrap_or_default();
        let (core, pre) = text.split_once('-').map_or((text, None), |(c, p)| (c, Some(p)));
        let numbers: Vec<_> = core.split('.').collect();
        let valid = numbers.iter().all(|n| is_number(n)) && pre.is_none_or(|p| !p.is_empty());
        valid.then_some(Self { numbers, pre })
    }
    /// What a short form leaves out is zero.
    fn number(&self, i: usize) -> &'a str {
        self.numbers.get(i).copied().unwrap_or("0")
    }
}

pub fn is_number(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

/// Two numbers of any length.
pub fn number(a: &str, b: &str) -> Ordering {
    let (a, b) = (a.trim_start_matches('0'), b.trim_start_matches('0'));
    a.len().cmp(&b.len()).then_with(|| a.cmp(b))
}

/// A release counts more than what comes before it, and numbers less than words.
fn prerelease(a: Option<&str>, b: Option<&str>) -> Ordering {
    let (Some(a), Some(b)) = (a, b) else { return a.is_none().cmp(&b.is_none()) };
    let (mut a, mut b) = (a.split('.'), b.split('.'));
    loop {
        let order = match (a.next(), b.next()) {
            (Some(a), Some(b)) => match (is_number(a), is_number(b)) {
                (true, true) => number(a, b),
                (a_number, b_number) => b_number.cmp(&a_number).then_with(|| a.cmp(b)),
            },
            (a, b) => return a.is_some().cmp(&b.is_some()),
        };
        if order.is_ne() {
            return order;
        }
    }
}

/// The order of semantic versions, for any count of numbers. Text that is not a version sorts first.
pub fn dotted(a: &str, b: &str) -> Ordering {
    match (Dotted::parse(a), Dotted::parse(b)) {
        (Some(a), Some(b)) => {
            let longest = a.numbers.len().max(b.numbers.len());
            let numbers = (0..longest).map(|i| number(a.number(i), b.number(i))).find(|o| o.is_ne());
            numbers.unwrap_or_else(|| prerelease(a.pre, b.pre))
        }
        (Some(_), None) => Ordering::Greater,
        (None, Some(_)) => Ordering::Less,
        (None, None) => a.cmp(b),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_mention_is_never_missed() {
        let m = super::Mention::of("1.0.0");
        assert!(m.in_(b"{\"vers\":\"1.0.0\"}"));
        assert!(!m.in_(b"{\"vers\":\"2.0.0\"}"));
        // Written with an escape, which a full read would take for the same text.
        assert!(m.in_(b"{\"vers\":\"1\\u002e0.0\"}"));
    }

    use super::*;

    #[test]
    fn dates() {
        assert_eq!(rfc3339("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(rfc3339("2024-11-06T22:37:10.868088Z"), Some(1_730_932_630));
        assert_eq!(rfc3339("2024-02-29T00:00:00Z"), Some(1_709_164_800));
        assert_eq!(compact_date("20241106223710"), Some(1_730_932_630));
        for bad in ["", "2024-11-06", "2024-13-06T00:00:00Z", "2024-11-06T22:37:10+02:00", "2024-1é-06T22:37:10Z"] {
            assert_eq!(rfc3339(bad), None, "{bad}");
        }
    }

    #[test]
    fn decoding() {
        assert_eq!(percent_decode("/@a%2fb").as_deref(), Some("/@a/b"));
        assert_eq!(percent_decode("/a%2"), None);
        assert_eq!(percent_decode("/a%é"), None);
        assert_eq!(hex("00ff"), Some(vec![0, 255]));
        assert_eq!(hex("0"), None);
    }
}
