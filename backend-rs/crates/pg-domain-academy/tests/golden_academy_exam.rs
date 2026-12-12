//! Golden vectors for the deterministic exam-set builder (`academy-exam.json`).
//!
//! The selector (`seedFor`/`mulberry32`/`seededShuffle`/`pickQuestions`/`buildQuestionState`) lives
//! in `bins/core-rs` today, so an integration test of this crate cannot link it without a Cargo
//! change. This consumer therefore:
//!
//! - mirrors the four documented primitives (the same algorithm as
//!   `bins/core-rs/src/routes/admin_academy/writes.rs`),
//! - reproduces every case from the published 36-question bank and the two blueprints, and
//! - feeds each picked set through this crate's production grader (`grade_exam`), so the vector
//!   result is consumed by real Rust code.
//!
//! When the selector moves into `pg-domain-academy`, delete the mirror and call the crate functions.

use std::collections::{BTreeMap, BTreeSet};

use pg_domain_academy::{
    grade_exam, ExamAnswer, ExamAnswers, ExamOption, ExamQuestion, QuestionKind,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const VECTOR: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/golden-vectors/academy-exam.json"
));

#[derive(Deserialize)]
struct File {
    cases: Vec<Case>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Case {
    id: String,
    #[serde(default)]
    user_id: Option<String>,
    #[serde(default)]
    exam_id: Option<String>,
    #[serde(default)]
    attempt_number: Option<i64>,
    #[serde(default)]
    previous_qids: Vec<String>,
    seed: u32,
    #[serde(default)]
    picked_qids: Vec<String>,
    #[serde(default)]
    critical_count: Option<usize>,
    #[serde(default)]
    state: Option<Value>,
    #[serde(default)]
    input: Option<Vec<String>>,
    #[serde(default)]
    output: Option<Vec<String>>,
}

#[derive(Clone)]
struct BankQuestion {
    id: String,
    module: String,
    tracks: Vec<String>,
    critical: bool,
    kind: &'static str,
    options: Vec<String>,
}

struct Blueprint {
    id: &'static str,
    track: &'static str,
    composition: &'static [(&'static str, usize)],
    critical_pick: usize,
}

const BLUEPRINTS: [Blueprint; 2] = [
    Blueprint {
        id: "bp-01",
        track: "FOUNDATION",
        composition: &[("m1", 3), ("m2", 2), ("m3", 2)],
        critical_pick: 2,
    },
    Blueprint {
        id: "bp-02",
        track: "ALL",
        composition: &[("m1", 2), ("m4", 3)],
        critical_pick: 1,
    },
];

/// The generator's 36-question bank (`backend-rs/tools/golden/lib/extra-vectors.ts`).
fn bank() -> Vec<BankQuestion> {
    (0..36)
        .map(|index| {
            let id = format!("q{:02}", index + 1);
            let tracks = match index % 3 {
                0 => vec!["FOUNDATION".to_owned(), "ALL".to_owned()],
                1 => vec!["FOUNDATION".to_owned()],
                _ => vec!["ALL".to_owned()],
            };
            BankQuestion {
                module: format!("m{}", index % 4 + 1),
                tracks,
                critical: index % 5 == 0,
                kind: if index % 7 == 0 { "number" } else { "single" },
                options: option_ids(&id),
                id,
            }
        })
        .collect()
}

fn option_ids(id: &str) -> Vec<String> {
    ["a", "b", "c"]
        .iter()
        .map(|suffix| format!("{id}-{suffix}"))
        .collect()
}

/// `mulberry32`.
fn mulberry32(seed: u32) -> impl FnMut() -> f64 {
    let mut state = seed;
    move || {
        state = state.wrapping_add(0x6d2b_79f5);
        let mut t = state;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        f64::from(t ^ (t >> 14)) / 4_294_967_296.0
    }
}

/// `seededShuffle`.
fn seeded_shuffle<T: Clone>(items: &[T], rng: &mut impl FnMut() -> f64) -> Vec<T> {
    let mut out = items.to_vec();
    for index in (1..out.len()).rev() {
        let bound = index + 1;
        let mut target = (rng() * bound as f64).floor() as usize;
        if target > index {
            target = index;
        }
        out.swap(index, target);
    }
    out
}

/// One composition entry's picks and the module pool they came from.
type PickedModule = (Vec<BankQuestion>, Vec<BankQuestion>);

