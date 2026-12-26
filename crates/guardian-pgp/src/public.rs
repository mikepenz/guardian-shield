//! The public key algorithms: reading a key's numbers and checking a digest against them. Only public values are used,
//! so nothing here needs to run in constant time.

use crate::{HashAlgorithm, Problem, PublicKeyAlgorithm, Signature, Unsupported, Weakness, packet::Reader, policy};
use aws_lc_rs::{
    digest::Digest,
    rsa::PublicKeyComponents,
    signature::{self as lc, EcdsaCurve, EcdsaSignatureFormat, EcdsaVerificationAlgorithm, RsaParameters, UnparsedPublicKey},
};
use crypto_bigint::BoxedUint;
use dsa::{Components, VerifyingKey, signature::hazmat::PrehashVerifier};

const NIST_P256: &[u8] = &[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07];
const NIST_P384: &[u8] = &[0x2b, 0x81, 0x04, 0x00, 0x22];
const NIST_P521: &[u8] = &[0x2b, 0x81, 0x04, 0x00, 0x23];
const ED25519: &[u8] = &[0x2b, 0x06, 0x01, 0x04, 0x01, 0xda, 0x47, 0x0f, 0x01];

#[derive(Clone)]
pub enum Public {
    Rsa {
        n: Vec<u8>,
        e: Vec<u8>,
    },
    Dsa {
        p: Vec<u8>,
        q: Vec<u8>,
        g: Vec<u8>,
        y: Vec<u8>,
    },
    Ecdsa {
        curve: EcdsaCurve,
        point: Vec<u8>,
    },
    EdDsa(Vec<u8>),
    Ed25519(Vec<u8>),
    /// Cannot sign here. Kept because the key still has a fingerprint.
    Other(Problem),
}

fn bit_length(value: &[u8]) -> u64 {
    value.first().map_or(0, |first| value.len() as u64 * 8 - u64::from(first.leading_zeros()))
}

/// `value` with zeros in front up to `length`, as fixed-width formats want it.
fn padded(value: &[u8], length: usize) -> Result<Vec<u8>, Problem> {
    let zeros = length.checked_sub(value.len()).ok_or(Problem::Wrong)?;
    let mut out = vec![0; zeros];
    out.extend_from_slice(value);
    Ok(out)
}

impl Public {
    /// `material` is what follows the algorithm number in a key packet.
    pub fn parse(algorithm: PublicKeyAlgorithm, material: &[u8]) -> Option<Self> {
        let mut r = Reader(material);
        let number = |r: &mut Reader| r.mpi().map(<[u8]>::to_vec);
        Some(match algorithm {
            PublicKeyAlgorithm::Rsa => Self::Rsa { n: number(&mut r)?, e: number(&mut r)? },
            PublicKeyAlgorithm::Dsa => Self::Dsa { p: number(&mut r)?, q: number(&mut r)?, g: number(&mut r)?, y: number(&mut r)? },
            PublicKeyAlgorithm::Ecdsa | PublicKeyAlgorithm::EdDsa => {
                let length = r.u8()?;
                let oid = r.take(length.into())?;
                let point = number(&mut r)?;
                match (algorithm, oid) {
                    (PublicKeyAlgorithm::Ecdsa, NIST_P256) => Self::Ecdsa { curve: EcdsaCurve::P256, point },
                    (PublicKeyAlgorithm::Ecdsa, NIST_P384) => Self::Ecdsa { curve: EcdsaCurve::P384, point },
                    (PublicKeyAlgorithm::Ecdsa, NIST_P521) => Self::Ecdsa { curve: EcdsaCurve::P521, point },
                    // The point is marked with 0x40 as being in its native form.
                    (PublicKeyAlgorithm::EdDsa, ED25519) => Self::EdDsa(point.strip_prefix(&[0x40])?.to_vec()),
                    _ => Self::Other(Problem::Unsupported(Unsupported::Curve)),
                }
            }
            PublicKeyAlgorithm::Ed25519 => Self::Ed25519(r.take(32)?.to_vec()),
            PublicKeyAlgorithm::Other(_) => Self::Other(Problem::Unsupported(Unsupported::PublicKey(algorithm))),
        })
    }

    pub fn bits(&self) -> u64 {
        match self {
            Self::Rsa { n, .. } => bit_length(n),
            Self::Dsa { p, .. } => bit_length(p),
            Self::Ecdsa { curve: EcdsaCurve::P256, .. } => 256,
            Self::Ecdsa { curve: EcdsaCurve::P384, .. } => 384,
            Self::Ecdsa { .. } => 521,
            Self::EdDsa(_) | Self::Ed25519(_) => 256,
            Self::Other(_) => 0,
        }
    }

