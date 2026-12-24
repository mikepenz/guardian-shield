//! Cases no well-behaved tool writes, put together packet by packet.

use aws_lc_rs::{
    digest,
    signature::{Ed25519KeyPair, KeyPair},
};
use guardian_pgp::{Key, Problem, Signature, Unsupported, Verifier};

const MADE: u32 = 1_700_000_000;
const DATA: &[u8] = b"data";

struct Signer {
    pair: Ed25519KeyPair,
    body: Vec<u8>,
}

fn mpi(value: &[u8]) -> Vec<u8> {
    let value = &value[value.iter().take_while(|b| **b == 0).count()..];
    let bits = value.first().map_or(0, |f| value.len() * 8 - f.leading_zeros() as usize);
    [&(bits as u16).to_be_bytes()[..], value].concat()
}

fn packet(tag: u8, body: &[u8]) -> Vec<u8> {
    [&[0xc0 | tag, 0xff][..], &(body.len() as u32).to_be_bytes(), body].concat()
}

fn sub(kind: u8, data: &[u8]) -> Vec<u8> {
    [&[data.len() as u8 + 1, kind][..], data].concat()
}

fn created(at: u32) -> Vec<u8> {
    sub(2, &at.to_be_bytes())
}

/// A key as it is hashed.
fn framed(signer: &Signer) -> Vec<u8> {
    [&[0x99][..], &(signer.body.len() as u16).to_be_bytes(), &signer.body].concat()
}

impl Signer {
    fn new() -> Self {
        let pair = Ed25519KeyPair::generate().unwrap();
        let point = [&[0x40][..], pair.public_key().as_ref()].concat();
        let oid = [9, 0x2b, 0x06, 0x01, 0x04, 0x01, 0xda, 0x47, 0x0f, 0x01];
        let body = [&[4][..], &(MADE - 1000).to_be_bytes(), &[22], &oid, &mpi(&point)].concat();
        Self { pair, body }
    }

    fn fingerprint(&self) -> String {
        let hash = digest::digest(&digest::SHA1_FOR_LEGACY_USE_ONLY, &framed(self));
        hash.as_ref().iter().map(|b| format!("{b:02X}")).collect()
    }

    fn value(&self, hashed_data: &[u8]) -> (Vec<u8>, Vec<u8>) {
        let hash = digest::digest(&digest::SHA256, hashed_data);
        let signature = self.pair.sign(hash.as_ref());
        let (r, s) = signature.as_ref().split_at(32);
        (hash.as_ref()[..2].to_vec(), [mpi(r), mpi(s)].concat())
    }

    /// The body of a version 4 signature packet over `data`.
    fn sign(&self, kind: u8, hashed: &[u8], unhashed: &[u8], data: &[u8]) -> Vec<u8> {
        let head = [&[4, kind, 22, 8][..], &(hashed.len() as u16).to_be_bytes(), hashed].concat();
        let all = [data, &head, &[4, 0xff], &(head.len() as u32).to_be_bytes()].concat();
        let (left, value) = self.value(&all);
        [&head[..], &(unhashed.len() as u16).to_be_bytes(), unhashed, &left, &value].concat()
    }

    fn key(&self, rest: &[Vec<u8>]) -> Vec<u8> {
        [packet(6, &self.body), rest.concat()].concat()
    }

    /// A subkey packet with a binding that carries `back` as its embedded signature.
    fn bind(&self, subkey: &Signer, back: Option<Vec<u8>>) -> Vec<u8> {
        let hashed = [created(MADE - 500), sub(27, &[2])].concat();
        let unhashed = back.map_or_else(Vec::new, |b| sub(32, &b));
        let data = [framed(self), framed(subkey)].concat();
        [packet(14, &subkey.body), packet(2, &self.sign(0x18, &hashed, &unhashed, &data))].concat()
    }

    /// What `subkey` signs to say it belongs to `self`.
    fn back(&self, subkey: &Signer) -> Vec<u8> {
        subkey.sign(0x19, &created(MADE - 500), &[], &[framed(self), framed(subkey)].concat())
    }

    fn file(&self, extra: &[u8]) -> Vec<u8> {
        packet(2, &self.sign(0, &[created(MADE), extra.to_vec()].concat(), &sub(16, &self.id()), DATA))
    }

    fn id(&self) -> Vec<u8> {
        digest::digest(&digest::SHA1_FOR_LEGACY_USE_ONLY, &framed(self)).as_ref()[12..].to_vec()
    }
}

fn check(signature: &[u8], key: &[u8]) -> Result<String, Problem> {
    let signature = Signature::parse(signature)?.remove(0);
    let mut verifier = Verifier::new(&signature)?;
    verifier.update(DATA);
    verifier.finish(&Key::parse(key)).map(|f| f.to_string())
}

#[test]
fn nobody_adopts_another_persons_subkey() {
    let (owner, thief, subkey) = (Signer::new(), Signer::new(), Signer::new());
    let file = subkey.file(&[]);
    let honest = owner.key(&[owner.bind(&subkey, Some(owner.back(&subkey)))]);
    assert_eq!(check(&file, &honest), Ok(owner.fingerprint()));
    assert_eq!(check(&file, &thief.key(&[thief.bind(&subkey, None)])), Err(Problem::NoKey));
    // The owner's back signature is about the owner's key, not the thief's.
    assert_eq!(check(&file, &thief.key(&[thief.bind(&subkey, Some(owner.back(&subkey)))])), Err(Problem::NoKey));
    // Signed by the thief instead of the subkey.
    let forged = thief.sign(0x19, &created(MADE - 500), &[], &[framed(&thief), framed(&subkey)].concat());
    assert_eq!(check(&file, &thief.key(&[thief.bind(&subkey, Some(forged))])), Err(Problem::NoKey));
}

