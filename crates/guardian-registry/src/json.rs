//! JSON as slices of the original text. Listings can be 30 MB and we change very little of them, so values are skipped,
//! not parsed, and copied as they are. This is several times faster than a JSON library, which checks every value.

use std::borrow::Cow;

/// An object: its keys and the untouched text of its values, in order.
pub struct Entries<'a>(pub Vec<(Cow<'a, str>, &'a str)>);

impl<'a> Entries<'a> {
    pub fn parse(body: &'a [u8]) -> Option<Self> {
        Self::of(std::str::from_utf8(body).ok()?)
    }

    pub fn of(text: &'a str) -> Option<Self> {
        let b = text.as_bytes();
        let mut entries = Vec::new();
        let mut i = expect(b, space(b, 0), b'{')?;
        if b.get(space(b, i)) == Some(&b'}') {
            return Some(Self(entries));
        }
        loop {
            let start = space(b, i);
            let end = string_end(b, start)?;
            let key = &text[start + 1..end - 1];
            let key = if key.contains('\\') { Cow::Owned(string(&text[start..end])?) } else { Cow::Borrowed(key) };
            let value = space(b, expect(b, space(b, end), b':')?);
            let end = value_end(b, value)?;
            entries.push((key, &text[value..end]));
            i = space(b, end);
            match b.get(i)? {
                b',' => i += 1,
                b'}' => return Some(Self(entries)),
                _ => return None,
            }
        }
    }

    /// The last one counts, as in every JSON parser our clients use.
    pub fn get(&self, key: &str) -> Option<&'a str> {
        self.0.iter().rev().find(|(k, _)| k == key).map(|(_, v)| *v)
    }
}

/// The untouched text of the items of an array.
pub fn items(text: &str) -> Option<Vec<&str>> {
    let (b, mut out) = (text.as_bytes(), Vec::new());
    let mut i = expect(b, space(b, 0), b'[')?;
    if b.get(space(b, i)) == Some(&b']') {
        return Some(out);
    }
    loop {
        let start = space(b, i);
        let end = value_end(b, start)?;
        out.push(&text[start..end]);
        i = space(b, end);
        match b.get(i)? {
            b',' => i += 1,
            b']' => return Some(out),
            _ => return None,
        }
    }
}

pub fn string(value: &str) -> Option<String> {
    serde_json::from_str(value).ok()
}

fn space(b: &[u8], mut i: usize) -> usize {
    while matches!(b.get(i), Some(b' ' | b'\n' | b'\r' | b'\t')) {
        i += 1;
    }
    i
}

fn expect(b: &[u8], i: usize, c: u8) -> Option<usize> {
    (b.get(i) == Some(&c)).then_some(i + 1)
}

/// The position after a string that starts at `i`.
#[inline]
fn string_end(b: &[u8], i: usize) -> Option<usize> {
    let mut i = expect(b, i, b'"')?;
    loop {
        // Most strings are short, where a plain loop beats the start-up cost of the vectorized search.
        let near = b.get(i..)?.iter().take(24).position(|c| matches!(c, b'"' | b'\\'));
        i = match near {
            Some(n) => i + n,
            None => i + 24 + memchr::memchr2(b'"', b'\\', b.get(i + 24..)?)?,
        };
        if b[i] == b'"' {
            return Some(i + 1);
        }
        i += 2;
    }
}

/// The position after the value that starts at `i`. Iterative, so deep nesting cannot exhaust the stack.
fn value_end(b: &[u8], start: usize) -> Option<usize> {
    let mut i = start;
    match b.get(i)? {
        b'"' => string_end(b, i),
        b'{' | b'[' => container_end(b, i),
        _ => {
            while b.get(i).is_some_and(|c| !matches!(c, b',' | b'}' | b']' | b' ' | b'\n' | b'\r' | b'\t')) {
                i += 1;
            }
            (i > start).then_some(i)
        }
    }
}

