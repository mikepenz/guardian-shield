//! Gives large blocks back to macOS as soon as they are freed. Its own allocator keeps them for later, so that one 30 MB
//! listing would leave a background service at over 100 MB for good.

use std::{
    alloc::{GlobalAlloc, Layout, System},
    ptr,
};

pub struct Allocator;

/// Asks macOS to take back what its allocator keeps for later.
pub fn release() {
    unsafe extern "C" {
        fn malloc_zone_pressure_relief(zone: *mut libc::c_void, goal: usize) -> usize;
    }
    // SAFETY: no zone means all zones, and a goal of 0 means as much as possible.
    unsafe { malloc_zone_pressure_relief(ptr::null_mut(), 0) };
}

const LARGE: usize = 128 << 10;
/// Mapped memory starts at a page. Nothing here needs more, but such a layout would go to the system allocator.
const PAGE: usize = 4096;

fn mapped(l: Layout) -> bool {
    l.size() >= LARGE && l.align() <= PAGE
}

// SAFETY: the same layout is passed to `alloc` and `dealloc`, so both take the same path. New mappings are zeroed, page
// aligned and used by nobody else.
unsafe impl GlobalAlloc for Allocator {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        if !mapped(l) {
            return unsafe { System.alloc(l) };
        }
        let p =
            unsafe { libc::mmap(ptr::null_mut(), l.size(), libc::PROT_READ | libc::PROT_WRITE, libc::MAP_ANON | libc::MAP_PRIVATE, -1, 0) };
        if p == libc::MAP_FAILED { ptr::null_mut() } else { p.cast() }
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        if mapped(l) { unsafe { self.alloc(l) } } else { unsafe { System.alloc_zeroed(l) } }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        if mapped(l) {
            unsafe { libc::munmap(p.cast(), l.size()) };
        } else {
            unsafe { System.dealloc(p, l) }
        }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, size: usize) -> *mut u8 {
        // SAFETY: the caller guarantees that the new size is valid for this alignment.
        let new = unsafe { Layout::from_size_align_unchecked(size, l.align()) };
        if !mapped(l) && !mapped(new) {
            return unsafe { System.realloc(p, l, size) };
        }
        let q = unsafe { self.alloc(new) };
        if !q.is_null() {
            unsafe {
                ptr::copy_nonoverlapping(p, q, l.size().min(size));
                self.dealloc(p, l);
            }
        }
        q
    }
}

#[cfg(test)]
mod tests {
    #[global_allocator]
    static ALLOCATOR: super::Allocator = super::Allocator;

    #[test]
    fn growing_and_shrinking_across_the_limit_keeps_the_content() {
        let mut v: Vec<u32> = Vec::new();
        for i in 0..1_000_000 {
            v.push(i);
        }
        v.truncate(1000);
        v.shrink_to_fit();
        v.extend(1000..500_000);
        assert!(v.iter().enumerate().all(|(i, x)| i as u32 == *x));
        assert!(vec![0u8; 3 << 20].iter().all(|b| *b == 0));
    }
}
