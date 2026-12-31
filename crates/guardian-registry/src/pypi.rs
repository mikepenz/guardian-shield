//! PyPI, used by pip and uv.

mod import;
mod repositories;

mod pins;
use crate::{
    Address, Algorithm, Cache, Ecosystem, Listing, Open, Pin, Proof, Registry, Release, Request,
    json::{self, Entries, Writer, items},
    text,
};
use serde::Deserialize;
use std::{borrow::Cow, cmp::Ordering, collections::HashSet, fmt::Write, str::FromStr};

pub struct PyPi;

const JSON: &str = "application/vnd.pypi.simple.v1+json";

/// One file of a listing. Files can be added to an old version later, so each has its own date.
#[derive(Deserialize)]
struct File<'a> {
    #[serde(borrow)]
    filename: Cow<'a, str>,
    #[serde(borrow)]
    url: Cow<'a, str>,
    #[serde(borrow, rename = "upload-time")]
    upload_time: Option<Cow<'a, str>>,
    #[serde(borrow, rename = "requires-python")]
    requires_python: Option<Cow<'a, str>>,
    hashes: Hashes<'a>,
}

#[derive(Deserialize)]
struct Hashes<'a> {
    #[serde(borrow)]
    sha256: Option<Cow<'a, str>>,
}

/// Name and version of `my_pkg-1.0-py3-none-any.whl` or `my-pkg-1.0.tar.gz`.
fn split(file: &str) -> Option<(&str, &str)> {
    if let Some(wheel) = file.strip_suffix(".whl") {
        let mut parts = wheel.split('-');
        return Some((parts.next()?, parts.next()?));
    }
    [".tar.gz", ".zip", ".tar.bz2", ".tgz", ".tar.xz"].iter().find_map(|s| file.strip_suffix(s))?.rsplit_once('-')
}

/// One link of an HTML listing. Many mirrors have nothing else.
struct Link {
    name: String,
    href: String,
    sha256: Option<String>,
    python: Option<String>,
    yanked: Option<String>,
}

fn links(html: &str) -> impl Iterator<Item = Link> {
    let mut rest = html;
    std::iter::from_fn(move || {
        loop {
            let at = rest.find("<a ").or_else(|| rest.find("<A "))?;
            let (tag, after) = rest[at + 3..].split_once('>')?;
            let (text, after) = after.split_once("</").unwrap_or((after, ""));
            rest = after;
            let value = |name: &str| {
                let v = &tag[tag.find(&format!("{name}=\""))? + name.len() + 2..];
                Some(unescape(&v[..v.find('"')?]))
            };
            let Some(url) = value("href") else { continue };
            let (href, fragment) = url.split_once('#').unwrap_or((&url, ""));
            let link = Link {
                name: unescape(text.trim()),
                href: href.to_owned(),
                sha256: fragment.split('&').find_map(|f| f.strip_prefix("sha256=")).map(str::to_owned),
                python: value("data-requires-python"),
                yanked: value("data-yanked"),
            };
            return Some(link);
        }
    })
}

/// The public address of a file. Most mirrors keep the unique part of it. The others get the general form, which
/// leads to the same file for everyone.
fn public_url(name: &str, href: &str) -> Option<String> {
    let parts: Vec<&str> = href.split('/').collect();
    let hash = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| b.is_ascii_hexdigit());
    if let [.., a, b, c, _] = parts[..]
        && hash(a, 2)
        && hash(b, 2)
        && hash(c, 60)
    {
        return Some(format!("https://files.pythonhosted.org/packages/{a}/{b}/{c}/{name}"));
    }
    let (package, _) = split(name)?;
    let kind = if let Some(wheel) = name.strip_suffix(".whl") { wheel.rsplit('-').nth(2)? } else { "source" };
    Some(format!("https://files.pythonhosted.org/packages/{kind}/{}/{package}/{name}", package.get(..1)?))
}

fn files<'a>(doc: &Entries<'a>) -> Option<Vec<&'a str>> {
    items(doc.get("files")?)
}

