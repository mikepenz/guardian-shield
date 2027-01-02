//! Package ecosystems. Each one lives in its own module and owns everything specific to it.
//! The daemon, policy and UI only use [`Ecosystem`], so they never match on a concrete one.
//!
//! Modules are pure: bytes in, bytes out. No network, no clock, no policy.
//!
//! To add an ecosystem: write its module, then add it to [`ALL`]. The tests below check the rest.

mod address;
mod cargo;
mod composer;
mod cran;
mod dart;
pub mod exploited;
mod go;
mod hackage;
mod hex;
mod homebrew;
mod jetbrains;
mod json;
mod maven;
pub mod news;
mod npm;
mod nuget;
mod openvsx;
pub mod pins;
mod pypi;
mod ruby;
mod swift;
mod text;
mod toml;
mod vscode;
mod vsix;
pub mod yaml;

pub use address::{Address, authority};
pub use pins::Open;
use std::{borrow::Cow, cmp::Ordering, path::Path};

/// What the rest of the app needs to know about an ecosystem.
pub trait Ecosystem: Sync {
    /// Stable key for the database and API. Never change it after release.
    fn id(&self) -> &'static str;
    /// Name shown to people.
    fn name(&self) -> &'static str;
    /// Whether it is shown before anything of this kind was seen on the Mac.
    fn shown_at_first(&self) -> bool {
        false
    }
    /// Ecosystem name in OSV data. Empty if there is none about it.
    fn osv(&self) -> &'static str;
    /// The folder of OSV that has its records, where that is not the name they give the ecosystem.
    fn osv_folder(&self) -> &'static str {
        self.osv()
    }
    /// Lists of packages that someone found bad, each in a small file of its own, besides what OSV has.
    fn warning_lists(&self) -> &'static [List] {
        &[]
    }
    /// The hosts by which editors name this gallery, where one editor can use one gallery or another. A copy that an
    /// editor did not get from its gallery can be of any of them.
    fn galleries(&self) -> &'static [&'static str] {
        &[]
    }
    /// Whether what is known about it is only fetched on a Mac that has something of it.
    fn only_if_used(&self) -> bool {
        self.advisory_file().is_some()
    }
    /// For what a person adds to a program, such as the extensions of an editor, instead of a project using it. `None` for
    /// packages.
    fn add_on(&self) -> Option<&'static AddOn> {
        None
    }
    /// Where all known problems are in one file, for an ecosystem that OSV itself does not have.
    fn advisory_file(&self) -> Option<&'static str> {
        None
    }
    /// The page about a known problem for people.
    fn advisory_page(&self, id: &str) -> String {
        match self.warning_lists().iter().find(|l| id.starts_with(l.prefix)) {
            Some(list) => list.page.into(),
            None => address("https://osv.dev/vulnerability", &[id]),
        }
    }
    /// Public hosts that serve metadata or packages. None for an ecosystem that has no registry.
    fn hosts(&self) -> &'static [&'static str];
    /// Whether its downloads can pass through us. If not, nothing of it is blocked or made to wait, only checked afterwards.
    fn passes_through(&self) -> bool {
        !self.hosts().is_empty()
    }
    /// Other names for some of these hosts, with the same content: the name, and the host it stands for.
    fn aliases(&self) -> &'static [(&'static str, &'static str)] {
        &[]
    }
    /// For a host that serves much else: a part of the path of the program whose connections matter. It, or one that it
    /// started, has to be the one that asks. Everyone else is passed on unread.
    fn only_for(&self, _host: &str) -> Option<&'static str> {
        None
    }
    /// Host and path below which the public registry has what another repository has below its address.
    fn root(&self) -> (&'static str, &'static str) {
        (self.hosts().first().copied().unwrap_or_default(), "/")
    }
    /// The version in the name of a package file, for repositories that keep files anywhere. The path is decoded.
    fn file_anywhere(&self, _path: &str) -> Option<Request> {
        None
    }
    /// The usual path, for a file that the host also serves under another one.
    fn usual_path(&self, _host: &str, _path: &str) -> Option<String> {
        None
    }
    /// Files that mark a project root.
    fn manifests(&self) -> &'static [&'static str];
    /// Whether [`Self::unpinned`] reads this file, which states which versions a project takes. `path` is its place in
    /// the project.
    fn declares(&self, _path: &str) -> bool {
        false
    }
    /// What such a file leaves open: ranges, moving names such as `latest`, and Git addresses without a full commit.
    fn unpinned(&self, _path: &str, _text: &str) -> Vec<Open> {
        Vec::new()
    }

    /// What a GET asks for. `path` is decoded and has no query. Use [`classify`], which also rejects odd paths.
    fn classify(&self, host: &str, path: &str) -> Request;
    /// For a tool that looks elsewhere when the registry has no answer: the package that a request is about, and the
    /// version if it names one. Where that is something to refuse, the missing answer becomes a refusal.
    fn sought(&self, _path: &str) -> Option<(String, Option<String>)> {
        None
    }
    /// One spelling per package, so lookups in the database and in advisories match.
    fn normalize(&self, package: &str) -> String {
        package.to_owned()
    }
    fn compare(&self, a: &str, b: &str) -> Ordering;
    /// Whether what a lockfile pins names a release. What does not, such as a branch, cannot be matched with known problems.
    fn is_version(&self, _version: &str) -> bool {
        true
    }

    /// A version as advisories write it, in the form that the tools use.
    fn advisory_version(&self, version: String) -> String {
        version
    }

    /// Versions that people get only when they ask for them.
    fn is_preview(&self, version: &str) -> bool {
        version.contains('-')
    }
    /// What to trust when someone trusts whoever published a package: a pattern such as `@scope/*`, or only the package.
    fn publisher(&self, package: &str) -> String {
        package.to_owned()
    }

    /// The page about a version for people, on the website of the registry.
    fn page(&self, package: &str, version: &str) -> String;

    /// Where the listing of a package is, for an artifact that was requested from `host`.
    /// `None` when artifacts are dated by [`Dates::Probe`] and need no listing.
    fn listing_url(&self, package: &str) -> Option<(&'static str, String)>;
    /// The `Accept` header to send for a listing, given what the client accepts.
    fn listing_accept(&self, _client: &str) -> &'static str {
        "*/*"
    }
    /// How to date releases when the listing itself has no dates.
    fn dates(&self) -> Dates {
        Dates::Listed
    }
    /// Path of a small file that is published together with a version. Only for [`Dates::Probe`].
    fn probe_path(&self, _listing_path: &str, _package: &str, _version: &str) -> Option<String> {
        None
    }

    fn parse(&self, body: &[u8]) -> Option<Listing>;
    /// The listing without the hidden releases. `hidden` has one entry per release, in the order of [`Self::parse`].
    fn hide(&self, body: &[u8], hidden: &[bool]) -> Option<Vec<u8>>;
    /// The `ETag` of a listing that we send, without quotes, for clients that check the content against it.
    fn etag(&self, _body: &[u8]) -> Option<String> {
        None
    }
    /// Converts a listing for clients that cannot read the form we fetch. Returns the content type with it.
    fn present(&self, _body: &[u8], _client_accept: &str) -> Option<(Vec<u8>, &'static str)> {
        None
    }

    /// Where our own server on this Mac has these hosts, for tools that are told to use it: the start of the path, and the
    /// host. A start begins with `_`, which no npm package does, or is empty for the one ecosystem that has the rest.
    /// Nothing for an ecosystem that this server does not serve yet.
    fn mounts(&self) -> &'static [(&'static str, &'static str)] {
        &[]
    }
    /// Whether our own server hands out this raw path of a host. A host that serves much else, such as Google's, hands out
    /// only what is of this ecosystem.
    fn offers(&self, _host: &str, _path: &str) -> bool {
        true
    }
    /// While tools are told to ask our own server, their own connections to a host are closed. For a host that serves much
    /// else, the part of the path of the program whose connections are: the others are passed on unread, since the
    /// connection says no more than the name of the host.
    fn closes_only(&self, _host: &str) -> Option<&'static str> {
        None
    }
    /// A document of the public registry with its links moved. `link` says where an address has moved to, and nothing for
    /// one that stays. `None` leaves the document as it is.
    fn relink(&self, _body: &[u8], _link: &dyn Fn(&str) -> Option<String>) -> Option<Vec<u8>> {
        None
    }
    /// Whether a `POST` to this path only asks something, such as which packages have known problems.
    fn only_asks(&self, _path: &str) -> bool {
        false
    }

    /// Registries that a mirror can stand in for.
    fn registries(&self) -> &'static [Registry];
    /// Path below the address of a mirror, for a raw path of the public registry. `None` stays with the public one.
    fn mirror_path(&self, _host: &str, _path: &str) -> Option<String> {
        None
    }
    /// For registries that keep files on another host: the document of a mirror that tells where a file is.
    fn mirror_index(&self, _package: &str) -> Option<String> {
        None
    }
    /// Address of a file according to that document. Can be relative to it.
    fn mirror_file(&self, _index: &[u8], _version: &str, _file: &str) -> Option<String> {
        None
    }
    /// Answers that are always the same, so a mirror does not need them.
    fn constant(&self, _host: &str, _path: &str) -> Option<&'static str> {
        None
    }
    /// The listing in the form that [`Self::parse`] reads, for repositories that may use an older one. Links stay.
    fn uniform<'a>(&self, body: &'a [u8]) -> Option<Cow<'a, [u8]>> {
        Some(Cow::Borrowed(body))
    }
    /// A listing from a mirror with links to the public registry, so lockfiles do not depend on the mirror.
    fn localize<'a>(&self, body: &'a [u8]) -> Option<Cow<'a, [u8]>> {
        Some(Cow::Borrowed(body))
    }

    /// What a document says about files whose address has no version, for [`Request::Contents`].
    fn contents(&self, _body: &[u8]) -> Vec<Content> {
        Vec::new()
    }
    /// The checksum of a file whose name is just that.
    fn named_by_checksum(&self, _file: &str) -> Option<Proof> {
        None
    }

    /// Whether nothing may be asked here, whatever the method: it cannot be checked, and tools have another way. Only
    /// downloads are looked at otherwise, so whatever is sent goes through.
    fn refuses(&self, _host: &str, _path: &str) -> bool {
        false
    }

    /// For a registry that its tools ask without encryption as they come: a request for a package is sent on to
    /// `https://`, where it is checked, instead of being refused.
    fn moves_to_https(&self) -> bool {
        false
    }

    /// Whether a file is the package itself. Descriptions are read for many versions that are never used.
    fn is_package(&self, _file: &str) -> bool {
        true
    }
    /// What the listing promises about one file.
    fn proof(&self, _listing: &[u8], _package: &str, _version: &str, _file: &str) -> Option<Proof> {
        None
    }
    /// Names of the files that pin exact versions for a project.
    fn lockfiles(&self) -> &'static [&'static str] {
        &[]
    }
    /// The versions a lockfile pins from the public registry. Skips what comes from elsewhere: folders, Git, other servers.
    fn locked(&self, _file: &str, _body: &[u8]) -> Vec<Pin> {
        Vec::new()
    }
    /// What versions stood for according to a lockfile, such as the commit behind a tag. A version is released once, so it
    /// has to stand for the same everywhere and later.
    fn stamps(&self, _file: &str, _body: &[u8]) -> Vec<Stamp> {
        Vec::new()
    }
    /// A page that shows what changed between two of those, for a server that is known to have one.
    fn changes_page(&self, _package: &str, _from: &str, _to: &str) -> Option<String> {
        None
    }
    /// The project that a lockfile in this folder belongs to, when a tool keeps it in folders of its own.
    fn project_folder<'a>(&self, folder: &'a Path) -> &'a Path {
        folder
    }
    /// Whether a file of a project can name the servers its packages come from. Lockfiles count without being named here.
    fn is_settings(&self, _file: &str) -> bool {
        false
    }
    /// Files that can name servers in places the search does not enter, below each folder with a manifest.
    fn hidden_settings(&self) -> &'static [&'static str] {
        &[]
    }
    /// The settings of the person that can name servers, relative to the home folder. A folder stands for the files in it.
    fn home_settings(&self) -> &'static [&'static str] {
        &[]
    }
    /// Every repository that such a file or a lockfile names, the public ones too. `file` is only the name of the file.
    fn repositories(&self, _file: &str, _body: &[u8]) -> Vec<Address> {
        Vec::new()
    }
    /// Hosts that serve nothing themselves and only send tools on to one of ours.
    fn forwarders(&self) -> &'static [&'static str] {
        &[]
    }
    /// Where the tools of this ecosystem keep what they downloaded.
    fn caches(&self) -> &'static [Cache] {
        &[]
    }
    /// Where packages are installed for the whole Mac instead of for a project.
    fn installed(&self) -> &'static [Installed] {
        &[]
    }
    /// The version a file of a cache belongs to. `path` is relative to the folder of the cache, with `/` between its parts.
    /// `body` is empty unless [`Cache::read`] asks for it.
    fn cached(&self, _cache: &Cache, _path: &str, _body: &[u8]) -> Option<Pin> {
        None
    }

    /// Downloads that come from servers we do not cover, so they never pass through us. A public list names their
    /// checksums, and what the tool keeps of them is compared with it afterwards.
    fn outside(&self) -> Option<&'static Outside> {
        None
    }
    /// Whether a package never passes through us.
    fn is_outside(&self, _package: &str) -> bool {
        !self.passes_through()
    }
    /// What the list of [`Self::outside`] names.
    fn listed(&self, _body: &[u8]) -> Vec<Listed> {
        Vec::new()
    }
    /// The version that a download in [`Outside::downloads`] holds, told by its name. `installed` helps where the name
    /// leaves something out.
    fn downloaded(&self, _name: &str, _installed: &[Pin]) -> Option<Pin> {
        None
    }

    /// Whether new versions wait unless a person says otherwise. Without a way to get an older version, waiting means
    /// going without.
    fn waits(&self) -> bool {
        true
    }
    /// Who signs packages, in a sentence for people who think about allowing only signed ones. `None` if nobody does, or
    /// if it cannot be checked.
    fn signed_by(&self) -> Option<&'static str> {
        None
    }
    /// Where the signature of a publisher over a file is. `None` for files that are never signed, such as signatures.
    fn signature_path(&self, _path: &str) -> Option<String> {
        None
    }
    /// Keys the registry signs with. Empty when it does not sign.
    fn signing_keys(&self) -> &'static [SigningKey] {
        &[]
    }
}

