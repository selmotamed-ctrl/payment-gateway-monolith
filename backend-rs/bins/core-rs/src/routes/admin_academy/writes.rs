//! Admin Academy progress, exam and certificate writes (P8-T08).
//!
//! Port of the `PUT`/`POST` handlers of `core-back/api/internal/academy.ts` plus the exam-set
//! builder of `core-back/engine/academy/examEngine.ts`:
//!
//! | Route | TS | Notes |
//! | :--- | :--- | :--- |
//! | `PUT /internal/admin/academy/progress` | `academy.ts:121` | compare-and-swap on `users.updated_at`, merge rules, `ACADEMY_PROGRESS` audit |
//! | `POST /internal/admin/academy/exams/:examId/start` | `academy.ts:133` | deterministic seeded set, opaque option ids, attempt consumed on start |
//! | `POST /internal/admin/academy/exams/:examId/submit` | `academy.ts:144` | server-side grading, badge, opaque certificate issuance |
//! | `POST /internal/admin/academy/certificates/:identifier/revoke` | `academy.ts:192` | `SECURITY_ADMIN` only, revocation reason |
//!
//! All four are `Channel::Admin`, `Authn::Session`, `PrincipalGuard::Staff`, have no authority
//! requirement (the TS router only applies `requireStaffPrincipal`) and the inventory's 1 MiB JSON
//! body limit. The handler rule is [`super::academy_user`]: a staff session with no merchant id.
//!
//! ## What is reused from the read slice
//!
//! The stored record is parsed by [`super::progress::parse_stored_progress`] (the TS
//! `parseStoredProgress`), so the guide/lesson/lab/exam/badge sanitisers exist once. This module
//! adds the *trusted* `_server` half (open sessions with their question mappings, `lastQids`,
//! `attemptCount`, `used`) that the read projection intentionally drops. The public envelope is the
//! read slice's [`super::progress::StoredProgress::public_json`] (`publicProgress`), so `_server`
//! and expired sessions can never leak.
//!
//! ## Parity notes
//!
//! - **Deterministic set:** `seedFor` is SHA-256(`userId:examId:attemptNumber`) with the first four
//!   bytes big-endian, feeding the exact `mulberry32`; the shuffles, unseen-first selection and
//!   critical floor are the TS algorithm. Opaque option ids are four random bytes (`uuid::Uuid`
//!   v4 bytes, DEV-015), not derived from the seed.
//! - **Grading:** `pg_domain_academy::grade_exam_with` (exact scoring mode). Answers arrive as
//!   session option ids and are mapped back to bank option ids exactly like `gradeQuestion`
//!   (`byOid`), with one deliberate hardening: an `order` answer that names an unknown option can
//!   never match (TS compares `undefined` positions; the crate would drop them).
//! - **`isoDate`** accepts the ISO forms `Date.parse` is given in practice (RFC 3339, `YYYY-MM-DD`,
//!   `YYYY-MM-DDTHH:MM:SS[.fff]`); a non-ISO format JS would also accept is refused with the zod
//!   `invalid_format` issue.
//! - The certificate row is issued by the read slice's `ensure_certificate`
//!   (`ensureAcademyCertificateForBadge`, opaque `publicId`/`displayId`, supersede + unique
//!   issuance). A certificate failure is logged and never fails the submission, exactly like the
//!   TS `try/catch`.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use chrono::{DateTime, SecondsFormat, Utc};
use ntex::http::StatusCode;
use ntex::web::types::Payload;
use ntex::web::HttpRequest;
use ntex::web::HttpResponse;
use pg_domain_academy::{
    expires_at, grade_exam_with, ExamAnswer, ExamAnswers, ExamOption, ExamQuestion, GradeOptions,
    QuestionKind, ScoringMode, UtcMillis, MAX_STORED_ATTEMPTS, SUBMIT_GRACE_MS,
};
use pg_domain_auth::Principal;
use pg_http::limits::MAX_JSON_BODY_BYTES_DEFAULT;
use pg_http::{ApiError, Authn, BodyRule, Channel, Policy};
use serde::Deserialize;
use serde_json::{json, Map, Number, Value};
use sqlx::Row;
use uuid::Uuid;

use crate::http::error_response;
use crate::routes::admin_writes::settings::{body_object, js_len, write_audit_on, Issues};
use crate::routes::common::{database_error, json_body, json_ok, json_response};
use crate::routes::write_support::AuditActor;
use crate::routes::{CustomHandler, Handler, HandlerFuture, MountedRoute, PrincipalGuard};
use crate::state::AppState;

use super::catalog::Catalog;
use super::progress::{
    parse_stored_progress, Badge, ExamAttempt, ExamEntry, GuideEntry, LabEntry, LessonEntry,
    OpenSession, StoredProgress,
};

/// `PROGRESS_MAX_BYTES`.
const PROGRESS_MAX_BYTES: usize = 64 * 1024;
/// `MAX_WRITE_ATTEMPTS`.
const MAX_WRITE_ATTEMPTS: usize = 4;

/// `core-back/content/academy/exam-bank.json` (the same generated file the read slice embeds).
const EXAM_BANK_JSON: &str =
    include_str!("../../../../../../core-back/content/academy/exam-bank.json");
/// `core-back/content/academy/catalog.json` (only `tracks[].badge` is read here).
const CATALOG_JSON: &str = include_str!("../../../../../../core-back/content/academy/catalog.json");

/// Routes owned by this module.
#[must_use]
pub fn routes() -> Vec<MountedRoute> {
    vec![
        mounted(
            "PUT",
            "/internal/admin/academy/progress",
            "core-back/api/internal/academy.ts:121",
            put_progress,
        ),
        mounted(
            "POST",
            "/internal/admin/academy/exams/:examId/start",
            "core-back/api/internal/academy.ts:133",
            start_exam,
        ),
        mounted(
            "POST",
            "/internal/admin/academy/exams/:examId/submit",
            "core-back/api/internal/academy.ts:144",
            submit_exam,
        ),
        mounted(
            "POST",
            "/internal/admin/academy/certificates/:identifier/revoke",
            "core-back/api/internal/academy.ts:192",
            revoke_certificate,
        ),
    ]
}

fn mounted(method: &str, path: &str, ts_origin: &str, handler: CustomHandler) -> MountedRoute {
    MountedRoute {
        policy: Policy::new(method, path, Channel::Admin, Authn::Session, ts_origin).body(
            BodyRule::Json {
                limit: MAX_JSON_BODY_BYTES_DEFAULT,
            },
        ),
        handler: Handler::Custom(handler),
        guard: PrincipalGuard::Staff,
    }
}

/* --------------------------------------------------------------------------------- exam content */

/// A bank option the exam engine needs.
#[derive(Debug, Clone, Deserialize)]
struct BankOption {
    id: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    correct: bool,
    #[serde(default)]
    note: Option<String>,
}

/// One bank question (`BankQuestion`).
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct BankQuestion {
    id: String,
    module: String,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    critical: bool,
    #[serde(default)]
    tracks: Vec<String>,
    #[serde(default)]
    refs: Vec<String>,
    #[serde(default)]
    stem: String,
    #[serde(default)]
    options: Vec<BankOption>,
    #[serde(default)]
    answer: Option<String>,
    #[serde(default)]
    tolerance: Option<String>,
    #[serde(default)]
    why: String,
}

/// One module count of a blueprint composition.
#[derive(Debug, Clone, Deserialize)]
struct Composition {
    module: String,
    count: usize,
}

/// The full `ExamBlueprint`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Blueprint {
    id: String,
    track: String,
    #[serde(default)]
    pass_percent: u32,
    #[serde(default)]
    time_limit_minutes: i64,
    #[serde(default)]
    composition: Vec<Composition>,
    #[serde(default)]
    critical_pick: usize,
    #[serde(default)]
    cooldown_minutes: i64,
}

/// The exam bank.
#[derive(Debug, Clone, Default, Deserialize)]
struct ExamBank {
    #[serde(default)]
    blueprints: Vec<Blueprint>,
    #[serde(default)]
    questions: Vec<BankQuestion>,
}

/// `catalog.tracks[].badge`.
#[derive(Debug, Clone, Default, Deserialize)]
struct CatalogTracks {
    #[serde(default)]
    tracks: Vec<TrackBadge>,
}

#[derive(Debug, Clone, Deserialize)]
struct TrackBadge {
    id: String,
    #[serde(default)]
    badge: String,
}

fn exam_bank() -> &'static ExamBank {
    static BANK: OnceLock<ExamBank> = OnceLock::new();
    BANK.get_or_init(|| serde_json::from_str(EXAM_BANK_JSON).unwrap_or_default())
}

fn track_badges() -> &'static BTreeMap<String, String> {
    static TRACKS: OnceLock<BTreeMap<String, String>> = OnceLock::new();
    TRACKS.get_or_init(|| {
        serde_json::from_str::<CatalogTracks>(CATALOG_JSON)
            .unwrap_or_default()
            .tracks
            .into_iter()
            .map(|track| (track.id, track.badge))
            .collect()
    })
}

fn blueprint_of(exam_id: &str) -> Option<&'static Blueprint> {
    exam_bank()
        .blueprints
        .iter()
        .find(|blueprint| blueprint.id == exam_id)
}

fn question_index() -> &'static BTreeMap<&'static str, &'static BankQuestion> {
    static INDEX: OnceLock<BTreeMap<&'static str, &'static BankQuestion>> = OnceLock::new();
    INDEX.get_or_init(|| {
        exam_bank()
            .questions
            .iter()
            .map(|question| (question.id.as_str(), question))
            .collect()
    })
}

fn question_kind(kind: &str) -> QuestionKind {
    match kind {
        "multi" => QuestionKind::Multi,
        "order" => QuestionKind::Order,
        "number" => QuestionKind::Number,
        "truefalse" => QuestionKind::TrueFalse,
        _ => QuestionKind::Single,
    }
}

/* ------------------------------------------------------------------------------------ exam engine */

/// `seedFor`: first 32 bits (big-endian) of `sha256(userId:examId:attemptNumber)`.
#[must_use]
pub fn seed_for(user_id: &str, exam_id: &str, attempt_number: i64) -> u32 {
    let digest = pg_crypto::sha256(format!("{user_id}:{exam_id}:{attempt_number}").as_bytes());
    let mut bytes = [0_u8; 4];
    if digest.len() >= 4 {
        bytes.copy_from_slice(&digest[..4]);
    }
    u32::from_be_bytes(bytes)
}

