// Allocator-level request region (scratch prototype, measured; not committed as generated code).
//
// While a request is being dispatched, small allocations (<= SMALL_MAX bytes) are bump-allocated from
// 64 KiB chunks carved out of one reserved virtual range. Every chunk counts its live blocks. A free of
// a region block decrements its chunk's count; a chunk goes back to the free list only when it is no
// longer the bump target AND its count is zero. So soundness does not depend on lifetime prediction:
// a block that outlives its request (a cache entry, a row, a delayed free) simply pins its chunk.
// Everything else (large blocks, allocations outside a dispatch) goes to mimalloc.
use std::alloc::{GlobalAlloc, Layout};
use std::cell::Cell;
use std::sync::atomic::{
    AtomicU32, AtomicUsize,
    Ordering::{Acquire, Relaxed, Release},
};

const CHUNK: usize = 64 * 1024;
const RESERVE: usize = 1 << 34; // 16 GiB of address space, committed lazily by the kernel
const SMALL_MAX: usize = 1024;

#[repr(C)]
struct ChunkHeader {
    live: AtomicU32,    // blocks allocated from this chunk and not yet freed
    current: AtomicU32, // 1 while it is some thread's bump target
    next_free: AtomicUsize,
}
const HEADER: usize = 64;

static BASE: AtomicUsize = AtomicUsize::new(0);
static TOP: AtomicUsize = AtomicUsize::new(0); // next never-used chunk offset
static FREE_LIST: AtomicUsize = AtomicUsize::new(0); // Treiber stack of reusable chunks (single-threaded server; kept atomic)
static ACTIVE: AtomicU32 = AtomicU32::new(0);
const COUNT: bool = true;
pub static STATS: [AtomicUsize; 6] = [const { AtomicUsize::new(0) }; 6]; // region allocs, region frees, chunks carved, chunks recycled, in-place grows, fallback allocs in region

thread_local! {
    static BUMP: Cell<(usize, usize)> = const { Cell::new((0, 0)) }; // (cursor, end) of this thread's current chunk
}

fn base() -> usize {
    let b = BASE.load(Acquire);
    if b != 0 {
        return b;
    }
    unsafe extern "C" {
        fn mmap(addr: *mut u8, len: usize, prot: i32, flags: i32, fd: i32, off: i64) -> *mut u8;
    }
    // PROT_READ|PROT_WRITE, MAP_PRIVATE|MAP_ANONYMOUS|MAP_NORESERVE
    let p = unsafe { mmap(std::ptr::null_mut(), RESERVE + CHUNK, 3, 0x02 | 0x20 | 0x4000, -1, 0) } as usize;
    assert!(p != usize::MAX && p != 0, "region reserve failed");
    let aligned = (p + CHUNK - 1) & !(CHUNK - 1);
    match BASE.compare_exchange(0, aligned, Release, Acquire) {
        Ok(_) => aligned,
        Err(other) => other,
    }
}

#[inline]
fn is_region(ptr: usize) -> bool {
    let b = BASE.load(Relaxed);
    b != 0 && ptr >= b && ptr < b + RESERVE
}
#[inline]
fn header(ptr: usize) -> &'static ChunkHeader {
    unsafe { &*((ptr & !(CHUNK - 1)) as *const ChunkHeader) }
}

fn release_chunk(chunk: usize) {
    let h = header(chunk);
    let mut head = FREE_LIST.load(Relaxed);
    loop {
        h.next_free.store(head, Relaxed);
        match FREE_LIST.compare_exchange_weak(head, chunk, Release, Relaxed) {
            Ok(_) => break,
            Err(x) => head = x,
        }
    }
}

fn fresh_chunk() -> usize {
    let mut head = FREE_LIST.load(Acquire);
    while head != 0 {
        let next = header(head).next_free.load(Relaxed);
        match FREE_LIST.compare_exchange_weak(head, next, Acquire, Acquire) {
            Ok(_) => {
                if COUNT {
                    STATS[3].fetch_add(1, Relaxed);
                }
                return head;
            }
            Err(x) => head = x,
        }
    }
    let b = base();
    let off = TOP.fetch_add(CHUNK, Relaxed);
    assert!(off + CHUNK <= RESERVE, "region reserve exhausted");
    if COUNT {
        STATS[2].fetch_add(1, Relaxed);
    }
    b + off
}

/// Retire this thread's bump chunk: it stops being a bump target, and is recycled now if empty.
fn retire_current() {
    BUMP.with(|bump| {
        let (cursor, _) = bump.get();
        if cursor != 0 {
            let chunk = (cursor - 1) & !(CHUNK - 1);
            let h = header(chunk);
            h.current.store(0, Release);
            if h.live.load(Acquire) == 0 && h.current.compare_exchange(0, 2, AcqRel2, Relaxed).is_ok() {
                release_chunk(chunk);
            }
        }
        bump.set((0, 0));
    });
}
#[allow(non_upper_case_globals)]
const AcqRel2: std::sync::atomic::Ordering = std::sync::atomic::Ordering::AcqRel;