/// See [`Ecosystem::add_on`].
#[derive(Debug, PartialEq, Eq)]
pub struct AddOn {
    /// What one of them is called.
    pub noun: &'static str,
    /// How a person removes one.
    pub remove: &'static str,
}

/// One list of [`Ecosystem::warning_lists`].
#[derive(Debug)]
pub struct List {
    /// Stable, for what is remembered about the file.
    pub key: &'static str,
    /// Starts the ID of every record that comes from this list, so that a new copy replaces only those.
    pub prefix: &'static str,
    pub url: &'static str,
    /// The page about the list, for people.
    pub page: &'static str,
    /// The most bytes it may have, also once unpacked. A larger file is refused.
    pub largest: usize,
    /// What it says. `None` for a file that cannot be read as this list, which must never look like an empty one.
    pub read: fn(&[u8]) -> Option<Vec<Warning>>,
}

/// What a list says about one package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Warning {
    pub package: String,
    /// The versions it is about. Empty for all of them.
    pub versions: Vec<String>,
    /// Whether the list calls it malware. Otherwise it is only a warning, and nothing is blocked because of it.
    pub malware: bool,
    /// One line that says which list, and what it says.
    pub why: String,
}

/// Where a tool keeps the downloads that do not pass through us, and the list to compare them with.
#[derive(Debug)]
pub struct Outside {
    pub list: &'static str,
    /// Relative to the home folder: a link for each download, with a name that tells what it is.
    pub downloads: &'static str,
    /// The only folder that those links may lead into.
    pub files: &'static str,
}