/// `mulberry32`.
pub fn mulberry32(seed: u32) -> impl FnMut() -> f64 {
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
pub fn seeded_shuffle<T: Clone>(items: &[T], rng: &mut impl FnMut() -> f64) -> Vec<T> {
    let mut out = items.to_vec();
    for index in (1..out.len()).rev() {
        let value = rng();
        let bound = index + 1;
        let mut target = (value * bound as f64).floor() as usize;
        if target > index {
            target = index;
        }
        out.swap(index, target);
    }
    out
}

/// `pickQuestions`: per module, unseen first, then the critical floor, then a final shuffle.
#[must_use]
pub fn pick_questions(
    blueprint: &Blueprint,
    bank: &[BankQuestion],
    rng: &mut impl FnMut() -> f64,
    previous_qids: &[String],
) -> Vec<BankQuestion> {
    let seen: BTreeSet<&str> = previous_qids.iter().map(String::as_str).collect();
    let mut picked: Vec<(Vec<BankQuestion>, Vec<BankQuestion>)> = Vec::new();
    for composition in &blueprint.composition {
        let pool: Vec<BankQuestion> = bank
            .iter()
            .filter(|question| {
                question.module == composition.module
                    && (question
                        .tracks
                        .iter()
                        .any(|track| track == &blueprint.track)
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
        let picks: Vec<BankQuestion> = ordered.into_iter().take(composition.count).collect();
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

/// `buildQuestionState`: opaque option ids in shuffled display order.
#[must_use]
pub fn build_question_state(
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
            OpenQuestion {
                qid: question.id.clone(),
                opts: seeded_shuffle(&question.options, rng)
                    .into_iter()
                    .map(|option| OpenOption {
                        oid: fresh(),
                        id: option.id.clone(),
                    })
                    .collect(),
            }
        })
        .collect()
}

/* ----------------------------------------------------------------------------------- full state */

/// One session question mapping.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenQuestion {
    pub qid: String,
    pub opts: Vec<OpenOption>,
}

/// One opaque option id and its bank option id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenOption {
    pub oid: String,
    pub id: String,
}

/// One open session (`_server.open[examId]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerSession {
    pub session_id: String,
    pub attempt_number: i64,
    pub started_at: String,
    pub expires_at: String,
    pub questions: Vec<OpenQuestion>,
}

/// `_server`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServerState {
    pub open: BTreeMap<String, ServerSession>,
    pub last_qids: BTreeMap<String, Vec<String>>,
    pub attempt_count: BTreeMap<String, i64>,
    pub used: BTreeMap<String, Vec<String>>,
}

/// The full stored record (public fields + `_server`).
#[derive(Debug, Clone)]
pub struct ProgressState {
    pub rev: i64,
    pub started_at: String,
    pub updated_at: String,
    pub content_version: String,
    pub active_track: Option<String>,
    pub integrity_accepted_at: Option<String>,
    pub guide_read: BTreeMap<String, GuideEntry>,
    pub lessons: BTreeMap<String, LessonEntry>,
    pub labs: BTreeMap<String, LabEntry>,
    pub exams: BTreeMap<String, ExamEntry>,
    pub badges: Vec<Badge>,
    pub server: ServerState,
    pub is_new: bool,
}

fn text_of(value: Option<&Value>, max: usize) -> Option<String> {
    let text = value?.as_str()?;
    (js_len(text) <= max).then(|| text.to_owned())
}

fn string_list(value: Option<&Value>, max_items: usize, max_len: usize) -> Vec<String> {
    match value.and_then(Value::as_array) {
        Some(entries) => entries
            .iter()
            .filter_map(Value::as_str)
            .filter(|entry| js_len(entry) <= max_len)
            .take(max_items)
            .map(str::to_owned)
            .collect(),
        None => Vec::new(),
    }
}

fn parse_open_question(value: &Value) -> Option<OpenQuestion> {
    let object = value.as_object()?;
    let qid = object.get("qid")?.as_str()?.to_owned();
    let opts = object
        .get("opts")?
        .as_array()?
        .iter()
        .filter_map(|entry| {
            let entry = entry.as_object()?;
            Some(OpenOption {
                oid: entry.get("oid")?.as_str()?.to_owned(),
                id: entry.get("id")?.as_str()?.to_owned(),
            })
        })
        .collect();
    Some(OpenQuestion { qid, opts })
}

fn parse_server(raw: Option<&Value>) -> ServerState {
    let mut server = ServerState::default();
    let Some(object) = raw.and_then(Value::as_object) else {
        return server;
    };
    if let Some(open) = object.get("open").and_then(Value::as_object) {
        for (exam_id, entry) in open {
            let Some(entry) = entry.as_object() else {
                continue;
            };
            let Some(questions) = entry.get("questions").and_then(Value::as_array) else {
                continue;
            };
            let Some(session_id) = text_of(entry.get("sessionId"), 80) else {
                continue;
            };
            let Some(started_at) = text_of(entry.get("startedAt"), 40) else {
                continue;
            };
            let Some(expires_at) = text_of(entry.get("expiresAt"), 40) else {
                continue;
            };
            let Some(attempt_number) = entry
                .get("attemptNumber")
                .and_then(Value::as_f64)
                .filter(|value| (1.0..=1_000_000.0).contains(value))
            else {
                continue;
            };
            server.open.insert(
                exam_id.clone(),
                ServerSession {
                    session_id,
                    attempt_number: attempt_number.trunc() as i64,
                    started_at,
                    expires_at,
                    questions: questions.iter().filter_map(parse_open_question).collect(),
                },
            );
        }
    }
    if let Some(last) = object.get("lastQids").and_then(Value::as_object) {
        for (exam_id, list) in last {
            server
                .last_qids
                .insert(exam_id.clone(), string_list(Some(list), 200, 120));
        }
    }
    if let Some(counts) = object.get("attemptCount").and_then(Value::as_object) {
        for (exam_id, count) in counts {
            if let Some(value) = count
                .as_f64()
                .filter(|value| (0.0..=1_000_000.0).contains(value))
            {
                server
                    .attempt_count
                    .insert(exam_id.clone(), value.trunc() as i64);
            }
        }
    }
    if let Some(used) = object.get("used").and_then(Value::as_object) {
        for (exam_id, list) in used {
            server
                .used
                .insert(exam_id.clone(), string_list(Some(list), 5, 80));
        }
    }
    server
}