/// `pickQuestions`: per module, unseen first, then the critical floor, then a final shuffle.
fn pick_questions(
    blueprint: &Blueprint,
    bank: &[BankQuestion],
    rng: &mut impl FnMut() -> f64,
    previous_qids: &[String],
) -> Vec<BankQuestion> {
    let seen: BTreeSet<&str> = previous_qids.iter().map(String::as_str).collect();
    let mut picked: Vec<PickedModule> = Vec::new();
    for composition in blueprint.composition {
        let (module, count) = *composition;
        let pool: Vec<BankQuestion> = bank
            .iter()
            .filter(|question| {
                question.module == module
                    && (question.tracks.iter().any(|track| track == blueprint.track)
                        || question.tracks.iter().any(|track| track == "ALL"))
            })
            .cloned()
            .collect();
        let shuffled = seeded_shuffle(&pool, rng);
        let mut ordered: Vec<BankQuestion> = shuffled
            .iter()
            .filter(|question| !seen.contains(question.id.as_str()))
            .cloned()
            .collect();
        ordered.extend(
            shuffled
                .iter()
                .filter(|question| seen.contains(question.id.as_str()))
                .cloned(),
        );
        let picks: Vec<BankQuestion> = ordered.into_iter().take(count).collect();
        picked.push((picks, pool));
    }
    let mut critical = picked
        .iter()
        .map(|(picks, _)| picks.iter().filter(|question| question.critical).count())
        .sum::<usize>();
    for (picks, pool) in picked.iter_mut() {
        while critical < blueprint.critical_pick {
            let chosen: BTreeSet<&str> =
                picks.iter().map(|question| question.id.as_str()).collect();
            let candidate = pool
                .iter()
                .find(|question| question.critical && !chosen.contains(question.id.as_str()))
                .cloned();
            let victim = picks
                .iter()
                .enumerate()
                .rev()
                .find(|(_, question)| !question.critical)
                .map(|(index, _)| index);
            let (Some(candidate), Some(victim)) = (candidate, victim) else {
                break;
            };
            picks[victim] = candidate;
            critical += 1;
        }
    }
    let mut unique: Vec<BankQuestion> = Vec::new();
    let mut seen_ids: BTreeSet<String> = BTreeSet::new();
    for (picks, _) in picked {
        for question in picks {
            if seen_ids.insert(question.id.clone()) {
                unique.push(question);
            }
        }
    }
    seeded_shuffle(&unique, rng)
}