/// One version according to such a list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub package: String,
    pub version: String,
    /// What its file may be, one for each system. Empty when the list names none.
    pub sha256: Vec<String>,
}

/// What one version stood for according to a lockfile. The name is normalized.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Stamp {
    pub package: String,
    pub version: String,
    pub stands_for: String,
}

/// One exact version that is on this Mac already. The name is normalized.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Pin {
    pub package: String,
    pub version: String,
}

/// Packages that are installed in one place for everything on the Mac. That place counts as their project.
#[derive(Debug)]
pub struct Installed {
    pub place: &'static str,
    /// With the whole path as its folder.
    pub packages: Cache,
}

/// The place where packages of an ecosystem are installed, if they are not installed for a project.
pub fn place(eco: &dyn Ecosystem) -> Option<&'static str> {
    eco.installed().iter().find(|i| std::path::Path::new(i.packages.folder).is_dir()).map(|i| i.place)
}

#[derive(Debug, PartialEq, Eq)]
pub struct Cache {
    /// Relative to the home folder.
    pub folder: &'static str,
    /// How many folders below it files can be.
    pub depth: usize,
    pub read: Read,
}

/// Which files of a cache tell something by their content. All others are known by their path.
#[derive(Debug, PartialEq, Eq)]
pub enum Read {
    Nothing,
    Named(&'static str),
    All,
}

/// Joins parts of an address. Names come from outside, so everything unusual in them is escaped.
fn address(base: &str, parts: &[&str]) -> String {
    let mut out = base.to_owned();
    for part in parts.iter().filter(|p| !p.is_empty()) {
        out.push('/');
        out.push_str(&escaped(part));
    }
    out
}

/// A name for use in an address.
fn escaped(part: &str) -> String {
    let mut out = String::with_capacity(part.len());
    for b in part.bytes() {
        // An npm scope keeps its slash.
        if b.is_ascii_alphanumeric() || b"-_.~@+/".contains(&b) { out.push(b as char) } else { out.push_str(&format!("%{b:02X}")) }
    }
    out
}

/// The texts that are addresses, sorted and each once.
fn addresses<S: AsRef<str>>(texts: impl IntoIterator<Item = S>) -> Vec<Address> {
    let mut all: Vec<_> = texts.into_iter().filter_map(|t| Address::parse(t.as_ref())).collect();
    all.sort_unstable();
    all.dedup();
    all
}

/// A registry as people know it. The first host is its key and never changes.
#[derive(Debug)]
pub struct Registry {
    pub name: &'static str,
    pub hosts: &'static [&'static str],
}

