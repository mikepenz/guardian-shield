//! Files made by GnuPG with throwaway keys.

use guardian_pgp::{HashAlgorithm, Key, Problem, Signature, Unsupported, Verifier, Weakness};

fn file(name: &str) -> Vec<u8> {
    std::fs::read(format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

fn keys(name: &str) -> Vec<Key> {
    let keys = Key::parse(&file(&format!("{name}.key.asc")));
    assert_eq!(keys.len(), 1, "{name}");
    keys
}

fn signature(name: &str) -> Signature {
    Signature::parse(&file(&format!("{name}.sig.asc"))).unwrap().remove(0)
}

/// Fed in small pieces, as a download arrives.
fn check(signature: &Signature, keys: &[Key], data: &[u8]) -> Result<String, Problem> {
    let mut verifier = Verifier::new(signature)?;
    data.chunks(3).for_each(|piece| verifier.update(piece));
    verifier.finish(keys).map(|f| f.to_string())
}

fn outcome(signature_name: &str, key_name: &str) -> Result<(), Problem> {
    check(&signature(signature_name), &keys(key_name), &file("data.bin")).map(drop)
}

#[test]
fn every_algorithm() {
    for name in ["rsa2048", "rsa1024", "dsa2048", "dsa1024", "ed25519", "nistp256", "nistp384", "nistp521"] {
        let (signature, keys) = (signature(name), keys(name));
        assert!(keys[0].matches(&signature), "{name}");
        assert_eq!(signature.issuer_fingerprint(), Some(keys[0].fingerprint()), "{name}");
        assert_eq!(signature.key_id(), Some(keys[0].fingerprint().key_id()), "{name}");
        assert_eq!(check(&signature, &keys, &file("data.bin")), Ok(keys[0].fingerprint().to_string()), "{name}");
        assert_eq!(check(&signature, &keys, b"guardian fixture\nsecond lime\n"), Err(Problem::Wrong), "{name}");
    }
}

#[test]
fn binary_files() {
    let signatures = Signature::parse(&file("ed25519.sig.pgp")).unwrap();
    let keys = Key::parse(&file("ed25519.key.pgp"));
    assert!(check(&signatures[0], &keys, &file("data.bin")).is_ok());
}

#[test]
fn two_signers() {
    let signatures = Signature::parse(&file("two.sig.asc")).unwrap();
    assert_eq!(signatures.len(), 2);
    let all = [keys("rsa2048"), keys("ed25519")].concat();
    for signature in &signatures {
        assert!(check(signature, &all, &file("data.bin")).is_ok());
    }
}

#[test]
fn another_key_is_no_key() {
    assert_eq!(outcome("rsa2048", "ed25519"), Err(Problem::NoKey));
    assert_eq!(check(&signature("rsa2048"), &[], &file("data.bin")), Err(Problem::NoKey));
}

#[test]
fn signing_subkey_names_the_primary_key() {
    let (signature, keys) = (signature("subkey"), keys("subkey"));
    assert_ne!(signature.issuer_fingerprint(), Some(keys[0].fingerprint()));
    assert_eq!(check(&signature, &keys, &file("data.bin")), Ok(keys[0].fingerprint().to_string()));
}

#[test]
fn revoked() {
    assert_eq!(outcome("revoked", "revoked"), Err(Problem::Revoked));
    assert_eq!(outcome("revsub", "revsub"), Err(Problem::Revoked));
}

#[test]
fn lifetime() {
    // The key was made in 2019 and ran out in 2021.
    assert_eq!(outcome("inside", "expiry"), Ok(()));
    assert_eq!(outcome("late", "expiry"), Err(Problem::Expired));
    assert_eq!(outcome("early", "expiry"), Err(Problem::Expired));
}

#[test]
fn sha1_only_before_2020() {
    assert_eq!(outcome("sha1old", "expiry"), Ok(()));
    assert!(outcome("dsa1024new", "dsa1024").is_ok());
    assert!(outcome("sha1new", "sha1new").is_ok());
    // Only a signature that is otherwise right is called weak.
    assert_eq!(check(&signature("sha1new"), &keys("sha1new"), b"other"), Err(Problem::Wrong));
    assert_eq!(outcome("sha1new", "ed25519"), Err(Problem::NoKey));
}

/// What is good but no longer strong is named, so that the caller can refuse it.
#[test]
fn old_fashioned_signatures() {
    let old = |signature_name: &str, key_name: &str| keys(key_name)[0].old(&signature(signature_name));
    for name in ["rsa2048", "dsa2048", "ed25519", "nistp256", "nistp384", "nistp521", "subkey"] {
        assert_eq!(old(name, name), None, "{name}");
    }
    assert_eq!(old("rsa1024", "rsa1024"), Some(Weakness::KeySize(1024)));
    // GnuPG signs with SHA-1 for such a DSA key, and the hash is what gets named then.
    for name in ["dsa1024", "sha1new"] {
        assert_eq!(old(name, name), Some(Weakness::Hash(HashAlgorithm::Sha1)), "{name}");
    }
    assert_eq!(old("rsa2048", "ed25519"), None, "not a signature by this key");
}

#[test]
fn text_signatures_are_not_checked() {
    assert_eq!(outcome("text", "ed25519"), Err(Problem::Unsupported(Unsupported::SignatureType(1))));
}

#[test]
fn a_key_listed_twice_is_one_key() {
    let twice = [file("subkey.key.asc"), file("subkey.key.asc")].concat();
    assert_eq!(Key::parse(&twice).len(), 1);
    let two = [file("subkey.key.asc"), file("ed25519.key.asc")].concat();
    assert_eq!(Key::parse(&two).len(), 2);
}
