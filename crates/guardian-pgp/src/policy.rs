//! What is strong enough. Every such decision is here.

use crate::{HashAlgorithm, Problem, Unsupported, Weakness, public::Public};
use aws_lc_rs::digest;
use std::ops::RangeInclusive;

pub const RSA_BITS: RangeInclusive<u64> = 1024..=8192;
pub const DSA_BITS: RangeInclusive<u64> = 1024..=3072;
/// RSA and DSA keys below this give less than NIST asks for through 2030.
const CURRENT_BITS: u64 = 2048;

/// Why a signature that may well be right is no longer strong: SHA-1, or a short key, whether it signed or vouches for the
/// one that did. Whoever asks for today's strength does not count it.
pub fn old(hash: HashAlgorithm, keys: [&Public; 2]) -> Option<Weakness> {
    if hash == HashAlgorithm::Sha1 {
        return Some(Weakness::Hash(hash));
    }
    let numbers = keys.into_iter().filter(|key| matches!(key, Public::Rsa { .. } | Public::Dsa { .. }));
    numbers.map(Public::bits).find(|bits| *bits < CURRENT_BITS).map(Weakness::KeySize)
}

/// The digest to use. SHA-1 is among them, see the top of this crate.
pub fn hash(h: HashAlgorithm) -> Result<&'static digest::Algorithm, Problem> {
    Ok(match h {
        HashAlgorithm::Sha1 => &digest::SHA1_FOR_LEGACY_USE_ONLY,
        HashAlgorithm::Sha224 => &digest::SHA224,
        HashAlgorithm::Sha256 => &digest::SHA256,
        HashAlgorithm::Sha384 => &digest::SHA384,
        HashAlgorithm::Sha512 => &digest::SHA512,
        HashAlgorithm::Md5 | HashAlgorithm::Ripemd160 => return Err(Problem::Weak(Weakness::Hash(h))),
        HashAlgorithm::Other(_) => return Err(Problem::Unsupported(Unsupported::Hash(h))),
    })
}

pub fn key_size(bits: u64, allowed: RangeInclusive<u64>) -> Result<(), Problem> {
    if bits < *allowed.start() {
        Err(Problem::Weak(Weakness::KeySize(bits)))
    } else if bits > *allowed.end() {
        Err(Problem::Unsupported(Unsupported::KeySize(bits)))
    } else {
        Ok(())
    }
}
