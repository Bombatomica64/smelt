// Region-lifetime probe (scratch instrumentation, never committed into generated code).
//
// Wraps mimalloc. Every block carries a 16-byte prefix: (epoch: u64, size: u32, phase: u32).
// `epoch` is the request number the block was allocated in (0 = outside any request).
// `smelt_probe_begin()` / `smelt_probe_dispatch_end()` are called from smelt_http_dispatch;
// with ONE sequential client, a request's epoch is [begin, next begin).
//
// Classes, per allocation made inside request N's dispatch:
//   in_dispatch : freed before dispatch N returned (handler + runtime request objects)
//   after       : freed after dispatch N returned, before request N+1 began (hyper writing the response)
//   survived    : freed during a later request, or still live at report time
use std::alloc::{GlobalAlloc, Layout};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

pub struct Probe;
static EPOCH: AtomicU64 = AtomicU64::new(0);
static IN_DISPATCH: AtomicBool = AtomicBool::new(false);
// counters (single-threaded server, but the allocator must be Sync)
static N_ALLOC: AtomicU64 = AtomicU64::new(0);
static B_ALLOC: AtomicU64 = AtomicU64::new(0);
static N_OUTSIDE: AtomicU64 = AtomicU64::new(0);
static B_OUTSIDE: AtomicU64 = AtomicU64::new(0);
static N_DIE_IN: AtomicU64 = AtomicU64::new(0);
static B_DIE_IN: AtomicU64 = AtomicU64::new(0);
static N_DIE_AFTER: AtomicU64 = AtomicU64::new(0);
static B_DIE_AFTER: AtomicU64 = AtomicU64::new(0);
static N_REALLOC: AtomicU64 = AtomicU64::new(0);
static N_REQ: AtomicU64 = AtomicU64::new(0);
// size histogram of in-request allocations: <=16, <=32, <=64, <=128, <=256, <=1k, <=4k, >4k
static HIST: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];
static HIST_DIE: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];
static N_SURV_NEXT: AtomicU64 = AtomicU64::new(0);
static N_SURV_LATER: AtomicU64 = AtomicU64::new(0);
static B_SURV_LATER: AtomicU64 = AtomicU64::new(0);
static IN_CC: AtomicBool = AtomicBool::new(false);
static N_CC_RUNS: AtomicU64 = AtomicU64::new(0);
static N_CC_NODES_FREED: AtomicU64 = AtomicU64::new(0);
static N_CC_FREES_TAGGED: AtomicU64 = AtomicU64::new(0);
static B_CC_FREES_TAGGED: AtomicU64 = AtomicU64::new(0);
pub fn cc_enter() {
    IN_CC.store(true, Relaxed);
    N_CC_RUNS.fetch_add(1, Relaxed);
}
pub fn cc_exit(n: usize) {
    IN_CC.store(false, Relaxed);
    N_CC_NODES_FREED.fetch_add(n as u64, Relaxed);
}
static IN_SWEEP: AtomicBool = AtomicBool::new(false);
static N_SWEEPS: AtomicU64 = AtomicU64::new(0);
static N_SWEEP_FREES_TAGGED: AtomicU64 = AtomicU64::new(0);
pub fn sweep_enter() {
    IN_SWEEP.store(true, Relaxed);
    N_SWEEPS.fetch_add(1, Relaxed);
}
pub fn sweep_exit() {
    IN_SWEEP.store(false, Relaxed);
}
// lag (in requests) of survivors freed later: 2, 3-10, 11-100, 101-1000, >1000
static LAG: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];
static PEAK_REQ_BYTES: AtomicU64 = AtomicU64::new(0);
static CUR_REQ_BYTES: AtomicU64 = AtomicU64::new(0);

const PREFIX: usize = 16;
fn bucket(size: usize) -> usize {
    match size {
        0..=16 => 0,
        17..=32 => 1,
        33..=64 => 2,
        65..=128 => 3,
        129..=256 => 4,
        257..=1024 => 5,
        1025..=4096 => 6,
        _ => 7,
    }
}
fn prefixed(layout: Layout) -> (Layout, usize) {
    let off = PREFIX.max(layout.align());
    (
        Layout::from_size_align(layout.size() + off, layout.align().max(8)).unwrap(),
        off,
    )
}

