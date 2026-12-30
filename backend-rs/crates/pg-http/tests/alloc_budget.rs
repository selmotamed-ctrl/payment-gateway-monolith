//! Test-only deterministic allocation budget gate for `pg-http` (Blood `@budget` equivalent).
//!
//! `unsafe impl GlobalAlloc` is strictly confined to this test binary and delegates directly to
//! `std::alloc::System`. Production crates retain `#![forbid(unsafe_code)]`.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::hint::black_box;
use std::time::{Duration, Instant};

use pg_http::FixedWindowLimiter;

struct CountingAlloc;

thread_local! {
    static TRACKING: Cell<bool> = const { Cell::new(false) };
    static ALLOCS: Cell<usize> = const { Cell::new(0) };
    static BYTES: Cell<usize> = const { Cell::new(0) };
}

unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        TRACKING.with(|tracking| {
            if tracking.get() {
                ALLOCS.with(|c| c.set(c.get() + 1));
                BYTES.with(|b| b.set(b.get() + layout.size()));
            }
        });
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        TRACKING.with(|tracking| {
            if tracking.get() {
                ALLOCS.with(|c| c.set(c.get() + 1));
                BYTES.with(|b| b.set(b.get() + new_size));
            }
        });
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

#[derive(Debug, Clone, Copy)]
struct AllocStats {
    allocs: usize,
    bytes: usize,
}

fn measure_allocs<R>(f: impl FnOnce() -> R) -> (R, AllocStats) {
    ALLOCS.with(|c| c.set(0));
    BYTES.with(|b| b.set(0));
    TRACKING.with(|t| t.set(true));
    let out = f();
    TRACKING.with(|t| t.set(false));
    let stats = AllocStats {
        allocs: ALLOCS.with(Cell::get),
        bytes: BYTES.with(Cell::get),
    };
    (out, stats)
}

fn bench_ns(label: &str, iters: usize, mut f: impl FnMut()) -> f64 {
    for _ in 0..(iters / 10).max(100) {
        f();
    }
    let start = Instant::now();
    for _ in 0..iters {
        f();
    }
    let ns = start.elapsed().as_nanos() as f64 / iters as f64;
    eprintln!("BENCH pg-http {label}: {ns:.2} ns/op ({iters} iters)");
    ns
}

#[test]
fn alloc_budget_and_bench() {
    let (_, noop) = measure_allocs(|| black_box(1u64.wrapping_add(2)));
    assert_eq!(noop.allocs, 0);
    let (_, one_vec) = measure_allocs(|| black_box(Vec::<u8>::with_capacity(16)));
    assert_eq!(one_vec.allocs, 1);

    let limiter = FixedWindowLimiter::new(Duration::from_secs(60), 1024);
    let key = "ip:203.0.113.42:checkout";
    assert!(limiter.check(key, u64::MAX).allowed);

    let (decision, s_hit) = measure_allocs(|| black_box(limiter.check(key, u64::MAX)));
    assert!(decision.allowed);
    eprintln!(
        "ALLOC pg-http rate_limit_hit={} ({}B)",
        s_hit.allocs, s_hit.bytes
    );
    assert_eq!(s_hit.allocs, 0, "rate_limit_hit must not heap-allocate");

    bench_ns("rate_limit_hit", 100_000, || {
        black_box(limiter.check(black_box(key), black_box(u64::MAX)));
    });
}