fn now_text(now: DateTime<Utc>) -> String {
    now.to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// Parse the stored record into the full state.
#[must_use]
pub fn parse_state(raw: Option<&Value>, catalog: &Catalog, now: DateTime<Utc>) -> ProgressState {
    let public = parse_stored_progress(raw, catalog, now);
    let server = if public.is_new {
        ServerState::default()
    } else {
        parse_server(raw.and_then(|value| value.get("_server")))
    };
    ProgressState {
        rev: public.rev,
        started_at: public.started_at,
        updated_at: public.updated_at,
        content_version: public.content_version,
        active_track: public.active_track,
        integrity_accepted_at: public.integrity_accepted_at,
        guide_read: public.guide_read,
        lessons: public.lessons,
        labs: public.labs,
        exams: public.exams,
        badges: public.badges,
        server,
        is_new: public.is_new,
    }
}

impl ProgressState {
    /// The read projection used for the public envelope.
    #[must_use]
    pub fn read_model(&self) -> StoredProgress {
        StoredProgress {
            rev: self.rev,
            started_at: self.started_at.clone(),
            updated_at: self.updated_at.clone(),
            content_version: self.content_version.clone(),
            active_track: self.active_track.clone(),
            integrity_accepted_at: self.integrity_accepted_at.clone(),
            guide_read: self.guide_read.clone(),
            lessons: self.lessons.clone(),
            labs: self.labs.clone(),
            exams: self.exams.clone(),
            server_open: self
                .server
                .open
                .iter()
                .map(|(exam_id, session)| {
                    (
                        exam_id.clone(),
                        OpenSession {
                            session_id: session.session_id.clone(),
                            started_at: session.started_at.clone(),
                            expires_at: session.expires_at.clone(),
                        },
                    )
                })
                .collect(),
            badges: self.badges.clone(),
            is_new: self.is_new,
        }
    }

    /// The public envelope value (`{progress, rev}`).
    #[must_use]
    pub fn envelope(&self, now: DateTime<Utc>) -> Value {
        let progress = self.read_model().public_json(now);
        let rev = progress
            .get("rev")
            .cloned()
            .unwrap_or(Value::from(self.rev));
        json!({ "progress": progress, "rev": rev })
    }

    /// The value written to `users.academy_progress_json` (includes `_server`).
    #[must_use]
    pub fn to_stored_json(&self) -> Value {
        let mut exams = Map::new();
        for (exam_id, entry) in &self.exams {
            let attempts: Vec<Value> = entry
                .attempts
                .iter()
                .map(|attempt| {
                    let module_scores: Map<String, Value> = attempt
                        .module_scores
                        .iter()
                        .map(|(module, score)| (module.clone(), number_value(*score)))
                        .collect();
                    json!({
                        "at": attempt.at,
                        "scorePercent": number_value(attempt.score_percent),
                        "passed": attempt.passed,
                        "criticalMissed": number_value(attempt.critical_missed),
                        "moduleScores": module_scores,
                        "durationSeconds": number_value(attempt.duration_seconds),
                    })
                })
                .collect();
            let mut value = Map::new();
            value.insert("attempts".to_owned(), Value::Array(attempts));
            if let Some(open) = &entry.open {
                value.insert(
                    "open".to_owned(),
                    json!({
                        "sessionId": open.session_id,
                        "startedAt": open.started_at,
                        "expiresAt": open.expires_at,
                    }),
                );
            }
            if let Some(passed_at) = &entry.passed_at {
                value.insert("passedAt".to_owned(), Value::String(passed_at.clone()));
            }
            value.insert("v".to_owned(), Value::String(entry.v.clone()));
            exams.insert(exam_id.clone(), Value::Object(value));
        }
        let open: Map<String, Value> = self
            .server
            .open
            .iter()
            .map(|(exam_id, session)| {
                let questions: Vec<Value> = session
                    .questions
                    .iter()
                    .map(|question| {
                        json!({
                            "qid": question.qid,
                            "opts": question
                                .opts
                                .iter()
                                .map(|option| json!({ "oid": option.oid, "id": option.id }))
                                .collect::<Vec<_>>(),
                        })
                    })
                    .collect();
                (
                    exam_id.clone(),
                    json!({
                        "sessionId": session.session_id,
                        "attemptNumber": session.attempt_number,
                        "startedAt": session.started_at,
                        "expiresAt": session.expires_at,
                        "questions": questions,
                    }),
                )
            })
            .collect();
        let server = json!({
            "open": open,
            "lastQids": self.server.last_qids,
            "attemptCount": self.server.attempt_count,
            "used": self.server.used,
        });
        let mut output = Map::new();
        output.insert("schema".to_owned(), Value::from(1));
        output.insert("rev".to_owned(), Value::from(self.rev));
        output.insert(
            "startedAt".to_owned(),
            Value::String(self.started_at.clone()),
        );
        output.insert(
            "updatedAt".to_owned(),
            Value::String(self.updated_at.clone()),
        );
        output.insert(
            "contentVersion".to_owned(),
            Value::String(self.content_version.clone()),
        );
        if let Some(track) = &self.active_track {
            output.insert("activeTrack".to_owned(), Value::String(track.clone()));
        }
        if let Some(accepted) = &self.integrity_accepted_at {
            output.insert(
                "integrityAcceptedAt".to_owned(),
                Value::String(accepted.clone()),
            );
        }
        output.insert(
            "guideRead".to_owned(),
            Value::Object(
                self.guide_read
                    .iter()
                    .map(|(id, entry)| (id.clone(), json!({ "v": entry.v, "at": entry.at })))
                    .collect(),
            ),
        );
        output.insert(
            "lessons".to_owned(),
            Value::Object(
                self.lessons
                    .iter()
                    .map(|(id, entry)| {
                        (
                            id.clone(),
                            json!({ "at": entry.at, "v": entry.v, "checkScore": entry.check_score }),
                        )
                    })
                    .collect(),
            ),
        );
        output.insert(
            "labs".to_owned(),
            Value::Object(
                self.labs
                    .iter()
                    .map(|(id, entry)| {
                        let mut value = Map::new();
                        value.insert("bestScore".to_owned(), number_value(entry.best_score));
                        value.insert("attempts".to_owned(), Value::from(entry.attempts));
                        if let Some(passed_at) = &entry.passed_at {
                            value.insert("passedAt".to_owned(), Value::String(passed_at.clone()));
                        }
                        value.insert(
                            "criticalErrors".to_owned(),
                            Value::from(entry.critical_errors),
                        );
                        value.insert("v".to_owned(), Value::String(entry.v.clone()));
                        (id.clone(), Value::Object(value))
                    })
                    .collect(),
            ),
        );
        output.insert("exams".to_owned(), Value::Object(exams));
        output.insert(
            "badges".to_owned(),
            Value::Array(
                self.badges
                    .iter()
                    .map(|badge| {
                        json!({
                            "id": badge.id,
                            "track": badge.track,
                            "earnedAt": badge.earned_at,
                            "expiresAt": badge.expires_at,
                            "v": badge.v,
                        })
                    })
                    .collect(),
            ),
        );
        output.insert("_server".to_owned(), server);
        Value::Object(output)
    }

    /// Apply the `mutate()` bump: `rev+1`, `updatedAt = now`, `contentVersion`.
    pub fn bump(&mut self, catalog: &Catalog, now: DateTime<Utc>) {
        self.rev += 1;
        self.updated_at = now_text(now);
        self.content_version = catalog.content_version.clone();
    }

    /// `hasLiveSession`.
    #[must_use]
    pub fn live_session(&self, exam_id: &str, now: DateTime<Utc>) -> Option<&ServerSession> {
        let session = self.server.open.get(exam_id)?;
        let expires = UtcMillis::parse_iso(&session.expires_at)?;
        (expires.as_millis() > now.timestamp_millis()).then_some(session)
    }
}

fn number_value(value: f64) -> Value {
    Number::from_f64(value).map_or(Value::Null, Value::Number)
}

/* ------------------------------------------------------------------------------- mutation loop */

/// The value a mutation returns plus the events to audit.
struct Mutation<T> {
    next: Option<ProgressState>,
    bump: bool,
    value: T,
    events: Vec<(String, Value)>,
}

impl<T> Mutation<T> {
    fn unchanged(value: T) -> Self {
        Self {
            next: None,
            bump: false,
            value,
            events: Vec::new(),
        }
    }
}

async fn load_user_record(
    state: &AppState,
    user_id: Uuid,
) -> Result<Option<(Option<Value>, chrono::NaiveDateTime)>, ApiError> {
    let row = sqlx::query("SELECT academy_progress_json, updated_at FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_optional(&state.pools.main)
        .await
        .map_err(database_error)?;
    let Some(row) = row else {
        return Ok(None);
    };
    let value: Option<Value> = row
        .try_get("academy_progress_json")
        .map_err(database_error)?;
    let version: chrono::NaiveDateTime = row.try_get("updated_at").map_err(database_error)?;
    Ok(Some((value, version)))
}

async fn save_progress(
    state: &AppState,
    user_id: Uuid,
    stored: &Value,
    version: chrono::NaiveDateTime,
    now: DateTime<Utc>,
) -> Result<bool, ApiError> {
    let updated = sqlx::query(
        "UPDATE users SET academy_progress_json = $2, updated_at = $3
          WHERE id = $1 AND updated_at = $4",
    )
    .bind(user_id)
    .bind(stored)
    .bind(now.naive_utc())
    .bind(version)
    .execute(&state.pools.main)
    .await
    .map_err(database_error)?
    .rows_affected();
    Ok(updated == 1)
}

/// `mutate()`: load, apply, compare-and-swap save (up to four attempts).
async fn mutate<T, F>(
    state: &AppState,
    user_id: Uuid,
    mut apply: F,
) -> Result<(T, Vec<(String, Value)>), ApiError>
where
    F: FnMut(&ProgressState, bool, DateTime<Utc>) -> Result<Mutation<T>, ApiError>,
{
    let catalog = super::catalog::catalog();
    for _ in 0..MAX_WRITE_ATTEMPTS {
        let Some((raw, version)) = load_user_record(state, user_id).await? else {
            return Err(super::user_not_found());
        };
        let now = Utc::now();
        let progress = parse_state(raw.as_ref(), catalog, now);
        let is_new = progress.is_new;
        let result = apply(&progress, is_new, now)?;
        let Some(mut next) = result.next else {
            return Ok((result.value, result.events));
        };
        if result.bump {
            next.bump(catalog, now);
        }
        let stored = next.to_stored_json();
        let encoded = stored.to_string();
        if encoded.len() > PROGRESS_MAX_BYTES {
            return Err(ApiError::new(
                413,
                "ACADEMY_PROGRESS_TOO_LARGE",
                "The academy progress record is too large",
            ));
        }
        if save_progress(state, user_id, &stored, version, now).await? {
            return Ok((result.value, result.events));
        }
    }
    Err(ApiError::new(
        409,
        "ACADEMY_BUSY",
        "The academy record is being updated, please retry",
    ))
}

/// `audit()`: one row per event, `entityType USER`, `entityId` the user.
async fn audit_events(
    state: &AppState,
    user_id: Uuid,
    role: &str,
    events: &[(String, Value)],
) -> Result<(), ApiError> {
    if events.is_empty() {
        return Ok(());
    }
    let actor = AuditActor {
        id: user_id,
        role: role.to_owned(),
        email: None,
        merchant_id: None,
        request_id: None,
        client_ip: None,
        user_agent: None,
    };
    let mut tx = state.pools.main.begin().await.map_err(database_error)?;
    for (action, after) in events {
        write_audit_on(
            &mut tx,
            state,
            &actor,
            action,
            "USER",
            &user_id.to_string(),
            json!({}),
            after.clone(),
        )
        .await?;
    }
    tx.commit().await.map_err(database_error)?;
    Ok(())
}

/* ------------------------------------------------------------------------------- zod helpers */

/// `isoDate`: a string of at most 40 characters that parses as a date.
fn iso_date(value: &Value, path: &str, issues: &mut Issues) -> Option<String> {
    let Some(text) = value.as_str() else {
        issues.at(
            &[path],
            "invalid_type",
            format!(
                "Invalid input: expected string, received {}",
                json_kind(value)
            ),
        );
        return None;
    };
    if js_len(text) > 40 {
        issues.at(
            &[path],
            "too_big",
            "Too big: expected string to have <=40 characters",
        );
        return None;
    }
    if !parse_iso_date(text) {
        issues.at(&[path], "custom", "must be an ISO date");
        return None;
    }
    Some(text.to_owned())
}

fn json_kind(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn parse_iso_date(value: &str) -> bool {
    if DateTime::parse_from_rfc3339(value.trim()).is_ok() {
        return true;
    }
    UtcMillis::parse_iso(value).is_some()
}

fn record_entries<'a>(
    value: &'a Value,
    path: &str,
    issues: &mut Issues,
) -> Option<&'a Map<String, Value>> {
    match value {
        Value::Object(map) => Some(map),
        other => {
            issues.at(
                &[path],
                "invalid_type",
                format!(
                    "Invalid input: expected record, received {}",
                    json_kind(other)
                ),
            );
            None
        }
    }
}

/// `progressPatchSchema`.
#[derive(Debug, Default, Clone)]
pub(crate) struct Patch {
    active_track: Option<String>,
    guide_read: BTreeMap<String, GuideEntry>,
    lessons: BTreeMap<String, LessonEntry>,
    labs: BTreeMap<String, LabEntry>,
}

fn parse_patch(value: &Value, catalog: &Catalog, issues: &mut Issues) -> Patch {
    let mut patch = Patch::default();
    let Some(map) = record_entries(value, "patch", issues) else {
        return patch;
    };
    if let Some(track) = map.get("activeTrack") {
        match track.as_str() {
            Some(track) if catalog.has_track(track) => {
                patch.active_track = Some(track.to_owned());
            }
            _ => {
                let options: Vec<&str> = catalog
                    .tracks
                    .iter()
                    .map(|track| track.id.as_str())
                    .collect();
                issues.at(
                    &["patch", "activeTrack"],
                    "invalid_value",
                    format!(
                        "Invalid option: expected one of {}",
                        options
                            .iter()
                            .map(|option| format!("\"{option}\""))
                            .collect::<Vec<_>>()
                            .join("|")
                    ),
                );
            }
        }
    }
    if let Some(entries) = map.get("guideRead") {
        let entries = match entries.as_object() {
            Some(entries) => Some(entries),
            None => {
                issues.at(
                    &["patch", "guideRead"],
                    "invalid_type",
                    "Invalid input: expected record, received non-object",
                );
                None
            }
        };
        if let Some(entries) = entries {
            for (id, entry) in entries {
                if id.is_empty() || js_len(id) > 120 {
                    issues.at(
                        &["patch", "guideRead", id.as_str()],
                        "too_big",
                        "key must be 1-120 characters",
                    );
                    continue;
                }
                let Some(entry) = entry.as_object() else {
                    issues.at(
                        &["patch", "guideRead", id.as_str()],
                        "invalid_type",
                        "Invalid input: expected object, received non-object",
                    );
                    continue;
                };
                let Some(v) =
                    version_field(entry, &["patch", "guideRead", id.as_str(), "v"], issues)
                else {
                    continue;
                };
                let Some(at) = entry
                    .get("at")
                    .and_then(|value| iso_date(value, "at", issues))
                else {
                    continue;
                };
                patch.guide_read.insert(id.clone(), GuideEntry { v, at });
            }
        }
    }
    if let Some(entries) = map.get("lessons") {
        let entries = match entries.as_object() {
            Some(entries) => Some(entries),
            None => {
                issues.at(
                    &["patch", "lessons"],
                    "invalid_type",
                    "Invalid input: expected record, received non-object",
                );
                None
            }
        };
        if let Some(entries) = entries {
            for (id, entry) in entries {
                if id.is_empty() || js_len(id) > 120 {
                    issues.at(
                        &["patch", "lessons", id.as_str()],
                        "too_big",
                        "key must be 1-120 characters",
                    );
                    continue;
                }
                let Some(entry) = entry.as_object() else {
                    issues.at(
                        &["patch", "lessons", id.as_str()],
                        "invalid_type",
                        "Invalid input: expected object, received non-object",
                    );
                    continue;
                };
                let Some(at) = entry
                    .get("at")
                    .and_then(|value| iso_date(value, "at", issues))
                else {
                    continue;
                };
                let Some(v) = version_field(entry, &["patch", "lessons", id.as_str(), "v"], issues)
                else {
                    continue;
                };
                let score = match entry.get("checkScore").and_then(Value::as_i64) {
                    Some(score) if (0..=2).contains(&score) => score,
                    _ => {
                        issues.at(
                            &["patch", "lessons", id.as_str(), "checkScore"],
                            "invalid_value",
                            "Invalid option: expected one of \"0\"|\"1\"|\"2\"",
                        );
                        continue;
                    }
                };
                patch.lessons.insert(
                    id.clone(),
                    LessonEntry {
                        at,
                        v,
                        check_score: score,
                    },
                );
            }
        }
    }
    if let Some(entries) = map.get("labs") {
        let entries = match entries.as_object() {
            Some(entries) => Some(entries),
            None => {
                issues.at(
                    &["patch", "labs"],
                    "invalid_type",
                    "Invalid input: expected record, received non-object",
                );
                None
            }
        };
        if let Some(entries) = entries {
            for (id, entry) in entries {
                if id.is_empty() || js_len(id) > 120 {
                    issues.at(
                        &["patch", "labs", id.as_str()],
                        "too_big",
                        "key must be 1-120 characters",
                    );
                    continue;
                }
                let Some(entry) = entry.as_object() else {
                    issues.at(
                        &["patch", "labs", id.as_str()],
                        "invalid_type",
                        "Invalid input: expected object, received non-object",
                    );
                    continue;
                };
                let Some(best_score) = number_in(
                    entry.get("bestScore"),
                    0.0,
                    100.0,
                    issues,
                    &["patch", "labs", id.as_str(), "bestScore"],
                ) else {
                    continue;
                };
                let Some(attempts) = int_in(
                    entry.get("attempts"),
                    0,
                    100_000,
                    issues,
                    &["patch", "labs", id.as_str(), "attempts"],
                ) else {
                    continue;
                };
                let Some(critical_errors) = int_in(
                    entry.get("criticalErrors"),
                    0,
                    10_000,
                    issues,
                    &["patch", "labs", id.as_str(), "criticalErrors"],
                ) else {
                    continue;
                };
                let Some(v) = version_field(entry, &["patch", "labs", id.as_str(), "v"], issues)
                else {
                    continue;
                };
                let passed_at = match entry.get("passedAt") {
                    None | Some(Value::Null) => None,
                    Some(value) => match iso_date(value, "passedAt", issues) {
                        Some(value) => Some(value),
                        None => continue,
                    },
                };
                patch.labs.insert(
                    id.clone(),
                    LabEntry {
                        best_score,
                        attempts,
                        passed_at,
                        critical_errors,
                        v,
                    },
                );
            }
        }
    }
    patch
}

fn version_field(entry: &Map<String, Value>, path: &[&str], issues: &mut Issues) -> Option<String> {
    match entry.get("v") {
        Some(Value::String(value)) => {
            if js_len(value) > 20 {
                issues.at(
                    path,
                    "too_big",
                    "Too big: expected string to have <=20 characters",
                );
                None
            } else {
                Some(value.clone())
            }
        }
        Some(other) => {
            issues.at(
                path,
                "invalid_type",
                format!(
                    "Invalid input: expected string, received {}",
                    json_kind(other)
                ),
            );
            None
        }
        None => {
            issues.at(
                path,
                "invalid_type",
                "Invalid input: expected string, received undefined",
            );
            None
        }
    }
}

fn number_in(
    value: Option<&Value>,
    min: f64,
    max: f64,
    issues: &mut Issues,
    path: &[&str],
) -> Option<f64> {
    let Some(value) = value else {
        issues.at(
            path,
            "invalid_type",
            "Invalid input: expected number, received undefined",
        );
        return None;
    };
    let Some(number) = value.as_f64() else {
        issues.at(
            path,
            "invalid_type",
            format!(
                "Invalid input: expected number, received {}",
                json_kind(value)
            ),
        );
        return None;
    };
    if number < min {
        issues.at(
            path,
            "too_small",
            format!("Too small: expected number to be >={min}"),
        );
        return None;
    }
    if number > max {
        issues.at(
            path,
            "too_big",
            format!("Too big: expected number to be <={max}"),
        );
        return None;
    }
    Some(number)
}

fn int_in(
    value: Option<&Value>,
    min: i64,
    max: i64,
    issues: &mut Issues,
    path: &[&str],
) -> Option<i64> {
    let Some(value) = value else {
        issues.at(
            path,
            "invalid_type",
            "Invalid input: expected number, received undefined",
        );
        return None;
    };
    let Some(number) = value.as_f64() else {
        issues.at(
            path,
            "invalid_type",
            format!(
                "Invalid input: expected number, received {}",
                json_kind(value)
            ),
        );
        return None;
    };
    if number.fract() != 0.0 {
        issues.at(
            path,
            "invalid_type",
            "Invalid input: expected int, received number",
        );
        return None;
    }
    let number = number as i64;
    if number < min {
        issues.at(
            path,
            "too_small",
            format!("Too small: expected number to be >={min}"),
        );
        return None;
    }
    if number > max {
        issues.at(
            path,
            "too_big",
            format!("Too big: expected number to be <={max}"),
        );
        return None;
    }
    Some(number)
}

/* ------------------------------------------------------------------------------- merge helpers */

fn time_ms(value: &str) -> i64 {
    UtcMillis::parse_iso(value).map_or(0, UtcMillis::as_millis)
}

/// `applyClientPatch` (already shape-validated): only known lesson/lab ids, never deletes.
#[must_use]
pub fn apply_client_patch(
    stored: &ProgressState,
    patch: Patch,
    catalog: &Catalog,
) -> ProgressState {
    let lesson_ids: BTreeSet<&str> = catalog
        .lessons
        .iter()
        .map(|lesson| lesson.id.as_str())
        .collect();
    let lab_ids: BTreeSet<&str> = catalog.labs.iter().map(|lab| lab.id.as_str()).collect();
    let mut next = stored.clone();
    if let Some(track) = patch.active_track {
        if catalog.has_track(&track) {
            next.active_track = Some(track);
        }
    }
    for (id, entry) in patch.guide_read {
        match next.guide_read.get(&id) {
            Some(existing) if time_ms(&entry.at) < time_ms(&existing.at) => {}
            _ => {
                next.guide_read.insert(id, entry);
            }
        }
    }
    for (id, entry) in patch.lessons {
        if !lesson_ids.contains(id.as_str()) {
            continue;
        }
        let replace = match next.lessons.get(&id) {
            None => true,
            Some(existing) => {
                time_ms(&entry.at) > time_ms(&existing.at)
                    || (time_ms(&entry.at) == time_ms(&existing.at)
                        && entry.check_score > existing.check_score)
            }
        };
        if replace {
            next.lessons.insert(id, entry);
        }
    }
    for (id, entry) in patch.labs {
        if !lab_ids.contains(id.as_str()) {
            continue;
        }
        let merged = match next.labs.get(&id) {
            None => entry,
            Some(existing) => {
                let best_is_new = entry.best_score > existing.best_score
                    || (entry.best_score == existing.best_score
                        && entry.critical_errors < existing.critical_errors);
                let best = if best_is_new { &entry } else { existing };
                let passed_at = [existing.passed_at.clone(), entry.passed_at.clone()]
                    .into_iter()
                    .flatten()
                    .min_by_key(|value| time_ms(value));
                LabEntry {
                    best_score: entry.best_score.max(existing.best_score),
                    attempts: entry.attempts.max(existing.attempts),
                    critical_errors: best.critical_errors,
                    v: best.v.clone(),
                    passed_at,
                }
            }
        };
        next.labs.insert(id, merged);
    }
    next
}

/// `patchKeyCounts`.
#[must_use]
pub fn patch_key_counts(patch: &Patch) -> Value {
    json!({
        "activeTrack": if patch.active_track.is_some() { 1 } else { 0 },
        "guideRead": patch.guide_read.len(),
        "lessons": patch.lessons.len(),
        "labs": patch.labs.len(),
    })
}

/// Wrap a handler returning an HTTP response (the read module's `respond` expects a JSON value).
fn respond_http<'a, F>(request: &'a HttpRequest, future: F) -> HandlerFuture<'a>
where
    F: std::future::Future<Output = Result<HttpResponse, ApiError>> + 'a,
{
    Box::pin(async move {
        match future.await {
            Ok(response) => response,
            Err(error) => error_response(request, error),
        }
    })
}

