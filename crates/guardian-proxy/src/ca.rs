//! The certificates that stand for the registries on this Mac. There is no authority that could make more of them: a root
//! signs one certificate for each year ahead, for exactly these servers, and its key is gone before anything is written.
//! So nothing on this Mac, not even root with all of our files, can make a certificate for another site.

use crate::{Error, backup};
use aws_lc_rs::digest::{SHA256, digest};
use rcgen::{
    BasicConstraints, CertificateParams, CidrSubnet, DnType, ExtendedKeyUsagePurpose, GeneralSubtree, IsCa, Issuer, KeyPair,
    KeyUsagePurpose, NameConstraints,
};
use rustls::{
    ServerConfig,
    crypto::aws_lc_rs as provider,
    pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject},
    server::{ClientHello, ParsedCertificate, ResolvesServerCert},
    sign::CertifiedKey,
};
use std::{
    fs,
    io::{ErrorKind, Write},
    net::IpAddr,
    os::unix::fs::OpenOptionsExt,
    path::Path,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// The file with the certificate that has to be trusted.
pub const ROOT: &str = "root.pem";
/// The certificates for the servers, each with its key. The first line says when they were made.
const LEAVES: &str = "leaves.pem";
/// Earlier versions kept a key that could sign.
const EARLIER: [&str; 2] = ["issuer.key", "issuer.pem"];
const DAY: Duration = Duration::from_secs(86_400);
const YEAR: Duration = Duration::from_secs(365 * 86_400);
/// macOS accepts no certificate for a server that is valid for much longer than a year or two, so there is one for each.
const YEARS: u32 = 10;

pub struct Authority {
    /// The certificate that tools have to trust.
    pub root_pem: String,
    pub server: Arc<ServerConfig>,
    /// The keys of the certificates for the servers. See [`key_of`].
    pub keys: Vec<String>,
}

/// Names the public key in a certificate. The same key counts, however the certificate around it is written.
pub(crate) fn key_of(certificate: &CertificateDer<'_>) -> Option<String> {
    let key = ParsedCertificate::try_from(certificate).ok()?.subject_public_key_info();
    Some(digest(&SHA256, key.as_ref()).as_ref().iter().map(|b| format!("{b:02x}")).collect())
}

impl Authority {
    /// Loads the certificates from `dir`, or creates them when there are none for exactly these hosts. `name` tells
    /// several of them apart, for people and for programs.
    pub fn open(dir: &Path, name: &str, hosts: &[&str]) -> Result<Self, Error> {
        Self::open_as(dir, name, hosts, Limit::ToHosts)
    }

    /// Like [`Self::open`], for a root that macOS is never told to trust, only single tools. Its limit to these hosts
    /// would add little, since its key is gone as well, and some tools refuse a limit on addresses.
    pub fn open_for_tools(dir: &Path, name: &str, hosts: &[&str]) -> Result<Self, Error> {
        Self::open_as(dir, name, hosts, Limit::None)
    }

    fn open_as(dir: &Path, name: &str, hosts: &[&str], limit: Limit) -> Result<Self, Error> {
        if !Self::made_for(dir, name, hosts, limit) {
            Self::make(dir, name, hosts, limit)?;
        }
        // Also for keys from before this was done.
        if let Err(e) = backup::exclude(&dir.join(LEAVES)) {
            guardian_log::warn!("the keys of the certificates could not be kept out of backups: {e}");
        }
        Self::load(fs::read_to_string(dir.join(ROOT))?, &fs::read_to_string(dir.join(LEAVES))?)
    }

    fn make(dir: &Path, name: &str, hosts: &[&str], limit: Limit) -> Result<(), Error> {
        let (root_pem, leaves) = create(name, hosts, SystemTime::now(), limit)?;
        fs::create_dir_all(dir)?;
        for file in EARLIER {
            if let Err(e) = fs::remove_file(dir.join(file))
                && e.kind() != ErrorKind::NotFound
            {
                return Err(e.into());
            }
        }
        let write = |file: &str, text: &str, mode| -> std::io::Result<()> {
            // A new file each time, so an existing one cannot keep looser permissions.
            let temp = dir.join(format!("{file}.new"));
            let _ = fs::remove_file(&temp);
            fs::OpenOptions::new().write(true).create_new(true).mode(mode).open(&temp)?.write_all(text.as_bytes())?;
            fs::rename(temp, dir.join(file))
        };
        write(LEAVES, &leaves, 0o600)?;
        write(ROOT, &root_pem, 0o644)?;
        write("hosts", &wanted(name, hosts, limit), 0o644)?;
        Ok(())
    }

    /// Whether `dir` already has the certificates for exactly these hosts.
    pub fn is_for(dir: &Path, name: &str, hosts: &[&str]) -> bool {
        Self::made_for(dir, name, hosts, Limit::ToHosts)
    }

    fn made_for(dir: &Path, name: &str, hosts: &[&str], limit: Limit) -> bool {
        let same = fs::read_to_string(dir.join("hosts")).is_ok_and(|l| l == wanted(name, hosts, limit));
        same && [ROOT, LEAVES].iter().all(|f| dir.join(f).exists())
    }

    fn load(root_pem: String, leaves: &str) -> Result<Self, Error> {
        let leaves = Leaves::read(&root_pem, leaves)?;
        let keys = leaves.names.iter().chain(&leaves.addresses).map(|l| l.cert.first().and_then(key_of));
        let keys = keys.collect::<Option<_>>().ok_or("a certificate cannot be read")?;
        let mut server = ServerConfig::builder_with_provider(provider::default_provider().into())
            .with_safe_default_protocol_versions()?
            .with_no_client_auth()
            .with_cert_resolver(Arc::new(leaves));
        server.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
        server.ticketer = provider::Ticketer::new()?;
        Ok(Self { root_pem, server: server.into(), keys })
    }
}

/// Some old programs, such as the Python that comes with Xcode, refuse every certificate with an address in it. So they
/// get to see one only when they use an address.
#[derive(Debug)]
struct Leaves {
    made: SystemTime,
    /// One for each year.
    names: Vec<Arc<CertifiedKey>>,
    addresses: Vec<Arc<CertifiedKey>>,
}

impl Leaves {
    fn read(root_pem: &str, text: &str) -> Result<Self, Error> {
        // macOS can trust the root without having it in a keychain. Then programs find it only in what we send.
        let root = CertificateDer::from_pem_slice(root_pem.as_bytes())?;
        let mut lines = text.splitn(2, '\n');
        let made = UNIX_EPOCH + Duration::from_secs(lines.next().unwrap_or_default().parse()?);
        let mut kinds = lines.next().unwrap_or_default().split(ADDRESSES).map(|part| -> Result<Vec<_>, Error> {
            let keys = PrivateKeyDer::pem_slice_iter(part.as_bytes());
            let each = CertificateDer::pem_slice_iter(part.as_bytes()).zip(keys);
            each.map(|(leaf, key)| Ok(Arc::new(CertifiedKey::from_der(vec![leaf?, root.clone()], key?, &provider::default_provider())?)))
                .collect()
        });
        let (names, addresses) = (kinds.next().transpose()?.unwrap_or_default(), kinds.next().transpose()?.unwrap_or_default());
        Ok(Self { made, names, addresses })
    }

    fn at(&self, now: SystemTime, named: bool) -> Option<&Arc<CertifiedKey>> {
        let kinds = if named { [&self.names, &self.addresses] } else { [&self.addresses, &self.names] };
        let all = kinds.into_iter().find(|k| !k.is_empty())?;
        let year = now.duration_since(self.made).unwrap_or_default().as_secs() / YEAR.as_secs();
        all.get(year as usize).or(all.last())
    }
}

impl ResolvesServerCert for Leaves {
    /// Whoever uses an address says no name.
    fn resolve(&self, hello: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        self.at(SystemTime::now(), hello.server_name().is_some()).cloned()
    }
}

/// Between the certificates with names and those with addresses.
const ADDRESSES: &str = "addresses\n";

fn params(name: &str, from: SystemTime, to: SystemTime) -> CertificateParams {
    let mut p = CertificateParams::default();
    p.distinguished_name.push(DnType::CommonName, name);
    // Some margin for clocks that are wrong.
    (p.not_before, p.not_after) = ((from - DAY).into(), (to + DAY).into());
    p
}

/// Exactly these servers. A limit counts only for the kinds that it names, so each kind without a server is ruled out:
/// a list of names alone would allow every address, and the other way round.
fn only(hosts: &[&str]) -> NameConstraints {
    let one = |h: &&str| match h.parse() {
        Ok(IpAddr::V4(ip)) => GeneralSubtree::IpAddress(CidrSubnet::V4(ip.octets(), [255; 4])),
        Ok(IpAddr::V6(ip)) => GeneralSubtree::IpAddress(CidrSubnet::V6(ip.octets(), [255; 16])),
        Err(_) => GeneralSubtree::DnsName((*h).to_owned()),
    };
    let mut permitted_subtrees: Vec<_> = hosts.iter().map(one).collect();
    let has = |f: fn(&GeneralSubtree) -> bool| permitted_subtrees.iter().any(f);
    let mut excluded_subtrees = Vec::new();
    if !has(|s| matches!(s, GeneralSubtree::IpAddress(CidrSubnet::V4(..)))) {
        excluded_subtrees.push(GeneralSubtree::IpAddress(CidrSubnet::V4([0; 4], [0; 4])));
    }
    if !has(|s| matches!(s, GeneralSubtree::IpAddress(CidrSubnet::V6(..)))) {
        excluded_subtrees.push(GeneralSubtree::IpAddress(CidrSubnet::V6([0; 16], [0; 16])));
    }
    if !has(|s| matches!(s, GeneralSubtree::DnsName(_))) {
        // Java cannot read a limit that rules out all names. This one never exists.
        permitted_subtrees.push(GeneralSubtree::DnsName("guardian-shield.invalid".into()));
    }
    NameConstraints { permitted_subtrees, excluded_subtrees }
}

/// What the certificates were made for.
fn wanted(name: &str, hosts: &[&str], limit: Limit) -> String {
    let limits = match limit {
        Limit::ToHosts => LIMITS,
        Limit::None => "no key that signs, for single tools",
    };
    format!("{name}\n{}\n{limits}", hosts.join("\n"))
}

/// Whether a root says for which servers it counts.
#[derive(Clone, Copy)]
enum Limit {
    ToHosts,
    None,
}

/// How the certificates are limited. When it changes, old ones are replaced.
const LIMITS: &str = "no key that signs";

/// The root certificate and the text with everything it signed. Its key ends here.
fn create(name: &str, hosts: &[&str], now: SystemTime, limit: Limit) -> Result<(String, String), Error> {
    let mut root = params(&format!("{name} (this Mac only)"), now, now + YEARS * YEAR);
    root.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    root.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
    root.name_constraints = matches!(limit, Limit::ToHosts).then(|| only(hosts));
    let key = KeyPair::generate()?;
    let root_pem = root.self_signed(&key)?.pem();
    let root = Issuer::new(root, key);
    let (addresses, names): (Vec<_>, Vec<_>) = hosts.iter().map(|h| (*h).to_owned()).partition(|h: &String| h.parse::<IpAddr>().is_ok());
    let mut text = format!("{}\n", now.duration_since(UNIX_EPOCH)?.as_secs());
    for (title, hosts) in [("", names), (ADDRESSES, addresses)] {
        text += title;
        for year in (0..YEARS).filter(|_| !hosts.is_empty()) {
            let mut leaf = params("Guardian Shield", now + year * YEAR, now + (year + 1) * YEAR);
            leaf.subject_alt_names = CertificateParams::new(hosts.clone())?.subject_alt_names;
            leaf.is_ca = IsCa::ExplicitNoCa;
            leaf.key_usages = vec![KeyUsagePurpose::DigitalSignature];
            leaf.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
            leaf.use_authority_key_identifier_extension = true;
            let key = KeyPair::generate()?;
            text += &leaf.signed_by(&key, &root)?.pem();
            text += &key.serialize_pem();
        }
    }
    Ok((root_pem, text))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustls::{RootCertStore, client::WebPkiServerVerifier, client::danger::ServerCertVerifier};

    fn accepts(root_pem: &str, chain: &[CertificateDer<'_>], name: &str, at: SystemTime) -> bool {
        let mut roots = RootCertStore::empty();
        roots.add(CertificateDer::from_pem_slice(root_pem.as_bytes()).unwrap()).unwrap();
        let check = WebPkiServerVerifier::builder_with_provider(Arc::new(roots), provider::default_provider().into()).build().unwrap();
        let at = rustls::pki_types::UnixTime::since_unix_epoch(at.duration_since(UNIX_EPOCH).unwrap());
        check.verify_server_cert(&chain[0], &chain[1..], &name.to_owned().try_into().unwrap(), &[], at).is_ok()
    }

    #[test]
    fn there_is_a_certificate_for_every_day_of_ten_years() {
        let now = SystemTime::now();
        let (root, text) = create("T", &["a.test", "10.0.0.1"], now, Limit::ToHosts).unwrap();
        let leaves = Leaves::read(&root, &text).unwrap();
        for day in 0..=YEARS * 365 {
            let at = now + day * DAY;
            assert!(accepts(&root, &leaves.at(at, true).unwrap().cert, "a.test", at), "day {day}");
            assert!(accepts(&root, &leaves.at(at, false).unwrap().cert, "10.0.0.1", at), "day {day}");
        }
        assert!(!accepts(&root, &leaves.names[0].cert, "a.test", now + 2 * YEAR));
        assert!(!accepts(&root, &leaves.names[0].cert, "b.test", now));
        assert!(!accepts(&root, &leaves.names[0].cert, "10.0.0.1", now));
    }

    /// The second lock, should a key of a root ever get out: what it signs counts for its servers only.
    #[test]
    fn the_root_is_limited_as_well() {
        let now = SystemTime::now();
        for (hosts, good, bad) in [
            (&["10.0.0.12"][..], &["10.0.0.12"][..], &["10.0.0.13", "fd00::12", "a.test"][..]),
            (&["fd00::12"], &["fd00::12"], &["fd00::13", "10.0.0.12", "a.test"]),
            (&["10.0.0.12", "a.test", "fd00::12"], &["10.0.0.12", "a.test", "fd00::12"], &["10.0.0.13", "b.test", "fd00::13"]),
            (&["a.test"], &["a.test"], &["10.0.0.12", "fd00::12", "test", "aa.test"]),
        ] {
            let mut root = params("T", now, now + YEAR);
            root.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
            root.name_constraints = Some(only(hosts));
            let key = KeyPair::generate().unwrap();
            let root_pem = root.self_signed(&key).unwrap().pem();
            let root = Issuer::new(root, key);
            for name in good.iter().chain(bad) {
                let leaf =
                    CertificateParams::new(vec![(*name).to_owned()]).unwrap().signed_by(&KeyPair::generate().unwrap(), &root).unwrap();
                assert_eq!(accepts(&root_pem, &[leaf.der().clone()], name, now), good.contains(name), "{name} of {hosts:?}");
            }
        }
    }
}