unsafe fn bump_alloc(layout: Layout) -> *mut u8 {
    BUMP.with(|bump| {
        let (cursor, end) = bump.get();
        let align = layout.align();
        let start = (cursor + align - 1) & !(align - 1);
        if cursor != 0 && start + layout.size() <= end {
            bump.set((start + layout.size().max(1), end));
            header(start).live.fetch_add(1, Relaxed);
            return start as *mut u8;
        }
        // new chunk
        retire_current();
        let chunk = fresh_chunk();
        let h = unsafe { &*(chunk as *const ChunkHeader) };
        h.live.store(1, Relaxed);
        h.current.store(1, Relaxed);
        let start = (chunk + HEADER + align - 1) & !(align - 1);
        bump.set((start + layout.size().max(1), chunk + CHUNK));
        start as *mut u8
    })
}

pub struct Region;

unsafe impl GlobalAlloc for Region {
    #[inline]
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if ACTIVE.load(Relaxed) != 0 && layout.size() <= SMALL_MAX && layout.align() <= 64 {
            if COUNT {
                STATS[0].fetch_add(1, Relaxed);
            }
            return unsafe { bump_alloc(layout) };
        }
        if ACTIVE.load(Relaxed) != 0 {
            if COUNT {
                STATS[5].fetch_add(1, Relaxed);
            }
        }
        unsafe { mimalloc::MiMalloc.alloc(layout) }
    }
    #[inline]
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        let p = ptr as usize;
        if !is_region(p) {
            return unsafe { mimalloc::MiMalloc.dealloc(ptr, layout) };
        }
        if COUNT {
            STATS[1].fetch_add(1, Relaxed);
        }
        let h = header(p);
        // Freeing the most recent block of this thread's bump chunk rewinds the cursor (LIFO temporaries).
        BUMP.with(|bump| {
            let (cursor, end) = bump.get();
            if cursor == p + layout.size().max(1) {
                bump.set((p, end));
            }
        });
        if h.live.fetch_sub(1, AcqRel2) == 1 && h.current.compare_exchange(0, 2, AcqRel2, Relaxed).is_ok() {
            release_chunk(p & !(CHUNK - 1));
        }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let p = ptr as usize;
        if is_region(p) {
            // Grow in place when the block is the top of this thread's bump chunk.
            let grown = BUMP.with(|bump| {
                let (cursor, end) = bump.get();
                if cursor == p + layout.size().max(1) && p + new_size <= end {
                    bump.set((p + new_size.max(1), end));
                    true
                } else {
                    false
                }
            });
            if grown {
                if COUNT {
                    STATS[4].fetch_add(1, Relaxed);
                }
                return ptr;
            }
        } else if ACTIVE.load(Relaxed) == 0 || new_size > SMALL_MAX {
            return unsafe { mimalloc::MiMalloc.realloc(ptr, layout, new_size) };
        }
        let new_layout = unsafe { Layout::from_size_align_unchecked(new_size, layout.align()) };
        let fresh = unsafe { self.alloc(new_layout) };
        if !fresh.is_null() {
            unsafe {
                std::ptr::copy_nonoverlapping(ptr, fresh, layout.size().min(new_size));
                self.dealloc(ptr, layout);
            }
        }
        fresh
    }
}

pub fn region_begin() {
    ACTIVE.fetch_add(1, Relaxed);
}
pub fn region_end() {
    if ACTIVE.fetch_sub(1, Relaxed) == 1 {
        retire_current();
    }
}
pub fn region_report() -> String {
    let s: Vec<usize> = STATS.iter().map(|c| c.load(Relaxed)).collect();
    let mut free = 0;
    let mut head = FREE_LIST.load(Acquire);
    while head != 0 {
        free += 1;
        head = header(head).next_free.load(Relaxed);
    }
    format!(
        "region allocs={} frees={} chunks carved={} recycled={} in-place-grows={} large-fallback={} chunks-in-use={} ({} KiB)",
        s[0],
        s[1],
        s[2],
        s[3],
        s[4],
        s[5],
        s[2] - free,
        (s[2] - free) * CHUNK / 1024
    )
}

/// Marks a dispatch in flight; ends it on every exit path, including a dropped (cancelled) future.
pub struct RegionGuard(());
impl RegionGuard {
    pub fn enter() -> Self {
        region_begin();
        RegionGuard(())
    }
}
impl Drop for RegionGuard {
    fn drop(&mut self) {
        region_end();
    }
}
