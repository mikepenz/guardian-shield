//! The local certificate authority. It can only vouch for registry hosts: the root signs one intermediate that is limited
//! to them, and the root's key is never written anywhere.

use crate::Error;
use rcgen::{
    BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, GeneralSubtree, CidrSubnet, IsCa, Issuer, KeyPair, KeyUsagePurpose, NameConstraints,
};
use rustls::{
    ServerConfig,
    crypto::aws_lc_rs,
    pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject},
    server::{ClientHello, ResolvesServerCert},
    sign::CertifiedKey,
};
use std::{fs, io::Write, net::IpAddr, os::unix::fs::OpenOptionsExt, path::Path, sync::Arc, time::Duration};

/// The file with the certificate that has to be trusted.
pub const ROOT: &str = "root.pem";
const YEAR: Duration = Duration::from_secs(365 * 86_400);

pub struct Authority {
    /// The certificate that tools have to trust.
    pub root_pem: String,
    pub server: Arc<ServerConfig>,
}

impl Authority {
    /// Loads the authority from `dir`, or creates it when there is none for exactly these hosts. `name` tells several of
    /// them apart, for people and for programs.
    pub fn open(dir: &Path, name: &str, hosts: &[&str]) -> Result<Self, Error> {
        let (root, chain, key, list) = (dir.join(ROOT), dir.join("issuer.pem"), dir.join("issuer.key"), dir.join("hosts"));
        if Self::is_for(dir, name, hosts) {
            return Self::load(fs::read_to_string(root)?, &fs::read_to_string(chain)?, &fs::read_to_string(key)?, hosts);
        }
        let (root_pem, issuer_pem, issuer_key) = create(name, hosts)?;
        fs::create_dir_all(dir)?;
        let write = |path: &Path, text: &str, mode| -> std::io::Result<()> {
            // A new file each time, so an existing one cannot keep looser permissions.
            let temp = path.with_extension("new");
            let _ = fs::remove_file(&temp);
            fs::OpenOptions::new().write(true).create_new(true).mode(mode).open(&temp)?.write_all(text.as_bytes())?;
            fs::rename(temp, path)
        };
        write(&key, &issuer_key, 0o600)?;
        write(&chain, &issuer_pem, 0o644)?;
        write(&root, &root_pem, 0o644)?;
        write(&list, &wanted(name, hosts), 0o644)?;
        Self::load(root_pem, &issuer_pem, &issuer_key, hosts)
    }

    /// Whether `dir` already has the authority for exactly these hosts.
    pub fn is_for(dir: &Path, name: &str, hosts: &[&str]) -> bool {
        fs::read_to_string(dir.join("hosts")).is_ok_and(|l| l == wanted(name, hosts)) && [ROOT, "issuer.pem", "issuer.key"].iter().all(|f| dir.join(f).exists())
    }

    fn load(root_pem: String, issuer_pem: &str, issuer_key: &str, hosts: &[&str]) -> Result<Self, Error> {
        let issuer = Issuer::from_ca_cert_pem(issuer_pem, KeyPair::from_pem(issuer_key)?)?;
        let issuer_pem = CertificateDer::from_pem_slice(issuer_pem.as_bytes())?;
        // macOS can trust the root without having it in a keychain. Then programs find it only in what we send.
        let root = CertificateDer::from_pem_slice(root_pem.as_bytes())?;
        // One certificate for all names and one for all addresses, made at every start and kept in memory only.
        let leaf = |hosts: Vec<String>| -> Result<Option<Arc<CertifiedKey>>, Error> {
            if hosts.is_empty() {
                return Ok(None);
            }
            let key = KeyPair::generate()?;
            let mut leaf = params("Guardian Shield", YEAR);
            leaf.subject_alt_names = CertificateParams::new(hosts)?.subject_alt_names;
            leaf.key_usages = vec![KeyUsagePurpose::DigitalSignature];
            leaf.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
            leaf.use_authority_key_identifier_extension = true;
            let chain = vec![leaf.signed_by(&key, &issuer)?.der().clone(), issuer_pem.clone(), root.clone()];
            Ok(Some(Arc::new(CertifiedKey::from_der(chain, PrivateKeyDer::try_from(key.serialize_der())?, &aws_lc_rs::default_provider())?)))
        };
        let (addresses, names) = hosts.iter().map(|h| (*h).to_owned()).partition(|h: &String| h.parse::<IpAddr>().is_ok());
        let mut server = ServerConfig::builder_with_provider(aws_lc_rs::default_provider().into())
            .with_safe_default_protocol_versions()?
            .with_no_client_auth()
            .with_cert_resolver(Arc::new(Leaves { names: leaf(names)?, addresses: leaf(addresses)? }));
        server.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
        server.ticketer = aws_lc_rs::Ticketer::new()?;
        Ok(Self { root_pem, server: server.into() })
    }
}

/// Some old programs, such as the Python that comes with Xcode, refuse every certificate with an address in it. So they
/// get to see one only when they use an address.
#[derive(Debug)]
struct Leaves {
    names: Option<Arc<CertifiedKey>>,
    addresses: Option<Arc<CertifiedKey>>,
}

impl ResolvesServerCert for Leaves {
    /// Whoever uses an address says no name.
    fn resolve(&self, hello: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        let (first, second) = if hello.server_name().is_some() { (&self.names, &self.addresses) } else { (&self.addresses, &self.names) };
        first.as_ref().or(second.as_ref()).cloned()
    }
}

fn params(name: &str, valid: Duration) -> CertificateParams {
    let mut p = CertificateParams::default();
    p.distinguished_name.push(DnType::CommonName, name);
    let now = std::time::SystemTime::now();
    // A day of margin for clocks that are behind.
    p.not_before = (now - Duration::from_secs(86_400)).into();
    p.not_after = (now + valid).into();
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

/// What an authority was made for.
fn wanted(name: &str, hosts: &[&str]) -> String {
    format!("{name}\n{}\n{LIMITS}", hosts.join("\n"))
}

/// What the certificates limit themselves to. When it changes, old ones are replaced.
const LIMITS: &str = "no addresses";

/// Root certificate, issuer certificate and issuer key.
fn create(name: &str, hosts: &[&str]) -> Result<(String, String, String), Error> {
    let authority = |name: &str, below| {
        let mut p = params(name, 10 * YEAR);
        p.is_ca = IsCa::Ca(BasicConstraints::Constrained(below));
        p.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
        p
    };
    let limit = || Some(only(hosts));
    let root_key = KeyPair::generate()?;
    let mut root = authority(&format!("{name} (this Mac only)"), 1);
    root.name_constraints = limit();
    let root_cert = root.self_signed(&root_key)?;
    let issuer_key = KeyPair::generate()?;
    let mut issuer = authority(&format!("{name} issuer"), 0);
    issuer.name_constraints = limit();
    issuer.use_authority_key_identifier_extension = true;
    let issuer_cert = issuer.signed_by(&issuer_key, &Issuer::new(root, root_key))?;
    Ok((root_cert.pem(), issuer_cert.pem(), issuer_key.serialize_pem()))
}