impl PyPi {
    /// The JSON form of an HTML listing. `url` says where a file is, given its name and link, or leaves it out.
    fn html(&self, body: &[u8], url: impl Fn(&str, &str) -> Option<String>) -> Option<Vec<u8>> {
        let html = std::str::from_utf8(body).ok().filter(|h| h.contains('<'))?;
        let files: Vec<_> = links(html)
            .filter_map(|l| {
                let hashes = l.sha256.map_or(serde_json::json!({}), |h| serde_json::json!({ "sha256": h }));
                let yanked = l.yanked.map_or(false.into(), |why| if why.is_empty() { true.into() } else { serde_json::Value::from(why) });
                let mut f = serde_json::json!({"filename": l.name, "url": url(&l.name, &l.href)?, "hashes": hashes, "yanked": yanked});
                if let Some(p) = l.python {
                    f["requires-python"] = p.into();
                }
                Some(f)
            })
            .collect();
        let name = files.first().and_then(|f| split(f["filename"].as_str()?)).map(|(n, _)| self.normalize(n)).unwrap_or_default();
        Some(serde_json::json!({"meta": {"api-version": "1.0"}, "name": name, "files": files}).to_string().into_bytes())
    }
}

impl Ecosystem for PyPi {
    fn id(&self) -> &'static str {
        "pypi"
    }
    fn name(&self) -> &'static str {
        "Python"
    }
    fn osv(&self) -> &'static str {
        "PyPI"
    }
    fn hosts(&self) -> &'static [&'static str] {
        &["pypi.org", "files.pythonhosted.org"]
    }
    fn page(&self, package: &str, version: &str) -> String {
        crate::address("https://pypi.org/project", &[package, version])
    }
    fn manifests(&self) -> &'static [&'static str] {
        &["pyproject.toml", "requirements.txt"]
    }
    fn declares(&self, path: &str) -> bool {
        pins::declares(path)
    }
    fn unpinned(&self, path: &str, text: &str) -> Vec<Open> {
        pins::unpinned(path, text)
    }

    /// `My.Pkg__x` and `my-pkg-x` are the same package.
    fn normalize(&self, package: &str) -> String {
        let mut out = String::with_capacity(package.len());
        for c in package.chars() {
            match c {
                '-' | '_' | '.' if out.ends_with('-') => {}
                '-' | '_' | '.' => out.push('-'),
                c => out.push(c.to_ascii_lowercase()),
            }
        }
        out
    }

    fn is_preview(&self, version: &str) -> bool {
        pep440_rs::Version::from_str(version).is_ok_and(|v| v.any_prerelease())
    }
    fn compare(&self, a: &str, b: &str) -> Ordering {
        use pep440_rs::Version;
        match (Version::from_str(a), Version::from_str(b)) {
            (Ok(a), Ok(b)) => a.cmp(&b),
            (Ok(_), Err(_)) => Ordering::Greater,
            (Err(_), Ok(_)) => Ordering::Less,
            _ => a.cmp(b),
        }
    }

    fn classify(&self, host: &str, path: &str) -> Request {
        if host == "pypi.org" {
            return match path.strip_prefix("/simple/").map(|p| p.strip_suffix('/').unwrap_or(p)) {
                Some("") | None => Request::Other,
                Some(p) if p.contains('/') => Request::Unrecognized,
                Some(p) => Request::Listing { package: self.normalize(p), checksum: None },
            };
        }
        let file = path.rsplit('/').next().unwrap_or_default();
        let base = file.strip_suffix(".metadata").or_else(|| file.strip_suffix(".asc")).unwrap_or(file);
        match split(base) {
            Some((name, version)) if path.starts_with("/packages/") && !name.is_empty() => {
                Request::Artifact { package: self.normalize(name), version: version.into(), file: file.into() }
            }
            _ => Request::Unrecognized,
        }
    }

    fn root(&self) -> (&'static str, &'static str) {
        ("pypi.org", "/simple/")
    }
    fn file_anywhere(&self, path: &str) -> Option<Request> {
        let file = path.rsplit('/').next()?;
        let found = self.classify("files.pythonhosted.org", &format!("/packages/{file}"));
        matches!(found, Request::Artifact { .. }).then_some(found)
    }

    fn is_package(&self, file: &str) -> bool {
        !file.ends_with(".metadata") && !file.ends_with(".asc")
    }
    fn listing_url(&self, package: &str) -> Option<(&'static str, String)> {
        Some(("pypi.org", format!("/simple/{package}/")))
    }
    fn listing_accept(&self, _client: &str) -> &'static str {
        JSON
    }

    fn lockfiles(&self) -> &'static [&'static str] {
        import::LOCKFILES
    }
    fn locked(&self, file: &str, body: &[u8]) -> Vec<Pin> {
        import::locked(file, body)
    }
    fn caches(&self) -> &'static [Cache] {
        import::CACHES
    }
    fn cached(&self, _cache: &Cache, path: &str, _body: &[u8]) -> Option<Pin> {
        import::cached(path)
    }
    fn is_settings(&self, file: &str) -> bool {
        repositories::is_settings(file)
    }
    fn home_settings(&self) -> &'static [&'static str] {
        repositories::HOME
    }
    fn repositories(&self, file: &str, body: &[u8]) -> Vec<Address> {
        repositories::repositories(file, body)
    }
    // The old name of the index.
    fn forwarders(&self) -> &'static [&'static str] {
        &["pypi.python.org"]
    }

    fn mounts(&self) -> &'static [(&'static str, &'static str)] {
        &[("_pypi", "pypi.org"), ("_pypi-files", "files.pythonhosted.org")]
    }
    fn relink(&self, body: &[u8], link: &dyn Fn(&str) -> Option<String>) -> Option<Vec<u8>> {
        let doc = Entries::parse(body)?;
        doc.get("files")?;
        let mut out = Vec::with_capacity(body.len() + 1024);
        let mut w = Writer::open(&mut out);
        for (key, value) in &doc.0 {
            if key != "files" {
                w.raw(key, value);
                continue;
            }
            let mut changed = Vec::new();
            for raw in items(value)? {
                let file = Entries::of(raw)?;
                let mut one = Vec::with_capacity(raw.len());
                let mut fields = Writer::open(&mut one);
                for (key, value) in &file.0 {
                    match (key == "url").then(|| link(&json::string(value)?)).flatten() {
                        Some(url) => serde_json::to_writer(fields.key(key), &url).ok()?,
                        None => fields.raw(key, value),
                    }
                }
                fields.close();
                changed.push(String::from_utf8(one).ok()?);
            }
            list(w.key(key), changed.iter().map(String::as_str));
        }
        w.close();
        Some(out)
    }

    fn registries(&self) -> &'static [Registry] {
        &[Registry { name: "PyPI", hosts: &["pypi.org", "files.pythonhosted.org"] }]
    }
    fn mirror_path(&self, host: &str, path: &str) -> Option<String> {
        (host == "pypi.org").then(|| path.strip_prefix("/simple/").filter(|p| !p.is_empty()).map(str::to_owned))?
    }
    fn mirror_index(&self, package: &str) -> Option<String> {
        Some(format!("{package}/"))
    }

    fn mirror_file(&self, index: &[u8], _version: &str, file: &str) -> Option<String> {
        let (base, extra) = [".metadata", ".asc"].into_iter().find_map(|e| Some((file.strip_suffix(e)?, e))).unwrap_or((file, ""));
        let href = match Entries::parse(index) {
            Some(doc) => files(&doc)?.into_iter().find_map(|raw| {
                let f: File = serde_json::from_str(raw).ok()?;
                (f.filename == base).then(|| f.url.split('#').next().unwrap_or_default().to_owned())
            })?,
            None => links(std::str::from_utf8(index).ok()?).find(|l| l.name == base)?.href,
        };
        Some(href + extra)
    }

    fn uniform<'a>(&self, body: &'a [u8]) -> Option<Cow<'a, [u8]>> {
        if Entries::parse(body).is_some() { Some(body.into()) } else { self.html(body, |_, href| Some(href.to_owned())).map(Into::into) }
    }
    fn localize<'a>(&self, body: &'a [u8]) -> Option<Cow<'a, [u8]>> {
        let mut out = Vec::with_capacity(body.len() + 1024);
        let Some(doc) = Entries::parse(body) else {
            return self.html(body, public_url).map(Into::into);
        };
        let mut w = Writer::open(&mut out);
        for (key, value) in &doc.0 {
            if key != "files" {
                w.raw(key, value);
                continue;
            }
            let mut changed = Vec::new();
            for raw in items(value)? {
                let file = Entries::of(raw)?;
                let name = json::string(file.get("filename")?)?;
                // Files we cannot place would lead around the checks.
                let Some(url) = public_url(&name, &json::string(file.get("url")?)?) else { continue };
                let mut one = Vec::with_capacity(raw.len());
                let mut fields = Writer::open(&mut one);
                for (key, value) in &file.0 {
                    if key == "url" {
                        serde_json::to_writer(fields.key(key), &url).ok()?;
                    } else {
                        fields.raw(key, value);
                    }
                }
                fields.close();
                changed.push(String::from_utf8(one).ok()?);
            }
            list(w.key(key), changed.iter().map(String::as_str));
        }
        w.close();
        Some(out.into())
    }

    fn parse(&self, body: &[u8]) -> Option<Listing> {
        let releases = files(&Entries::parse(body)?)?.into_iter().map(|raw| {
            let f: File = serde_json::from_str(raw).ok()?;
            let version = split(&f.filename).map_or("", |(_, v)| v).to_owned();
            Some(Release { version, published: f.upload_time.as_deref().and_then(text::rfc3339), file: Some(f.filename.into_owned()) })
        });
        Some(Listing { last_change: None, releases: releases.collect::<Option<_>>()? })
    }

    fn hide(&self, body: &[u8], hidden: &[bool]) -> Option<Vec<u8>> {
        let doc = Entries::parse(body)?;
        let files = files(&doc)?;
        let names = |hide: bool| -> HashSet<String> {
            files
                .iter()
                .zip(hidden)
                .filter(|(_, h)| **h == hide)
                .filter_map(|(f, _)| {
                    let f: File = serde_json::from_str(f).ok()?;
                    split(&f.filename).map(|(_, v)| v.to_owned())
                })
                .collect()
        };
        // A version disappears once none of its files are left.
        let (gone, left) = (names(true), names(false));
        let mut out = Vec::with_capacity(body.len());
        let mut w = Writer::open(&mut out);
        for (key, value) in &doc.0 {
            match key.as_ref() {
                "files" => {
                    let out = w.key(key);
                    list(out, files.iter().zip(hidden).filter(|(_, h)| !**h).map(|(f, _)| *f));
                }
                "versions" => {
                    let versions = items(value)?;
                    list(
                        w.key(key),
                        versions.into_iter().filter(|v| {
                            let v = v.trim_matches('"');
                            !gone.contains(v) || left.contains(v)
                        }),
                    );
                }
                _ => w.raw(key, value),
            }
        }
        w.close();
        Some(out)
    }

    fn present(&self, body: &[u8], client_accept: &str) -> Option<(Vec<u8>, &'static str)> {
        if client_accept.contains(JSON) || client_accept.contains("application/vnd.pypi.simple.latest+json") {
            return None;
        }
        let doc = Entries::parse(body)?;
        let mut html = String::from("<!DOCTYPE html><html><head><meta name=\"pypi:repository-version\" content=\"1.0\"></head><body>\n");
        for raw in files(&doc)? {
            let f: File = serde_json::from_str(raw).ok()?;
            let hash = f.hashes.sha256.as_deref().map(|h| format!("#sha256={}", escape(h))).unwrap_or_default();
            let _ = write!(html, "<a href=\"{}{hash}\"", escape(&f.url));
            if let Some(python) = &f.requires_python {
                let _ = write!(html, " data-requires-python=\"{}\"", escape(python));
            }
            let _ = writeln!(html, ">{}</a><br>", escape(&f.filename));
        }
        html.push_str("</body></html>\n");
        Some((html.into_bytes(), "text/html; charset=utf-8"))
    }

    fn proof(&self, listing: &[u8], _package: &str, _version: &str, file: &str) -> Option<Proof> {
        let mention = text::Mention::of(file);
        let sha256 = files(&Entries::parse(listing)?)?.into_iter().filter(|raw| mention.in_(raw.as_bytes())).find_map(|raw| {
            let f: File = serde_json::from_str(raw).ok()?;
            (f.filename == file).then_some(f.hashes.sha256?.into_owned())
        })?;
        Some(Proof { algorithm: Algorithm::Sha256, digest: text::hex(&sha256)?, signature: None })
    }
}

