//! Signatures and keys come from the network. Each input is tried as both, against a real counterpart, so that the
//! checks behind the parsers are reached too.
#![no_main]

use guardian_pgp::{Key, Signature, Verifier};
use libfuzzer_sys::fuzz_target;
use std::sync::LazyLock;

macro_rules! fixtures {
    ($kind:literal) => {
        [
            include_bytes!(concat!("../../crates/guardian-pgp/tests/fixtures/rsa2048.", $kind, ".asc")).as_slice(),
            include_bytes!(concat!("../../crates/guardian-pgp/tests/fixtures/dsa1024.", $kind, ".asc")),
            include_bytes!(concat!("../../crates/guardian-pgp/tests/fixtures/dsa2048.", $kind, ".asc")),
            include_bytes!(concat!("../../crates/guardian-pgp/tests/fixtures/ed25519.", $kind, ".asc")),
            include_bytes!(concat!("../../crates/guardian-pgp/tests/fixtures/nistp256.", $kind, ".asc")),
            include_bytes!(concat!("../../crates/guardian-pgp/tests/fixtures/subkey.", $kind, ".asc")),
        ]
    };
}

static KEYS: LazyLock<Vec<Key>> = LazyLock::new(|| fixtures!("key").into_iter().flat_map(Key::parse).collect());
static SIGNATURES: LazyLock<Vec<Signature>> =
    LazyLock::new(|| fixtures!("sig").into_iter().flat_map(|s| Signature::parse(s).expect("a fixture")).collect());

fn check(signature: &Signature, keys: &[Key]) {
    for key in keys {
        key.matches(signature);
        key.bits(signature);
        key.old(signature);
    }
    if let Ok(mut verifier) = Verifier::new(signature) {
        verifier.update(b"guardian fixture\nsecond line\n");
        let _ = verifier.finish(keys);
    }
}

fuzz_target!(|input: &[u8]| {
    if let Ok(signatures) = Signature::parse(input) {
        signatures.iter().for_each(|signature| check(signature, &KEYS));
    }
    let keys = Key::parse(input);
    if !keys.is_empty() {
        SIGNATURES.iter().for_each(|signature| check(signature, &keys));
    }
});
