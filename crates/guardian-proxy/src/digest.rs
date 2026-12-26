//! Checksums and registry signatures.

use aws_lc_rs::{
    digest::{self, Context},
    signature::{ECDSA_P256_SHA256_ASN1, UnparsedPublicKey},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use guardian_registry::{Algorithm, Ecosystem, Signature};

/// `None` for MD5, which proves nothing.
pub fn context(a: Algorithm) -> Option<Context> {
    Some(Context::new(match a {
        Algorithm::Md5 => return None,
        Algorithm::Sha1 => &digest::SHA1_FOR_LEGACY_USE_ONLY,
        Algorithm::Sha256 => &digest::SHA256,
        Algorithm::Sha512 => &digest::SHA512,
    }))
}

pub fn hex(a: Algorithm, data: &[u8]) -> Option<String> {
    let mut c = context(a)?;
    c.update(data);
    Some(to_hex(c.finish().as_ref()))
}

/// Two lowercase digits for each byte, in one allocation.
fn to_hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push(DIGITS[usize::from(b >> 4)] as char);
        out.push(DIGITS[usize::from(b & 15)] as char);
    }
    out
}

/// Whether the registry signed this. `published` is `None` when only an upper limit is known.
pub fn signed(eco: &dyn Ecosystem, s: &Signature, published: Option<i64>) -> bool {
    let Some(key) = eco.signing_keys().iter().find(|k| k.id == s.key_id) else { return false };
    if key.expires.zip(published).is_some_and(|(expires, at)| at > expires) {
        return false;
    }
    // The last 65 bytes of the encoded P-256 key are the point itself.
    let Some(spki) = STANDARD.decode(key.spki).ok().filter(|k| k.len() == 91) else { return false };
    UnparsedPublicKey::new(&ECDSA_P256_SHA256_ASN1, &spki[26..]).verify(s.message.as_bytes(), &s.value).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_has_two_digits_for_each_byte() {
        assert_eq!(to_hex(&[0, 1, 0x0f, 0x10, 0xab, 0xff]), "00010f10abff");
        assert_eq!(hex(Algorithm::Sha1, b"abc").unwrap(), "a9993e364706816aba3e25717850c26c9cd0d89d");
    }

    #[test]
    fn real_npm_signature() {
        let npm = guardian_registry::by_id("npm").unwrap();
        let sign = |message: &str| Signature {
            key_id: "SHA256:jl3bwswu80PjjokCgh0o2w5c2U4LhQAE57gj9cz1kzA".into(),
            message: message.into(),
            value: STANDARD
                .decode("MEUCIQC/EuYEcwumIh3BWR4qQd2ePcVqj994eiB0Nr62t4tU7wIga9Vr8kSDkXAsFoDBGj074mtGYD8EAyykePA9Hppu2z4=")
                .unwrap(),
        };
        let good = "typescript@5.4.5:sha512-vcI4UpRgg81oIRUFwR0WSIHKt11nJ7SAVlYNIu+QpqeyXP+gpQJy/Z4+F0aGxSE4MqwjyXvW/TzgkLAx2AGHwQ==";
        assert!(signed(npm, &sign(good), Some(1_712_000_000)));
        assert!(!signed(npm, &sign(&good.replace("5.4.5", "5.4.6")), None));
        // Published after the key was retired.
        assert!(!signed(npm, &sign(good), Some(1_800_000_000)));
    }
}