/* ----------------------------------------------------------------------------- PUT /progress */

/// `PUT /internal/admin/academy/progress` (`academy.ts:121`).
pub fn put_progress<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    respond_http(request, async move {
        let (user_id, role) = academy_user_id(principal)?;
        let body = json_body(payload, MAX_JSON_BODY_BYTES_DEFAULT).await?;
        let map = body_object(&body);
        let catalog = super::catalog::catalog();
        let mut issues = Issues::default();
        let base_rev = match map.get("baseRev").and_then(Value::as_i64) {
            Some(value) if value >= 0 => value,
            _ => {
                issues.at(
                    &["baseRev"],
                    "invalid_type",
                    "Invalid input: expected number, received non-number",
                );
                0
            }
        };
        let patch = match map.get("patch") {
            Some(value) => parse_patch(value, catalog, &mut issues),
            None => {
                issues.at(
                    &["patch"],
                    "invalid_type",
                    "Invalid input: expected object, received undefined",
                );
                Patch::default()
            }
        };
        issues.finish()?;
        let (value, events) = mutate(state, user_id, |progress, _is_new, now| {
            if base_rev != progress.rev {
                return Err(ApiError::new(
                    409,
                    "ACADEMY_REV_CONFLICT",
                    "The progress record changed; merge and retry",
                )
                .with_details(progress.envelope(now)));
            }
            let next = apply_client_patch(progress, patch.clone(), catalog);
            let mut bumped = next.clone();
            bumped.bump(catalog, now);
            let value = bumped.envelope(now);
            Ok(Mutation {
                next: Some(next),
                bump: true,
                value,
                events: vec![(
                    "ACADEMY_PROGRESS".to_owned(),
                    json!({ "keys": patch_key_counts(&patch), "rev": bumped.rev }),
                )],
            })
        })
        .await?;
        audit_events(state, user_id, role, &events).await?;
        Ok(json_ok(&value))
    })
}

/* -------------------------------------------------------------------------------- exam start */

fn academy_user_id(principal: Option<&Principal>) -> Result<(Uuid, &str), ApiError> {
    let (user_id, role) = super::academy_user(principal)?;
    let parsed = Uuid::parse_str(user_id)
        .map_err(|_| ApiError::new(401, "AUTH_REQUIRED", "The session subject is invalid"))?;
    Ok((parsed, role))
}

fn exam_id_param(request: &HttpRequest) -> Result<String, ApiError> {
    let segments: Vec<&str> = request.path().split('/').collect();
    let Some(raw) = segments.iter().rev().nth(1).copied() else {
        return Err(ApiError::new(400, "INVALID_BODY", "Invalid request data"));
    };
    if raw.is_empty() || js_len(raw) > 64 {
        return Err(
            ApiError::new(400, "INVALID_BODY", "Invalid request data").with_details(json!([{
                "path": ["examId"],
                "code": "too_big",
                "message": "examId must be 1-64 characters",
            }])),
        );
    }
    Ok(raw.to_owned())
}

/// The parsed `{integrityAccepted, checklist}` start body.
struct StartBody {
    integrity_accepted: bool,
    checklist: Option<Vec<String>>,
}

fn parse_start_body(body: &Value) -> Result<StartBody, ApiError> {
    let map = body_object(body);
    let mut issues = Issues::default();
    let integrity_accepted = match map.get("integrityAccepted") {
        None => false,
        Some(Value::Bool(value)) => *value,
        Some(_) => {
            issues.at(
                &["integrityAccepted"],
                "invalid_type",
                "Invalid input: expected boolean, received non-boolean",
            );
            false
        }
    };
    let checklist = match map.get("checklist") {
        None => None,
        Some(Value::Array(entries)) => {
            if entries.len() > 10 {
                issues.at(
                    &["checklist"],
                    "too_big",
                    "Too big: expected array to have <=10 items",
                );
            }
            let mut out = Vec::new();
            for (index, entry) in entries.iter().enumerate() {
                let index_text = index.to_string();
                match entry {
                    Value::String(text) if js_len(text) <= 64 => out.push(text.clone()),
                    Value::String(_) => issues.at(
                        &["checklist", index_text.as_str()],
                        "too_big",
                        "Too big: expected string to have <=64 characters",
                    ),
                    _ => issues.at(
                        &["checklist", index_text.as_str()],
                        "invalid_type",
                        "Invalid input: expected string, received non-string",
                    ),
                }
            }
            Some(out)
        }
        Some(_) => {
            issues.at(
                &["checklist"],
                "invalid_type",
                "Invalid input: expected array, received non-array",
            );
            None
        }
    };
    issues.finish()?;
    Ok(StartBody {
        integrity_accepted,
        checklist,
    })
}

