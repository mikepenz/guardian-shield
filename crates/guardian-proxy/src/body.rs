//! Response and request bodies. Packages are never held in memory as a whole.

use crate::Error;
use aws_lc_rs::digest::Context;
use bytes::Bytes;
use guardian_core::Reason;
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

/// Something that a whole file has to live up to.
pub trait Seal: Send + Sync {
    fn update(&mut self, data: &Bytes);
    fn finish(self: Box<Self>) -> Result<(), Failure>;
}

/// Why a file was not handed over whole, as it stands in the database.
pub struct Failure {
    pub result: &'static str,
    pub detail: String,
}

/// The checksum so far and the expected one.
pub struct Sum(pub Context, pub Vec<u8>);

impl Seal for Sum {
    fn update(&mut self, data: &Bytes) {
        self.0.update(data);
    }
    fn finish(self: Box<Self>) -> Result<(), Failure> {
        if self.0.finish().as_ref() == self.1 {
            Ok(())
        } else {
            Err(Failure { result: Reason::BadSignature.id(), detail: "checksum".into() })
        }
    }
}

/// Called once with the outcome and the size of what came.
type Done = Box<dyn FnOnce(Result<(), Failure>, u64) + Send + Sync>;

/// Streams a package while checking it. The last piece is held back until all is right, so a client can never receive a
/// complete file that was tampered with.
pub struct Checked {
    pub inner: Incoming,
    /// `None` when there is nothing to compare with.
    pub seal: Option<Box<dyn Seal>>,
    pub held: Option<Bytes>,
    /// How much came so far.
    pub size: u64,
    /// Not called when the client gives up early.
    pub done: Option<Done>,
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
                    self.size += data.len() as u64;
                    if let Some(seal) = &mut self.seal {
                        seal.update(&data);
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
                    let outcome = self.seal.take().map_or(Ok(()), Seal::finish);
                    let ok = outcome.is_ok();
                    if let Some(done) = self.done.take() {
                        done(outcome, self.size);
                    }
                    return Poll::Ready(if ok {
                        self.held.take().map(|h| Ok(Frame::data(h)))
                    } else {
                        Some(Err("the file is not the one that was published".into()))
                    });
                }
            }
        }
    }
}
