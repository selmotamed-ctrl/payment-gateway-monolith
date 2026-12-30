//! Test-only deterministic allocation budget gate for `pg-domain-ledger` (Blood `@budget` equivalent).
//!
//! `unsafe impl GlobalAlloc` is strictly confined to this test binary and delegates directly to
//! `std::alloc::System`. Production crates retain `#![forbid(unsafe_code)]`.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::hint::black_box;
use std::time::Instant;

use pg_domain_ledger::{
    fold_lines, fold_lines_into, route_line, shard_for_reference, validate_template, AccountType,
    Direction, JournalTemplate, LedgerLineInput, ValidatedLine,
};
use rust_decimal::Decimal;
use uuid::Uuid;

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
    // Prime TLS slots before tracking starts so first-touch never pollutes counts.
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
    eprintln!("BENCH pg-domain-ledger {label}: {ns:.2} ns/op ({iters} iters)");
    ns
}

#[test]
fn alloc_budget_and_bench() {
    let (_, noop) = measure_allocs(|| black_box(1u64.wrapping_add(2)));
    assert_eq!(noop.allocs, 0, "counter self-test noop must be 0");
    let (_, one_vec) = measure_allocs(|| black_box(Vec::<u8>::with_capacity(16)));
    assert_eq!(one_vec.allocs, 1, "counter self-test vec must be 1");

    let ref_ascii = "pay-attempt-01945a2b-7c3d-7000-8000-0123456789ab";
    let ref_unicode = "مرجع-دفع-😀-01945a2b";
    let (_, s_fnv_ascii) = measure_allocs(|| black_box(shard_for_reference(ref_ascii, 128)));
    let (_, s_fnv_uni) = measure_allocs(|| black_box(shard_for_reference(ref_unicode, 128)));
    let (_, s_route) = measure_allocs(|| {
        black_box(route_line(
            AccountType::Treasury,
            128,
            ref_ascii,
            Direction::Debit,
        ))
    });
    eprintln!(
        "ALLOC pg-domain-ledger fnv_ascii={} ({}B) fnv_unicode={} ({}B) route_line={} ({}B)",
        s_fnv_ascii.allocs,
        s_fnv_ascii.bytes,
        s_fnv_uni.allocs,
        s_fnv_uni.bytes,
        s_route.allocs,
        s_route.bytes
    );
    assert_eq!(s_fnv_ascii.allocs, 0, "fnv ASCII must not heap-allocate");
    assert_eq!(s_fnv_uni.allocs, 0, "fnv Unicode must not heap-allocate");
    assert_eq!(s_route.allocs, 0, "route_line must not heap-allocate");

    let acc1 = Uuid::from_u128(1);
    let acc2 = Uuid::from_u128(2);
    let acc3 = Uuid::from_u128(3);
    let acc4 = Uuid::from_u128(4);
    let lines4 = [
        ValidatedLine {
            gl_account_id: acc2,
            direction: Direction::Debit,
            amount: Decimal::new(100_0000, 4),
            shard_id: 7,
        },
        ValidatedLine {
            gl_account_id: acc1,
            direction: Direction::Credit,
            amount: Decimal::new(97_5000, 4),
            shard_id: 3,
        },
        ValidatedLine {
            gl_account_id: acc3,
            direction: Direction::Credit,
            amount: Decimal::new(2_0000, 4),
            shard_id: 11,
        },
        ValidatedLine {
            gl_account_id: acc4,
            direction: Direction::Credit,
            amount: Decimal::new(5000, 4),
            shard_id: 1,
        },
    ];
    let (_, s_fold4) = measure_allocs(|| black_box(fold_lines(&lines4)));
    let mut reusable_folds = Vec::with_capacity(8);
    fold_lines_into(&lines4, &mut reusable_folds);
    let (_, s_fold4_reused) = measure_allocs(|| {
        fold_lines_into(black_box(&lines4), &mut reusable_folds);
        black_box(reusable_folds.len())
    });
    eprintln!(
        "ALLOC pg-domain-ledger fold_lines_4={} ({}B) fold_lines_into_4_reused={} ({}B)",
        s_fold4.allocs, s_fold4.bytes, s_fold4_reused.allocs, s_fold4_reused.bytes
    );
    assert_eq!(
        s_fold4.allocs, 1,
        "fold_lines(4) must perform only 1 output Vec alloc"
    );
    assert_eq!(
        s_fold4_reused.allocs, 0,
        "fold_lines_into(4) with warmed buffer must allocate 0"
    );

    let tpl4 = JournalTemplate {
        ref_type: "PAYMENT_ATTEMPT".to_owned(),
        ref_id: ref_ascii.to_owned(),
        currency: "LYD".to_owned(),
        description: Some("checkout confirmation".to_owned()),
        lines: lines4
            .iter()
            .map(|l| LedgerLineInput {
                gl_account_id: l.gl_account_id,
                direction: l.direction,
                amount: l.amount,
                optional: false,
            })
            .collect(),
    };
    let (_, s_val4) = measure_allocs(|| black_box(validate_template(&tpl4).expect("valid")));
    eprintln!(
        "ALLOC pg-domain-ledger validate_template_4={} ({}B)",
        s_val4.allocs, s_val4.bytes
    );

    bench_ns("shard_for_reference_ascii", 200_000, || {
        black_box(shard_for_reference(black_box(ref_ascii), black_box(128)));
    });
    bench_ns("fold_lines_4", 50_000, || {
        black_box(fold_lines(black_box(&lines4)));
    });
    bench_ns("fold_lines_into_4_reused", 50_000, || {
        fold_lines_into(black_box(&lines4), &mut reusable_folds);
        black_box(reusable_folds.len());
    });
    bench_ns("validate_template_4", 50_000, || {
        black_box(validate_template(black_box(&tpl4)).expect("valid"));
    });
}