fn random_id() -> String {
    let uuid = Uuid::new_v4();
    uuid.as_bytes()[..4]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// `startResponse`.
fn start_response(
    progress: &ProgressState,
    blueprint: &Blueprint,
    resumed: bool,
) -> Result<Value, ApiError> {
    let session =
        progress.server.open.get(&blueprint.id).ok_or_else(|| {
            ApiError::new(500, "SERVER_ERROR", "The exam session could not be read")
        })?;
    let index = question_index();
    let mut questions = Vec::with_capacity(session.questions.len());
    for state in &session.questions {
        let Some(question) = index.get(state.qid.as_str()) else {
            continue;
        };
        let texts: BTreeMap<&str, &str> = question
            .options
            .iter()
            .map(|option| (option.id.as_str(), option.text.as_str()))
            .collect();
        questions.push(json!({
            "qid": question.id,
            "type": question.kind,
            "stem": question.stem,
            "options": state
                .opts
                .iter()
                .map(|option| json!({
                    "oid": option.oid,
                    "text": texts.get(option.id.as_str()).copied().unwrap_or(""),
                }))
                .collect::<Vec<_>>(),
        }));
    }
    Ok(json!({
        "examId": blueprint.id,
        "sessionId": session.session_id,
        "startedAt": session.started_at,
        "expiresAt": session.expires_at,
        "questionCount": questions.len(),
        "resumed": resumed,
        "questions": questions,
    }))
}

/// `POST /exams/:examId/start` (`academy.ts:133`).
pub fn start_exam<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    respond_http(request, async move {
        let (user_id, role) = academy_user_id(principal)?;
        let exam_id = exam_id_param(request)?;
        let body = json_body(payload, MAX_JSON_BODY_BYTES_DEFAULT).await?;
        let parsed = parse_start_body(&body)?;
        let Some(blueprint) = blueprint_of(&exam_id) else {
            return Err(ApiError::new(
                404,
                "ACADEMY_EXAM_NOT_FOUND",
                "The exam does not exist",
            ));
        };
        let catalog = super::catalog::catalog();
        let read_blueprint = super::catalog::blueprint(&exam_id).ok_or_else(|| {
            ApiError::new(404, "ACADEMY_EXAM_NOT_FOUND", "The exam does not exist")
        })?;
        let (value, events) = mutate(state, user_id, |progress, _is_new, now| {
            if progress.live_session(&exam_id, now).is_some() {
                return Ok(Mutation::unchanged(start_response(
                    progress, blueprint, true,
                )?));
            }
            if !parsed.integrity_accepted {
                return Err(ApiError::new(
                    422,
                    "ACADEMY_INTEGRITY_REQUIRED",
                    "The integrity statement must be accepted before an exam can be started",
                ));
            }
            let eligibility = super::catalog::compute_eligibility(
                &progress.read_model(),
                read_blueprint,
                catalog,
                now,
            );
            if eligibility.get("eligible") != Some(&Value::Bool(true)) {
                return Err(ApiError::new(
                    422,
                    "ACADEMY_NOT_ELIGIBLE",
                    "You are not eligible to start this exam yet",
                )
                .with_details(eligibility));
            }
            let existing_attempts = progress
                .exams
                .get(&exam_id)
                .map_or(0, |entry| entry.attempts.len() as i64);
            let attempt_number = progress
                .server
                .attempt_count
                .get(&exam_id)
                .copied()
                .unwrap_or(existing_attempts)
                + 1;
            let seed = seed_for(&user_id.to_string(), &exam_id, attempt_number);
            let mut rng = mulberry32(seed);
            let previous = progress
                .server
                .last_qids
                .get(&exam_id)
                .cloned()
                .unwrap_or_default();
            let picked = pick_questions(blueprint, &exam_bank().questions, &mut rng, &previous);
            let mut next_id = random_id;
            let questions = build_question_state(&picked, &mut rng, &mut next_id);
            let started_at = now_text(now);
            let expires_at =
                now_text(now + chrono::Duration::minutes(blueprint.time_limit_minutes.max(0)));
            let session_id = Uuid::new_v4().to_string();
            let mut next = progress.clone();
            next.server.open.insert(
                exam_id.clone(),
                ServerSession {
                    session_id: session_id.clone(),
                    attempt_number,
                    started_at: started_at.clone(),
                    expires_at: expires_at.clone(),
                    questions: questions.clone(),
                },
            );
            next.server
                .attempt_count
                .insert(exam_id.clone(), attempt_number);
            next.server.last_qids.insert(
                exam_id.clone(),
                questions
                    .iter()
                    .map(|question| question.qid.clone())
                    .collect(),
            );
            if next.integrity_accepted_at.is_none() {
                next.integrity_accepted_at = Some(started_at.clone());
            }
            let entry = next
                .exams
                .entry(exam_id.clone())
                .or_insert_with(|| ExamEntry {
                    attempts: Vec::new(),
                    open: None,
                    passed_at: None,
                    v: catalog.content_version.clone(),
                });
            entry.open = Some(OpenSession {
                session_id: session_id.clone(),
                started_at: started_at.clone(),
                expires_at: expires_at.clone(),
            });
            entry.v = catalog.content_version.clone();
            let value = start_response(&next, blueprint, false)?;
            Ok(Mutation {
                next: Some(next),
                bump: true,
                value,
                events: vec![(
                    "ACADEMY_EXAM_STARTED".to_owned(),
                    json!({
                        "examId": exam_id,
                        "attemptNumber": attempt_number,
                        "questionCount": questions.len(),
                    }),
                )],
            })
        })
        .await?;
        audit_events(state, user_id, role, &events).await?;
        if let Some(checklist) = parsed.checklist.filter(|checklist| !checklist.is_empty()) {
            audit_events(
                state,
                user_id,
                role,
                &[(
                    "ACADEMY_EXAM_STARTED_WITH_CHECKLIST".to_owned(),
                    json!({ "examId": exam_id, "checklist": checklist }),
                )],
            )
            .await?;
        }
        Ok(json_ok(&value))
    })
}

/* ------------------------------------------------------------------------------- exam submit */

/// The parsed submit body.
struct SubmitBody {
    session_id: String,
    answers: BTreeMap<String, AnswerValue>,
}

#[derive(Debug, Clone)]
enum AnswerValue {
    One(String),
    Many(Vec<String>),
}

fn parse_submit_body(body: &Value) -> Result<SubmitBody, ApiError> {
    let map = body_object(body);
    let mut issues = Issues::default();
    let session_id = match map.get("sessionId") {
        Some(Value::String(value)) if !value.is_empty() && js_len(value) <= 80 => {
            Some(value.clone())
        }
        Some(_) => {
            issues.at(
                &["sessionId"],
                "invalid_type",
                "Invalid input: expected string, received non-string",
            );
            None
        }
        None => {
            issues.at(
                &["sessionId"],
                "invalid_type",
                "Invalid input: expected string, received undefined",
            );
            None
        }
    };
    let mut answers = BTreeMap::new();
    match map.get("answers") {
        Some(Value::Object(entries)) => {
            for (qid, answer) in entries {
                if qid.is_empty() || js_len(qid) > 40 {
                    issues.at(&["answers", qid], "too_big", "qid must be 1-40 characters");
                    continue;
                }
                match answer {
                    Value::String(value) if js_len(value) <= 40 => {
                        answers.insert(qid.clone(), AnswerValue::One(value.clone()));
                    }
                    Value::Array(values) => {
                        if values.len() > 20 {
                            issues.at(
                                &["answers", qid],
                                "too_big",
                                "Too big: expected array to have <=20 items",
                            );
                            continue;
                        }
                        let mut out = Vec::new();
                        let mut valid = true;
                        for value in values {
                            match value {
                                Value::String(value) if js_len(value) <= 40 => {
                                    out.push(value.clone());
                                }
                                _ => {
                                    issues.at(
                                        &["answers", qid],
                                        "invalid_type",
                                        "Invalid input: expected string, received non-string",
                                    );
                                    valid = false;
                                    break;
                                }
                            }
                        }
                        if valid {
                            answers.insert(qid.clone(), AnswerValue::Many(out));
                        }
                    }
                    _ => issues.at(
                        &["answers", qid],
                        "invalid_type",
                        "Invalid input: expected string or array, received non-string",
                    ),
                }
            }
        }
        Some(_) => issues.at(
            &["answers"],
            "invalid_type",
            "Invalid input: expected record, received non-array",
        ),
        None => issues.at(
            &["answers"],
            "invalid_type",
            "Invalid input: expected record, received undefined",
        ),
    }
    issues.finish()?;
    Ok(SubmitBody {
        session_id: session_id.ok_or_else(ApiError::server_error)?,
        answers,
    })
}

/// Map session answers onto bank option ids (`byOid`) and build the crate answers.
fn graded_answers(
    session: &ServerSession,
    submitted: &BTreeMap<String, AnswerValue>,
) -> ExamAnswers {
    let mut answers = ExamAnswers::new();
    for state in &session.questions {
        let Some(answer) = submitted.get(&state.qid) else {
            continue;
        };
        let by_oid: BTreeMap<&str, &str> = state
            .opts
            .iter()
            .map(|option| (option.oid.as_str(), option.id.as_str()))
            .collect();
        let kind = question_index()
            .get(state.qid.as_str())
            .map_or("single", |question| question.kind.as_str());
        match kind {
            "number" => {
                if let AnswerValue::One(value) = answer {
                    answers.insert(state.qid.clone(), ExamAnswer::Choice(value.clone()));
                }
            }
            "multi" => {
                let mapped: Vec<String> = match answer {
                    AnswerValue::One(value) => by_oid
                        .get(value.as_str())
                        .map(|id| vec![(*id).to_owned()])
                        .unwrap_or_default(),
                    AnswerValue::Many(values) => values
                        .iter()
                        .filter_map(|value| by_oid.get(value.as_str()))
                        .map(|id| (*id).to_owned())
                        .collect(),
                };
                if !mapped.is_empty() {
                    answers.insert(state.qid.clone(), ExamAnswer::Multi(unique(mapped)));
                }
            }
            "order" => {
                let raw: Vec<&str> = match answer {
                    AnswerValue::One(value) => vec![value.as_str()],
                    AnswerValue::Many(values) => values.iter().map(String::as_str).collect(),
                };
                let mut mapped = Vec::with_capacity(raw.len());
                let mut unknown = false;
                for value in raw {
                    match by_oid.get(value) {
                        Some(id) => mapped.push((*id).to_owned()),
                        None => unknown = true,
                    }
                }
                // The TS compares the mapped sequence, so an unknown id can never match.
                let answer = if unknown {
                    ExamAnswer::Multi(vec!["__unknown_option__".to_owned()])
                } else {
                    ExamAnswer::Multi(mapped)
                };
                answers.insert(state.qid.clone(), answer);
            }
            _ => {
                let mapped: Vec<String> = match answer {
                    AnswerValue::One(value) => by_oid
                        .get(value.as_str())
                        .map(|id| vec![(*id).to_owned()])
                        .unwrap_or_default(),
                    AnswerValue::Many(values) => values
                        .iter()
                        .filter_map(|value| by_oid.get(value.as_str()))
                        .map(|id| (*id).to_owned())
                        .collect(),
                };
                let mapped = unique(mapped);
                match mapped.len() {
                    0 => {}
                    1 => {
                        answers.insert(state.qid.clone(), ExamAnswer::Choice(mapped[0].clone()));
                    }
                    _ => {
                        answers.insert(state.qid.clone(), ExamAnswer::Multi(mapped));
                    }
                }
            }
        }
    }
    answers
}

fn unique(values: Vec<String>) -> Vec<String> {
    let mut out = Vec::new();
    for value in values {
        if !out.contains(&value) {
            out.push(value);
        }
    }
    out
}

