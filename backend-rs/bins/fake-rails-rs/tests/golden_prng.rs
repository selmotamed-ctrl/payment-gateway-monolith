//! Golden vectors for the Fake Rails chaos PRNG (`fake-rails-prng.json`).
//!
//! Generated from `fake-rails-back/engine/chaos/prng.ts`. Every case starts a fresh stream from
//! the published seed and consumes the draws, ints, picks, chances and weighted rolls in exactly
//! the order the generator did, so `Prng` (the production implementation) is the code under test.

use fake_rails_rs::chaos::{hash_string, Prng};
use serde::Deserialize;
use serde_json::Value;

const VECTOR: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/golden-vectors/fake-rails-prng.json"
));

#[derive(Deserialize)]
struct File {
    cases: Vec<Case>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Case {
    id: String,
    seed: Value,
    seed_hash: u32,
    draws: Vec<f64>,
    ints: Vec<i64>,
    picks: Vec<String>,
    chances: Vec<bool>,
    weighted: Vec<Option<String>>,
}

/// The literal order of `prng.weighted({ low: 1, medium: 2, high: 0, top: 3 })` in the generator.
const WEIGHTS: [(&str, f64); 4] = [("low", 1.0), ("medium", 2.0), ("high", 0.0), ("top", 3.0)];

#[test]
fn the_vector_covers_every_draw_family() {
    let file: File = serde_json::from_str(VECTOR).expect("prng vectors");
    assert_eq!(file.cases.len(), 8);
    for case in &file.cases {
        assert_eq!(case.draws.len(), 12, "{}: draws", case.id);
        assert_eq!(case.ints.len(), 8, "{}: ints", case.id);
        assert_eq!(case.picks.len(), 6, "{}: picks", case.id);
        assert_eq!(case.chances.len(), 8, "{}: chances", case.id);
        assert_eq!(case.weighted.len(), 8, "{}: weighted", case.id);
    }
}

#[test]
fn every_seed_reproduces_the_typescript_stream() {
    let file: File = serde_json::from_str(VECTOR).expect("prng vectors");
    let picks = ["a", "b", "c"];

    for case in &file.cases {
        let mut prng = match &case.seed {
            Value::String(seed) => {
                assert_eq!(hash_string(seed), case.seed_hash, "{}: hashString", case.id);
                Prng::new(seed)
            }
            Value::Number(number) => {
                let seed = number.as_u64().expect("an integer seed") as u32;
                assert_eq!(seed, case.seed_hash, "{}: numeric seed", case.id);
                Prng::from_u32(seed)
            }
            other => panic!("{}: unexpected seed {other}", case.id),
        };

        for (index, expected) in case.draws.iter().enumerate() {
            assert_eq!(prng.next_f64(), *expected, "{}: draw {index}", case.id);
        }
        for (index, expected) in case.ints.iter().enumerate() {
            assert_eq!(prng.int(-5, 5), *expected, "{}: int {index}", case.id);
        }
        for (index, expected) in case.picks.iter().enumerate() {
            let pick = picks[prng.int(0, 2) as usize];
            assert_eq!(pick, expected.as_str(), "{}: pick {index}", case.id);
        }
        for (index, expected) in case.chances.iter().enumerate() {
            assert_eq!(prng.chance(37.0), *expected, "{}: chance {index}", case.id);
        }
        for (index, expected) in case.weighted.iter().enumerate() {
            let got = prng.weighted(&WEIGHTS).map(str::to_owned);
            assert_eq!(
                got.as_deref(),
                expected.as_deref(),
                "{}: weighted {index}",
                case.id
            );
        }
    }
}
