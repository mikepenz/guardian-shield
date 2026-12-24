//! Checking a signature while the file streams by.

use crate::{Fingerprint, Key, Problem, PublicKeyAlgorithm, Signature, Unsupported, key, policy};
use aws_lc_rs::digest::Context;
use std::time::{SystemTime, UNIX_EPOCH};

/// The hash of one file for one signature. A file with several signatures needs one of these for each.
pub struct Verifier {
    signature: Signature,
    context: Context,
}

/// Which problem tells the most when several keys were tried.
fn weight(problem: &Problem) -> u8 {
    match problem {
        Problem::NoKey => 0,
        Problem::Wrong => 1,
        Problem::Unsupported(_) => 2,
        Problem::Weak(_) => 3,
        Problem::Expired => 4,
        Problem::Revoked => 5,
    }
}

impl Verifier {
    /// Fails for what can be refused before reading the file.
    pub fn new(signature: &Signature) -> Result<Self, Problem> {
        // 0x00 is a signature over binary data.
        if signature.kind != 0 {
            return Err(Problem::Unsupported(Unsupported::SignatureType(signature.kind)));
        }
        if let Some(kind) = signature.unknown_critical {
            return Err(Problem::Unsupported(Unsupported::Subpacket(kind)));
        }
        if let algorithm @ PublicKeyAlgorithm::Other(_) = signature.public_key_algorithm() {
            return Err(Problem::Unsupported(Unsupported::PublicKey(algorithm)));
        }
        if signature.created().is_none() {
            return Err(Problem::Wrong);
        }
        let context = Context::new(policy::hash(signature.hash_algorithm())?);
        Ok(Self { signature: signature.clone(), context })
    }

    pub fn update(&mut self, data: &[u8]) {
        self.context.update(data);
    }

    /// The fingerprint of the primary key that signed the file, directly or through a subkey.
    pub fn finish(mut self, keys: &[Key]) -> Result<Fingerprint, Problem> {
        let signature = &self.signature;
        self.context.update(&signature.trailer);
        let digest = self.context.finish();
        if digest.as_ref()[..2] != signature.left {
            return Err(Problem::Wrong);
        }
        let made = signature.created().ok_or(Problem::Wrong)?;
        let mut problem = Problem::NoKey;
        // Combined first: a copy without the signing subkey can still say the key is revoked.
        for key in key::merge(keys.iter().cloned()).iter().filter(|k| k.matches(signature)) {
            for outcome in key.check(signature, &digest) {
                match outcome {
                    Ok(()) => {
                        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
                        if signature.expires.is_some_and(|seconds| now > u64::from(made) + u64::from(seconds)) {
                            return Err(Problem::Expired);
                        }
                        return Ok(key.fingerprint());
                    }
                    Err(other) if weight(&other) > weight(&problem) => problem = other,
                    Err(_) => {}
                }
            }
        }
        Err(problem)
    }
}