/// The item list of `gradeExam` (`ExamResultItem`).
fn graded_items(
    session: &ServerSession,
    submitted: &BTreeMap<String, AnswerValue>,
    graded: &pg_domain_academy::ExamResult,
) -> Vec<Value> {
    let index = question_index();
    let mut items = Vec::new();
    for state in &session.questions {
        let Some(question) = index.get(state.qid.as_str()) else {
            continue;
        };
        let Some(outcome) = graded.outcome_of(&question.id) else {
            continue;
        };
        let by_oid: BTreeMap<&str, &str> = state
            .opts
            .iter()
            .map(|option| (option.oid.as_str(), option.id.as_str()))
            .collect();
        let answer = submitted.get(&state.qid);
        let mut item = Map::new();
        item.insert("qid".to_owned(), Value::String(question.id.clone()));
        item.insert("module".to_owned(), Value::String(question.module.clone()));
        item.insert("type".to_owned(), Value::String(question.kind.clone()));
        item.insert("stem".to_owned(), Value::String(question.stem.clone()));
        item.insert("critical".to_owned(), Value::Bool(question.critical));
        item.insert("correct".to_owned(), Value::Bool(outcome.correct));
        item.insert("answered".to_owned(), Value::Bool(outcome.answered));
        item.insert("why".to_owned(), Value::String(question.why.clone()));
        item.insert(
            "refs".to_owned(),
            Value::Array(question.refs.iter().cloned().map(Value::String).collect()),
        );
        match question.kind.as_str() {
            "number" => {
                let given = match answer {
                    Some(AnswerValue::One(value)) => Some(value.as_str()),
                    _ => None,
                };
                let mut number = Map::new();
                if let Some(given) = given.filter(|value| js_len(value) <= 40) {
                    number.insert("yourAnswer".to_owned(), Value::String(given.to_owned()));
                }
                number.insert(
                    "correctAnswer".to_owned(),
                    Value::String(question.answer.clone().unwrap_or_default()),
                );
                if let Some(tolerance) = &question.tolerance {
                    number.insert("tolerance".to_owned(), Value::String(tolerance.clone()));
                }
                item.insert("number".to_owned(), Value::Object(number));
            }
            "order" => {
                let raw: Vec<&str> = match answer {
                    Some(AnswerValue::One(value)) => vec![value.as_str()],
                    Some(AnswerValue::Many(values)) => values.iter().map(String::as_str).collect(),
                    None => Vec::new(),
                };
                let your_order: Vec<String> = unique(
                    raw.iter()
                        .filter(|value| by_oid.contains_key(**value))
                        .map(|value| (*value).to_owned())
                        .collect(),
                );
                let texts: BTreeMap<&str, &str> = question
                    .options
                    .iter()
                    .map(|option| (option.id.as_str(), option.text.as_str()))
                    .collect();
                let oid_of: BTreeMap<&str, &str> = state
                    .opts
                    .iter()
                    .map(|option| (option.id.as_str(), option.oid.as_str()))
                    .collect();
                item.insert(
                    "order".to_owned(),
                    json!({
                        "items": state
                            .opts
                            .iter()
                            .map(|option| json!({
                                "oid": option.oid,
                                "text": texts.get(option.id.as_str()).copied().unwrap_or(""),
                            }))
                            .collect::<Vec<_>>(),
                        "yourOrder": your_order,
                        "correctOrder": question
                            .options
                            .iter()
                            .map(|option| oid_of.get(option.id.as_str()).copied().unwrap_or("").to_owned())
                            .collect::<Vec<_>>(),
                    }),
                );
            }
            _ => {
                let picked: BTreeSet<&str> = match answer {
                    Some(AnswerValue::One(value)) => {
                        by_oid.get(value.as_str()).copied().into_iter().collect()
                    }
                    Some(AnswerValue::Many(values)) => values
                        .iter()
                        .filter_map(|value| by_oid.get(value.as_str()).copied())
                        .collect(),
                    None => BTreeSet::new(),
                };
                let options: Vec<Value> = state
                    .opts
                    .iter()
                    .map(|option| {
                        let bank = question
                            .options
                            .iter()
                            .find(|candidate| candidate.id == option.id);
                        let mut value = Map::new();
                        value.insert("oid".to_owned(), Value::String(option.oid.clone()));
                        value.insert(
                            "text".to_owned(),
                            Value::String(
                                bank.map_or_else(String::new, |option| option.text.clone()),
                            ),
                        );
                        value.insert(
                            "correct".to_owned(),
                            Value::Bool(bank.is_some_and(|option| option.correct)),
                        );
                        value.insert(
                            "selected".to_owned(),
                            Value::Bool(picked.contains(option.id.as_str())),
                        );
                        if let Some(note) = bank.and_then(|option| option.note.clone()) {
                            value.insert("note".to_owned(), Value::String(note));
                        }
                        Value::Object(value)
                    })
                    .collect();
                item.insert("options".to_owned(), Value::Array(options));
            }
        }
        items.push(Value::Object(item));
    }
    items
}

/// `POST /exams/:examId/submit` (`academy.ts:144`).
pub fn submit_exam<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    respond_http(request, async move {
        let (user_id, role) = academy_user_id(principal)?;
        let exam_id = exam_id_param(request)?;
        let body = json_body(payload, MAX_JSON_BODY_BYTES_DEFAULT).await?;
        let parsed = parse_submit_body(&body)?;
        let Some(blueprint) = blueprint_of(&exam_id) else {
            return Err(ApiError::new(
                404,
                "ACADEMY_EXAM_NOT_FOUND",
                "The exam does not exist",
            ));
        };
        let catalog = super::catalog::catalog();
        #[allow(clippy::type_complexity)]
        let ((result, badge), events): ((Value, Option<Badge>), Vec<(String, Value)>) =
            mutate(state, user_id, |progress, _is_new, now| {
                let Some(session) = progress.server.open.get(&exam_id) else {
                    let used = progress.server.used.get(&exam_id);
                    if used.is_some_and(|used| used.contains(&parsed.session_id)) {
                        return Err(ApiError::new(
                            422,
                            "ACADEMY_SESSION_USED",
                            "This exam session was already submitted",
                        ));
                    }
                    return Err(ApiError::new(
                        422,
                        "ACADEMY_SESSION_EXPIRED",
                        "This exam session is no longer open",
                    ));
                };
                if session.session_id != parsed.session_id {
                    let used = progress.server.used.get(&exam_id);
                    if used.is_some_and(|used| used.contains(&parsed.session_id)) {
                        return Err(ApiError::new(
                            422,
                            "ACADEMY_SESSION_USED",
                            "This exam session was already submitted",
                        ));
                    }
                    return Err(ApiError::new(
                        422,
                        "ACADEMY_SESSION_EXPIRED",
                        "This exam session is no longer open",
                    ));
                }
                let started_ms = UtcMillis::parse_iso(&session.started_at)
                    .map_or(now.timestamp_millis(), UtcMillis::as_millis);
                let expires_ms = UtcMillis::parse_iso(&session.expires_at)
                    .map_or(now.timestamp_millis(), UtcMillis::as_millis);
                let expired = now.timestamp_millis() > expires_ms + SUBMIT_GRACE_MS;
                let answers = graded_answers(session, &parsed.answers);
                let questions: Vec<ExamQuestion> = session
                    .questions
                    .iter()
                    .filter_map(|state| {
                        question_index()
                            .get(state.qid.as_str())
                            .map(|question| ExamQuestion {
                                id: question.id.clone(),
                                module: question.module.clone(),
                                kind: question_kind(&question.kind),
                                points: 1,
                                critical: question.critical,
                                options: question
                                    .options
                                    .iter()
                                    .map(|option| ExamOption {
                                        id: option.id.clone(),
                                        correct: option.correct,
                                    })
                                    .collect(),
                                answer: question.answer.clone(),
                                tolerance: question.tolerance.clone(),
                            })
                    })
                    .collect();
                let graded = grade_exam_with(
                    &answers,
                    &questions,
                    GradeOptions {
                        pass_threshold: blueprint.pass_percent,
                        zero_out: expired,
                        mode: ScoringMode::Exact,
                    },
                );
                let passed = graded.passed;
                let limit_ms = blueprint.time_limit_minutes.max(0) * 60_000;
                let duration_ms = (now.timestamp_millis() - started_ms).clamp(0, limit_ms);
                let duration_seconds = (duration_ms as f64 / 1000.0).round() as i64;
                let at = now_text(now);
                let attempts_list = {
                    let mut attempts = progress
                        .exams
                        .get(&exam_id)
                        .map(|entry| entry.attempts.clone())
                        .unwrap_or_default();
                    attempts.push(ExamAttempt {
                        at: at.clone(),
                        score_percent: f64::from(graded.score_percent),
                        passed,
                        critical_missed: f64::from(
                            u32::try_from(graded.critical_missed).unwrap_or(u32::MAX),
                        ),
                        module_scores: graded
                            .module_scores
                            .iter()
                            .map(|(module, score)| (module.clone(), f64::from(*score)))
                            .collect(),
                        duration_seconds: duration_seconds as f64,
                    });
                    let drain = attempts.len().saturating_sub(MAX_STORED_ATTEMPTS);
                    attempts.drain(..drain);
                    attempts
                };
                let mut next = progress.clone();
                let mut used = next.server.used.get(&exam_id).cloned().unwrap_or_default();
                used.push(session.session_id.clone());
                let drain = used.len().saturating_sub(5);
                used.drain(..drain);
                next.server.used.insert(exam_id.clone(), used);
                next.server
                    .attempt_count
                    .insert(exam_id.clone(), session.attempt_number);
                next.server.last_qids.insert(
                    exam_id.clone(),
                    session
                        .questions
                        .iter()
                        .map(|question| question.qid.clone())
                        .collect(),
                );
                next.server.open.remove(&exam_id);
                let previous_passed_at = progress
                    .exams
                    .get(&exam_id)
                    .and_then(|entry| entry.passed_at.clone());
                let entry = next
                    .exams
                    .entry(exam_id.clone())
                    .or_insert_with(|| ExamEntry {
                        attempts: Vec::new(),
                        open: None,
                        passed_at: None,
                        v: catalog.content_version.clone(),
                    });
                entry.attempts = attempts_list;
                entry.open = None;
                entry.v = catalog.content_version.clone();
                entry.passed_at = if passed {
                    Some(at.clone())
                } else {
                    previous_passed_at
                };
                let mut badge: Option<Badge> = None;
                let mut item_events = vec![(
                    "ACADEMY_EXAM_SUBMITTED".to_owned(),
                    json!({
                        "examId": exam_id,
                        "attemptNumber": session.attempt_number,
                        "scorePercent": graded.score_percent,
                        "passed": passed,
                        "criticalMissed": graded.critical_missed,
                    }),
                )];
                if passed {
                    if let Some(_track) = catalog.track(&blueprint.track) {
                        let badge_code = track_badges()
                            .get(&blueprint.track)
                            .cloned()
                            .filter(|badge| !badge.is_empty())
                            .unwrap_or_else(|| format!("{}_CERTIFIED", blueprint.track));
                        let earned = UtcMillis::from_millis(now.timestamp_millis());
                        let expires = expires_at(earned)
                            .and_then(UtcMillis::to_iso_string)
                            .unwrap_or_else(|| at.clone());
                        let earned_badge = Badge {
                            id: badge_code,
                            track: blueprint.track.clone(),
                            earned_at: at.clone(),
                            expires_at: expires,
                            v: catalog.content_version.clone(),
                        };
                        next.badges
                            .retain(|existing| existing.track != blueprint.track);
                        next.badges.push(earned_badge.clone());
                        item_events.push((
                            "ACADEMY_BADGE_ISSUED".to_owned(),
                            json!({
                                "examId": exam_id,
                                "track": blueprint.track,
                                "badgeId": earned_badge.id,
                                "expiresAt": earned_badge.expires_at,
                            }),
                        ));
                        badge = Some(earned_badge);
                    }
                }
                let cooldown_until = if passed {
                    None
                } else {
                    Some(now_text(
                        now + chrono::Duration::minutes(blueprint.cooldown_minutes.max(0)),
                    ))
                };
                let module_scores: Map<String, Value> = graded
                    .module_scores
                    .iter()
                    .map(|(module, score)| (module.clone(), Value::from(*score)))
                    .collect();
                let mut result = Map::new();
                result.insert("examId".to_owned(), Value::String(exam_id.clone()));
                result.insert("track".to_owned(), Value::String(blueprint.track.clone()));
                result.insert(
                    "attemptNumber".to_owned(),
                    Value::from(session.attempt_number),
                );
                result.insert("passed".to_owned(), Value::Bool(passed));
                result.insert("scorePercent".to_owned(), Value::from(graded.score_percent));
                result.insert(
                    "passPercent".to_owned(),
                    Value::from(blueprint.pass_percent),
                );
                result.insert(
                    "criticalMissed".to_owned(),
                    Value::from(u64::try_from(graded.critical_missed).unwrap_or(u64::MAX)),
                );
                result.insert("moduleScores".to_owned(), Value::Object(module_scores));
                result.insert("durationSeconds".to_owned(), Value::from(duration_seconds));
                result.insert("expired".to_owned(), Value::Bool(expired));
                result.insert(
                    "items".to_owned(),
                    Value::Array(graded_items(session, &parsed.answers, &graded)),
                );
                result.insert(
                    "reviewRequired".to_owned(),
                    Value::Array(
                        graded
                            .review_required
                            .iter()
                            .cloned()
                            .map(Value::String)
                            .collect(),
                    ),
                );
                if let Some(badge) = &badge {
                    result.insert(
                        "badge".to_owned(),
                        json!({
                            "id": badge.id,
                            "track": badge.track,
                            "earnedAt": badge.earned_at,
                            "expiresAt": badge.expires_at,
                            "v": badge.v,
                        }),
                    );
                }
                if let Some(until) = cooldown_until {
                    result.insert("cooldownUntil".to_owned(), Value::String(until));
                }
                Ok(Mutation {
                    next: Some(next),
                    bump: true,
                    value: (Value::Object(result), badge),
                    events: item_events,
                })
            })
            .await?;
        audit_events(state, user_id, role, &events).await?;
        if let Some(badge) = badge {
            // The certificate is best-effort, like the TS `try/catch`.
            match issue_certificate(state, user_id, &badge).await {
                Ok(certificate) => {
                    audit_events(
                        state,
                        user_id,
                        role,
                        &[(
                            "ACADEMY_CERTIFICATE_ISSUED".to_owned(),
                            json!({
                                "track": certificate.track_id,
                                "certificateId": certificate.display_id,
                                "badgeCode": badge.id,
                                "earnedAt": badge.earned_at,
                                "expiresAt": badge.expires_at,
                            }),
                        )],
                    )
                    .await?;
                }
                Err(error) => {
                    tracing::error!(error = %error.message, "academy certificate issuance failed");
                }
            }
        }
        Ok(json_ok(&result))
    })
}

