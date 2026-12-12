//! Report writer: Markdown, JSON, CSV and the raw server sample stream.
//!
//! Capacity is decided by **resource saturation and throughput plateau**, not by absolute latency:
//! when the generator is remote, every journey includes one network RTT per HTTP request. The
//! report keeps the raw latency for the payer view, subtracts a measured network floor for a
//! server-side estimate, and derives the capacity knee from CPU, memory, database connections,
//! lock waits, I/O wait and the achieved/offered throughput ratio.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::Serialize;
use serde_json::Value;

use crate::load::StageResult;
use crate::preflight::PreflightReport;
use crate::sampler::Sample;

#[derive(Debug, Clone, Serialize)]
pub struct RunMeta {
    pub run_id: String,
    pub deployment: String,
    pub environment: String,
    pub target_host: String,
    pub profile: String,
    pub scenario: String,
    pub closed_loop: bool,
    pub checkout_base: String,
    pub merchant_base: String,
    pub source_sha256: String,
    pub started_at: String,
    pub finished_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct FixtureSummary {
    pub merchant_email: String,
    pub token_id: String,
    pub link_count: usize,
    pub route_override: bool,
    pub velocity_relaxed: bool,
    pub limits_raised: bool,
    pub fake_rails_clean: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub meta: RunMeta,
    pub fixtures: FixtureSummary,
    pub preflight: PreflightReport,
    pub stages: Vec<StageResult>,
    pub stage_resources: Vec<StageResource>,
    pub scaling: ScalingSummary,
    pub stress: StressSummary,
    pub server: ServerSummary,
    pub notes: Vec<String>,
}

/// Payer-perspective latency view. Kept secondary because it includes the generator's RTT.
#[derive(Debug, Clone, Serialize, Default)]
pub struct ScalingSummary {
    pub latency_slo_ms: f64,
    pub stable_rate: f64,
    pub stable_achieved_rate: f64,
    pub stable_concurrency: Option<u32>,
    pub first_breach_rate: Option<f64>,
    pub breach_concurrency: Option<u32>,
    pub breach_achieved_rate: Option<f64>,
    pub breach_reason: Option<String>,
}

impl ScalingSummary {
    #[must_use]
    pub fn from_stages(stages: &[StageResult]) -> Self {
        let slo = 2_500.0;
        let stable_stage = stages
            .iter()
            .filter(|stage| stage.failure == 0 && stage.p99_ms <= slo)
            .max_by(|left, right| {
                left.target_rate
                    .partial_cmp(&right.target_rate)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
        let stable = stable_stage.map_or(0.0, |stage| stage.target_rate);
        let first_breach = stages
            .iter()
            .find(|stage| stage.failure > 0 || stage.p99_ms > slo);
        let breach_reason = first_breach.map(|stage| {
            let label = if stage.closed_loop {
                format!("concurrency {}", stage.target_concurrency)
            } else {
                format!("{:.0} ops/s", stage.target_rate)
            };
            if stage.failure > 0 {
                format!(
                    "{label}: {} failures, first error {:?}",
                    stage.failure,
                    stage.errors.keys().next()
                )
            } else {
                format!(
                    "{label}: p99 {:.0} ms exceeds the {:.0} ms payer SLO",
                    stage.p99_ms, slo
                )
            }
        });
        Self {
            latency_slo_ms: slo,
            stable_rate: stable,
            stable_achieved_rate: stable_stage.map_or(0.0, |stage| stage.achieved_rate),
            stable_concurrency: stable_stage.and_then(|stage| {
                (stage.target_concurrency > 0).then_some(stage.target_concurrency)
            }),
            first_breach_rate: first_breach.map(|stage| stage.target_rate),
            breach_concurrency: first_breach.and_then(|stage| {
                (stage.target_concurrency > 0).then_some(stage.target_concurrency)
            }),
            breach_achieved_rate: first_breach.map(|stage| stage.achieved_rate),
            breach_reason,
        }
    }
}

/// One stage joined with the server samples that fall inside its time window.
#[derive(Debug, Clone, Serialize, Default)]
pub struct StageResource {
    pub target_rate: f64,
    pub achieved_rate: f64,
    pub success: u64,
    pub failure: u64,
    pub dropped: u64,
    #[serde(default)]
    pub closed_loop: bool,
    pub samples: usize,
    pub cpu_busy_pct_avg: f64,
    pub cpu_busy_pct_max: f64,
    pub iowait_pct_avg: f64,
    pub load_per_core_avg: f64,
    pub mem_used_pct_max: f64,
    pub db_backends_max: u64,
    pub db_connections_pct_max: f64,
    pub active_backends_max: u64,
    pub locks_waiting_avg: f64,
    pub locks_waiting_max: u64,
    pub commits_per_s: f64,
    pub wal_mb_per_s: f64,
    pub postgres_counters: PostgresStageCounters,
    pub net_rx_mb_per_s: f64,
    pub net_tx_mb_per_s: f64,
    pub service_cpu_pct: BTreeMap<String, f64>,
    pub tier_cpu_pct: BTreeMap<String, f64>,
    pub requests_per_op: u32,
    pub network_floor_ms: f64,
    pub server_p50_estimate_ms: f64,
    pub server_p95_estimate_ms: f64,
    pub server_p99_estimate_ms: f64,
}

/// Missing samples or reset counters provide no evidence of a zero delta.
#[derive(Debug, Clone, Serialize, Default)]
pub struct PostgresStageCounters {
    pub sample_window_ms: Option<[i64; 2]>,
    pub wal_fpi: Option<u64>,
    pub wal_buffers_full: Option<u64>,
    pub checkpoints_timed: Option<u64>,
    pub checkpoints_requested: Option<u64>,
    pub slru: BTreeMap<String, SlruStageCounters>,
    pub hot_update_pct: BTreeMap<String, f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SlruStageCounters {
    pub blks_hit: u64,
    pub blks_read: u64,
    pub flushes: u64,
}

impl PostgresStageCounters {
    /// Build stage counters from the already stage-filtered sampler timeline.
    ///
    /// The sampler's own `Sample.ts` is the clock for the window, so a remote generator and a
    /// remote PostgreSQL never mix clocks. A reset inside the window yields `null`, never a
    /// plausible-looking delta.
    fn from_window(window: &[&Sample]) -> Self {
        let db_samples: Vec<(i64, &Value)> = window
            .iter()
            .filter_map(|sample| sample.db.as_ref().map(|db| (sample.ts, db)))
            .collect();
        let (Some(&(first_at, first)), Some(&(last_at, last))) =
            (db_samples.first(), db_samples.last())
        else {
            return Self::default();
        };
        if last_at <= first_at {
            return Self::default();
        }
        let unchanged = |reset_key| {
            first
                .get(reset_key)
                .is_some_and(|v| Some(v) == last.get(reset_key))
        };
        let delta = |reset_key, key| {
            unchanged(reset_key)
                .then(|| counter_delta(first, last, key))
                .flatten()
        };
        let slru = last["slru"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(name, after)| {
                let before = first["slru"].get(name)?;
                if before.get("stats_reset")? != after.get("stats_reset")? {
                    return None;
                }
                Some((
                    name.clone(),
                    SlruStageCounters {
                        blks_hit: counter_delta(before, after, "blks_hit")?,
                        blks_read: counter_delta(before, after, "blks_read")?,
                        flushes: counter_delta(before, after, "flushes")?,
                    },
                ))
            })
            .collect();
        let mut hot_update_pct = BTreeMap::new();
        if unchanged("database_stats_reset") {
            for (name, after) in last["table_updates"].as_object().into_iter().flatten() {
                if !db_samples.windows(2).all(|pair| {
                    let before = &pair[0].1["table_updates"][name];
                    let after = &pair[1].1["table_updates"][name];
                    before
                        .get("relid")
                        .is_some_and(|id| Some(id) == after.get("relid"))
                        && counter_delta(before, after, "updates").is_some()
                        && counter_delta(before, after, "hot_updates").is_some()
                }) {
                    continue;
                }
                let before = &first["table_updates"][name];
                let (Some(updates), Some(hot)) = (
                    counter_delta(before, after, "updates"),
                    counter_delta(before, after, "hot_updates"),
                ) else {
                    continue;
                };
                if updates > 0 && hot <= updates {
                    hot_update_pct.insert(name.clone(), 100.0 * hot as f64 / updates as f64);
                }
            }
        }
        Self {
            sample_window_ms: Some([first_at * 1_000, last_at * 1_000]),
            wal_fpi: delta("wal_stats_reset", "wal_fpi"),
            wal_buffers_full: delta("wal_stats_reset", "wal_buffers_full"),
            checkpoints_timed: delta("checkpointer_stats_reset", "checkpoints_timed"),
            checkpoints_requested: delta("checkpointer_stats_reset", "checkpoints_requested"),
            slru,
            hot_update_pct,
        }
    }
}

fn counter_delta(first: &Value, last: &Value, key: &str) -> Option<u64> {
    last.get(key)?
        .as_u64()?
        .checked_sub(first.get(key)?.as_u64()?)
}

impl StageResource {
    #[must_use]
    pub fn from_window(
        stage: &StageResult,
        samples: &[Sample],
        rtt_ms: Option<f64>,
        scenario: &str,
    ) -> Self {
        let requests = requests_per_op(scenario);
        let network_floor = rtt_ms.unwrap_or(0.0) * f64::from(requests);
        let mut result = Self {
            target_rate: stage.target_rate,
            achieved_rate: stage.achieved_rate,
            success: stage.success,
            failure: stage.failure,
            dropped: stage.dropped,
            closed_loop: stage.closed_loop,
            requests_per_op: requests,
            network_floor_ms: network_floor,
            server_p50_estimate_ms: (stage.p50_ms - network_floor).max(0.0),
            server_p95_estimate_ms: (stage.p95_ms - network_floor).max(0.0),
            server_p99_estimate_ms: (stage.p99_ms - network_floor).max(0.0),
            ..Self::default()
        };
        if stage.started_at == 0 || stage.finished_at == 0 {
            return result;
        }
        let window: Vec<&Sample> = samples
            .iter()
            .filter(|sample| sample.ts >= stage.started_at && sample.ts <= stage.finished_at)
            .collect();
        result.samples = window.len();
        result.postgres_counters = PostgresStageCounters::from_window(&window);
        if window.len() < 2 {
            return result;
        }

        let mut cpu_busy_sum = 0.0;
        let mut cpu_busy_max: f64 = 0.0;
        let mut iowait_sum = 0.0;
        let mut cpu_pairs = 0_u32;
        for index in 1..window.len() {
            if let Some((busy, iowait)) = window[index - 1].cpu_delta(window[index]) {
                cpu_busy_sum += busy;
                cpu_busy_max = cpu_busy_max.max(busy);
                iowait_sum += iowait;
                cpu_pairs += 1;
            }
        }
        if cpu_pairs > 0 {
            let divisor = f64::from(cpu_pairs);
            result.cpu_busy_pct_avg = cpu_busy_sum / divisor;
            result.cpu_busy_pct_max = cpu_busy_max;
            result.iowait_pct_avg = iowait_sum / divisor;
        }

        let cpu_count = window
            .iter()
            .map(|sample| sample.cpu_count)
            .find(|count| *count > 0)
            .unwrap_or(1);
        let load_sum: f64 = window.iter().map(|sample| sample.load_1m).sum();
        result.load_per_core_avg = load_sum / window.len() as f64 / f64::from(cpu_count);
        result.mem_used_pct_max = window
            .iter()
            .map(|sample| sample.mem_used_pct())
            .fold(0.0, f64::max);

        let first_db = window.iter().find(|sample| sample.db.is_some());
        let last_db = window.iter().rev().find(|sample| sample.db.is_some());
        let mut locks_sum = 0.0;
        let mut lock_samples = 0_u32;
        for sample in &window {
            if sample.db.is_none() {
                continue;
            }
            let max_connections = sample.db_u64("max_connections");
            let backends = sample.db_u64("backends");
            result.db_backends_max = result.db_backends_max.max(backends);
            result.active_backends_max = result
                .active_backends_max
                .max(sample.db_u64("active_backends"));
            if max_connections > 0 {
                result.db_connections_pct_max = result
                    .db_connections_pct_max
                    .max(backends as f64 * 100.0 / max_connections as f64);
            }
            let waiting = sample.db_u64("locks_waiting");
            result.locks_waiting_max = result.locks_waiting_max.max(waiting);
            locks_sum += waiting as f64;
            lock_samples += 1;
        }
        if lock_samples > 0 {
            result.locks_waiting_avg = locks_sum / f64::from(lock_samples);
        }

        if let (Some(first), Some(last)) = (first_db, last_db) {
            let seconds = (last.ts - first.ts).max(1) as f64;
            let delta = |key: &str| -> u64 { last.db_u64(key).saturating_sub(first.db_u64(key)) };
            result.commits_per_s = delta("xact_commit") as f64 / seconds;
            result.wal_mb_per_s = delta("wal_bytes") as f64 / seconds / 1_048_576.0;
            result.net_rx_mb_per_s =
                last.net_rx_bytes.saturating_sub(first.net_rx_bytes) as f64 / seconds / 1_048_576.0;
            result.net_tx_mb_per_s =
                last.net_tx_bytes.saturating_sub(first.net_tx_bytes) as f64 / seconds / 1_048_576.0;
        }

        let mut service_first: BTreeMap<String, (i64, u64)> = BTreeMap::new();
        let mut service_last: BTreeMap<String, (i64, u64)> = BTreeMap::new();
        for sample in &window {
            for (name, service) in &sample.services {
                service_first
                    .entry(name.clone())
                    .or_insert((sample.ts, service.cpu_usec));
                service_last.insert(name.clone(), (sample.ts, service.cpu_usec));
            }
        }
        for (name, (first_ts, first_cpu)) in &service_first {
            let Some((last_ts, last_cpu)) = service_last.get(name) else {
                continue;
            };
            let seconds = (*last_ts - *first_ts).max(1) as f64;
            let cpu_usec = last_cpu.saturating_sub(*first_cpu) as f64;
            let pct = cpu_usec / seconds / 1_000_000.0 * 100.0;
            result.service_cpu_pct.insert(name.clone(), pct);
            *result
                .tier_cpu_pct
                .entry(tier_for(name).to_owned())
                .or_insert(0.0) += pct;
        }
        result
    }

    #[must_use]
    pub fn saturation_reason(&self) -> Option<(&'static str, String)> {
        if self.failure > 0 {
            return Some((
                "ERRORS",
                format!("{} failed requests in this stage", self.failure),
            ));
        }
        if !self.closed_loop {
            let offered = self.success + self.failure + self.dropped;
            if offered > 0 && self.dropped as f64 / offered as f64 > 0.05 {
                return Some((
                    "OVERLOAD",
                    format!(
                        "{} dropped requests ({}% of offered)",
                        self.dropped,
                        self.dropped as f64 * 100.0 / offered as f64
                    ),
                ));
            }
        }
        if self.cpu_busy_pct_avg >= 85.0 {
            return Some((
                "CPU",
                format!(
                    "CPU busy {:.0}% average, {:.0}% peak",
                    self.cpu_busy_pct_avg, self.cpu_busy_pct_max
                ),
            ));
        }
        if self.mem_used_pct_max >= 90.0 {
            return Some((
                "MEMORY",
                format!("memory used {:.0}%", self.mem_used_pct_max),
            ));
        }
        if self.db_connections_pct_max >= 85.0 {
            return Some((
                "DB_CONNECTIONS",
                format!(
                    "{} of the PostgreSQL connection limit used",
                    format_pct(self.db_connections_pct_max)
                ),
            ));
        }
        if self.locks_waiting_avg >= 2.0 || self.locks_waiting_max >= 10 {
            return Some((
                "LOCK_CONTENTION",
                format!(
                    "{:.1} waiting locks average, {} peak",
                    self.locks_waiting_avg, self.locks_waiting_max
                ),
            ));
        }
        if self.iowait_pct_avg >= 20.0 {
            return Some(("DISK_IO", format!("{:.0}% iowait", self.iowait_pct_avg)));
        }
        if self.target_rate > 0.0
            && !self.closed_loop
            && self.achieved_rate / self.target_rate < 0.90
        {
            return Some((
                "THROUGHPUT",
                format!(
                    "only {:.0}% of the offered rate completed",
                    self.achieved_rate * 100.0 / self.target_rate
                ),
            ));
        }
        None
    }
}

/// Resource-based stress result and scale-out projection.
#[derive(Debug, Clone, Serialize, Default)]
pub struct StressSummary {
    pub closed_loop: bool,
    pub max_achieved_rate: f64,
    pub max_achieved_concurrency: u32,
    pub max_offered_rate: f64,
    pub last_efficiency_pct: f64,
    pub plateau_detected: bool,
    pub saturation_offered_rate: Option<f64>,
    pub saturation_achieved_rate: Option<f64>,
    pub limiting_resource: String,
    pub limiting_detail: String,
    pub cpu_headroom_pct: f64,
    pub mem_headroom_pct: f64,
    pub db_connection_headroom_pct: f64,
    pub per_tier_cpu_pct: BTreeMap<String, f64>,
    pub hottest_tier: String,
    pub network_rtt_ms: f64,
    pub network_floor_ms: f64,
    pub raw_p50_ms: f64,
    pub server_p50_estimate_ms: f64,
    pub network_share_pct: f64,
    pub scale_expectations: Vec<ScaleExpectation>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ScaleExpectation {
    pub scenario: String,
    pub projected_rate: Option<f64>,
    pub basis: String,
    pub confidence: String,
}

impl StressSummary {
    #[must_use]
    pub fn from_resources(
        stages: &[StageResult],
        resources: &[StageResource],
        rtt_ms: Option<f64>,
    ) -> Self {
        let mut summary = Self::default();
        if stages.is_empty() {
            return summary;
        }
        summary.closed_loop = resources
            .first()
            .is_some_and(|resource| resource.closed_loop);
        let max_stage = stages.iter().max_by(|left, right| {
            left.achieved_rate
                .partial_cmp(&right.achieved_rate)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        summary.max_achieved_rate = max_stage.map_or(0.0, |stage| stage.achieved_rate);
        summary.max_achieved_concurrency = max_stage.map_or(0, |stage| stage.target_concurrency);
        summary.max_offered_rate = stages
            .iter()
            .map(|stage| stage.target_rate)
            .fold(0.0_f64, f64::max);
        let last = &stages[stages.len() - 1];
        summary.last_efficiency_pct = if last.target_rate > 0.0 {
            last.achieved_rate * 100.0 / last.target_rate
        } else {
            0.0
        };
        if stages.len() >= 2 {
            let previous = &stages[stages.len() - 2];
            summary.plateau_detected = last.target_rate >= previous.target_rate * 1.2
                && last.achieved_rate <= previous.achieved_rate * 1.10;
        }
        summary.network_rtt_ms = rtt_ms.unwrap_or(0.0);

        let saturation = resources.iter().enumerate().find_map(|(index, resource)| {
            resource.saturation_reason().map(|reason| (index, reason))
        });
        let reference = saturation
            .as_ref()
            .map(|(index, _)| &resources[*index])
            .or_else(|| resources.last());
        if let Some(resource) = reference {
            summary.per_tier_cpu_pct = resource.tier_cpu_pct.clone();
            summary.hottest_tier = resource
                .tier_cpu_pct
                .iter()
                .max_by(|left, right| {
                    left.1
                        .partial_cmp(right.1)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .map(|(name, _)| name.clone())
                .unwrap_or_default();
            summary.cpu_headroom_pct = (100.0 - resource.cpu_busy_pct_avg).max(0.0);
            summary.mem_headroom_pct = (100.0 - resource.mem_used_pct_max).max(0.0);
            summary.db_connection_headroom_pct = (100.0 - resource.db_connections_pct_max).max(0.0);
            summary.network_floor_ms = resource.network_floor_ms;
            summary.raw_p50_ms = stages
                .iter()
                .find(|stage| (stage.target_rate - resource.target_rate).abs() < f64::EPSILON)
                .map_or(0.0, |stage| stage.p50_ms);
            summary.server_p50_estimate_ms = resource.server_p50_estimate_ms;
            summary.network_share_pct = if summary.raw_p50_ms > 0.0 {
                (summary.network_floor_ms * 100.0 / summary.raw_p50_ms).min(100.0)
            } else {
                0.0
            };
        }

        if let Some((index, (kind, detail))) = &saturation {
            let resource = &resources[*index];
            summary.saturation_offered_rate = Some(resource.target_rate);
            summary.saturation_achieved_rate = Some(resource.achieved_rate);
            summary.limiting_resource = kind.to_string();
            summary.limiting_detail = detail.clone();
        } else {
            summary.limiting_resource = "NONE".to_owned();
            summary.limiting_detail =
                "no CPU, memory, connection, lock, I/O, error or throughput threshold was crossed in the tested stages; raise --stages until throughput plateaus or a resource crosses 85%".to_owned();
        }

        summary.scale_expectations = scale_expectations(&summary, reference);
        summary
    }
}

fn scale_expectations(
    summary: &StressSummary,
    reference: Option<&StageResource>,
) -> Vec<ScaleExpectation> {
    let Some(reference) = reference else {
        return vec![ScaleExpectation {
            scenario: "More stages".to_owned(),
            projected_rate: None,
            basis: "No server samples were captured; enable the SSH sampler and rerun.".to_owned(),
            confidence: "low".to_owned(),
        }];
    };
    if summary.limiting_resource == "NONE" && reference.cpu_busy_pct_avg < 50.0 {
        return vec![ScaleExpectation {
            scenario: "More stages".to_owned(),
            projected_rate: None,
            basis: format!(
                "Only {:.0}% CPU at {:.2}/s and no other resource is above 85%; the host is not close to saturation. Raise --stages until throughput plateaus or CPU, memory, connections or locks cross the threshold.",
                reference.cpu_busy_pct_avg, reference.achieved_rate
            ),
            confidence: "high".to_owned(),
        }];
    }
    let base = summary
        .saturation_achieved_rate
        .unwrap_or(reference.achieved_rate)
        .max(0.0);
    let cpu_bound = summary.limiting_resource == "CPU"
        || (summary.limiting_resource == "NONE" && reference.cpu_busy_pct_avg > 50.0);
    let mut rows = Vec::new();
    if base > 0.0 {
        if cpu_bound {
            rows.push(ScaleExpectation {
                scenario: "2× CPU (same single-node shape)".to_owned(),
                projected_rate: Some(base * 2.0),
                basis: format!(
                    "CPU is the limiting resource at {:.0}% average; the workload has roughly linear CPU cost per journey. The DB and lock path must stay below saturation.",
                    reference.cpu_busy_pct_avg
                ),
                confidence: "medium".to_owned(),
            });
            rows.push(ScaleExpectation {
                scenario: "4× CPU (same single-node shape)".to_owned(),
                projected_rate: Some(base * 4.0),
                basis: "Same linear CPU assumption, but this is where PostgreSQL WAL, lock waits and the single-primary write path usually stop scaling. Treat it as an upper bound, not a promise."
                    .to_owned(),
                confidence: "low".to_owned(),
            });
        } else if summary.limiting_resource == "DB_CONNECTIONS" {
            rows.push(ScaleExpectation {
                scenario: "Raise PostgreSQL connections / add a pooler".to_owned(),
                projected_rate: Some(base * 1.2),
                basis: format!(
                    "The connection limit is the immediate cap ({} used). Adding CPU alone will not help; raise max_connections within RAM limits, keep PgBouncer transaction pooling and retest.",
                    format_pct(reference.db_connections_pct_max)
                ),
                confidence: "medium".to_owned(),
            });
        } else if summary.limiting_resource == "LOCK_CONTENTION" {
            rows.push(ScaleExpectation {
                scenario: "Reduce lock hold / split hot rows".to_owned(),
                projected_rate: None,
                basis: format!(
                    "Waiting locks are the cap ({:.1} average, {} peak). More CPU or connections will mostly queue. Split hot wallets/system accounts across shards, shorten transaction hold time, or batch postings before scaling hardware.",
                    reference.locks_waiting_avg, reference.locks_waiting_max
                ),
                confidence: "medium".to_owned(),
            });
        } else if summary.limiting_resource == "MEMORY" {
            rows.push(ScaleExpectation {
                scenario: "Add RAM".to_owned(),
                projected_rate: None,
                basis: format!(
                    "Memory is the cap ({:.0}% used). Workload memory must fall or the host needs more RAM; CPU scaling alone will swap or OOM.",
                    reference.mem_used_pct_max
                ),
                confidence: "medium".to_owned(),
            });
        } else if summary.limiting_resource == "ERRORS" || summary.limiting_resource == "OVERLOAD" {
            rows.push(ScaleExpectation {
                scenario: "Fix the failure before scaling".to_owned(),
                projected_rate: None,
                basis: format!(
                    "The run failed before the hardware maxed out: {}. More capacity would only produce more failures.",
                    summary.limiting_detail
                ),
                confidence: "high".to_owned(),
            });
        } else if summary.limiting_resource == "DISK_IO" {
            rows.push(ScaleExpectation {
                scenario: "Move WAL/data to faster storage".to_owned(),
                projected_rate: None,
                basis: "I/O wait is above 20%; NVMe or a separate WAL device before adding CPU."
                    .to_owned(),
                confidence: "medium".to_owned(),
            });
        }
    }
    if summary.hottest_tier == "postgresql" {
        rows.push(ScaleExpectation {
            scenario: "Move PostgreSQL to its own host".to_owned(),
            projected_rate: Some(base * 1.3),
            basis: "PostgreSQL is the hottest tier on the co-located box. Separating it removes CPU/disk contention with core and Fake Rails; the ledger remains single-primary, so this raises the ceiling only until DB CPU or WAL becomes limiting."
                .to_owned(),
            confidence: "low".to_owned(),
        });
    } else if summary.hottest_tier == "core" {
        rows.push(ScaleExpectation {
            scenario: "Add a second core node".to_owned(),
            projected_rate: Some(base * 1.8),
            basis: "Core is the hottest tier. Two core nodes behind the edges should roughly double HTTP/guard capacity if the DB and Fake Rails stay below saturation; the single-primary ledger write path remains the long-term vertical limit."
                .to_owned(),
            confidence: "low".to_owned(),
        });
    } else if summary.hottest_tier == "fake-rails" {
        rows.push(ScaleExpectation {
            scenario: "Separate / scale Fake Rails".to_owned(),
            projected_rate: Some(base * 1.5),
            basis: "The Fake Rails emulator (SQLite) is the hottest tier. It is a test double: use a multi-process/stub emulator or move it to its own host."
                .to_owned(),
            confidence: "medium".to_owned(),
        });
    }
    if rows.is_empty() {
        rows.push(ScaleExpectation {
            scenario: "More stages".to_owned(),
            projected_rate: None,
            basis: "No saturation was observed and the per-tier samples were inconclusive; add higher stages and enable the sampler.".to_owned(),
            confidence: "low".to_owned(),
        });
    }
    rows
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct ServerSummary {
    pub samples: usize,
    pub cpu_count: u32,
    pub max_load_1m: f64,
    pub max_cpu_busy_pct: f64,
    pub max_iowait_pct: f64,
    pub min_mem_available_kb: u64,
    pub max_mem_used_pct: f64,
    pub max_db_backends: u64,
    pub max_db_connections_pct: f64,
    pub max_locks_waiting: u64,
    pub xact_commit_delta: u64,
    pub xact_rollback_delta: u64,
    pub wal_bytes_delta: u64,
    pub deadlocks_delta: u64,
}

impl ServerSummary {
    #[must_use]
    pub fn from_samples(samples: &[Sample]) -> Self {
        let Some(first) = samples.first() else {
            return Self::default();
        };
        let Some(last) = samples.last() else {
            return Self::default();
        };
        let max_load = samples
            .iter()
            .map(|sample| sample.load_1m)
            .fold(0.0_f64, f64::max);
        let min_mem = samples
            .iter()
            .map(|sample| sample.mem_available_kb)
            .min()
            .unwrap_or(0);
        let cpu_count = samples
            .iter()
            .map(|sample| sample.cpu_count)
            .find(|count| *count > 0)
            .unwrap_or(0);
        let mut max_cpu = 0.0_f64;
        let mut max_iowait = 0.0_f64;
        for index in 1..samples.len() {
            if let Some((busy, iowait)) = samples[index - 1].cpu_delta(&samples[index]) {
                max_cpu = max_cpu.max(busy);
                max_iowait = max_iowait.max(iowait);
            }
        }
        let mut max_backends = 0;
        let mut max_locks = 0;
        let mut max_connection_pct = 0.0_f64;
        for sample in samples {
            if let Some(db) = &sample.db {
                max_backends = max_backends.max(json_u64(db, "backends"));
                max_locks = max_locks.max(json_u64(db, "locks_waiting"));
                let limit = json_u64(db, "max_connections");
                if limit > 0 {
                    max_connection_pct = max_connection_pct
                        .max(json_u64(db, "backends") as f64 * 100.0 / limit as f64);
                }
            }
        }
        let delta = |key: &str| -> u64 {
            let start = first.db.as_ref().map_or(0, |db| json_u64(db, key));
            let end = last.db.as_ref().map_or(0, |db| json_u64(db, key));
            end.saturating_sub(start)
        };
        Self {
            samples: samples.len(),
            cpu_count,
            max_load_1m: max_load,
            max_cpu_busy_pct: max_cpu,
            max_iowait_pct: max_iowait,
            min_mem_available_kb: min_mem,
            max_mem_used_pct: samples
                .iter()
                .map(|sample| sample.mem_used_pct())
                .fold(0.0_f64, f64::max),
            max_db_backends: max_backends,
            max_db_connections_pct: max_connection_pct,
            max_locks_waiting: max_locks,
            xact_commit_delta: delta("xact_commit"),
            xact_rollback_delta: delta("xact_rollback"),
            wal_bytes_delta: delta("wal_bytes"),
            deadlocks_delta: delta("deadlocks"),
        }
    }
}

impl Report {
    pub fn write(&self, out_dir: &Path) -> Result<PathBuf> {
        fs::create_dir_all(out_dir)
            .with_context(|| format!("cannot create {}", out_dir.display()))?;
        let json = serde_json::to_string_pretty(self)?;
        fs::write(out_dir.join("summary.json"), json)?;
        fs::write(out_dir.join("stages.csv"), stages_csv(&self.stages))?;
        fs::write(
            out_dir.join("resources.csv"),
            resources_csv(&self.stage_resources),
        )?;
        let markdown = self.markdown();
        fs::write(out_dir.join("report.md"), &markdown)?;
        Ok(out_dir.join("report.md"))
    }

    pub fn write_samples(&self, out_dir: &Path, samples: &[Sample]) -> Result<()> {
        let path = out_dir.join("server.jsonl");
        let mut text = String::new();
        for sample in samples {
            text.push_str(&serde_json::to_string(sample)?);
            text.push('\n');
        }
        fs::write(path, text)?;
        Ok(())
    }

    #[must_use]
    pub fn markdown(&self) -> String {
        let mut text = String::new();
        text.push_str(&format!(
            "# Payment Gateway stress benchmark — {}\n\n",
            self.meta.deployment
        ));
        text.push_str(&format!(
            "- **Target:** `{}` ({})\n- **Profile:** `{}`\n- **Scenario:** `{}`\n- **Run:** `{}`\n- **Started:** {}\n- **Finished:** {}\n- **Env fingerprint:** `{}`\n\n",
            self.meta.target_host,
            self.meta.environment,
            self.meta.profile,
            self.meta.scenario,
            self.meta.run_id,
            self.meta.started_at,
            self.meta.finished_at,
            self.meta.source_sha256
        ));
        text.push_str("## Readiness\n\n");
        text.push_str(&format!(
            "- Merchant: `{}`\n- API token id: `{}`\n- Link pool: {} links\n- Route-health override: {}\n- Velocity rules relaxed: {}\n- Edge limits raised: {}\n- Fake Rails clean profile: {}\n\n",
            self.fixtures.merchant_email,
            self.fixtures.token_id,
            self.fixtures.link_count,
            self.fixtures.route_override,
            self.fixtures.velocity_relaxed,
            self.fixtures.limits_raised,
            self.fixtures.fake_rails_clean
        ));
        if self.preflight.blockers.is_empty() {
            text.push_str("Preflight passed.\n\n");
        } else {
            text.push_str("Preflight blockers at run time:\n\n");
            for blocker in &self.preflight.blockers {
                text.push_str(&format!("- {blocker}\n"));
            }
            text.push('\n');
        }

        text.push_str("## Results\n\n");
        if self.meta.closed_loop {
            text.push_str("| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |\n");
        } else {
            text.push_str("| target ops/s | achieved | success | failure | dropped | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |\n");
        }
        text.push_str("| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |\n");
        for stage in &self.stages {
            let offered = if stage.closed_loop {
                f64::from(stage.target_concurrency)
            } else {
                stage.target_rate
            };
            let unfinished = if stage.closed_loop {
                stage.cutoff
            } else {
                stage.dropped
            };
            text.push_str(&format!(
                "| {:.0} | {:.2} | {} | {} | {} | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} |\n",
                offered,
                stage.achieved_rate,
                stage.success,
                stage.failure,
                unfinished,
                stage.p50_ms,
                stage.p95_ms,
                stage.p99_ms,
                stage.p999_ms,
                stage.max_ms
            ));
        }
        text.push('\n');
        if self.meta.closed_loop {
            text.push_str("`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.\n\n");
        }

        text.push_str("## Stress result\n\n");
        if self.meta.closed_loop {
            text.push_str(&format!(
                "- **Max measured throughput:** {:.2} journeys/s at concurrency {} (tested up to concurrency {:.0}).\n",
                self.stress.max_achieved_rate,
                self.stress.max_achieved_concurrency,
                self.stress.max_offered_rate
            ));
        } else {
            text.push_str(&format!(
                "- **Max measured throughput:** {:.2} journeys/s (highest offered {:.1}/s, {:.0}% completed in the last stage).\n",
                self.stress.max_achieved_rate,
                self.stress.max_offered_rate,
                self.stress.last_efficiency_pct
            ));
        }
        if let (Some(offered), Some(achieved)) = (
            self.stress.saturation_offered_rate,
            self.stress.saturation_achieved_rate,
        ) {
            if self.meta.closed_loop {
                text.push_str(&format!(
                    "- **Resource saturation:** reached at concurrency {:.0} ({:.2}/s achieved).\n- **Limiting resource:** `{}` — {}.\n",
                    offered, achieved, self.stress.limiting_resource, self.stress.limiting_detail
                ));
            } else {
                text.push_str(&format!(
                    "- **Resource saturation:** reached at {:.2}/s offered ({:.2}/s achieved).\n- **Limiting resource:** `{}` — {}.\n",
                    offered, achieved, self.stress.limiting_resource, self.stress.limiting_detail
                ));
            }
        } else {
            text.push_str(&format!(
                "- **Resource saturation:** not reached in the tested stages.\n- **Limiting resource:** `{}` — {}\n",
                self.stress.limiting_resource, self.stress.limiting_detail
            ));
        }
        text.push_str(&format!(
            "- **Throughput plateau:** {}.\n",
            if self.stress.plateau_detected {
                if self.meta.closed_loop {
                    "yes — concurrency rose while completed throughput stayed flat, which is the practical max for this host"
                } else {
                    "yes — offered load rose while completed throughput stayed flat, which is the practical max for this host"
                }
            } else {
                "not detected in the tested stages"
            }
        ));
        if !self.stress.per_tier_cpu_pct.is_empty() {
            text.push_str(&format!(
                "- **Per-tier CPU at the reference stage:** {} (percent of one core; the host has {} cores).\n",
                format_tiers(&self.stress.per_tier_cpu_pct),
                self.server.cpu_count
            ));
            if !self.stress.hottest_tier.is_empty() {
                text.push_str(&format!(
                    "- **Hottest tier:** `{}`.\n",
                    self.stress.hottest_tier
                ));
            }
        }
        if self.stress.network_rtt_ms > 0.0 {
            text.push_str(&format!(
                "- **Network floor:** ~{:.0} ms RTT × {} requests = {:.0} ms per journey. Raw p50 {:.0} ms → **~{:.0} ms server-side estimate** (network ≈ {:.0}% of raw p50).\n",
                self.stress.network_rtt_ms,
                requests_per_op(&self.meta.scenario),
                self.stress.network_floor_ms,
                self.stress.raw_p50_ms,
                self.stress.server_p50_estimate_ms,
                self.stress.network_share_pct
            ));
        } else {
            text.push_str("- **Network floor:** unavailable (preflight RTT probe failed); raw latency includes the generator's network RTT.\n");
        }
        text.push_str(&format!(
            "- **Headroom at the reference stage:** CPU {:.0}% free, memory {:.0}% free, PostgreSQL connections {:.0}% free.\n\n",
            self.stress.cpu_headroom_pct,
            self.stress.mem_headroom_pct,
            self.stress.db_connection_headroom_pct
        ));

        text.push_str("## Scaling projection\n\n");
        if self.stress.scale_expectations.is_empty() {
            text.push_str(
                "No projection available; enable the SSH sampler and add higher stages.\n\n",
            );
        } else {
            text.push_str("| Scenario | Projected rate | Basis | Confidence |\n| :--- | ---: | :--- | :--- |\n");
            for row in &self.stress.scale_expectations {
                let rate = row.projected_rate.map_or_else(
                    || "not a hardware change".to_owned(),
                    |rate| format!("{rate:.1}/s"),
                );
                text.push_str(&format!(
                    "| {} | {} | {} | {} |\n",
                    row.scenario, rate, row.basis, row.confidence
                ));
            }
            text.push_str("\nThese are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.\n\n");
        }

        text.push_str("## Resource use per stage\n\n");
        if self
            .stage_resources
            .iter()
            .all(|resource| resource.samples == 0)
        {
            text.push_str("No server samples were captured (SSH sampler disabled or unavailable). Resource saturation cannot be judged from this run.\n\n");
        } else {
            if self.meta.closed_loop {
                text.push_str("| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |\n");
            } else {
                text.push_str("| target | achieved | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |\n");
            }
            text.push_str(
                "| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |\n",
            );
            for resource in &self.stage_resources {
                let hottest = resource
                    .tier_cpu_pct
                    .iter()
                    .max_by(|left, right| {
                        left.1
                            .partial_cmp(right.1)
                            .unwrap_or(std::cmp::Ordering::Equal)
                    })
                    .map_or_else(|| "-".to_owned(), |(name, pct)| format!("{name} {pct:.0}%"));
                let offered = if self.meta.closed_loop {
                    format!("{:.0}", resource.target_rate)
                } else {
                    format!("{:.1}", resource.target_rate)
                };
                text.push_str(&format!(
                    "| {} | {:.2} | {:.0}% / {:.0}% | {:.2} | {:.0}% | {:.0}% | {:.1} / {} | {:.1} | {:.2} | {} |\n",
                    offered,
                    resource.achieved_rate,
                    resource.cpu_busy_pct_avg,
                    resource.cpu_busy_pct_max,
                    resource.load_per_core_avg,
                    resource.mem_used_pct_max,
                    resource.db_connections_pct_max,
                    resource.locks_waiting_avg,
                    resource.locks_waiting_max,
                    resource.commits_per_s,
                    resource.wal_mb_per_s,
                    hottest
                ));
            }
            text.push_str("\nCPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.\n\n");
        }

        text.push_str("## Latency (secondary)\n\n");
        text.push_str(&format!(
            "Raw journey latency is payer-perspective and includes ~{:.0} ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.\n\n",
            self.stress.network_rtt_ms
        ));
        if self.meta.closed_loop {
            if let Some(concurrency) = self.scaling.stable_concurrency {
                text.push_str(&format!(
                    "- **Latency-stable point:** concurrency {} at {:.2} journeys/s (p99 ≤ {:.0} ms).\n",
                    concurrency,
                    self.scaling.stable_achieved_rate,
                    self.scaling.latency_slo_ms
                ));
            }
        } else if self.scaling.stable_rate > 0.0 {
            text.push_str(&format!(
                "- **Latency-stable rate:** {:.2} journeys/s at p99 ≤ {:.0} ms.\n",
                self.scaling.stable_rate, self.scaling.latency_slo_ms
            ));
        }
        if let Some(concurrency) = self.scaling.breach_concurrency {
            text.push_str(&format!(
                "- **First latency breach:** concurrency {} at {:.2} journeys/s ({})\n",
                concurrency,
                self.scaling.breach_achieved_rate.unwrap_or(0.0),
                self.scaling
                    .breach_reason
                    .as_deref()
                    .unwrap_or("SLO breach")
            ));
        } else if let Some(rate) = self.scaling.first_breach_rate {
            text.push_str(&format!(
                "- **First latency breach:** {:.2} journeys/s ({})\n",
                rate,
                self.scaling
                    .breach_reason
                    .as_deref()
                    .unwrap_or("SLO breach")
            ));
        } else {
            text.push_str("- **First latency breach:** not reached in the tested stages.\n");
        }
        text.push('\n');

        text.push_str("## Server during the run\n\n");
        text.push_str(&format!(
            "- Samples: {}\n- CPU cores: {}\n- Max 1-minute load: {:.2}\n- Max CPU busy: {:.0}%\n- Max iowait: {:.0}%\n- Min available memory: {:.0} MiB\n- Max memory used: {:.0}%\n- Max DB backends: {} ({:.0}% of the connection limit)\n- Max waiting locks: {}\n- Commits: {}\n- Rollbacks: {}\n- WAL bytes: {}\n- Deadlocks: {}\n\n",
            self.server.samples,
            self.server.cpu_count,
            self.server.max_load_1m,
            self.server.max_cpu_busy_pct,
            self.server.max_iowait_pct,
            self.server.min_mem_available_kb as f64 / 1024.0,
            self.server.max_mem_used_pct,
            self.server.max_db_backends,
            self.server.max_db_connections_pct,
            self.server.max_locks_waiting,
            self.server.xact_commit_delta,
            self.server.xact_rollback_delta,
            self.server.wal_bytes_delta,
            self.server.deadlocks_delta
        ));

        let errors: Vec<String> = self
            .stages
            .iter()
            .flat_map(|stage| stage.errors.iter())
            .map(|(code, count)| format!("`{code}` ×{count}"))
            .collect();
        if !errors.is_empty() {
            text.push_str("## Error codes\n\n");
            text.push_str(&errors.join(", "));
            text.push_str("\n\n");
        }
        if !self.notes.is_empty() {
            text.push_str("## Notes\n\n");
            for note in &self.notes {
                text.push_str(&format!("- {note}\n"));
            }
            text.push('\n');
        }
        text.push_str("## Reproduce\n\n");
        text.push_str(&format!(
            "```bash\npg-bench run --env <deploy.env> --profile {} --scenario {}{} --stages ...\n```\n\n",
            self.meta.profile,
            self.meta.scenario,
            if self.meta.closed_loop { " --closed-loop" } else { "" }
        ));
        text
    }
}

fn stages_csv(stages: &[StageResult]) -> String {
    let mut text = String::from(
        "target_rate,achieved_rate,success,failure,dropped,duration_s,p50_ms,p90_ms,p95_ms,p99_ms,p999_ms,max_ms,started_at,finished_at\n",
    );
    for stage in stages {
        text.push_str(&format!(
            "{:.3},{:.3},{},{},{},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3},{},{}\n",
            stage.target_rate,
            stage.achieved_rate,
            stage.success,
            stage.failure,
            stage.dropped,
            stage.duration_s,
            stage.p50_ms,
            stage.p90_ms,
            stage.p95_ms,
            stage.p99_ms,
            stage.p999_ms,
            stage.max_ms,
            stage.started_at,
            stage.finished_at
        ));
    }
    text
}

fn resources_csv(resources: &[StageResource]) -> String {
    let mut text = String::from(
        "target_rate,achieved_rate,samples,cpu_busy_pct_avg,cpu_busy_pct_max,iowait_pct_avg,load_per_core_avg,mem_used_pct_max,db_backends_max,db_connections_pct_max,active_backends_max,locks_waiting_avg,locks_waiting_max,commits_per_s,wal_mb_per_s,net_rx_mb_per_s,net_tx_mb_per_s,core_cpu_pct,edges_cpu_pct,postgresql_cpu_pct,fake_rails_cpu_pct,redis_cpu_pct,pgbouncer_cpu_pct,object_storage_cpu_pct,backup_cpu_pct,server_p50_estimate_ms,server_p95_estimate_ms,server_p99_estimate_ms,wal_fpi,wal_buffers_full,checkpoints_timed,checkpoints_requested,slru_blks_read,slru_flushes,xact_per_success,attempts_hot_pct,outbox_hot_pct\n",
    );
    for resource in resources {
        // A tier with no matched process is missing evidence, never a 0% CPU reading.
        let tier = |name: &str| {
            resource
                .tier_cpu_pct
                .get(name)
                .map(|value| format!("{value:.3}"))
                .unwrap_or_default()
        };
        text.push_str(&format!(
            "{:.3},{:.3},{},{:.3},{:.3},{:.3},{:.3},{:.3},{},{:.3},{},{:.3},{},{:.3},{:.3},{:.3},{:.3},{},{},{},{},{},{},{},{},{:.3},{:.3},{:.3},{},{},{},{},{},{},{:.4},{:.2},{:.2}\n",
            resource.target_rate,
            resource.achieved_rate,
            resource.samples,
            resource.cpu_busy_pct_avg,
            resource.cpu_busy_pct_max,
            resource.iowait_pct_avg,
            resource.load_per_core_avg,
            resource.mem_used_pct_max,
            resource.db_backends_max,
            resource.db_connections_pct_max,
            resource.active_backends_max,
            resource.locks_waiting_avg,
            resource.locks_waiting_max,
            resource.commits_per_s,
            resource.wal_mb_per_s,
            resource.net_rx_mb_per_s,
            resource.net_tx_mb_per_s,
            tier("core"),
            tier("edges"),
            tier("postgresql"),
            tier("fake-rails"),
            tier("redis"),
            tier("pgbouncer"),
            tier("object-storage"),
            tier("backup"),
            resource.server_p50_estimate_ms,
            resource.server_p95_estimate_ms,
            resource.server_p99_estimate_ms,
            resource.postgres_counters.wal_fpi.map_or(String::new(), |value| value.to_string()),
            resource.postgres_counters.wal_buffers_full.map_or(String::new(), |value| value.to_string()),
            resource.postgres_counters.checkpoints_timed.map_or(String::new(), |value| value.to_string()),
            resource.postgres_counters.checkpoints_requested.map_or(String::new(), |value| value.to_string()),
            resource.postgres_counters.slru.values().map(|value| value.blks_read).sum::<u64>(),
            resource.postgres_counters.slru.values().map(|value| value.flushes).sum::<u64>(),
            if resource.achieved_rate > 0.0 { resource.commits_per_s / resource.achieved_rate } else { 0.0 },
            resource.postgres_counters.hot_update_pct.get("payment_attempts").copied().unwrap_or(0.0),
            resource.postgres_counters.hot_update_pct.get("outbox_events").copied().unwrap_or(0.0)
        ));
    }
    text
}

fn requests_per_op(scenario: &str) -> u32 {
    match scenario {
        "checkout-e2e" => 3,
        "checkout-confirm" | "mixed" => 2,
        _ => 1,
    }
}

fn tier_for(service: &str) -> &'static str {
    if service.starts_with("pg-core") || service == "core-rs" {
        "core"
    } else if service.starts_with("pg-admin-back")
        || service.starts_with("pg-merchant-back")
        || service.starts_with("pg-checkout-back")
        || service.ends_with("-edge")
    {
        "edges"
    } else if service.starts_with("pg-fake-rails") || service.starts_with("fake-rails") {
        "fake-rails"
    } else if service.starts_with("postgresql") || service == "postgres" {
        "postgresql"
    } else if service.starts_with("pgbouncer") {
        "pgbouncer"
    } else if service.starts_with("pg-object-storage") || service.starts_with("object-storage") {
        "object-storage"
    } else if service.starts_with("pg-backup-daemon") || service.starts_with("backup-daemon") {
        "backup"
    } else if service.starts_with("redis") || service.starts_with("valkey") {
        "redis"
    } else if service.starts_with("pg-") {
        "other-pg"
    } else {
        "other"
    }
}

fn format_tiers(tiers: &BTreeMap<String, f64>) -> String {
    tiers
        .iter()
        .map(|(name, pct)| format!("`{name}` {pct:.0}%"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn format_pct(value: f64) -> String {
    format!("{value:.0}%")
}

fn json_u64(value: &Value, key: &str) -> u64 {
    value.get(key).and_then(Value::as_u64).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sampler::ServiceSample;

    fn sample(ts: i64, cpu_total: u64, cpu_idle: u64) -> Sample {
        Sample {
            ts,
            cpu_total,
            cpu_idle,
            cpu_iowait: 0,
            mem_total_kb: 1_000,
            mem_available_kb: 500,
            cpu_count: 2,
            db: Some(serde_json::json!({
                "backends": 10,
                "max_connections": 100,
                "locks_waiting": 0,
                "xact_commit": 100,
                "wal_bytes": 0,
            })),
            services: BTreeMap::from([(
                "pg-core-back".to_owned(),
                ServiceSample {
                    cpu_usec: ts as u64 * 1_000_000,
                    mem_bytes: 0,
                },
            )]),
            ..Sample::default()
        }
    }

    #[test]
    fn empty_server_summary_is_zero() {
        let summary = ServerSummary::from_samples(&[]);
        assert_eq!(summary.samples, 0);
        assert_eq!(summary.xact_commit_delta, 0);
    }

    #[test]
    fn stage_resources_join_the_window_and_compute_cpu_and_network() {
        let stage = StageResult {
            target_rate: 4.0,
            achieved_rate: 4.0,
            success: 4,
            started_at: 10,
            finished_at: 13,
            p50_ms: 1_100.0,
            p95_ms: 1_200.0,
            p99_ms: 1_300.0,
            ..StageResult::default()
        };
        let samples = vec![
            sample(9, 0, 0),
            sample(10, 100, 70),
            sample(11, 200, 120),
            sample(12, 300, 170),
        ];
        let resource = StageResource::from_window(&stage, &samples, Some(100.0), "checkout-e2e");
        assert_eq!(resource.samples, 3);
        assert!((resource.cpu_busy_pct_avg - 50.0).abs() < 0.001);
        assert_eq!(resource.network_floor_ms, 300.0);
        assert!((resource.server_p50_estimate_ms - 800.0).abs() < 0.001);
        assert_eq!(resource.tier_cpu_pct.get("core"), Some(&100.0));
    }

    #[test]
    fn postgres_stage_counters_use_window_deltas_and_skip_resets() {
        let mut first = sample(10, 0, 0);
        first.db = Some(serde_json::json!({
            "observed_at_ms": 10_200,
            "wal_stats_reset": null,
            "wal_fpi": 100,
            "wal_buffers_full": 5,
            "checkpointer_stats_reset": null,
            "checkpoints_requested": 1,
            "database_stats_reset": null,
            "slru": {"multixact_member": {
                "stats_reset": null, "blks_hit": 50, "blks_read": 10, "flushes": 2,
            }},
            "table_updates": {
                "payment_attempts": {"relid": 1, "updates": 100, "hot_updates": 10},
                "payment_links": {"relid": 2, "updates": 5, "hot_updates": 0},
                "outbox_events": {"relid": 3, "updates": 5, "hot_updates": 1},
            },
        }));
        let mut last = sample(12, 300, 170);
        last.db = Some(serde_json::json!({
            "observed_at_ms": 12_900,
            "wal_stats_reset": null,
            "wal_fpi": 140,
            "wal_buffers_full": 5,
            "checkpointer_stats_reset": "reset-during-stage",
            "checkpoints_requested": 3,
            "database_stats_reset": null,
            "slru": {"multixact_member": {
                "stats_reset": null, "blks_hit": 55, "blks_read": 13, "flushes": 2,
            }},
            "table_updates": {
                "payment_attempts": {"relid": 1, "updates": 120, "hot_updates": 15},
                "payment_links": {"relid": 2, "updates": 5, "hot_updates": 0},
                "outbox_events": {"relid": 4, "updates": 10, "hot_updates": 3},
            },
        }));
        let counters = PostgresStageCounters::from_window(&[&first, &last]);
        assert_eq!(counters.sample_window_ms, Some([10_000, 12_000]));
        assert_eq!(counters.wal_fpi, Some(40));
        assert_eq!(counters.wal_buffers_full, Some(0));
        assert_eq!(counters.checkpoints_requested, None);
        assert_eq!(counters.slru["multixact_member"].blks_read, 3);
        assert_eq!(counters.hot_update_pct["payment_attempts"], 25.0);
        assert!(!counters.hot_update_pct.contains_key("payment_links"));
        assert!(!counters.hot_update_pct.contains_key("outbox_events"));
    }

    #[test]
    fn cpu_saturation_is_the_stress_knee_even_when_latency_is_high() {
        let stages = vec![
            StageResult {
                target_rate: 4.0,
                achieved_rate: 4.0,
                success: 4,
                started_at: 10,
                finished_at: 13,
                p99_ms: 2_000.0,
                ..StageResult::default()
            },
            StageResult {
                target_rate: 8.0,
                achieved_rate: 8.0,
                success: 8,
                started_at: 20,
                finished_at: 23,
                p99_ms: 5_000.0,
                ..StageResult::default()
            },
        ];
        let resources = vec![
            StageResource {
                target_rate: 4.0,
                achieved_rate: 4.0,
                cpu_busy_pct_avg: 40.0,
                samples: 3,
                ..StageResource::default()
            },
            StageResource {
                target_rate: 8.0,
                achieved_rate: 8.0,
                cpu_busy_pct_avg: 95.0,
                samples: 3,
                ..StageResource::default()
            },
        ];
        let summary = StressSummary::from_resources(&stages, &resources, Some(100.0));
        assert_eq!(summary.saturation_offered_rate, Some(8.0));
        assert_eq!(summary.limiting_resource, "CPU");
        assert_eq!(summary.max_achieved_rate, 8.0);
        assert!(summary
            .scale_expectations
            .iter()
            .any(|row| row.scenario.starts_with("2× CPU")));
    }

    #[test]
    fn latency_breach_alone_is_not_a_resource_saturation_point() {
        let stages = vec![StageResult {
            target_rate: 1.0,
            achieved_rate: 1.0,
            success: 1,
            started_at: 10,
            finished_at: 13,
            p99_ms: 5_000.0,
            ..StageResult::default()
        }];
        let resources = vec![StageResource {
            target_rate: 1.0,
            achieved_rate: 1.0,
            cpu_busy_pct_avg: 20.0,
            samples: 3,
            ..StageResource::default()
        }];
        let summary = StressSummary::from_resources(&stages, &resources, Some(100.0));
        assert!(summary.saturation_offered_rate.is_none());
        assert_eq!(summary.limiting_resource, "NONE");
    }

    #[test]
    fn scaling_marks_the_latency_slo_separately() {
        let stages = vec![
            StageResult {
                target_rate: 1.0,
                p99_ms: 1_200.0,
                ..StageResult::default()
            },
            StageResult {
                target_rate: 6.0,
                p99_ms: 2_400.0,
                ..StageResult::default()
            },
            StageResult {
                target_rate: 8.0,
                p99_ms: 5_400.0,
                ..StageResult::default()
            },
        ];
        let summary = ScalingSummary::from_stages(&stages);
        assert_eq!(summary.stable_rate, 6.0);
        assert_eq!(summary.first_breach_rate, Some(8.0));
        assert!(summary
            .breach_reason
            .as_deref()
            .unwrap_or_default()
            .contains("p99"));
    }
}
