//! A server that stands in for a public registry, such as the one of a company.
//!
//! Tools keep asking for the public address. We fetch from the mirror and answer in its place.

use crate::{Error, Upstream, body::Body};
use http::{
    HeaderMap, HeaderValue, Method, Request, Response, StatusCode, Uri,
    header::{self, AUTHORIZATION},
    uri::Authority,
};
use hyper::body::Incoming;
use std::sync::Arc;

pub struct Mirror {
    /// Without a slash at the end.
    url: String,
    authority: Authority,
    login: Option<HeaderValue>,
}

impl Mirror {
    /// `login` is a complete `Authorization` header. It is sent to this server only.
    pub fn new(url: &str, login: Option<&str>) -> Result<Self, Error> {
        let url = url.trim_end_matches('/');
        let uri: Uri = url.parse()?;
        let authority = uri.authority().filter(|a| uri.scheme_str() == Some("https") && !a.as_str().contains('@')).cloned();
        if uri.query().is_some() || url.contains('#') {
            return Err("the address of a mirror cannot contain ? or #".into());
        }
        let login = login.map(HeaderValue::from_str).transpose()?.map(|mut l| {
            l.set_sensitive(true);
            l
        });
        Ok(Self { url: url.to_owned(), authority: authority.ok_or("a mirror needs an https:// address without a password in it")?, login })
    }
}

impl Mirror {
    pub fn host(&self) -> &str {
        self.authority.host()
    }
    /// The host, with its port if the address has one.
    pub fn server(&self) -> &str {
        self.authority.as_str()
    }
}

/// One address on a mirror.
#[derive(Clone)]
pub struct Target {
    mirror: Arc<Mirror>,
    pub url: String,
}

/// What a mirror gets to see of a request. Everything else, above all tokens for the public registry, stays here.
const PASSED: [header::HeaderName; 7] = [
    header::ACCEPT,
    header::ACCEPT_ENCODING,
    header::USER_AGENT,
    header::RANGE,
    header::IF_RANGE,
    header::IF_NONE_MATCH,
    header::IF_MODIFIED_SINCE,
];

impl Target {
    pub fn new(mirror: Arc<Mirror>, path: &str) -> Self {
        let url = format!("{}/{path}", mirror.url);
        Self { mirror, url }
    }
    /// An address that a document of this mirror contains.
    pub fn link(&self, to: &str) -> Result<Self, Error> {
        Ok(Self { mirror: self.mirror.clone(), url: join(&self.url, to)? })
    }
    pub fn source(&self) -> &str {
        &self.mirror.url
    }

    /// Follows redirects itself, since mirrors often keep files in a storage service that tools know nothing about.
    pub async fn send(&self, upstream: &Upstream, method: &Method, headers: &HeaderMap) -> Result<Response<Incoming>, Error> {
        let mut url: Uri = self.url.parse()?;
        for _ in 0..5 {
            let mut request = Request::builder().method(method.clone()).uri(url.clone()).body(Body::Empty)?;
            for name in PASSED {
                if let Some(v) = headers.get(&name) {
                    // Some mirrors know only the older form of a listing and would answer with an error.
                    let any = v.to_str().ok().filter(|v| name == header::ACCEPT && !v.contains("*/*")).map(|v| format!("{v}, */*;q=0.1"));
                    let v = any.map(HeaderValue::try_from).transpose()?.unwrap_or_else(|| v.clone());
                    request.headers_mut().insert(name, v);
                }
            }
            if let Some(login) = self.mirror.login.as_ref().filter(|_| url.authority() == Some(&self.mirror.authority)) {
                request.headers_mut().insert(AUTHORIZATION, login.clone());
            }
            let response = upstream.send(request).await?;
            let status = response.status();
            if matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) {
                return Err(format!("the mirror refused access ({status})").into());
            }
            let Some(to) = response.headers().get(header::LOCATION).filter(|_| status.is_redirection()) else { return Ok(response) };
            url = join(&url.to_string(), to.to_str()?)?.parse()?;
        }
        Err("the mirror redirects too often".into())
    }
}

/// Resolves a link the way a browser does, but only to HTTPS.
fn join(base: &str, to: &str) -> Result<String, Error> {
    if to.starts_with("https://") {
        return Ok(to.to_owned());
    }
    let base = base.split(['?', '#']).next().unwrap_or_default();
    let (host, path) = base.strip_prefix("https://").ok_or("not https")?.split_once('/').unwrap_or((&base[8..], ""));
    if to.starts_with("//") || to.split('/').next().is_some_and(|p| p.contains(':')) {
        return Err("the mirror points to an address without HTTPS".into());
    }
    if to.starts_with('/') {
        return Ok(format!("https://{host}{to}"));
    }
    let (to, query) = to.find('?').map_or((to, ""), |i| to.split_at(i));
    let mut parts: Vec<&str> = path.rsplit_once('/').map_or(vec![], |(p, _)| p.split('/').collect());
    for p in to.split('/') {
        match p {
            "." => {}
            ".." => drop(parts.pop()),
            p => parts.push(p),
        }
    }
    Ok(format!("https://{host}/{}{query}", parts.join("/")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_links_only_to_https() {
        let base = "https://n.example/repo/simple/a/";
        for (to, url) in [
            ("https://x.example/f", "https://x.example/f"),
            ("/f?a=b", "https://n.example/f?a=b"),
            ("../../packages/f-1.whl", "https://n.example/repo/packages/f-1.whl"),
            ("../../../../../f", "https://n.example/f"),
            ("f?u=../x", "https://n.example/repo/simple/a/f?u=../x"),
        ] {
            assert_eq!(join(base, to).unwrap(), url);
        }
        for bad in ["http://x.example/f", "//x.example/f", "file:///etc/passwd"] {
            assert!(join(base, bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn accepts_only_plain_https_addresses() {
        assert_eq!(Mirror::new("https://nexus.example/repository/npm/", None).unwrap().url, "https://nexus.example/repository/npm");
        for bad in [
            "http://nexus.example/x",
            "https://me:pw@nexus.example/x",
            "https://nexus.example/x?a=b",
            "https://nexus.example/x#a",
            "nexus.example",
            "",
            "/x",
        ] {
            assert!(Mirror::new(bad, None).is_err(), "{bad}");
        }
        assert!(Mirror::new("https://nexus.example", Some("Bearer a\r\nx: y")).is_err());
    }
}