/// The certificate identity a successful submission records.
struct IssuedCertificate {
    track_id: String,
    display_id: String,
}

async fn issue_certificate(
    state: &AppState,
    user_id: Uuid,
    badge: &Badge,
) -> Result<IssuedCertificate, ApiError> {
    let email: String = sqlx::query("SELECT email FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_optional(&state.pools.main)
        .await
        .map_err(database_error)?
        .map(|row| row.try_get::<String, _>("email"))
        .transpose()
        .map_err(database_error)?
        .ok_or_else(super::user_not_found)?;
    let holder_name = email
        .split('@')
        .next()
        .unwrap_or("Certified operator")
        .trim()
        .to_owned();
    let holder_name = if holder_name.is_empty() {
        "Certified operator".to_owned()
    } else {
        holder_name
    };
    let certificate =
        super::ensure_certificate(state, user_id, &badge.track, badge, &holder_name).await?;
    Ok(IssuedCertificate {
        track_id: badge.track.clone(),
        display_id: certificate.display_id,
    })
}

/* ------------------------------------------------------------------- certificate revocation */

/// `POST /certificates/:identifier/revoke` (`academy.ts:192`).
pub fn revoke_certificate<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    respond_http(request, async move {
        let (user_id, role) = academy_user_id(principal)?;
        super::require_security_admin(
            role,
            "Only security administrators can revoke a certificate",
        )?;
        let segments: Vec<&str> = request.path().split('/').collect();
        let identifier = segments
            .iter()
            .rev()
            .nth(1)
            .copied()
            .unwrap_or_default()
            .trim()
            .to_owned();
        if js_len(&identifier) < 8 || js_len(&identifier) > 64 {
            return Err(
                ApiError::new(400, "INVALID_BODY", "Invalid request data").with_details(json!([{
                    "path": ["identifier"],
                    "code": "too_small",
                    "message": "identifier must be 8-64 characters",
                }])),
            );
        }
        let body = json_body(payload, MAX_JSON_BODY_BYTES_DEFAULT).await?;
        let map = body_object(&body);
        let mut issues = Issues::default();
        let unknown: Vec<&str> = map
            .keys()
            .filter(|key| *key != "reason")
            .map(String::as_str)
            .collect();
        if !unknown.is_empty() {
            issues.at(
                &[],
                "unrecognized_keys",
                format!("Unrecognized keys: {unknown:?}"),
            );
        }
        let reason = match map.get("reason") {
            Some(Value::String(value)) => {
                let trimmed = value.trim().to_owned();
                let length = js_len(&trimmed);
                if length < 5 {
                    issues.at(
                        &["reason"],
                        "too_small",
                        "Too small: expected string to have >=5 characters",
                    );
                    None
                } else if length > 500 {
                    issues.at(
                        &["reason"],
                        "too_big",
                        "Too big: expected string to have <=500 characters",
                    );
                    None
                } else {
                    Some(trimmed)
                }
            }
            Some(_) => {
                issues.at(
                    &["reason"],
                    "invalid_type",
                    "Invalid input: expected string, received non-string",
                );
                None
            }
            None => {
                issues.at(
                    &["reason"],
                    "invalid_type",
                    "Invalid input: expected string, received undefined",
                );
                None
            }
        };
        issues.finish()?;
        let reason = reason.ok_or_else(ApiError::server_error)?;
        let row = sqlx::query(
            "SELECT id, status::text AS status FROM academy_certificates
              WHERE public_id = $1 OR display_id = $1
              LIMIT 1",
        )
        .bind(&identifier)
        .fetch_optional(&state.pools.main)
        .await
        .map_err(database_error)?;
        let Some(row) = row else {
            return Err(ApiError::new(
                404,
                "CERTIFICATE_NOT_FOUND",
                "The certificate could not be revoked",
            ));
        };
        let certificate_id: Uuid = row.try_get("id").map_err(database_error)?;
        let status: String = row.try_get("status").map_err(database_error)?;
        if status != "REVOKED" {
            let revocation_reason: String = reason.chars().take(500).collect();
            sqlx::query(
                "UPDATE academy_certificates
                    SET status = 'REVOKED'::\"AcademyCertificateStatus\", revoked_at = now(),
                        revoked_by_user_id = $2, revocation_reason = $3, updated_at = now()
                  WHERE id = $1",
            )
            .bind(certificate_id)
            .bind(user_id)
            .bind(&revocation_reason)
            .execute(&state.pools.main)
            .await
            .map_err(database_error)?;
        }
        audit_events(
            state,
            user_id,
            role,
            &[(
                "ACADEMY_CERTIFICATE_REVOKED".to_owned(),
                json!({ "identifier": identifier, "reason": reason }),
            )],
        )
        .await?;
        Ok(json_response(
            StatusCode::OK,
            &json!({ "identifier": identifier, "status": "REVOKED" }),
        ))
    })
}