#[test]
fn a_binding_by_another_primary_key_is_ignored() {
    let (owner, other, subkey) = (Signer::new(), Signer::new(), Signer::new());
    let binding = other.bind(&subkey, Some(other.back(&subkey)));
    assert_eq!(check(&subkey.file(&[]), &owner.key(&[binding])), Err(Problem::NoKey));
}

#[test]
fn version_3_signature() {
    let signer = Signer::new();
    let hashed = [&[0][..], &MADE.to_be_bytes()].concat();
    let (left, value) = signer.value(&[DATA, &hashed].concat());
    let body = [&[3, 5][..], &hashed, &signer.id(), &[22, 8], &left, &value].concat();
    assert_eq!(check(&packet(2, &body), &signer.key(&[])), Ok(signer.fingerprint()));
}

#[test]
fn critical_subpackets_and_signature_expiry() {
    let signer = Signer::new();
    let key = signer.key(&[]);
    assert_eq!(check(&signer.file(&sub(100, &[1])), &key), Ok(signer.fingerprint()));
    assert_eq!(check(&signer.file(&sub(0x80 | 100, &[1])), &key), Err(Problem::Unsupported(Unsupported::Subpacket(100))));
    assert_eq!(check(&signer.file(&sub(3, &60u32.to_be_bytes())), &key), Err(Problem::Expired));
}

#[test]
fn only_real_revocations_count() {
    let (signer, other) = (Signer::new(), Signer::new());
    let revocation = |by: &Signer| packet(2, &by.sign(0x20, &created(MADE), &[], &framed(&signer)));
    assert_eq!(check(&signer.file(&[]), &signer.key(&[revocation(&signer)])), Err(Problem::Revoked));
    assert_eq!(check(&signer.file(&[]), &signer.key(&[revocation(&other)])), Ok(signer.fingerprint()));
    // One with a hash nobody here can compute is believed.
    let mut unknown = signer.sign(0x20, &created(MADE), &[], &framed(&signer));
    unknown[3] = 99;
    assert_eq!(check(&signer.file(&[]), &signer.key(&[packet(2, &unknown)])), Err(Problem::Revoked));
}

#[test]
fn copies_of_a_key_add_up() {
    let signer = Signer::new();
    let expired = [created(MADE - 500), sub(9, &600u32.to_be_bytes())].concat();
    let data = [framed(&signer), vec![0xb4, 0, 0, 0, 1], b"a".to_vec()].concat();
    let full = signer.key(&[packet(13, b"a"), packet(2, &signer.sign(0x13, &expired, &[], &data))]);
    let bare = signer.key(&[]);
    let signature = Signature::parse(&signer.file(&[])).unwrap().remove(0);
    let finish = |keys: Vec<Key>| {
        let mut verifier = Verifier::new(&signature).unwrap();
        verifier.update(DATA);
        verifier.finish(&keys).map(drop)
    };
    assert_eq!(finish(Key::parse(&bare)), Ok(()));
    assert_eq!(finish(Key::parse(&full)), Err(Problem::Expired));
    assert_eq!(finish([Key::parse(&bare), Key::parse(&full)].concat()), Err(Problem::Expired));
}

/// A key with more signatures to check than are checked is dropped whole, so none of them is skipped unnoticed.
#[test]
fn too_many_signatures_drop_the_key() {
    let signer = Signer::new();
    let mut bad = signer.sign(0x20, &created(MADE), &[], &framed(&signer));
    *bad.last_mut().unwrap() ^= 1;
    let few = signer.key(&vec![packet(2, &bad); 10]);
    let many = signer.key(&vec![packet(2, &bad); 300]);
    assert_eq!(check(&signer.file(&[]), &few), Ok(signer.fingerprint()));
    assert_eq!(check(&signer.file(&[]), &many), Err(Problem::NoKey));
}

/// A copy that lacks the signing subkey must still be able to revoke the key.
#[test]
fn a_revocation_in_any_copy_counts() {
    let (owner, subkey) = (Signer::new(), Signer::new());
    let full = owner.key(&[owner.bind(&subkey, Some(owner.back(&subkey)))]);
    let revoked = owner.key(&[packet(2, &owner.sign(0x20, &created(MADE), &[], &framed(&owner)))]);
    assert_eq!(check(&subkey.file(&[]), &[full, revoked].concat()), Err(Problem::Revoked));
}

/// Ed25519 the way RFC 9580 writes it: algorithm 27, plain bytes instead of integers.
#[test]
fn native_ed25519() {
    let pair = Ed25519KeyPair::generate().unwrap();
    let body = [&[4][..], &(MADE - 1000).to_be_bytes(), &[27], pair.public_key().as_ref()].concat();
    let signer = Signer { pair, body };
    let head = [&[4, 0, 27, 8, 0, 6][..], &created(MADE)].concat();
    let hash = digest::digest(&digest::SHA256, &[DATA, &head, &[4, 0xff], &(head.len() as u32).to_be_bytes()].concat());
    let unhashed = sub(16, &signer.id());
    let signature = signer.pair.sign(hash.as_ref());
    let body = [&head[..], &[0, unhashed.len() as u8], &unhashed, &hash.as_ref()[..2], signature.as_ref()].concat();
    assert_eq!(check(&packet(2, &body), &signer.key(&[])), Ok(signer.fingerprint()));
}

#[test]
fn usable_across_threads() {
    fn shared<T: Send + Sync>() {}
    shared::<(Verifier, Signature, Key)>();
}
