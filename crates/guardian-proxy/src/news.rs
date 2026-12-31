//! Asks the feeds that a person turned on, each as often as it says, and only for what changed.

use crate::{
    Upstream,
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
pub async fn ask(store: &Store, upstream: &Upstream, feed: &dyn Feed) -> Result<(), crate::Error> {
    if !store.feed_on(feed)? {
        return Ok(());
    }
    let (at_key, tag_key) = (format!("news_at:{}", feed.id()), format!("news_etag:{}", feed.id()));
    let at = store.state(&at_key)?.and_then(|t| t.parse::<i64>().ok()).unwrap_or(0);
    // A time ahead of now means that the clock was wrong then.
    if at <= now() && now() - at < feed.interval() {
        return Ok(());
    }
    // As if asked long enough ago to try again soon, until it has worked.
    store.set_state(&at_key, &(now() - feed.interval() + RETRY).to_string())?;
    // Have I Been Pwned refuses a request that does not say what sends it.
    let mut request = Request::get(feed.url()).header(header::USER_AGENT, "Guardian-Shield").header(header::ACCEPT_ENCODING, "gzip");
    if let Some(tag) = store.state(&tag_key)?.filter(|t| !t.is_empty()) {
        request = request.header(header::IF_NONE_MATCH, tag);
    }
    let r = upstream.send(request.body(Body::Empty)?).await?;
    if r.status() != StatusCode::NOT_MODIFIED {
        if r.status() != StatusCode::OK {
            return Err(format!("it answered {}", r.status()).into());
        }
        let tag = etag(&r);
        let packed = r.headers().get(header::CONTENT_ENCODING).is_some_and(|e| e == "gzip");
        let body = Limited::new(r.into_body(), 32 << 20).collect().await?.to_bytes();
        let items = feed.parse(&unpack(&body, packed)?).ok_or("the list could not be read")?;
        tokio::task::block_in_place(|| store.set_news(feed, &items, now()))?;
        store.set_state(&tag_key, &tag)?;
    }
    store.set_state(&at_key, &now().to_string())?;
    Ok(())
}
