//! Writes a list of trusted certificates that every Java version can read (the old JKS format, documented in the JDK).
//! Doing this here means no Java has to run with the rights of the background service.

use aws_lc_rs::digest::{SHA1_FOR_LEGACY_USE_ONLY, digest};

/// The password protects nothing: the content is public. Java wants to have one.
const PASSWORD: &str = "changeit";

pub fn trust_store<C: AsRef<[u8]>>(certificates: &[C]) -> Vec<u8> {
    let mut out = Vec::new();
    let text = |out: &mut Vec<u8>, t: &str| {
        out.extend((t.len() as u16).to_be_bytes());
        out.extend(t.bytes());
    };
    out.extend(0xFEED_FEED_u32.to_be_bytes());
    out.extend(2_u32.to_be_bytes());
    out.extend((certificates.len() as u32).to_be_bytes());
    for (i, c) in certificates.iter().enumerate() {
        let c = c.as_ref();
        // A trusted certificate, not a key.
        out.extend(2_u32.to_be_bytes());
        text(&mut out, &format!("guardian-{i}"));
        out.extend(0_u64.to_be_bytes());
        text(&mut out, "X.509");
        out.extend((c.len() as u32).to_be_bytes());
        out.extend(c);
    }
    let mut sealed: Vec<u8> = PASSWORD.encode_utf16().flat_map(u16::to_be_bytes).collect();
    sealed.extend(b"Mighty Aphrodite");
    sealed.extend(&out);
    out.extend(digest(&SHA1_FOR_LEGACY_USE_ONLY, &sealed).as_ref());
    out
}