/* ------------------------------------------------------------------------------------- tests */

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_bank() -> Vec<BankQuestion> {
        let mut bank = Vec::new();
        for index in 0..10 {
            bank.push(BankQuestion {
                id: format!("q-m1-{index:03}"),
                module: "m1".to_owned(),
                kind: if index % 3 == 0 {
                    "multi".to_owned()
                } else {
                    "single".to_owned()
                },
                critical: index < 4,
                tracks: vec!["FOUNDATION".to_owned()],
                refs: vec!["b01-01".to_owned()],
                stem: format!("Question {index}"),
                options: vec![
                    BankOption {
                        id: "o1".to_owned(),
                        text: "Yes".to_owned(),
                        correct: true,
                        note: None,
                    },
                    BankOption {
                        id: "o2".to_owned(),
                        text: "No".to_owned(),
                        correct: false,
                        note: None,
                    },
                ],
                answer: None,
                tolerance: None,
                why: "because".to_owned(),
            });
        }
        for index in 0..6 {
            bank.push(BankQuestion {
                id: format!("q-m2-{index:03}"),
                module: "m2".to_owned(),
                kind: "single".to_owned(),
                critical: index == 0,
                tracks: vec!["FOUNDATION".to_owned()],
                refs: Vec::new(),
                stem: format!("Other {index}"),
                options: vec![BankOption {
                    id: "o1".to_owned(),
                    text: "Yes".to_owned(),
                    correct: true,
                    note: None,
                }],
                answer: None,
                tolerance: None,
                why: String::new(),
            });
        }
        bank
    }

    fn sample_blueprint() -> Blueprint {
        Blueprint {
            id: "exam-foundation".to_owned(),
            track: "FOUNDATION".to_owned(),
            pass_percent: 80,
            time_limit_minutes: 60,
            composition: vec![
                Composition {
                    module: "m1".to_owned(),
                    count: 3,
                },
                Composition {
                    module: "m2".to_owned(),
                    count: 2,
                },
            ],
            critical_pick: 3,
            cooldown_minutes: 30,
        }
    }

    #[test]
    fn seed_and_mulberry_follow_the_ts_algorithm() {
        // The seed is SHA-256(user:exam:attempt)[0..4] big-endian.
        let seed = seed_for("user-1", "exam-foundation", 1);
        assert_eq!(seed, seed_for("user-1", "exam-foundation", 1));
        assert_ne!(seed, seed_for("user-1", "exam-foundation", 2));
        let mut rng = mulberry32(1);
        let first = rng();
        let second = rng();
        assert!((0.0..1.0).contains(&first));
        assert!((0.0..1.0).contains(&second));
        assert_ne!(first, second);
    }

    #[test]
    fn shuffles_and_picks_are_deterministic_and_prefer_unseen() {
        let bank = sample_bank();
        let blueprint = sample_blueprint();
        let mut rng_a = mulberry32(seed_for("u", "exam-foundation", 1));
        let first = pick_questions(&blueprint, &bank, &mut rng_a, &[]);
        let mut rng_b = mulberry32(seed_for("u", "exam-foundation", 1));
        let second = pick_questions(&blueprint, &bank, &mut rng_b, &[]);
        assert_eq!(
            first
                .iter()
                .map(|question| &question.id)
                .collect::<Vec<_>>(),
            second
                .iter()
                .map(|question| &question.id)
                .collect::<Vec<_>>()
        );
        assert_eq!(first.len(), 5);
        // The critical floor is met.
        assert!(first.iter().filter(|question| question.critical).count() >= 3);
        // The previous set is avoided when the pool allows it (with no critical floor, which is
        // allowed to pull a seen critical question back in, exactly like the TS algorithm).
        let previous: Vec<String> = first.iter().map(|question| question.id.clone()).collect();
        let mut no_floor = sample_blueprint();
        no_floor.critical_pick = 0;
        let mut rng_c = mulberry32(seed_for("u", "exam-foundation", 2));
        let third = pick_questions(&no_floor, &bank, &mut rng_c, &previous);
        assert_eq!(third.len(), 5);
        let overlap = third
            .iter()
            .filter(|question| previous.contains(&question.id))
            .count();
        assert_eq!(overlap, 0, "unseen-first must avoid the previous set");
    }

    #[test]
    fn option_ids_are_opaque_and_shuffled() {
        let question = BankQuestion {
            id: "q".to_owned(),
            module: "m1".to_owned(),
            kind: "single".to_owned(),
            critical: false,
            tracks: vec!["FOUNDATION".to_owned()],
            refs: Vec::new(),
            stem: "S".to_owned(),
            options: vec![
                BankOption {
                    id: "o1".to_owned(),
                    text: "A".to_owned(),
                    correct: true,
                    note: None,
                },
                BankOption {
                    id: "o2".to_owned(),
                    text: "B".to_owned(),
                    correct: false,
                    note: None,
                },
            ],
            answer: None,
            tolerance: None,
            why: String::new(),
        };
        let mut rng = mulberry32(7);
        let counter = std::sync::atomic::AtomicUsize::new(0);
        let mut random_id = || {
            let value = counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            format!("{value:04x}")
        };
        let states =
            build_question_state(std::slice::from_ref(&question), &mut rng, &mut random_id);
        assert_eq!(states.len(), 1);
        assert_eq!(states[0].opts.len(), 2);
        assert!(states[0].opts.iter().all(|option| option.oid.len() == 4));
        assert!(states[0].opts.iter().any(|option| option.id == "o1"));
        assert!(states[0].opts.iter().any(|option| option.id == "o2"));
    }

    #[test]
    fn grading_maps_oids_and_scores_like_the_exam_engine() {
        // A real single question and a real number question from the embedded bank.
        let session = ServerSession {
            session_id: "s1".to_owned(),
            attempt_number: 1,
            started_at: "2026-11-28T09:00:00.000Z".to_owned(),
            expires_at: "2026-11-28T10:00:00.000Z".to_owned(),
            questions: vec![
                OpenQuestion {
                    qid: "q-m1-001".to_owned(),
                    opts: vec![
                        OpenOption {
                            oid: "a1".to_owned(),
                            id: "o1".to_owned(),
                        },
                        OpenOption {
                            oid: "a2".to_owned(),
                            id: "o2".to_owned(),
                        },
                    ],
                },
                OpenQuestion {
                    qid: "q-m6-006".to_owned(),
                    opts: Vec::new(),
                },
            ],
        };
        let mut submitted = BTreeMap::new();
        // A one-element array on a single-choice question is accepted, like `asList` in TS.
        submitted.insert(
            "q-m1-001".to_owned(),
            AnswerValue::Many(vec!["a1".to_owned()]),
        );
        submitted.insert(
            "q-m6-006".to_owned(),
            AnswerValue::One("103.0000".to_owned()),
        );
        let answers = graded_answers(&session, &submitted);
        assert_eq!(
            answers.get("q-m1-001"),
            Some(&ExamAnswer::Choice("o1".to_owned()))
        );
        assert_eq!(
            answers.get("q-m6-006"),
            Some(&ExamAnswer::Choice("103.0000".to_owned()))
        );
        let questions = vec![
            ExamQuestion {
                id: "q-m1-001".to_owned(),
                module: "m1".to_owned(),
                kind: QuestionKind::Single,
                points: 1,
                critical: true,
                options: vec![
                    ExamOption {
                        id: "o1".to_owned(),
                        correct: true,
                    },
                    ExamOption {
                        id: "o2".to_owned(),
                        correct: false,
                    },
                ],
                answer: None,
                tolerance: None,
            },
            ExamQuestion {
                id: "q-m6-006".to_owned(),
                module: "m6".to_owned(),
                kind: QuestionKind::Number,
                points: 1,
                critical: false,
                options: Vec::new(),
                answer: Some("103.0000".to_owned()),
                tolerance: None,
            },
        ];
        let graded = grade_exam_with(
            &answers,
            &questions,
            GradeOptions {
                pass_threshold: 80,
                zero_out: false,
                mode: ScoringMode::Exact,
            },
        );
        assert_eq!(graded.score_percent, 100);
        assert!(graded.passed);
        assert_eq!(graded.critical_missed, 0);
    }

    #[test]
    fn order_answers_map_back_to_the_bank_order_and_reject_unknown_ids() {
        let opts = vec![
            OpenOption {
                oid: "a1".to_owned(),
                id: "o1".to_owned(),
            },
            OpenOption {
                oid: "a2".to_owned(),
                id: "o2".to_owned(),
            },
            OpenOption {
                oid: "a3".to_owned(),
                id: "o3".to_owned(),
            },
            OpenOption {
                oid: "a4".to_owned(),
                id: "o4".to_owned(),
            },
        ];
        let session = ServerSession {
            session_id: "s1".to_owned(),
            attempt_number: 1,
            started_at: String::new(),
            expires_at: String::new(),
            questions: vec![OpenQuestion {
                qid: "q-m6-030".to_owned(),
                opts: opts.clone(),
            }],
        };
        let mut correct = BTreeMap::new();
        correct.insert(
            "q-m6-030".to_owned(),
            AnswerValue::Many(vec![
                "a1".to_owned(),
                "a2".to_owned(),
                "a3".to_owned(),
                "a4".to_owned(),
            ]),
        );
        let answers = graded_answers(&session, &correct);
        assert_eq!(
            answers.get("q-m6-030"),
            Some(&ExamAnswer::Multi(vec![
                "o1".to_owned(),
                "o2".to_owned(),
                "o3".to_owned(),
                "o4".to_owned()
            ]))
        );
        let mut unknown = BTreeMap::new();
        unknown.insert(
            "q-m6-030".to_owned(),
            AnswerValue::Many(vec!["a1".to_owned(), "zz".to_owned()]),
        );
        let answers = graded_answers(&session, &unknown);
        assert_eq!(
            answers.get("q-m6-030"),
            Some(&ExamAnswer::Multi(vec!["__unknown_option__".to_owned()]))
        );
    }

    #[test]
    fn patch_merge_never_deletes_and_keeps_the_best_lab() {
        let catalog = super::super::catalog::catalog().clone();
        let now = DateTime::parse_from_rfc3339("2026-11-28T09:00:00.000Z")
            .expect("timestamp")
            .with_timezone(&Utc);
        let mut state = parse_state(None, &catalog, now);
        state.is_new = false;
        state.labs.insert(
            "lab-flow-tracer".to_owned(),
            LabEntry {
                best_score: 70.0,
                attempts: 2,
                passed_at: None,
                critical_errors: 1,
                v: catalog.content_version.clone(),
            },
        );
        let mut patch = Patch::default();
        patch.labs.insert(
            "lab-flow-tracer".to_owned(),
            LabEntry {
                best_score: 90.0,
                attempts: 1,
                passed_at: None,
                critical_errors: 0,
                v: catalog.content_version.clone(),
            },
        );
        patch.labs.insert(
            "not-a-lab".to_owned(),
            LabEntry {
                best_score: 100.0,
                attempts: 1,
                passed_at: None,
                critical_errors: 0,
                v: catalog.content_version.clone(),
            },
        );
        patch.lessons.insert(
            "not-a-lesson".to_owned(),
            LessonEntry {
                at: "2026-11-28T09:00:00.000Z".to_owned(),
                v: catalog.content_version.clone(),
                check_score: 2,
            },
        );
        let next = apply_client_patch(&state, patch, &catalog);
        let lab = next.labs.get("lab-flow-tracer").expect("merged lab");
        assert_eq!(lab.best_score, 90.0);
        assert_eq!(lab.attempts, 2);
        assert_eq!(lab.critical_errors, 0);
        assert!(!next.labs.contains_key("not-a-lab"));
        assert!(!next.lessons.contains_key("not-a-lesson"));
    }

    #[test]
    fn stored_json_round_trips_the_server_state() {
        let catalog = super::super::catalog::catalog().clone();
        let now = DateTime::parse_from_rfc3339("2026-11-28T09:00:00.000Z")
            .expect("timestamp")
            .with_timezone(&Utc);
        let mut state = parse_state(None, &catalog, now);
        state.is_new = false;
        state.server.open.insert(
            "exam-foundation".to_owned(),
            ServerSession {
                session_id: "session-1".to_owned(),
                attempt_number: 2,
                started_at: "2026-11-28T08:00:00.000Z".to_owned(),
                expires_at: "2099-11-28T09:00:00.000Z".to_owned(),
                questions: vec![OpenQuestion {
                    qid: "q-m1-000".to_owned(),
                    opts: vec![OpenOption {
                        oid: "a1".to_owned(),
                        id: "o1".to_owned(),
                    }],
                }],
            },
        );
        state.exams.insert(
            "exam-foundation".to_owned(),
            ExamEntry {
                attempts: Vec::new(),
                open: Some(OpenSession {
                    session_id: "session-1".to_owned(),
                    started_at: "2026-11-28T08:00:00.000Z".to_owned(),
                    expires_at: "2099-11-28T09:00:00.000Z".to_owned(),
                }),
                passed_at: None,
                v: catalog.content_version.clone(),
            },
        );
        state
            .server
            .attempt_count
            .insert("exam-foundation".to_owned(), 2);
        state
            .server
            .last_qids
            .insert("exam-foundation".to_owned(), vec!["q-m1-000".to_owned()]);
        state
            .server
            .used
            .insert("exam-foundation".to_owned(), vec!["session-0".to_owned()]);
        let stored = state.to_stored_json();
        let reparsed = parse_state(Some(&stored), &catalog, now);
        assert_eq!(reparsed.server, state.server);
        // The public projection never carries `_server`.
        let public = reparsed.read_model().public_json(now);
        assert!(public.get("_server").is_none());
        assert_eq!(
            public["exams"]["exam-foundation"]["open"]["sessionId"],
            "session-1"
        );
        assert_eq!(public["rev"], state.rev);
    }

    #[test]
    fn an_envelope_is_rev_consistent() {
        let catalog = super::super::catalog::catalog().clone();
        let now = DateTime::parse_from_rfc3339("2026-11-28T09:00:00.000Z")
            .expect("timestamp")
            .with_timezone(&Utc);
        let mut state = parse_state(None, &catalog, now);
        state.is_new = false;
        state.rev = 4;
        state.bump(&catalog, now);
        let envelope = state.envelope(now);
        assert_eq!(envelope["rev"], 5);
        assert_eq!(envelope["progress"]["rev"], 5);
        assert!(envelope["progress"].get("_server").is_none());
    }

    #[test]
    #[allow(clippy::field_reassign_with_default)]
    fn patch_key_counts_match_the_ts() {
        let mut patch = Patch::default();
        patch.active_track = Some("FOUNDATION".to_owned());
        patch.guide_read.insert(
            "b01-01".to_owned(),
            GuideEntry {
                v: "1.0.0".to_owned(),
                at: "2026-11-28T09:00:00Z".to_owned(),
            },
        );
        let counts = patch_key_counts(&patch);
        assert_eq!(counts["activeTrack"], 1);
        assert_eq!(counts["guideRead"], 1);
        assert_eq!(counts["lessons"], 0);
        assert_eq!(counts["labs"], 0);
    }
}