unsafe impl GlobalAlloc for Probe {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let (l, off) = prefixed(layout);
        let base = unsafe { mimalloc::MiMalloc.alloc(l) };
        if base.is_null() {
            return base;
        }
        let user = unsafe { base.add(off) };
        let tag = if IN_DISPATCH.load(Relaxed) {
            EPOCH.load(Relaxed)
        } else {
            0
        };
        unsafe {
            (user.sub(16) as *mut u64).write(tag);
            (user.sub(8) as *mut u64).write(layout.size() as u64);
        }
        let sz = layout.size() as u64;
        N_ALLOC.fetch_add(1, Relaxed);
        B_ALLOC.fetch_add(sz, Relaxed);
        if tag == 0 {
            N_OUTSIDE.fetch_add(1, Relaxed);
            B_OUTSIDE.fetch_add(sz, Relaxed);
        } else {
            HIST[bucket(layout.size())].fetch_add(1, Relaxed);
            let c = CUR_REQ_BYTES.fetch_add(sz, Relaxed) + sz;
            if c > PEAK_REQ_BYTES.load(Relaxed) {
                PEAK_REQ_BYTES.store(c, Relaxed);
            }
        }
        user
    }
    unsafe fn dealloc(&self, user: *mut u8, layout: Layout) {
        let (l, off) = prefixed(layout);
        let tag = unsafe { (user.sub(16) as *const u64).read() };
        let sz = layout.size() as u64;
        if tag != 0 && IN_SWEEP.load(Relaxed) {
            N_SWEEP_FREES_TAGGED.fetch_add(1, Relaxed);
        }
        if tag != 0 && IN_CC.load(Relaxed) {
            N_CC_FREES_TAGGED.fetch_add(1, Relaxed);
            B_CC_FREES_TAGGED.fetch_add(sz, Relaxed);
        }
        if tag != 0 {
            let cur = EPOCH.load(Relaxed);
            if tag == cur {
                CUR_REQ_BYTES.fetch_sub(sz, Relaxed);
                HIST_DIE[bucket(layout.size())].fetch_add(1, Relaxed);
                if IN_DISPATCH.load(Relaxed) {
                    N_DIE_IN.fetch_add(1, Relaxed);
                    B_DIE_IN.fetch_add(sz, Relaxed);
                } else {
                    N_DIE_AFTER.fetch_add(1, Relaxed);
                    B_DIE_AFTER.fetch_add(sz, Relaxed);
                }
            } else if tag + 1 == cur {
                N_SURV_NEXT.fetch_add(1, Relaxed);
            } else {
                N_SURV_LATER.fetch_add(1, Relaxed);
                B_SURV_LATER.fetch_add(sz, Relaxed);
                let lag = cur - tag;
                LAG[match lag {
                    0..=2 => 0,
                    3..=10 => 1,
                    11..=100 => 2,
                    101..=1000 => 3,
                    _ => 4,
                }]
                .fetch_add(1, Relaxed);
            }
        }
        unsafe { mimalloc::MiMalloc.dealloc(user.sub(off), l) }
    }
    unsafe fn realloc(&self, user: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // Counted as alloc(new) + copy + dealloc(old): a bump arena would do exactly that.
        N_REALLOC.fetch_add(1, Relaxed);
        let new_layout = unsafe { Layout::from_size_align_unchecked(new_size, layout.align()) };
        let fresh = unsafe { self.alloc(new_layout) };
        if !fresh.is_null() {
            unsafe {
                std::ptr::copy_nonoverlapping(user, fresh, layout.size().min(new_size));
                self.dealloc(user, layout);
            }
        }
        fresh
    }
}

pub fn smelt_probe_begin() {
    CUR_REQ_BYTES.store(0, Relaxed);
    EPOCH.fetch_add(1, Relaxed);
    N_REQ.fetch_add(1, Relaxed);
    IN_DISPATCH.store(true, Relaxed);
}
pub fn smelt_probe_dispatch_end() {
    IN_DISPATCH.store(false, Relaxed);
}

