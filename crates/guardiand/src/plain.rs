//! Connections without encryption, to servers that are known to have packages. Those are refused, since anyone on the way
//! could change them, or sent on to `https://` where a registry's tools start there. Everything else on such a server
//! is passed on.

use crate::{containers, repositories::Repositories};
use bytes::Bytes;
use guardian_core::{Reason, store::Event};
use guardian_proxy::{Error, Origin, now, server::Rewind};
use std::{net::SocketAddr, sync::Arc};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::TcpStream,
};

const HEAD: usize = 65_536;

/// Where a connection was going.
pub enum Target {
    Address(String, u16),
    Container(SocketAddr),
}

/// The first request decides for its connection: tools ask one server for packages, or for something else.
pub async fn route<S>(
    mut stream: S,
    target: Target,
    store: &guardian_core::Store,
    known: &Repositories,
    origin: Arc<dyn Origin>,
) -> Result<(), Error>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let mut first = Vec::with_capacity(2048);
    let whole = |b: &[u8]| b.windows(4).any(|w| w == b"\r\n\r\n");
    let read = tokio::time::timeout(crate::PATIENCE, async {
        while !whole(&first) && first.len() < HEAD && is_http(&first) {
            if stream.read_buf(&mut first).await? == 0 {
                return Ok::<_, std::io::Error>(false);
            }
        }
        Ok(true)
    });
    if !read.await.map_err(|_| "its request took too long")?? {
        return Ok(());
    }
    let text = String::from_utf8_lossy(&first).into_owned();
    let asked = request(&text);
    // What cannot be read could ask for a package. In a container it can be another protocol, for any server.
    if is_http(&first) && asked.is_none() && (matches!(target, Target::Address(..)) || !first.starts_with(b"PRI ")) {
        return Err("its request cannot be read".into());
    }
    let (address, port) = match &target {
        Target::Address(address, port) => (address.clone(), *port),
        // The packet filter would have to be asked for the port, which is slow. The request says it too.
        Target::Container(_) => (String::new(), asked.as_ref().and_then(|r| r.port).unwrap_or(80)),
    };
    let policy = store.policy();
    if policy.require_https
        && !policy.off
        && let Some(Asked { host, path, .. }) = asked
        && let host = host.unwrap_or(&address)
        && let Some((eco, package, version)) = known.asks(host, port, path)
    {
        if let Some(address) = https(host, port, path) {
            let head = format!("HTTP/1.1 301 Moved Permanently\r\nLocation: {address}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            stream.write_all(head.as_bytes()).await?;
            return Ok(stream.shutdown().await?);
        }
        let name = guardian_registry::by_id(eco).map_or(eco, |e| e.name());
        let what = if package.is_empty() { format!("http://{host}") } else { package.clone() };
        let text = Reason::Insecure.explain(name, &what, &version, now());
        let (project, tool) = origin.resolve();
        guardian_log::info!(package, version, ecosystem = eco, host, project, tool, "blocked without encryption");
        store.record(Event {
            at: now(),
            eco,
            package,
            version,
            result: Reason::Insecure.id(),
            detail: host.into(),
            project,
            tool,
            ..Default::default()
        });
        let body = serde_json::json!({ "error": text }).to_string();
        // Gradle shows only the status line, others only the content.
        let head =
            format!("HTTP/1.1 403 {text}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
        stream.write_all(format!("{head}{body}").as_bytes()).await?;
        return Ok(stream.shutdown().await?);
    }
    let mut upstream = match target {
        Target::Address(address, port) => TcpStream::connect((address, port)).await?,
        // As with TLS: a name must not lead to what only this Mac can reach.
        Target::Container(peer) => {
            let named = match asked.and_then(|a| a.host) {
                Some(host) => containers::public(host, port).await,
                None => None,
            };
            match named {
                Some(all) => TcpStream::connect(&all[..]).await?,
                None => {
                    let to = tokio::task::spawn_blocking(move || containers::destination(peer)).await?;
                    TcpStream::connect(to.ok_or("the original address is not known")?).await?
                }
            }
        }
    };
    tokio::io::copy_bidirectional(&mut Rewind { first: Bytes::from(first), inner: stream }, &mut upstream).await?;
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Asked<'a> {
    host: Option<&'a str>,
    port: Option<u16>,
    path: &'a str,
}

/// Where a request for a package of a public registry goes on, if its tools start without encryption.
fn https(host: &str, port: u16, path: &str) -> Option<String> {
    let (eco, host) = guardian_registry::for_host(host).filter(|_| port == 80)?;
    let plain = path.starts_with('/') && !path.contains(|c: char| c.is_ascii_control());
    (eco.moves_to_https() && plain).then(|| format!("https://{host}{path}"))
}

/// Whether this can be the start of a request, as far as it was read.
fn is_http(b: &[u8]) -> bool {
    let word = b.iter().position(|c| *c == b' ').unwrap_or(b.len());
    word <= 20 && b[..word].iter().all(|c| c.is_ascii_uppercase() || *c == b'-')
}

/// What a request names.
fn request(text: &str) -> Option<Asked<'_>> {
    let mut lines = text.split_once("\r\n\r\n")?.0.split("\r\n");
    let mut words = lines.next()?.split(' ');
    let (_, target, version) = (words.next()?, words.next()?, words.next()?);
    if !version.starts_with("HTTP/1.") {
        return None;
    }
    let host = lines.find_map(|l| l.split_once(':').filter(|(n, _)| n.eq_ignore_ascii_case("host"))).map(|(_, h)| h.trim());
    // Some clients name the whole address.
    let (host, path) = match target.get(..7).filter(|s| s.eq_ignore_ascii_case("http://")) {
        Some(_) => target[7..].find('/').map(|i| target[7..].split_at(i)).map_or((Some(&target[7..]), "/"), |(h, p)| (Some(h), p)),
        None => (host, target),
    };
    let parts = host.map(|h| h.rsplit_once(':').and_then(|(h, p)| Some((h, Some(p.parse().ok()?)))).unwrap_or((h, None)));
    Some(Asked { host: parts.map(|p| p.0), port: parts.and_then(|p| p.1), path })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_packages_of_tools_that_start_without_encryption_move_on() {
        let path = "/package/split-1.0.tar.gz";
        assert_eq!(https("hackage.haskell.org", 80, path).unwrap(), "https://hackage.haskell.org/package/split-1.0.tar.gz");
        // Always to the registry's own name, never to what the request says.
        assert_eq!(https("Hackage.Haskell.org.", 80, path).unwrap(), "https://hackage.haskell.org/package/split-1.0.tar.gz");
        for (host, port, path) in [
            ("registry.npmjs.org", 80, "/a"),
            ("hackage.acme.test", 80, path),
            ("hackage.haskell.org", 8080, path),
            ("hackage.haskell.org", 80, "/a\nSet: 1"),
        ] {
            assert_eq!(https(host, port, path), None, "{host}{path}");
        }
    }

    #[test]
    fn reads_what_a_request_asks_for() {
        for (text, expected) in [
            ("GET /a/b?c HTTP/1.1\r\nAccept: x\r\nhOst: N.test:8081\r\n\r\nbody", Some((Some("N.test"), Some(8081), "/a/b?c"))),
            ("GET http://n.test:80/a HTTP/1.1\r\nHost: other\r\n\r\n", Some((Some("n.test"), Some(80), "/a"))),
            ("GET / HTTP/1.0\r\n\r\n", Some((None, None, "/"))),
            ("GET / HTTP/1.1\r\nHost: n", None),
            ("SSH-2.0-x\r\n\r\n", None),
        ] {
            assert_eq!(request(text), expected.map(|(host, port, path)| Asked { host, port, path }), "{text}");
        }
        for (start, http) in
            [("", true), ("GE", true), ("GET /a", true), ("M-SEARCH * ", true), ("SSH-2.0-x", false), ("\x16\x03", false), ("get /", false)]
        {
            assert_eq!(is_http(start.as_bytes()), http, "{start}");
        }
    }
}