/// The position after the object or array that starts at `start`, found 64 bytes at a time.
fn container_end(b: &[u8], start: usize) -> Option<usize> {
    let (mut depth, mut in_string, mut escape, mut at) = (0i64, 0u64, false, start);
    while at < b.len() {
        let mut padded = [b' '; 64];
        let block = match b.get(at..at + 64) {
            Some(block) => block.try_into().ok()?,
            None => {
                padded[..b.len() - at].copy_from_slice(&b[at..]);
                &padded
            }
        };
        let mut m = masks(block);
        if escape || m.backslash != 0 {
            // Rare in listings, so one by one.
            for i in 0..64 {
                let bit = 1u64 << i;
                if escape {
                    m.quote &= !bit;
                    escape = false;
                } else {
                    escape = m.backslash & bit != 0;
                }
            }
        }
        // Each bit becomes the parity of the quotes up to it: set from an opening quote until its closing one.
        let mut string = m.quote;
        for shift in [1, 2, 4, 8, 16, 32] {
            string ^= string << shift;
        }
        string ^= in_string;
        in_string = ((string as i64) >> 63) as u64;
        let (open, close) = (m.open & !string, m.close & !string);
        // Not valid JSON. Refused, so that we never read a text differently than the client.
        let stray = m.backslash & !string;
        if i64::from(close.count_ones()) < depth {
            depth += i64::from(open.count_ones()) - i64::from(close.count_ones());
        } else {
            let mut both = open | close;
            while both != 0 {
                let bit = both.isolate_lowest_one();
                depth += if open & bit != 0 { 1 } else { -1 };
                if depth == 0 {
                    return (stray & (bit - 1) == 0).then(|| at + both.trailing_zeros() as usize + 1);
                }
                both ^= bit;
            }
        }
        if stray != 0 {
            return None;
        }
        at += 64;
    }
    None
}

/// One bit per byte of a block.
struct Masks {
    quote: u64,
    backslash: u64,
    open: u64,
    close: u64,
}

#[cfg(target_arch = "aarch64")]
#[inline]
fn masks(block: &[u8; 64]) -> Masks {
    use std::arch::aarch64::*;
    const BITS: [u8; 16] = [1, 2, 4, 8, 16, 32, 64, 128, 1, 2, 4, 8, 16, 32, 64, 128];
    // SAFETY: every aarch64 CPU has NEON, and all reads stay inside `block` and `BITS`.
    unsafe {
        let v = vld1q_u8_x4(block.as_ptr());
        let bits = vld1q_u8(BITS.as_ptr());
        let pack = |a, b, c, d| {
            let low = vpaddq_u8(vandq_u8(a, bits), vandq_u8(b, bits));
            let high = vpaddq_u8(vandq_u8(c, bits), vandq_u8(d, bits));
            let all = vpaddq_u8(low, high);
            vgetq_lane_u64::<0>(vreinterpretq_u64_u8(vpaddq_u8(all, all)))
        };
        let find = |c: u8| {
            let c = vdupq_n_u8(c);
            pack(vceqq_u8(v.0, c), vceqq_u8(v.1, c), vceqq_u8(v.2, c), vceqq_u8(v.3, c))
        };
        // Setting this bit turns `[` into `{` and `]` into `}`, and nothing else into either.
        let fold = vdupq_n_u8(0x20);
        let f = [vorrq_u8(v.0, fold), vorrq_u8(v.1, fold), vorrq_u8(v.2, fold), vorrq_u8(v.3, fold)];
        let find_folded = |c: u8| {
            let c = vdupq_n_u8(c);
            pack(vceqq_u8(f[0], c), vceqq_u8(f[1], c), vceqq_u8(f[2], c), vceqq_u8(f[3], c))
        };
        Masks { quote: find(b'"'), backslash: find(b'\\'), open: find_folded(b'{'), close: find_folded(b'}') }
    }
}

#[cfg(not(target_arch = "aarch64"))]
fn masks(block: &[u8; 64]) -> Masks {
    plain_masks(block)
}

