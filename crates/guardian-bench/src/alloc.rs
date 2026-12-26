//! An allocator that counts, while a measurement asks for it. Outside of one it costs a single relaxed load per call.

use std::{
    alloc::{GlobalAlloc, Layout, System},
    sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering::Relaxed},
};

static ON: AtomicBool = AtomicBool::new(false);
static CALLS: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);
/// Net bytes since counting started. Frees of older memory make it negative.
static LIVE: AtomicI64 = AtomicI64::new(0);
static PEAK: AtomicI64 = AtomicI64::new(0);

/// Install with `#[global_allocator] static A: guardian_bench::Counting = guardian_bench::Counting;`.
pub struct Counting;

fn grow(n: usize) {
    CALLS.fetch_add(1, Relaxed);
    BYTES.fetch_add(n as u64, Relaxed);
    let live = LIVE.fetch_add(n as i64, Relaxed) + n as i64;
    PEAK.fetch_max(live, Relaxed);
}

// SAFETY: every call is passed on to the system allocator unchanged.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        if ON.load(Relaxed) {
            grow(l.size());
        }
        unsafe { System.alloc(l) }
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        if ON.load(Relaxed) {
            grow(l.size());
        }
        unsafe { System.alloc_zeroed(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        if ON.load(Relaxed) {
            LIVE.fetch_sub(l.size() as i64, Relaxed);
        }
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, size: usize) -> *mut u8 {
        if ON.load(Relaxed) {
            // A resize counts as a call, and as the bytes it adds.
            CALLS.fetch_add(1, Relaxed);
            let diff = size as i64 - l.size() as i64;
            if diff > 0 {
                BYTES.fetch_add(diff as u64, Relaxed);
            }
            let live = LIVE.fetch_add(diff, Relaxed) + diff;
            PEAK.fetch_max(live, Relaxed);
        }
        unsafe { System.realloc(p, l, size) }
    }
}

/// What one run asked the allocator for.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Usage {
    pub calls: u64,
    pub bytes: u64,
    /// The most that was held at once, on top of what was held before.
    pub peak: u64,
}

/// Runs `f` and tells what it allocated. Only meaningful with [`Counting`] installed; otherwise all zero.
pub fn measure<T>(f: impl FnOnce() -> T) -> (T, Usage) {
    CALLS.store(0, Relaxed);
    BYTES.store(0, Relaxed);
    LIVE.store(0, Relaxed);
    PEAK.store(0, Relaxed);
    ON.store(true, Relaxed);
    let out = f();
    ON.store(false, Relaxed);
    let usage = Usage { calls: CALLS.load(Relaxed), bytes: BYTES.load(Relaxed), peak: PEAK.load(Relaxed).max(0) as u64 };
    (out, usage)
}
