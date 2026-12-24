//! Signature packets.

use crate::{Fingerprint, HashAlgorithm, KeyId, Problem, PublicKeyAlgorithm, Unsupported, packet, packet::Reader};

/// A detached signature file holds one packet per signer, a few hundred bytes each.
const MAX_FILE: usize = 64 * 1024;
const MAX_SIGNATURES: usize = 8;
/// Subpackets that change nothing here, so marking them critical is fine.
const HARMLESS: &[u8] = &[4, 7, 11, 12, 16, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 34, 39];

#[derive(Clone, Debug)]
pub struct Signature {
    pub(crate) kind: u8,
    pub(crate) version: u8,
    algorithm: PublicKeyAlgorithm,
    hash: HashAlgorithm,
    created: Option<u32>,
    /// Seconds after `created`.
    pub(crate) expires: Option<u32>,
    /// Seconds after the signed key was created. Only in signatures on keys.
    pub(crate) key_expires: Option<u32>,
    pub(crate) flags: Option<u8>,
    /// The body of another signature inside this one.
    pub(crate) embedded: Option<Vec<u8>>,
    pub(crate) unknown_critical: Option<u8>,
    issuer_fingerprint: Option<Fingerprint>,
    issuer: Option<KeyId>,
    /// What is hashed after the signed data.
    pub(crate) trailer: Vec<u8>,
    /// The first two bytes of the hash.
    pub(crate) left: [u8; 2],
    pub(crate) value: Vec<u8>,
}

fn nonzero(data: &[u8]) -> Option<Option<u32>> {
    Some(Some(u32::from_be_bytes(data.try_into().ok()?)).filter(|v| *v != 0))
}

impl Signature {
    /// All signatures of a detached signature file, armored or binary.
    pub fn parse(asc: &[u8]) -> Result<Vec<Self>, Problem> {
        if asc.len() > MAX_FILE {
            return Err(Problem::Wrong);
        }
        let data = packet::binary(asc, "SIGNATURE").ok_or(Problem::Wrong)?;
        let mut r = Reader(&data);
        let (mut all, mut unknown) = (Vec::new(), Problem::Wrong);
        while !r.is_empty() {
            match r.packet().ok_or(Problem::Wrong)? {
                (2, body) => match Self::from_body(body) {
                    Ok(signature) => all.push(signature),
                    // Another signer's newer format must not hide a signature that can be checked.
                    Err(problem @ Problem::Unsupported(_)) => unknown = problem,
                    Err(problem) => return Err(problem),
                },
                // Marker packets mean nothing.
                (10, _) => {}
                _ => return Err(Problem::Wrong),
            }
            if all.len() > MAX_SIGNATURES {
                return Err(Problem::Wrong);
            }
        }
        if all.is_empty() { Err(unknown) } else { Ok(all) }
    }

    pub(crate) fn from_body(body: &[u8]) -> Result<Self, Problem> {
        let version = *body.first().ok_or(Problem::Wrong)?;
        match version {
            3 | 4 => Self::read(version, body).ok_or(Problem::Wrong),
            _ => Err(Problem::Unsupported(Unsupported::Version(version))),
        }
    }

    fn read(version: u8, body: &[u8]) -> Option<Self> {
        let mut r = Reader(body.get(1..)?);
        let mut s = Self {
            kind: 0,
            version,
            algorithm: PublicKeyAlgorithm::Other(0),
            hash: HashAlgorithm::Other(0),
            created: None,
            expires: None,
            key_expires: None,
            flags: None,
            embedded: None,
            unknown_critical: None,
            issuer_fingerprint: None,
            issuer: None,
            trailer: Vec::new(),
            left: [0; 2],
            value: Vec::new(),
        };
        if version == 3 {
            // The length of the two hashed fields, always 5.
            if r.u8()? != 5 {
                return None;
            }
            s.trailer = r.take(5)?.to_vec();
            s.kind = s.trailer[0];
            s.created = Some(u32::from_be_bytes(s.trailer[1..].try_into().ok()?));
            s.issuer = Some(KeyId(r.array()?));
            s.algorithm = r.u8()?.into();
            s.hash = r.u8()?.into();
        } else {
            s.kind = r.u8()?;
            s.algorithm = r.u8()?.into();
            s.hash = r.u8()?.into();
            let length = r.u16()?;
            let hashed = r.take(length.into())?;
            // Version, type, both algorithms, the length and the hashed subpackets, then how long that was.
            let end = 6 + usize::from(length);
            s.trailer = body.get(..end)?.to_vec();
            s.trailer.extend([4, 0xff]);
            s.trailer.extend(u32::try_from(end).ok()?.to_be_bytes());
            s.subpackets(hashed, true)?;
            let length = r.u16()?;
            s.subpackets(r.take(length.into())?, false)?;
        }
        s.left = r.array()?;
        s.value = r.0.to_vec();
        Some(s)
    }

    /// Only hashed subpackets are signed. From the others, only what proves itself or merely helps to find the key is used.
    fn subpackets(&mut self, area: &[u8], hashed: bool) -> Option<()> {
        let mut r = Reader(area);
        while !r.is_empty() {
            let (&tag, data) = r.subpacket()?.split_first()?;
            match tag & 0x7f {
                2 if hashed => self.created = Some(u32::from_be_bytes(data.try_into().ok()?)),
                3 if hashed => self.expires = nonzero(data)?,
                9 if hashed => self.key_expires = nonzero(data)?,
                27 if hashed => self.flags = Some(data.first().copied().unwrap_or(0)),
                16 if hashed || self.issuer.is_none() => self.issuer = Some(KeyId(data.try_into().ok()?)),
                32 if hashed || self.embedded.is_none() => self.embedded = Some(data.to_vec()),
                // Fingerprints of other key versions are longer and of no use here.
                33 if hashed || self.issuer_fingerprint.is_none() => {
                    if let Some((4, fingerprint)) = data.split_first() {
                        self.issuer_fingerprint = Some(Fingerprint(fingerprint.try_into().ok()?));
                    }
                }
                kind if hashed && tag & 0x80 != 0 && !HARMLESS.contains(&kind) => self.unknown_critical = Some(kind),
                _ => {}
            }
        }
        Some(())
    }

    /// Whether this signature says it was made by the key with this fingerprint. `None` if it names no key.
    pub(crate) fn names(&self, fingerprint: &Fingerprint) -> Option<bool> {
        match (&self.issuer_fingerprint, &self.issuer) {
            (Some(f), _) => Some(f == fingerprint),
            (None, Some(id)) => Some(*id == fingerprint.key_id()),
            (None, None) => None,
        }
    }

    /// The signing key or subkey, if the signature says.
    pub fn issuer_fingerprint(&self) -> Option<Fingerprint> {
        self.issuer_fingerprint
    }

    pub fn key_id(&self) -> Option<KeyId> {
        self.issuer.or_else(|| self.issuer_fingerprint.map(|f| f.key_id()))
    }

    pub fn hash_algorithm(&self) -> HashAlgorithm {
        self.hash
    }

    pub fn public_key_algorithm(&self) -> PublicKeyAlgorithm {
        self.algorithm
    }

    /// Seconds since 1970, as the signer's clock had it.
    pub fn created(&self) -> Option<u32> {
        self.created
    }
}