#[derive(Debug, PartialEq, Eq, Serialize)]
struct OpenQuestion {
    qid: String,
    opts: Vec<OpenOption>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
struct OpenOption {
    oid: String,
    id: String,
}

/// `buildQuestionState`: opaque option ids in shuffled display order.
fn build_question_state(
    questions: &[BankQuestion],
    rng: &mut impl FnMut() -> f64,
    random_id: &mut impl FnMut() -> String,
) -> Vec<OpenQuestion> {
    questions
        .iter()
        .map(|question| {
            if question.kind == "number" {
                return OpenQuestion {
                    qid: question.id.clone(),
                    opts: Vec::new(),
                };
            }
            let mut used: BTreeSet<String> = BTreeSet::new();
            let mut fresh = || {
                let mut oid = random_id();
                while used.contains(&oid) {
                    oid = random_id();
                }
                used.insert(oid.clone());
                oid
            };
            let opts = seeded_shuffle(&question.options, rng)
                .into_iter()
                .map(|id| OpenOption { oid: fresh(), id })
                .collect();
            OpenQuestion {
                qid: question.id.clone(),
                opts,
            }
        })
        .collect()
}

fn exam_question(question: &BankQuestion) -> ExamQuestion {
    let exam = if question.kind == "number" {
        ExamQuestion::number(question.id.clone(), question.module.clone(), "42", "0")
    } else {
        let options: Vec<ExamOption> = question
            .options
            .iter()
            .enumerate()
            .map(|(index, id)| ExamOption::new(id.clone(), index == 0))
            .collect();
        ExamQuestion::new(
            question.id.clone(),
            question.module.clone(),
            QuestionKind::Single,
            options,
        )
    };
    if question.critical {
        exam.critical()
    } else {
        exam
    }
}

fn correct_answers(questions: &[BankQuestion]) -> ExamAnswers {
    let mut answers = ExamAnswers::new();
    for question in questions {
        let answer = if question.kind == "number" {
            ExamAnswer::Choice("42".to_owned())
        } else {
            ExamAnswer::Choice(question.options[0].clone())
        };
        answers.insert(question.id.clone(), answer);
    }
    answers
}

#[test]
fn the_vector_covers_every_case_family() {
    let file: File = serde_json::from_str(VECTOR).expect("academy vectors");
    assert_eq!(file.cases.len(), 10);
    assert_eq!(
        file.cases
            .iter()
            .filter(|case| case.state.is_some())
            .count(),
        1
    );
    assert_eq!(
        file.cases
            .iter()
            .filter(|case| case.output.is_some())
            .count(),
        1
    );
    assert_eq!(
        file.cases
            .iter()
            .filter(|case| !case.picked_qids.is_empty())
            .count(),
        8
    );
}

#[test]
fn the_shuffle_case_matches() {
    let file: File = serde_json::from_str(VECTOR).expect("academy vectors");
    let mut checked = 0;
    for case in &file.cases {
        if case.input.is_none() || case.output.is_none() {
            continue;
        }
        let input = case.input.as_deref().expect("shuffle input");
        let output = case.output.as_deref().expect("shuffle output");
        let mut rng = mulberry32(case.seed);
        let shuffled = seeded_shuffle(input, &mut rng);
        assert_eq!(shuffled.as_slice(), output, "{}", case.id);
        checked += 1;
    }
    assert_eq!(checked, 1);
}

#[test]
fn the_question_state_case_matches() {
    let file: File = serde_json::from_str(VECTOR).expect("academy vectors");
    let case = file
        .cases
        .iter()
        .find(|case| case.state.is_some())
        .expect("a question-state case");
    let mut rng = mulberry32(case.seed);
    let mut next = 0_usize;
    let mut random_id = || {
        next += 1;
        format!("oid-{next:03}")
    };
    let state = build_question_state(&bank()[..4], &mut rng, &mut random_id);
    let expected = case.state.clone().expect("state");
    assert_eq!(serde_json::to_value(state).expect("json"), expected);
}

#[test]
fn every_pick_case_reproduces_the_typescript_selection() {
    let file: File = serde_json::from_str(VECTOR).expect("academy vectors");
    let bank = bank();
    let mut seeds: BTreeMap<String, u32> = BTreeMap::new();
    let mut checked = 0;

    for case in &file.cases {
        if case.user_id.is_none() || case.exam_id.is_none() || case.attempt_number.is_none() {
            continue;
        }
        let user_id = case.user_id.as_deref().expect("user id");
        let exam_id = case.exam_id.as_deref().expect("exam id");
        let attempt = case.attempt_number.expect("attempt number");
        let key = format!("{user_id}:{exam_id}:{attempt}");
        if let Some(previous) = seeds.insert(key, case.seed) {
            assert_eq!(previous, case.seed, "{}: seed depends on identity", case.id);
        }

        let blueprint = BLUEPRINTS
            .iter()
            .find(|blueprint| blueprint.id == exam_id)
            .unwrap_or_else(|| panic!("{}: unknown blueprint {exam_id}", case.id));
        let mut rng = mulberry32(case.seed);
        let picked = pick_questions(blueprint, &bank, &mut rng, &case.previous_qids);
        let picked_ids: Vec<String> = picked.iter().map(|question| question.id.clone()).collect();
        assert_eq!(picked_ids, case.picked_qids, "{}", case.id);
        let critical = picked.iter().filter(|question| question.critical).count();
        assert_eq!(
            critical,
            case.critical_count.expect("critical count"),
            "{}",
            case.id
        );

        let mut repeat_rng = mulberry32(case.seed);
        let repeat = pick_questions(blueprint, &bank, &mut repeat_rng, &case.previous_qids);
        let repeat_ids: Vec<String> = repeat.iter().map(|question| question.id.clone()).collect();
        assert_eq!(repeat_ids, picked_ids, "{}: repeat", case.id);

        // The production grader consumes the selection: all-correct passes, all-unanswered fails.
        let questions: Vec<ExamQuestion> = picked.iter().map(exam_question).collect();
        let all_correct = correct_answers(&picked);
        let result = grade_exam(&all_correct, &questions, 70);
        assert!(result.passed, "{}: all-correct", case.id);
        assert_eq!(result.score_percent, 100, "{}: score", case.id);
        assert_eq!(result.critical_missed, 0, "{}: critical", case.id);
        let failed = grade_exam(&ExamAnswers::new(), &questions, 70);
        assert!(!failed.passed, "{}: unanswered", case.id);
        assert_eq!(
            failed.critical_missed, critical,
            "{}: unanswered critical",
            case.id
        );
        checked += 1;
    }
    assert_eq!(checked, 8);
}
