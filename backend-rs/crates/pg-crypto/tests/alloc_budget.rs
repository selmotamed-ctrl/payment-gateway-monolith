//! Test-only deterministic allocation budget gate for `pg-crypto` (Blood `@budget` equivalent).
//!
//! `unsafe impl GlobalAlloc` is strictly confined to this test binary and delegates directly to
//! `std::alloc::System`. Production crates retain `#![forbid(unsafe_code)]`.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::hint::black_box;
use std::time::Instant;

use pg_crypto::{fnv1a32_utf16, timing_safe_string_equal};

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
    eprintln!("BENCH pg-crypto {label}: {ns:.2} ns/op ({iters} iters)");
    ns
}

#[test]
fn alloc_budget_and_bench() {
    let (_, noop) = measure_allocs(|| black_box(1u64.wrapping_add(2)));
    assert_eq!(noop.allocs, 0);
    let (_, one_vec) = measure_allocs(|| black_box(Vec::<u8>::with_capacity(16)));
    assert_eq!(one_vec.allocs, 1);

    let a = b"whsec_0123456789abcdef0123456789abcdef";
    let b = b"whsec_0123456789abcdef0123456789abcdef";
    let (eq, s_ct) = measure_allocs(|| black_box(timing_safe_string_equal(a, b)));
    assert!(eq);
    let ref_ascii = "pay-attempt-01945a2b-7c3d-7000-8000-0123456789ab";
    let (_, s_fnv) = measure_allocs(|| black_box(fnv1a32_utf16(ref_ascii)));
    eprintln!(
        "ALLOC pg-crypto timing_safe_string_equal={} ({}B) fnv1a32_utf16={} ({}B)",
        s_ct.allocs, s_ct.bytes, s_fnv.allocs, s_fnv.bytes
    );
    assert_eq!(
        s_ct.allocs, 0,
        "timing_safe_string_equal must not heap-allocate"
    );
    assert_eq!(s_fnv.allocs, 0, "fnv1a32_utf16 must not heap-allocate");

    bench_ns("timing_safe_string_equal", 100_000, || {
        black_box(timing_safe_string_equal(black_box(a), black_box(b)));
    });
    bench_ns("fnv1a32_utf16_ascii", 200_000, || {
        black_box(fnv1a32_utf16(black_box(ref_ascii)));
    });
}
