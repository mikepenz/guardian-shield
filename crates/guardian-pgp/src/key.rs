//! Public keys as key servers return them, and which of their parts may sign.

use crate::{Fingerprint, Problem, Signature, Weakness, packet, packet::Reader, policy, public::Public};
use aws_lc_rs::digest::{self, Context, Digest};

/// Popular keys collect many certifications by others, but not this many.
const MAX_FILE: usize = 4 * 1024 * 1024;
const MAX_PACKETS: usize = 20_000;
const MAX_KEYS: usize = 16;
const MAX_SUBKEYS: usize = 64;
const MAX_KEY_BODY: usize = 8 * 1024;
const MAX_USER_ID: usize = 8 * 1024;
/// Public key operations for one `parse`. A key that needs more is dropped whole, as a revocation could be among the
/// signatures left unchecked.
const MAX_CHECKS: u32 = 256;

const CERTIFICATIONS: std::ops::RangeInclusive<u8> = 0x10..=0x13;
const SUBKEY_BINDING: u8 = 0x18;
const BACK_SIGNATURE: u8 = 0x19;
const DIRECT: u8 = 0x1f;
const KEY_REVOCATION: u8 = 0x20;
const SUBKEY_REVOCATION: u8 = 0x28;
const MAY_SIGN: u8 = 0x02;

#[derive(Clone)]
struct Part {
    fingerprint: Fingerprint,
    created: u32,
    public: Public,
}

/// What the newest good signature of the primary key says about a part.
#[derive(Clone, Copy)]
struct Validity {
    made: u32,
    until: Option<u64>,
    /// For subkeys: allowed to sign, and the subkey agreed to belong to this key.
    signs: bool,
}

#[derive(Clone)]
struct Subkey {
    part: Part,
    revoked: bool,
    binding: Option<Validity>,
}

/// A primary key with its subkeys, after its own signatures were checked.
#[derive(Clone)]
pub struct Key {
    primary: Part,
    revoked: bool,
    /// From the key's signature on itself. Missing when a server removed the user ids.
    own: Option<Validity>,
    subkeys: Vec<Subkey>,
}

/// The packets of one key, not yet checked.
struct Block<'a> {
    primary: &'a [u8],
    /// What signatures are about, each with those that follow it.
    groups: Vec<(Owner<'a>, Vec<Signature>)>,
}

#[derive(Clone, Copy)]
enum Owner<'a> {
    Primary,
    User(&'a [u8]),
    Subkey(&'a [u8]),
    Ignored,
}

/// A key as it is hashed for fingerprints and signatures.
fn framed(body: &[u8]) -> Vec<u8> {
    let mut out = vec![0x99];
    // At most MAX_KEY_BODY, so it fits.
    out.extend((body.len() as u16).to_be_bytes());
    out.extend_from_slice(body);
    out
}

impl Part {
    /// Only version 4. `None` for anything else.
    fn parse(body: &[u8]) -> Option<Self> {
        if body.len() > MAX_KEY_BODY {
            return None;
        }
        let mut r = Reader(body);
        if r.u8()? != 4 {
            return None;
        }
        let created = r.u32()?;
        let public = Public::parse(r.u8()?.into(), r.0)?;
        let fingerprint = digest::digest(&digest::SHA1_FOR_LEGACY_USE_ONLY, &framed(body));
        Some(Self { fingerprint: Fingerprint(fingerprint.as_ref().try_into().ok()?), created, public })
    }
}

enum Check {
    Good,
    Bad,
    /// Its hash cannot be computed or checked here.
    Unknown,
}

struct Budget(u32);

impl Budget {
    /// `None` when the budget is used up.
    fn check(&mut self, signer: &Part, signature: &Signature, signed: &[&[u8]]) -> Option<Check> {
        let Ok(algorithm) = policy::hash(signature.hash_algorithm()) else { return Some(Check::Unknown) };
        let mut context = Context::new(algorithm);
        signed.iter().chain([&signature.trailer.as_slice()]).for_each(|data| context.update(data));
        let digest: Digest = context.finish();
        if digest.as_ref()[..2] != signature.left {
            return Some(Check::Bad);
        }
        self.0 = self.0.checked_sub(1)?;
        Some(match signer.public.verify(signature, &digest) {
            Ok(()) => Check::Good,
            Err(Problem::Unsupported(_)) => Check::Unknown,
            Err(_) => Check::Bad,
        })
    }

    /// The newest of `signatures` that `primary` really made.
    fn newest<'a>(
        &mut self,
        primary: &Part,
        signatures: impl Iterator<Item = &'a Signature>,
        signed: &[&[u8]],
    ) -> Option<Option<&'a Signature>> {
        let mut own: Vec<_> = signatures
            .filter(|s| s.created().is_some() && s.unknown_critical.is_none() && s.names(&primary.fingerprint) != Some(false))
            .collect();
        own.sort_by_key(|s| std::cmp::Reverse(s.created()));
        for signature in own {
            if matches!(self.check(primary, signature, signed)?, Check::Good) {
                return Some(Some(signature));
            }
        }
        Some(None)
    }

    /// A revocation that cannot be checked counts: better to refuse.
    fn revoked(&mut self, primary: &Part, signatures: &[Signature], kind: u8, signed: &[&[u8]]) -> Option<bool> {
        for signature in signatures.iter().filter(|s| s.kind == kind && s.names(&primary.fingerprint) != Some(false)) {
            if !matches!(self.check(primary, signature, signed)?, Check::Bad) {
                return Some(true);
            }
        }
        Some(false)
    }
}

