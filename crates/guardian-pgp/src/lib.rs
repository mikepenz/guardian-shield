//! Detached OpenPGP signatures, as published next to Maven artifacts (`name.jar.asc`). The file is streamed through a
//! [`Verifier`] and never held in memory. All input is hostile: sizes and counts are limited and nothing panics.
//!
//! Understood: version 3 and 4 signatures over binary data by version 4 keys, with RSA (1024 to 8192 bits), DSA (1024 to
//! 3072 bits), Ed25519 and ECDSA (P-256, P-384, P-521). Version 6 keys and signatures are not: nothing that signs for
//! Maven produces them. Revocations by designated third-party revokers are not followed.
//!
//! A good signature says which key signed, nothing more. Anyone can put a key on a key server, so whether it is the right
//! key for an artifact is for the caller to decide.
//!
//! What is too weak is decided in `policy.rs`:
//! - MD5 and RIPEMD-160 prove nothing.
//! - SHA-1 counts. To pass off another file with an existing signature, someone would have to find a second file for a
//!   given hash, which nobody can. They can only make two files with the same hash themselves, and would then have to get
//!   the publisher to sign one of them. Much that is published today is still signed this way.
//! - 1024-bit keys are accepted: much of Maven Central is signed with them. Smaller ones are not.

mod key;
mod packet;
mod policy;
mod public;
mod signature;
mod verify;

pub use key::Key;
pub use signature::Signature;
pub use verify::Verifier;

use std::fmt;

/// The fingerprint of a version 4 key.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Fingerprint([u8; 20]);

/// The last 64 bits of a fingerprint. Easy to clash, so it only says which keys to try.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct KeyId([u8; 8]);

impl Fingerprint {
    pub fn as_bytes(&self) -> &[u8; 20] {
        &self.0
    }

    pub fn key_id(&self) -> KeyId {
        let mut id = [0; 8];
        id.copy_from_slice(&self.0[12..]);
        KeyId(id)
    }
}

/// Upper-case hex, the form key servers take.
fn hex(bytes: &[u8], f: &mut fmt::Formatter) -> fmt::Result {
    bytes.iter().try_for_each(|b| write!(f, "{b:02X}"))
}

impl fmt::Display for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        hex(&self.0, f)
    }
}

impl fmt::Debug for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        hex(&self.0, f)
    }
}

impl fmt::Display for KeyId {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        hex(&self.0, f)
    }
}

impl fmt::Debug for KeyId {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        hex(&self.0, f)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HashAlgorithm {
    Md5,
    Sha1,
    Ripemd160,
    Sha224,
    Sha256,
    Sha384,
    Sha512,
    Other(u8),
}

impl From<u8> for HashAlgorithm {
    fn from(id: u8) -> Self {
        match id {
            1 => Self::Md5,
            2 => Self::Sha1,
            3 => Self::Ripemd160,
            8 => Self::Sha256,
            9 => Self::Sha384,
            10 => Self::Sha512,
            11 => Self::Sha224,
            _ => Self::Other(id),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PublicKeyAlgorithm {
    Rsa,
    Dsa,
    Ecdsa,
    /// Ed25519 as version 4 keys have long written it.
    EdDsa,
    /// Ed25519 as RFC 9580 writes it.
    Ed25519,
    Other(u8),
}

impl From<u8> for PublicKeyAlgorithm {
    fn from(id: u8) -> Self {
        match id {
            // 3 is RSA that only signs.
            1 | 3 => Self::Rsa,
            17 => Self::Dsa,
            19 => Self::Ecdsa,
            22 => Self::EdDsa,
            27 => Self::Ed25519,
            _ => Self::Other(id),
        }
    }
}

/// Why a signature does not count.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Problem {
    /// Cannot be checked here.
    Unsupported(Unsupported),
    /// Uses something too weak to prove anything.
    Weak(Weakness),
    /// None of the keys given may have made it.
    NoKey,
    Revoked,
    /// Made outside the time the key was valid, or the signature itself has run out.
    Expired,
    /// The signature does not fit the file, or is not a signature at all.
    Wrong,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Unsupported {
    PublicKey(PublicKeyAlgorithm),
    Hash(HashAlgorithm),
    Curve,
    /// Key size in bits.
    KeySize(u64),
    /// Signature packet version.
    Version(u8),
    /// Only signatures over binary data are checked.
    SignatureType(u8),
    /// A part of the signature that must be understood.
    Subpacket(u8),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Weakness {
    Hash(HashAlgorithm),
    /// Key size in bits.
    KeySize(u64),
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Unsupported(Unsupported::PublicKey(a)) => write!(f, "unsupported key algorithm {a:?}"),
            Self::Unsupported(Unsupported::Hash(h)) => write!(f, "unsupported hash {h:?}"),
            Self::Unsupported(Unsupported::Curve) => f.write_str("unsupported curve"),
            Self::Unsupported(Unsupported::KeySize(bits)) => write!(f, "unsupported key size of {bits} bits"),
            Self::Unsupported(Unsupported::Version(v)) => write!(f, "unsupported signature version {v}"),
            Self::Unsupported(Unsupported::SignatureType(t)) => write!(f, "unsupported signature type {t:#04x}"),
            Self::Unsupported(Unsupported::Subpacket(t)) => write!(f, "unsupported critical subpacket {t}"),
            Self::Weak(Weakness::Hash(h)) => write!(f, "{h:?} is too weak for this signature"),
            Self::Weak(Weakness::KeySize(bits)) => write!(f, "a key of {bits} bits is too weak"),
            Self::NoKey => f.write_str("no key for this signature"),
            Self::Revoked => f.write_str("the key is revoked"),
            Self::Expired => f.write_str("made outside the key's lifetime, or run out"),
            Self::Wrong => f.write_str("the signature does not match"),
        }
    }
}

impl std::error::Error for Problem {}