    /// `digest` is the hash `signature` is about.
    pub fn verify(&self, signature: &Signature, digest: &Digest) -> Result<(), Problem> {
        let mut r = Reader(&signature.value);
        let mut number = || r.mpi().ok_or(Problem::Wrong);
        let ok = |good: bool| if good { Ok(()) } else { Err(Problem::Wrong) };
        match (self, signature.public_key_algorithm()) {
            (Self::Rsa { n, e }, PublicKeyAlgorithm::Rsa) => {
                let bits = bit_length(n);
                policy::key_size(bits, policy::RSA_BITS)?;
                let value = padded(number()?, n.len())?;
                let parameters = rsa_parameters(signature.hash_algorithm(), bits)?;
                let key = PublicKeyComponents { n, e }.to_parsed_public_key(parameters).map_err(|_| Problem::Wrong)?;
                ok(key.verify_digest_sig(digest, &value).is_ok())
            }
            (Self::Dsa { p, q, g, y }, PublicKeyAlgorithm::Dsa) => {
                policy::key_size(bit_length(p), policy::DSA_BITS)?;
                dsa([p, q, g, y, number()?, number()?], digest.as_ref())
            }
            (Self::Ecdsa { curve, point }, PublicKeyAlgorithm::Ecdsa) => {
                let width = self.bits().div_ceil(8) as usize;
                let mut value = padded(number()?, width)?;
                value.extend(padded(number()?, width)?);
                let verifier = EcdsaVerificationAlgorithm::get(*curve, digest.algorithm(), EcdsaSignatureFormat::Fixed)
                    .ok_or(Problem::Unsupported(Unsupported::Hash(signature.hash_algorithm())))?;
                ok(UnparsedPublicKey::new(verifier, point).verify_digest(digest, &value).is_ok())
            }
            // Ed25519 signs the digest as if it were the message.
            (Self::EdDsa(point), PublicKeyAlgorithm::EdDsa) => {
                let mut value = padded(number()?, 32)?;
                value.extend(padded(number()?, 32)?);
                ok(UnparsedPublicKey::new(&lc::ED25519, point).verify(digest.as_ref(), &value).is_ok())
            }
            (Self::Ed25519(point), PublicKeyAlgorithm::Ed25519) => {
                ok(UnparsedPublicKey::new(&lc::ED25519, point).verify(digest.as_ref(), &signature.value).is_ok())
            }
            (Self::Other(problem), _) => Err(*problem),
            // The signature names an algorithm the key is not for.
            _ => Err(Problem::Wrong),
        }
    }
}

/// The library offers no SHA-224, and no SHA-384 for keys below 2048 bits.
fn rsa_parameters(hash: HashAlgorithm, bits: u64) -> Result<&'static RsaParameters, Problem> {
    use HashAlgorithm::{Sha1, Sha256, Sha384, Sha512};
    Ok(match (hash, bits < 2048) {
        (Sha1, true) => &lc::RSA_PKCS1_1024_8192_SHA1_FOR_LEGACY_USE_ONLY,
        (Sha1, false) => &lc::RSA_PKCS1_2048_8192_SHA1_FOR_LEGACY_USE_ONLY,
        (Sha256, true) => &lc::RSA_PKCS1_1024_8192_SHA256_FOR_LEGACY_USE_ONLY,
        (Sha256, false) => &lc::RSA_PKCS1_2048_8192_SHA256,
        (Sha384, false) => &lc::RSA_PKCS1_2048_8192_SHA384,
        (Sha512, true) => &lc::RSA_PKCS1_1024_8192_SHA512_FOR_LEGACY_USE_ONLY,
        (Sha512, false) => &lc::RSA_PKCS1_2048_8192_SHA512,
        _ => return Err(Problem::Unsupported(Unsupported::Hash(hash))),
    })
}

/// DSA verification (FIPS 186-4, 4.7), which aws-lc-rs does not offer, so it comes from RustCrypto. That takes the
/// sizes of the standard only: 1024/160, 2048/224, 2048/256 and 3072/256.
fn dsa(numbers: [&[u8]; 6], digest: &[u8]) -> Result<(), Problem> {
    let [p, q, g, y, r, s] = numbers.map(BoxedUint::from_be_slice_vartime);
    let bits = q.bit_width_vartime();
    if !matches!(bits, 160 | 224 | 256) {
        return Err(Problem::Unsupported(Unsupported::KeySize(bits.into())));
    }
    // Only the hash's leftmost bits count, and there must be enough of them.
    let z = digest.get(..bits as usize / 8).ok_or(Problem::Weak(Weakness::KeySize(digest.len() as u64 * 8)))?;
    let size = u64::from(p.bit_width_vartime());
    let components = Components::from_components(p, q, g).map_err(|_| Problem::Unsupported(Unsupported::KeySize(size)))?;
    let key = VerifyingKey::from_components(components, y).map_err(|_| Problem::Wrong)?;
    let signature = dsa::Signature::from_components(r, s).ok_or(Problem::Wrong)?;
    key.verify_prehash(z, &signature).map_err(|_| Problem::Wrong)
}