fn validity(part: &Part, signature: &Signature, signs: bool) -> Option<Validity> {
    let made = signature.created()?;
    let key_end = signature.key_expires.map(|seconds| u64::from(part.created) + u64::from(seconds));
    let signature_end = signature.expires.map(|seconds| u64::from(made) + u64::from(seconds));
    Some(Validity { made, until: key_end.into_iter().chain(signature_end).min(), signs })
}

fn newer(a: Option<Validity>, b: Option<Validity>) -> Option<Validity> {
    a.into_iter().chain(b).max_by_key(|v| (v.made, v.signs))
}

impl Block<'_> {
    fn check(self, budget: &mut Budget) -> Option<Key> {
        let primary = Part::parse(self.primary)?;
        let framed_primary = framed(self.primary);
        let mut key = Key { primary: primary.clone(), revoked: false, own: None, subkeys: Vec::new() };
        for (owner, signatures) in &self.groups {
            match *owner {
                Owner::Primary => {
                    key.revoked |= budget.revoked(&primary, signatures, KEY_REVOCATION, &[&framed_primary])?;
                    let direct = budget.newest(&primary, signatures.iter().filter(|s| s.kind == DIRECT), &[&framed_primary])?;
                    key.own = newer(key.own, direct.and_then(|s| validity(&primary, s, false)));
                }
                Owner::User(id) if id.len() <= MAX_USER_ID => {
                    // Version 3 signatures hash a user id without a header in front.
                    let mut header = vec![0xb4];
                    header.extend((id.len() as u32).to_be_bytes());
                    for (version, header) in [(4, header.as_slice()), (3, &[])] {
                        let certifications = signatures.iter().filter(|s| s.version == version && CERTIFICATIONS.contains(&s.kind));
                        let newest = budget.newest(&primary, certifications, &[&framed_primary, header, id])?;
                        key.own = newer(key.own, newest.and_then(|s| validity(&primary, s, false)));
                    }
                }
                Owner::Subkey(body) => {
                    let Some(part) = Part::parse(body) else { continue };
                    if key.subkeys.len() >= MAX_SUBKEYS {
                        return None;
                    }
                    let framed_subkey = framed(body);
                    let signed: [&[u8]; 2] = [&framed_primary, &framed_subkey];
                    let revoked = budget.revoked(&primary, signatures, SUBKEY_REVOCATION, &signed)?;
                    let binding = budget.newest(&primary, signatures.iter().filter(|s| s.kind == SUBKEY_BINDING), &signed)?;
                    let binding = match binding {
                        Some(binding) => {
                            // Without the subkey's own signature, anyone could claim someone else's subkey.
                            let back = binding.embedded.as_deref().and_then(|b| Signature::from_body(b).ok());
                            let signs = binding.flags.is_none_or(|f| f & MAY_SIGN != 0)
                                && match back.filter(|b| b.kind == BACK_SIGNATURE && b.unknown_critical.is_none()) {
                                    Some(back) => matches!(budget.check(&part, &back, &signed)?, Check::Good),
                                    None => false,
                                };
                            validity(&part, binding, signs)
                        }
                        None => None,
                    };
                    key.add(Subkey { part, revoked, binding });
                }
                Owner::User(_) | Owner::Ignored => {}
            }
        }
        Some(key)
    }
}

/// `None` if the packets make no sense or hold a secret key.
fn blocks(data: &[u8]) -> Option<Vec<Block<'_>>> {
    let mut r = Reader(data);
    let mut blocks: Vec<Block> = Vec::new();
    let mut packets = 0;
    while !r.is_empty() {
        let (tag, body) = r.packet()?;
        packets += 1;
        if packets > MAX_PACKETS || matches!(tag, 5 | 7) {
            return None;
        }
        let owner = match tag {
            6 if blocks.len() < MAX_KEYS => {
                blocks.push(Block { primary: body, groups: vec![(Owner::Primary, Vec::new())] });
                continue;
            }
            6 => return None,
            13 => Owner::User(body),
            14 => Owner::Subkey(body),
            17 => Owner::Ignored,
            2 => {
                let group = blocks.last_mut().and_then(|b| b.groups.last_mut());
                if let (Some((_, signatures)), Ok(signature)) = (group, Signature::from_body(body)) {
                    signatures.push(signature);
                }
                continue;
            }
            // Marker and trust packets.
            _ => continue,
        };
        blocks.last_mut()?.groups.push((owner, Vec::new()));
    }
    Some(blocks)
}

