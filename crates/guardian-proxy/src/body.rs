//! Response and request bodies. Packages are never held in memory as a whole.

use crate::Error;
use aws_lc_rs::digest::Context;
use bytes::Bytes;
use http_body::{Body as _, Frame, SizeHint};
use hyper::body::Incoming;
use std::{
    pin::Pin,
    task::{Context as Task, Poll, ready},
};

#[derive(Default)]
pub enum Body {
    #[default]
    Empty,
    Full(Bytes),
    Stream(Incoming),
    Checked(Box<Checked>),
}

/// Streams a package while computing its checksum. The last piece is held back until the checksum is right, so a client
/// can never receive a complete file that was tampered with.
pub struct Checked {
    pub inner: Incoming,
    /// Checksum so far and the expected one. `None` when there is nothing to compare with.
    pub digest: Option<(Context, Vec<u8>)>,
    pub held: Option<Bytes>,
    /// Called once with the outcome. Not called when the client gives up early.
    pub done: Option<Box<dyn FnOnce(bool) + Send + Sync>>,
}

impl From<Bytes> for Body {
    fn from(b: Bytes) -> Self {
        if b.is_empty() { Self::Empty } else { Self::Full(b) }
    }
}

impl http_body::Body for Body {
    type Data = Bytes;
    type Error = Error;

    fn poll_frame(mut self: Pin<&mut Self>, cx: &mut Task) -> Poll<Option<Result<Frame<Bytes>, Error>>> {
        match &mut *self {
            Self::Empty => Poll::Ready(None),
            Self::Full(b) => {
                let b = std::mem::take(b);
                *self = Self::Empty;
                Poll::Ready(Some(Ok(Frame::data(b))))
            }
            Self::Stream(s) => Pin::new(s).poll_frame(cx).map_err(Into::into),
            Self::Checked(c) => c.poll(cx),
        }
    }

    fn is_end_stream(&self) -> bool {
        match self {
            Self::Empty => true,
            Self::Full(_) => false,
            Self::Stream(s) => s.is_end_stream(),
            Self::Checked(c) => c.done.is_none(),
        }
    }

    fn size_hint(&self) -> SizeHint {
        match self {
            Self::Empty => SizeHint::with_exact(0),
            Self::Full(b) => SizeHint::with_exact(b.len() as u64),
            Self::Stream(s) => s.size_hint(),
            Self::Checked(c) => {
                let (mut hint, held) = (c.inner.size_hint(), c.held.as_ref().map_or(0, |h| h.len() as u64));
                if let Some(upper) = hint.upper() {
                    hint.set_upper(upper + held);
                }
                hint.set_lower(hint.lower() + held);
                hint
            }
        }
    }
}

impl Checked {
    fn poll(&mut self, cx: &mut Task) -> Poll<Option<Result<Frame<Bytes>, Error>>> {
        loop {
            if self.done.is_none() {
                return Poll::Ready(None);
            }
            match ready!(Pin::new(&mut self.inner).poll_frame(cx)) {
                Some(Ok(frame)) => {
                    // Trailers mean nothing to package managers.
                    let Ok(data) = frame.into_data() else { continue };
                    if data.is_empty() {
                        continue;
                    }
                    if let Some((context, _)) = &mut self.digest {
                        context.update(&data);
                    }
                    if let Some(previous) = self.held.replace(data) {
                        return Poll::Ready(Some(Ok(Frame::data(previous))));
                    }
                }
                Some(Err(e)) => {
                    self.done = None;
                    return Poll::Ready(Some(Err(e.into())));
                }
                None => {
                    let ok = self.digest.take().is_none_or(|(context, expected)| context.finish().as_ref() == expected);
                    if let Some(done) = self.done.take() {
                        done(ok);
                    }
                    return Poll::Ready(if ok { self.held.take().map(|h| Ok(Frame::data(h))) } else { Some(Err("the checksum does not match".into())) });
                }
            }
        }
    }
}