#[derive(Debug, PartialEq, Eq, Clone)]
pub enum Request {
    /// The versions of a package. With `checksum`, the client wants only a digest of that document.
    Listing { package: String, checksum: Option<Algorithm> },
    /// A file of one version.
    Artifact { package: String, version: String, file: String },
    /// A document that says which versions some files belong to, whose own address does not. Passed on unchanged.
    Contents { package: String },
    /// Search, login, publish and so on. Passed on unchanged.
    Other,
    /// Looks like a package but cannot be identified. Blocked, or a crafted lockfile could avoid the checks.
    Unrecognized,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Dates {
    /// The listing has them.
    Listed,
    /// A larger form of the listing has them, fetched with this `Accept` header.
    Larger(&'static str),
    /// Only the `Last-Modified` of a file per version tells.
    Probe,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Listing {
    /// Nothing was published after this moment. Unix seconds.
    pub last_change: Option<i64>,
    pub releases: Vec<Release>,
}

#[derive(Debug, PartialEq, Eq, Clone)]
pub struct Release {
    pub version: String,
    /// Set where files of one version are published separately and so have their own date.
    pub file: Option<String>,
    pub published: Option<i64>,
}

/// One file according to [`Ecosystem::contents`].
#[derive(Debug, PartialEq, Eq)]
pub struct Content {
    pub file: String,
    pub version: String,
    /// Unix seconds.
    pub published: i64,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Algorithm {
    Md5,
    Sha1,
    Sha256,
    Sha512,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Proof {
    pub algorithm: Algorithm,
    pub digest: Vec<u8>,
    pub signature: Option<Signature>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Signature {
    pub key_id: String,
    pub message: String,
    pub value: Vec<u8>,
}

/// An ECDSA P-256 key.
pub struct SigningKey {
    pub id: &'static str,
    /// Uncompressed point, base64 of the SubjectPublicKeyInfo.
    pub spki: &'static str,
    /// Releases published later must not use this key.
    pub expires: Option<i64>,
}

/// Every supported ecosystem. This is the only list.
pub static ALL: &[&dyn Ecosystem] = &[
    &maven::Maven,
    &npm::Npm,
    &cargo::Cargo,
    &pypi::PyPi,
    &go::Go,
    &nuget::NuGet,
    &dart::Dart,
    &cran::Cran,
    &hex::Hex,
    &hackage::Hackage,
    &composer::Composer,
    &homebrew::Homebrew,
    &ruby::Ruby,
    &swift::Swift,
    &vscode::VsCode,
    &openvsx::OpenVsx,
    &jetbrains::JetBrains,
];

/// Whose registry a host name belongs to, and the usual name of that host.
pub fn for_host(host: &str) -> Option<(&'static dyn Ecosystem, &'static str)> {
    // The full form of the same name.
    let host = host.strip_suffix('.').unwrap_or(host);
    let is = |h: &str| h.eq_ignore_ascii_case(host);
    ALL.iter().find_map(|e| {
        let usual = e.hosts().iter().copied().find(|h| is(h)).or_else(|| e.aliases().iter().find(|(a, _)| is(a)).map(|(_, h)| *h))?;
        Some((*e, usual))
    })
}

/// Every name of every registry, in a stable order.
pub fn names() -> Vec<&'static str> {
    ALL.iter().flat_map(|e| e.hosts().iter().copied().chain(e.aliases().iter().map(|(a, _)| *a))).collect()
}

pub fn by_id(id: &str) -> Option<&'static dyn Ecosystem> {
    ALL.iter().copied().find(|e| e.id() == id)
}

pub fn is_manifest(file: &str) -> bool {
    ALL.iter().any(|e| e.manifests().contains(&file))
}

/// Identifies a request by its raw path. Servers may read odd paths differently than we do, so those are refused.
pub fn classify(ecosystem: &dyn Ecosystem, host: &str, raw_path: &str) -> Request {
    let path = raw_path.split(['?', '#']).next().unwrap_or_default();
    plain(path).map_or(Request::Unrecognized, |p| ecosystem.classify(host, &p))
}

/// The decoded path, if it can be read in only one way.
pub fn plain(path: &str) -> Option<String> {
    text::percent_decode(path).filter(|p| {
        p.starts_with('/') && !p.contains(['%', '\\', '\0']) && !p[1..].split('/').any(|s| matches!(s, "." | "..")) && !p.contains("//")
    })
}

/// The path that the public registry would have for a raw path of another repository. `base` is the path of its address.
pub fn to_root(ecosystem: &dyn Ecosystem, base: &str, raw_path: &str) -> Option<String> {
    Some(format!("{}{}", ecosystem.root().1, raw_path.strip_prefix(base)?))
}
/// The other way round.
pub fn from_root(ecosystem: &dyn Ecosystem, base: &str, path: &str) -> Option<String> {
    Some(format!("{base}{}", path.strip_prefix(ecosystem.root().1)?))
}

/// Like [`classify`], for a repository with an address of its own. Such servers also have pages and interfaces that we do
/// not know, so only a path that can be read in two ways is refused.
pub fn classify_below(ecosystem: &dyn Ecosystem, base: &str, raw_path: &str) -> Request {
    let path = raw_path.split(['?', '#']).next().unwrap_or_default();
    let Some(plain) = plain(path) else { return Request::Unrecognized };
    // Written in another way than we know it.
    if plain.starts_with(base) && !path.starts_with(base) {
        return Request::Unrecognized;
    }
    let known = to_root(ecosystem, base, path).map(|p| classify(ecosystem, ecosystem.root().0, &p));
    match known {
        Some(r @ (Request::Listing { .. } | Request::Artifact { .. })) => r,
        _ => ecosystem.file_anywhere(&plain).unwrap_or(Request::Other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_package_has_a_page_and_odd_names_cannot_change_it() {
        let page = |id: &str, p: &str, v: &str| by_id(id).unwrap().page(p, v);
        assert_eq!(page("npm", "@a/b", "1.0.0"), "https://www.npmjs.com/package/@a/b/v/1.0.0");
        assert_eq!(page("npm", "a", ""), "https://www.npmjs.com/package/a");
        assert_eq!(page("cargo", "serde", "1.0.0"), "https://crates.io/crates/serde/1.0.0");
        assert_eq!(page("pypi", "a", "1!2"), "https://pypi.org/project/a/1%212");
        assert_eq!(page("maven", "org.x:y", "1"), "https://central.sonatype.com/artifact/org.x/y/1");
        assert_eq!(page("maven", "androidx.core:core", "1.9"), "https://maven.google.com/web/index.html#androidx.core%3Acore%3A1.9");
        assert_eq!(page("maven", "com.x:com.x.gradle.plugin", "1"), "https://plugins.gradle.org/plugin/com.x/1");
        assert_eq!(page("rubygems", "rails", "8.0.0"), "https://rubygems.org/gems/rails/versions/8.0.0");
        for e in ALL {
            assert!(page(e.id(), "a?b#c\"<", "1").starts_with("https://"));
            let odd = page(e.id(), "a?b\"<", "1");
            // A page may be asked for with a question of its own, and a name adds none.
            assert_eq!(odd.matches('?').count(), page(e.id(), "ab", "1").matches('?').count(), "{odd}");
            assert!(!odd.contains(['"', '<']), "{odd}");
        }
    }

    #[test]
    fn each_part_of_our_own_server_has_one_owner() {
        let mut starts = HashSet::new();
        for e in ALL {
            for (start, host) in e.mounts() {
                assert!(starts.insert(*start), "{start} is taken twice");
                assert!(e.hosts().contains(host), "{host} is not of {}", e.id());
                assert!(start.is_empty() || (start.starts_with('_') && !start.contains('/')), "{start}");
            }
        }
    }

    #[test]
    fn links_move_where_a_document_has_them() {
        let link = |url: &str| url.strip_prefix("https://").map(|rest| format!("here/{rest}"));
        let moved = |id: &str, body: &str| by_id(id).unwrap().relink(body.as_bytes(), &link).map(|b| String::from_utf8(b).unwrap());
        assert_eq!(
            moved("cargo", r#"{"dl":"https://static.crates.io/crates","api":"https://crates.io"}"#).unwrap(),
            r#"{"dl":"here/static.crates.io/crates","api":"https://crates.io"}"#,
            "only the address of the files"
        );
        assert_eq!(
            moved(
                "pypi",
                r#"{"name":"a","files":[{"filename":"a-1.tar.gz","url":"https://files.pythonhosted.org/a-1.tar.gz","hashes":{}},{"url":"a-2.tar.gz"}]}"#
            )
            .unwrap(),
            r#"{"name":"a","files":[{"filename":"a-1.tar.gz","url":"here/files.pythonhosted.org/a-1.tar.gz","hashes":{}},{"url":"a-2.tar.gz"}]}"#
        );
        assert_eq!(moved("npm", r#"{"versions":{}}"#), None, "npm wants the public address");
        assert_eq!(moved("pypi", "not a listing"), None);
    }

    #[test]
    fn every_ecosystem_is_complete_and_distinct() {
        let (mut ids, mut hosts) = (HashSet::new(), HashSet::new());
        for e in ALL {
            assert!(ids.insert(e.id()), "duplicate id {}", e.id());
            // What is added to a program belongs to no project, so nothing marks one.
            assert!(!e.name().is_empty() && e.manifests().is_empty() == e.add_on().is_some(), "{} is incomplete", e.id());
            // Without a registry there is nothing to stand in for, and nothing to protect.
            assert_eq!(e.passes_through(), e.id() != "swift" && e.add_on().is_none(), "{}", e.id());
            assert!(
                e.passes_through() || (e.registries().is_empty() && e.aliases().is_empty() && e.signed_by().is_none() && e.is_outside("a")),
                "{}",
                e.id()
            );
            for h in e.hosts() {
                assert_eq!(*h, h.to_ascii_lowercase());
                assert!(hosts.insert(*h), "{h} belongs to two ecosystems");
            }
            for (a, h) in e.aliases() {
                assert!(hosts.insert(*a) && e.hosts().contains(h), "{a}");
            }
            assert!(e.registries().iter().flat_map(|r| r.hosts).all(|h| e.hosts().contains(h)));
        }
    }

    #[test]
    fn every_ecosystem_survives_foreign_input_and_orders_versions() {
        for e in ALL {
            for body in [&b""[..], b"{", b"[]", b"null", b"<a>", b"\xff\xfe", b"{\"versions\":3}", b"<versions><version>"] {
                if let Some(l) = e.parse(body) {
                    let _ = e.hide(body, &vec![true; l.releases.len()]);
                }
                let _ = e.localize(body);
                let _ = e.contents(body);
                let _ = e.mirror_file(body, "1.0.0", "x-1.0.0.crate");
                let _ = e.proof(body, "x", "1.0.0", "x");
                let _ = e.present(body, "text/html");
                for file in e.lockfiles() {
                    let _ = e.locked(file, body);
                    let _ = e.stamps(file, body);
                }
                for cache in e.caches().iter().chain(e.installed().iter().map(|i| &i.packages)) {
                    let _ = e.cached(cache, "a/b/c", body);
                }
            }
            // Every file name that any ecosystem reads, cut in the middle of what it looks for.
            let settings =
                ALL.iter().flat_map(|e| e.home_settings().iter().chain(e.hidden_settings())).map(|f| f.rsplit('/').next().unwrap());
            let files = [
                ".npmrc",
                "bunfig.toml",
                "pnpm-workspace.yaml",
                "pip.ini",
                "pyproject.toml",
                "Pipfile",
                "requirements.txt",
                "pom.xml",
                "a.gradle.kts",
            ];
            for file in settings.chain(files).chain(ALL.iter().flat_map(|e| e.lockfiles().iter().copied())) {
                for body in [
                    &b""[..],
                    b"\xff\xfe",
                    b"{\"_meta\":3",
                    b"<repositories><repository><url>",
                    b"maven { url '",
                    b"maven(\"\xc3\xa9\\",
                    b"}}})))'\"/*",
                    b"[[\na = [\"",
                    b"  '\xc3\xa9: x\n\"",
                    b"-i",
                    b"https:///-/",
                    b"https://\xc3\xa9/-/.tgz __archiveUrl=%",
                    b"registry \"",
                    b"=\n[\n#",
                ] {
                    let found = e.repositories(file, body);
                    assert!(found.windows(2).all(|w| w[0] < w[1]), "{} {file}", e.id());
                }
                let _ = e.is_settings(file);
            }
            assert_eq!(e.compare("1.10.0", "1.9.0"), Ordering::Greater, "{}", e.id());
            assert_eq!(e.compare("1.0.0", "1.0.0"), Ordering::Equal, "{}", e.id());
            assert!(!e.is_preview("1.0.0") && e.is_preview(if e.id() == "pypi" { "1.0.0rc1" } else { "1.0.0-rc.1" }), "{}", e.id());
            for host in e.hosts() {
                assert_eq!(classify(*e, host, "/a/../b"), Request::Unrecognized);
                assert_eq!(classify(*e, host, "//a/-/a-1.0.0.tgz"), Request::Unrecognized);
                assert_eq!(classify(*e, host, "/a/%2e%2e/b"), Request::Unrecognized);
                assert_eq!(classify(*e, host, "/a%252fb"), Request::Unrecognized);
            }
        }
    }

    #[test]
    fn finds_ecosystem_by_exact_host() {
        assert_eq!(for_host("Registry.npmjs.org").map(|(e, h)| (e.id(), h)), Some(("npm", "registry.npmjs.org")));
        assert_eq!(
            for_host("registry.Yarnpkg.com").map(|(e, h)| (e.id(), h)),
            Some(("npm", "registry.npmjs.org")),
            "the same registry under another name"
        );
        assert!(for_host("evil-registry.npmjs.org").is_none());
        assert!(for_host("example.com").is_none());
    }
}
