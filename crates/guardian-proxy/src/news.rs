//! Asks the feeds that a person turned on, each as often as it says, and downloads a list only when it changed.
//!
//! What came is kept in the database, with when it was asked and what the server called that version of the list, so a
//! restart asks for nothing again. A server that names its versions is asked whether there is a newer one, and answers
//! without the list if there is not. For one that does not, a feed may name a small question whose answer changes when
//! the list does.

use crate::{
    Error, Upstream,
    body::Body,
    now,
    sync::{etag, unpack},
};
use guardian_core::Store;
use guardian_registry::news::{ALL, Feed};
use http::{Request, StatusCode, header};
use http_body_util::{BodyExt, Limited};
use std::{sync::Arc, time::Duration};

/// How often it looks whether a question is due, so that a feed that was just turned on is soon there.
const LOOK: Duration = Duration::from_secs(10);
/// Seconds until the next try after a question failed.
const RETRY: i64 = 600;

pub async fn run(store: Arc<Store>, upstream: Upstream) {
    loop {
        for feed in ALL {
            if let Err(e) = ask(&store, &upstream, *feed).await {
                guardian_log::warn!("{} could not be updated: {e}", feed.name());
            }
        }
        tokio::time::sleep(LOOK).await;
    }
}

/// Asks one feed, if it is on and due.
pub async fn ask(store: &Store, upstream: &Upstream, feed: &dyn Feed) -> Result<(), Error> {
    if !store.feed_on(feed)? {
        return Ok(());
    }
    let at = store.state(&format!("news_at:{}", feed.id()))?.and_then(|t| t.parse::<i64>().ok()).unwrap_or(0);
    // A time ahead of now means that the clock was wrong then.
    if at <= now() && now() - at < feed.interval() {
        return Ok(());
    }
    // As if asked long enough ago to try again soon, until it has worked.
    store.news_asked(feed, now() - feed.interval() + RETRY)?;
    let known = store.state(&format!("news_etag:{}", feed.id()))?.unwrap_or_default();
    let newest = match feed.latest() {
        Some(url) => {
            let (body, _) = get(upstream, url, "").await?.ok_or("it sent no answer")?;
            let newest = String::from_utf8_lossy(&body).into_owned();
            if newest == known {
                store.news_asked(feed, now())?;
                return Ok(());
            }
            Some(newest)
        }
        None => None,
    };
    if let Some((body, tag)) = get(upstream, feed.url(), if newest.is_some() { "" } else { &known }).await? {
        let items = feed.parse(&body).ok_or("the list could not be read")?;
        tokio::task::block_in_place(|| store.set_news(feed, &items, newest.as_deref().unwrap_or(&tag), now()))?;
    }
    store.news_asked(feed, now())?;
    Ok(())
}

/// What an address holds and the name of that version, or nothing if it is still the version that `known` names.
async fn get(upstream: &Upstream, url: &str, known: &str) -> Result<Option<(Vec<u8>, String)>, Error> {
    // Have I Been Pwned refuses a request that does not say what sends it.
    let mut request = Request::get(url).header(header::USER_AGENT, "Guardian-Shield").header(header::ACCEPT_ENCODING, "gzip");
    if !known.is_empty() {
        request = request.header(header::IF_NONE_MATCH, known);
    }
    let r = upstream.send(request.body(Body::Empty)?).await?;
    if r.status() == StatusCode::NOT_MODIFIED && !known.is_empty() {
        return Ok(None);
    }
    if r.status() != StatusCode::OK {
        return Err(format!("it answered {}", r.status()).into());
    }
    let tag = etag(&r);
    let packed = r.headers().get(header::CONTENT_ENCODING).is_some_and(|e| e == "gzip");
    let body = Limited::new(r.into_body(), 32 << 20).collect().await?.to_bytes();
    Ok(Some((unpack(&body, packed)?, tag)))
}