pub fn smelt_probe_reset() {
    for c in [
        &N_ALLOC,
        &B_ALLOC,
        &N_OUTSIDE,
        &B_OUTSIDE,
        &N_DIE_IN,
        &B_DIE_IN,
        &N_DIE_AFTER,
        &B_DIE_AFTER,
        &N_REALLOC,
        &N_REQ,
        &PEAK_REQ_BYTES,
        &N_SURV_NEXT,
        &N_SURV_LATER,
        &B_SURV_LATER,
        &N_CC_RUNS,
        &N_CC_NODES_FREED,
        &N_CC_FREES_TAGGED,
        &B_CC_FREES_TAGGED,
        &N_SWEEPS,
        &N_SWEEP_FREES_TAGGED,
    ] {
        c.store(0, Relaxed);
    }
    for h in HIST.iter().chain(HIST_DIE.iter()).chain(LAG.iter()) {
        h.store(0, Relaxed);
    }
}

pub fn smelt_probe_report() -> String {
    let g = |c: &AtomicU64| c.load(Relaxed);
    let req = g(&N_REQ).max(1) as f64;
    let tagged_n = g(&N_ALLOC) - g(&N_OUTSIDE);
    let tagged_b = g(&B_ALLOC) - g(&B_OUTSIDE);
    let surv_n = tagged_n.saturating_sub(g(&N_DIE_IN) + g(&N_DIE_AFTER));
    let surv_b = tagged_b.saturating_sub(g(&B_DIE_IN) + g(&B_DIE_AFTER));
    let hist: Vec<String> = (0..8).map(|i| format!("{}/{}", g(&HIST_DIE[i]), g(&HIST[i]))).collect();
    format!(
        "requests={} allocs/req={:.1} bytes/req={:.0} | outside-dispatch allocs/req={:.1} bytes/req={:.0} | in-dispatch allocs/req={:.1} bytes/req={:.0}: die-in-dispatch {:.1} ({:.1}%) / {:.0}B, die-after {:.1} ({:.1}%) / {:.0}B, survive {:.2} ({:.2}%) / {:.0}B | survivors freed in next request {:.2}, freed later {:.2} ({:.0}B), cc runs {} nodes freed {} request-allocated blocks freed inside cc/req {:.2} ({:.0}B) | sweeps {} request-allocated blocks freed inside sweeps/req {:.2} | later-lag [2,3-10,11-100,101-1000,>1000] {} | reallocs/req={:.1} peak-req-live-bytes={} | size-hist died/total [<=16,<=32,<=64,<=128,<=256,<=1k,<=4k,>4k]: {}",
        g(&N_REQ),
        g(&N_ALLOC) as f64 / req,
        g(&B_ALLOC) as f64 / req,
        g(&N_OUTSIDE) as f64 / req,
        g(&B_OUTSIDE) as f64 / req,
        tagged_n as f64 / req,
        tagged_b as f64 / req,
        g(&N_DIE_IN) as f64 / req,
        100.0 * g(&N_DIE_IN) as f64 / tagged_n.max(1) as f64,
        g(&B_DIE_IN) as f64 / req,
        g(&N_DIE_AFTER) as f64 / req,
        100.0 * g(&N_DIE_AFTER) as f64 / tagged_n.max(1) as f64,
        g(&B_DIE_AFTER) as f64 / req,
        surv_n as f64 / req,
        100.0 * surv_n as f64 / tagged_n.max(1) as f64,
        surv_b as f64 / req,
        g(&N_SURV_NEXT) as f64 / req,
        g(&N_SURV_LATER) as f64 / req,
        g(&B_SURV_LATER) as f64 / req,
        g(&N_CC_RUNS),
        g(&N_CC_NODES_FREED),
        g(&N_CC_FREES_TAGGED) as f64 / req,
        g(&B_CC_FREES_TAGGED) as f64 / req,
        g(&N_SWEEPS),
        g(&N_SWEEP_FREES_TAGGED) as f64 / req,
        (0..5).map(|i| g(&LAG[i]).to_string()).collect::<Vec<_>>().join("/"),
        g(&N_REALLOC) as f64 / req,
        g(&PEAK_REQ_BYTES),
        hist.join(" "),
    )
}
