//! Test-only deterministic allocation budget gate for `pg-ledger` (Blood `@budget` equivalent).
//!
//! `unsafe impl GlobalAlloc` is strictly confined to this test binary and delegates directly to
//! `std::alloc::System`. Production crates retain `#![forbid(unsafe_code)]`.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::hint::black_box;
use std::time::Instant;

use pg_domain_ledger::AccountType;
use pg_ledger::{canonical_resolved_hash, AccountSelector, JournalTemplate, LedgerLineTemplate};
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
    eprintln!("BENCH pg-ledger {label}: {ns:.2} ns/op ({iters} iters)");
    ns
}

#[test]
fn alloc_budget_and_bench() {
    let (_, noop) = measure_allocs(|| black_box(1u64.wrapping_add(2)));
    assert_eq!(noop.allocs, 0);
    let (_, one_vec) = measure_allocs(|| black_box(Vec::<u8>::with_capacity(16)));
    assert_eq!(one_vec.allocs, 1);

    let t = JournalTemplate::new(
        "PAYMENT_ATTEMPT",
        "pay-attempt-01945a2b-7c3d-7000-8000-0123456789ab",
        "checkout confirmation",
        "LYD",
    )
    .with_line(LedgerLineTemplate::debit(
        Decimal::new(100_0000, 4),
        AccountSelector::new(AccountType::GatewayClearing),
    ))
    .with_line(LedgerLineTemplate::credit(
        Decimal::new(97_5000, 4),
        AccountSelector::new(AccountType::MerchantWallet),
    ))
    .with_line(LedgerLineTemplate::credit(
        Decimal::new(2_0000, 4),
        AccountSelector::new(AccountType::PlatformIncome),
    ))
    .with_line(LedgerLineTemplate::credit(
        Decimal::new(5000, 4),
        AccountSelector::new(AccountType::ProviderFeeExpense),
    ));
    let ids = [
        Uuid::from_u128(0x0194_5a2b_7c3d_7000_8000_0000_0000_0001),
        Uuid::from_u128(0x0194_5a2b_7c3d_7000_8000_0000_0000_0002),
        Uuid::from_u128(0x0194_5a2b_7c3d_7000_8000_0000_0000_0003),
        Uuid::from_u128(0x0194_5a2b_7c3d_7000_8000_0000_0000_0004),
    ];

    let (hash, s_hash4) = measure_allocs(|| black_box(canonical_resolved_hash(&t, &ids)));
    eprintln!(
        "ALLOC pg-ledger canonical_resolved_hash_4={} ({}B) hash={hash}",
        s_hash4.allocs, s_hash4.bytes
    );
    assert_eq!(
        hash, "00287b96f38a58cc3d98dd5a04eeb4ad766bd329b53aa91557a893a128e36a63",
        "canonical_resolved_hash output must remain byte-for-byte identical to baseline"
    );
    assert_eq!(
        s_hash4.allocs, 1,
        "canonical_resolved_hash(4) must allocate only the returned 64-byte hex String"
    );

    bench_ns("canonical_resolved_hash_4", 20_000, || {
        black_box(canonical_resolved_hash(black_box(&t), black_box(&ids)));
    });
}