#[cfg(any(test, not(target_arch = "aarch64")))]
fn plain_masks(block: &[u8; 64]) -> Masks {
    let find = |set: &[u8]| block.iter().enumerate().fold(0, |m, (i, b)| m | u64::from(set.contains(b)) << i);
    Masks { quote: find(b"\""), backslash: find(b"\\"), open: find(b"{["), close: find(b"}]") }
}

/// Writes an object from its parts.
pub struct Writer<'o> {
    out: &'o mut Vec<u8>,
    first: bool,
}

impl<'o> Writer<'o> {
    pub fn open(out: &'o mut Vec<u8>) -> Self {
        out.push(b'{');
        Self { out, first: true }
    }
    pub fn key(&mut self, key: &str) -> &mut Vec<u8> {
        if !std::mem::take(&mut self.first) {
            self.out.push(b',');
        }
        let _ = serde_json::to_writer(&mut *self.out, key);
        self.out.push(b':');
        self.out
    }
    pub fn raw(&mut self, key: &str, value: &str) {
        self.key(key).extend_from_slice(value.as_bytes());
    }
    pub fn close(self) {
        self.out.push(b'}');
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agrees_with_a_full_parser() {
        let text = r#" { "a" : [1, {"b":"}\"]"}], "\u00e9\n":null ,"c":"x\\","long":"0123456789012345678901234567890\"1","n":-1.5e3,"o":{},"l":[] } "#;
        let full: serde_json::Map<String, serde_json::Value> = serde_json::from_str(text).unwrap();
        let ours = Entries::of(text).unwrap();
        assert_eq!(ours.0.len(), full.len());
        for (k, v) in &ours.0 {
            assert_eq!(full[k.as_ref()], serde_json::from_str::<serde_json::Value>(v).unwrap(), "{k}");
        }
        assert_eq!(items(ours.get("a").unwrap()).unwrap(), ["1", r#"{"b":"}\"]"}"#]);
        assert!(items(ours.get("l").unwrap()).unwrap().is_empty() && Entries::of("{}").unwrap().0.is_empty());
    }

    #[test]
    fn cut_input_is_refused() {
        let text = r#"{"a":[1,{"b":"c\\"}],"d":"e"}"#;
        for end in 0..text.len() {
            assert!(Entries::of(&text[..end]).is_none(), "{end}");
        }
    }

    /// A simple generator, so the test needs no crate and fails the same way every time.
    fn random(seed: &mut u64) -> u64 {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        *seed
    }

    #[test]
    fn block_scan_matches_a_byte_by_byte_scan() {
        fn slow(b: &[u8]) -> Option<usize> {
            let (mut depth, mut i) = (0, 0);
            loop {
                match b.get(i)? {
                    b'"' => {
                        i = string_end(b, i)?;
                        continue;
                    }
                    b'{' | b'[' => depth += 1,
                    b'}' | b']' => depth -= 1,
                    b'\\' => return None,
                    _ => {}
                }
                i += 1;
                if depth == 0 {
                    return Some(i);
                }
            }
        }
        let mut seed = 0x9e37_79b9_7f4a_7c15;
        for round in 0..200_000 {
            // Few different characters, so quotes, escapes and brackets meet at every position of a block.
            let set: &[u8] = if round % 2 == 0 { b"{}[]\"\\a, \xc3" } else { b"aaaaaaaaaaaaaaaaaaaaaaaaaaa\"\\{}[]" };
            let mut text = vec![b'{'];
            text.extend((0..random(&mut seed) % 300).map(|_| set[(random(&mut seed) % set.len() as u64) as usize]));
            assert_eq!(container_end(&text, 0), slow(&text), "{:?}", String::from_utf8_lossy(&text));
        }
        let mut block = [0u8; 64];
        for _ in 0..10_000 {
            block.fill_with(|| random(&mut seed) as u8);
            let (a, b) = (masks(&block), plain_masks(&block));
            assert_eq!((a.quote, a.backslash, a.open, a.close), (b.quote, b.backslash, b.open, b.close));
        }
    }
}