/// One key per primary fingerprint, knowing everything any copy knows.
pub(crate) fn merge(keys: impl IntoIterator<Item = Key>) -> Vec<Key> {
    let mut merged: Vec<Key> = Vec::new();
    for key in keys {
        match merged.iter_mut().find(|k| k.primary.fingerprint == key.primary.fingerprint) {
            Some(known) => known.absorb(key),
            None => merged.push(key),
        }
    }
    merged
}

impl Key {
    /// The public keys in an armored or binary key file. Empty if there are none that can be used.
    ///
    /// Servers differ in what they keep. One that removes user ids also removes when the key expires, so hand all copies
    /// of a key to [`crate::Verifier::finish`] together: it combines them.
    pub fn parse(input: &[u8]) -> Vec<Self> {
        if input.len() > MAX_FILE {
            return Vec::new();
        }
        let Some(data) = packet::binary(input, "PUBLIC KEY BLOCK") else { return Vec::new() };
        let mut budget = Budget(MAX_CHECKS);
        merge(blocks(&data).unwrap_or_default().into_iter().filter_map(|block| block.check(&mut budget)))
    }

    /// The primary key's fingerprint.
    pub fn fingerprint(&self) -> Fingerprint {
        self.primary.fingerprint
    }

    /// Whether `signature` names this key or one of its subkeys. Says nothing about whether it may sign.
    pub fn matches(&self, signature: &Signature) -> bool {
        self.signers(signature).next().is_some()
    }

    /// The size in bits of the key or subkey `signature` names.
    pub fn bits(&self, signature: &Signature) -> Option<u64> {
        self.signers(signature).next().map(|(part, _)| part.public.bits())
    }

    /// What makes a signature by this key old-fashioned, if anything. `policy.rs` says what counts as that. It says
    /// nothing about whether the signature is right.
    pub fn old(&self, signature: &Signature) -> Option<Weakness> {
        let (signer, _) = self.signers(signature).next()?;
        policy::old(signature.hash_algorithm(), [&self.primary.public, &signer.public])
    }

    fn signers<'a>(&'a self, signature: &'a Signature) -> impl Iterator<Item = (&'a Part, Option<&'a Subkey>)> {
        let subkeys = self.subkeys.iter().map(|s| (&s.part, Some(s)));
        std::iter::once((&self.primary, None)).chain(subkeys).filter(|(part, _)| signature.names(&part.fingerprint) == Some(true))
    }

    /// Whether `signature`, whose hash is `digest`, was validly made by each part it names.
    pub(crate) fn check<'a>(&'a self, signature: &'a Signature, digest: &'a Digest) -> impl Iterator<Item = Result<(), Problem>> + 'a {
        self.signers(signature).map(move |(part, subkey)| self.judge(part, subkey, signature, digest))
    }

    fn judge(&self, part: &Part, subkey: Option<&Subkey>, signature: &Signature, digest: &Digest) -> Result<(), Problem> {
        let binding = subkey.map(|s| s.binding.filter(|b| b.signs).ok_or(Problem::NoKey)).transpose()?;
        part.public.verify(signature, digest)?;
        if self.revoked || subkey.is_some_and(|s| s.revoked) {
            return Err(Problem::Revoked);
        }
        let at = signature.created().ok_or(Problem::Wrong)?;
        let inside = |created: u32, validity: Option<Validity>| {
            at >= created && validity.and_then(|v| v.until).is_none_or(|end| u64::from(at) < end)
        };
        if inside(self.primary.created, self.own) && subkey.is_none_or(|s| inside(s.part.created, binding)) {
            Ok(())
        } else {
            Err(Problem::Expired)
        }
    }

    fn absorb(&mut self, other: Self) {
        self.revoked |= other.revoked;
        self.own = newer(self.own, other.own);
        other.subkeys.into_iter().for_each(|subkey| self.add(subkey));
    }

    /// A subkey listed twice is one subkey, revoked if either says so.
    fn add(&mut self, subkey: Subkey) {
        match self.subkeys.iter_mut().find(|s| s.part.fingerprint == subkey.part.fingerprint) {
            Some(known) => {
                known.revoked |= subkey.revoked;
                known.binding = newer(known.binding, subkey.binding);
            }
            None => self.subkeys.push(subkey),
        }
    }
}
