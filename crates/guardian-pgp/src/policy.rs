//! What is strong enough. Every such decision is here.

use crate::{HashAlgorithm, Problem, Unsupported, Weakness};
use aws_lc_rs::digest;
use std::ops::RangeInclusive;

pub const RSA_BITS: RangeInclusive<u64> = 1024..=8192;
pub const DSA_BITS: RangeInclusive<u64> = 1024..=3072;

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