fn list<'a>(out: &mut Vec<u8>, items: impl Iterator<Item = &'a str>) {
    out.push(b'[');
    for (i, item) in items.enumerate() {
        if i > 0 {
            out.push(b',');
        }
        out.extend_from_slice(item.as_bytes());
    }
    out.push(b']');
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&#x27;", "'").replace("&amp;", "&")
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &[u8] = br#"{"files":[{"filename":"a_b-1.0.tar.gz","hashes":{"sha256":"00"},"url":"https://x/1","upload-time":"2024-01-01T00:00:00Z","requires-python":">=3.9"},{"filename":"a_b-1.0-py3-none-any.whl","hashes":{"sha256":"01"},"url":"https://x/2","upload-time":"2026-12-20T00:00:00Z"},{"filename":"a_b-2.0.tar.gz","hashes":{"sha256":"02"},"url":"https://x/3","upload-time":"2026-12-20T00:00:00Z"}],"name":"a-b","versions":["1.0","2.0"]}"#;

    #[test]
    fn requests() {
        let c = |h, p| crate::classify(&PyPi, h, p);
        assert_eq!(c("pypi.org", "/simple/My.Pkg__x/"), Request::Listing { package: "my-pkg-x".into(), checksum: None });
        assert_eq!(c("pypi.org", "/simple/"), Request::Other);
        assert_eq!(
            c("files.pythonhosted.org", "/packages/a/b/c/my_pkg-1.0-py3-none-any.whl.metadata"),
            Request::Artifact { package: "my-pkg".into(), version: "1.0".into(), file: "my_pkg-1.0-py3-none-any.whl.metadata".into() }
        );
        assert_eq!(c("files.pythonhosted.org", "/packages/a/b/c/odd"), Request::Unrecognized);
    }

    #[test]
    fn hides_files_added_later_to_an_old_version() {
        let out = PyPi.hide(DOC, &[false, true, true]).unwrap();
        let v: serde_json::Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(v["versions"], serde_json::json!(["1.0"]));
        assert_eq!(v["files"].as_array().unwrap().len(), 1);
        assert_eq!(PyPi.hide(DOC, &[false; 3]).unwrap(), DOC);
        let (html, _) = PyPi.present(&out, "text/html").unwrap();
        assert!(
            String::from_utf8(html)
                .unwrap()
                .contains(r#"<a href="https://x/1#sha256=00" data-requires-python="&gt;=3.9">a_b-1.0.tar.gz</a>"#)
        );
        assert!(PyPi.present(&out, JSON).is_none());
    }

    #[test]
    fn python_version_order() {
        for (a, b) in [("1.0rc1", "1.0"), ("1.0", "1.0.post1"), ("1.9", "1.10"), ("1.0.dev1", "1.0a1")] {
            assert_eq!(PyPi.compare(a, b), Ordering::Less, "{a} {b}");
        }
        assert_eq!(PyPi.compare("1.0", "1.0.0"), Ordering::Equal);
    }
}
