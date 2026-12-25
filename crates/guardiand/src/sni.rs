//! Reads the server name from a TLS ClientHello without decrypting anything.

pub enum Hello {
    Name(String),
    Incomplete,
    None,
}

pub fn parse(b: &[u8]) -> Hello {
    // Join handshake fragments that span several TLS records.
    let (mut hello, mut at) = (Vec::new(), 0);
    loop {
        if b.len() < at + 5 {
            if at == 0 && b.first().is_some_and(|t| *t != 22) {
                return Hello::None;
            }
            return Hello::Incomplete;
        }
        if b[at] != 22 {
            return Hello::None;
        }
        let len = u16::from_be_bytes([b[at + 3], b[at + 4]]) as usize;
        let Some(part) = b.get(at + 5..at + 5 + len) else { return Hello::Incomplete };
        hello.extend_from_slice(part);
        at += 5 + len;
        if hello.len() >= 4 {
            if hello[0] != 1 {
                return Hello::None;
            }
            let need = 4 + u32::from_be_bytes([0, hello[1], hello[2], hello[3]]) as usize;
            if hello.len() >= need {
                return server_name(&hello[4..need]).map_or(Hello::None, Hello::Name);
            }
        }
    }
}

fn server_name(h: &[u8]) -> Option<String> {
    let u16_at = |i: usize| Some(u16::from_be_bytes([*h.get(i)?, *h.get(i + 1)?]) as usize);
    let mut i = 34; // version + random
    i += 1 + *h.get(i)? as usize; // session id
    i += 2 + u16_at(i)?; // cipher suites
    i += 1 + *h.get(i)? as usize; // compression
    let end = i + 2 + u16_at(i)?;
    i += 2;
    while i + 4 <= end {
        let (kind, len) = (u16_at(i)?, u16_at(i + 2)?);
        if kind == 0 {
            let n = u16_at(i + 7)?;
            return String::from_utf8(h.get(i + 9..i + 9 + n)?.to_vec()).ok();
        }
        i += 4 + len;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hello(name: &str) -> Vec<u8> {
        let n = name.len() as u16;
        let mut ext = vec![0, 43, 0, 1, 0, 0, 0];
        ext.extend((n + 5).to_be_bytes());
        ext.extend((n + 3).to_be_bytes());
        ext.push(0);
        ext.extend(n.to_be_bytes());
        ext.extend(name.bytes());
        let mut body = vec![3, 3];
        body.extend([0; 32]);
        body.push(0);
        body.extend([0, 2, 19, 1, 1, 0]);
        body.extend((ext.len() as u16).to_be_bytes());
        body.extend(ext);
        let mut hs = vec![1, 0];
        hs.extend((body.len() as u16).to_be_bytes());
        hs.extend(body);
        hs
    }
    fn record(b: &[u8]) -> Vec<u8> {
        let mut r = vec![22, 3, 1];
        r.extend((b.len() as u16).to_be_bytes());
        r.extend(b);
        r
    }

    #[test]
    fn reads_name_whole_and_fragmented() {
        let h = hello("registry.npmjs.org");
        assert!(matches!(parse(&record(&h)), Hello::Name(n) if n == "registry.npmjs.org"));
        let mut split = record(&h[..20]);
        split.extend(record(&h[20..]));
        assert!(matches!(parse(&split), Hello::Name(n) if n == "registry.npmjs.org"));
    }

    #[test]
    fn never_panics_on_cut_or_foreign_input() {
        let r = record(&hello("pypi.org"));
        for i in 0..r.len() {
            assert!(!matches!(parse(&r[..i]), Hello::Name(_)));
        }
        assert!(matches!(parse(b"GET / HTTP/1.1"), Hello::None));
        for i in 0..r.len() {
            let mut x = r.clone();
            x[i] ^= 0xff;
            let _ = parse(&x);
        }
    }
}
