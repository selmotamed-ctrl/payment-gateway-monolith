//! Process state: pools, leader election, authenticator, realtime bus, worker snapshot and the
//! access-log sink.
//!
//! Port of the storage/worker wiring of `core-back/index.ts:294-390` (`start`) restricted to what
//! the P3 shell owns: no communication bootstrap (P8) and no workers (P6). The S-DB-01 schema gate
//! and the v38 execution-plane fence run here, before any listener or worker exists.
//!
//! Boot order kept:
//! 1. open the main pool, prove the schema window (`[N-1, N]`) and the process/database
//!    execution-plane match;
//! 2. open the remaining pools (audit, log, leader) and the read replicas of
//!    `DATABASE_REPLICA_URLS`;
//! 3. prove the leader-election endpoint preserves a session when workers are enabled
//!    (`verifySessionSafety`);
//! 4. connect Redis for session revocation and the realtime bus (a failure only disables the
//!    fast paths);
//! 5. install the process realtime bus and bridge the engine's `attempt:transition` sink to it;
//! 6. start the access-log flusher.

#![forbid(unsafe_code)]

use std::sync::{Arc, OnceLock};
use std::time::Instant;

use chrono::{DateTime, Utc};
use parking_lot::RwLock;
use redis::aio::ConnectionManager;
use sqlx::PgPool;
use thiserror::Error;
use tokio::sync::broadcast::error::RecvError;
use tracing::{info, warn};

use pg_db::replica::{ReplicaNode, ReplicaRouter, ReplicaState};
use pg_db::{connect_pool, DbError, PgLeaderElection, PoolKind, PoolSpec};
use pg_redis::{AttemptTransitionEvent, RealtimeBus};

use crate::auth::{AuthService, REDIS_CONNECT_TIMEOUT};
use crate::config::CoreConfig;
use crate::health::HealthPayload;
use crate::logging::AccessLogSink;
use crate::workers::WorkerRegistry;

/// The process-wide realtime bus.
///
/// It is a module singleton like the TS `invalidationBus`: install once from
/// [`AppState::connect`], read from any handler with [`realtime_bus`]. Until it is installed (unit
/// tests that build `AppState` by hand) the accessor returns a local-only bus, so a handler never
/// fails because Redis was not configured.
static REALTIME_BUS: OnceLock<Arc<RealtimeBus>> = OnceLock::new();

/// The realtime fan-out bus of this process.
#[must_use]
pub fn realtime_bus() -> &'static RealtimeBus {
    REALTIME_BUS
        .get_or_init(|| Arc::new(RealtimeBus::local()))
        .as_ref()
}

/// The read-replica router built by [`AppState::connect`].
///
/// It is a module singleton for the same reason as [`REALTIME_BUS`]: the route modules receive a
/// `&PgPool`, not the whole state, and a process serves exactly one database. It is never created
/// before `AppState::connect`, so a test or embedder that builds a state by hand keeps reading the
/// primary it passed in (see [`read_router_for`]).
static READ_ROUTER: OnceLock<Arc<ReplicaRouter>> = OnceLock::new();

/// The installed read-replica router, if this process opened one.
#[must_use]
pub fn read_router() -> Option<&'static ReplicaRouter> {
    READ_ROUTER.get().map(|router| router.as_ref())
}

/// The installed router when it was built for exactly `primary`.
///
/// `Arc::ptr_eq` on the pool's connect options identifies the pool instance, so a second `AppState`
/// in the same process (tests with their own database) can never be routed to another state's
/// replicas. `None` means "read the primary you were given": no replicas are configured, or the
/// router belongs to a different database.
#[must_use]
pub fn read_router_for(primary: &PgPool) -> Option<&'static ReplicaRouter> {
    let router = read_router()?;
    if !router.has_replicas() {
        return None;
    }
    if Arc::ptr_eq(
        &primary.connect_options(),
        &router.primary.connect_options(),
    ) {
        Some(router)
    } else {
        None
    }
}

#[derive(Debug, Error)]
pub enum StartupError {
    #[error("invalid configuration: {0}")]
    Config(String),
    #[error("database: {0}")]
    Database(#[from] DbError),
    #[error("leader election: {0}")]
    Leader(String),
    #[error("{0}")]
    SchemaGate(#[from] pg_db::SchemaGateError),
    #[error("{0}")]
    PlaneFence(String),
    #[error("{0}")]
    InsecureTransport(String),
    #[error("KMS_MASTER_KEY is required to verify sessions")]
    MasterKeyMissing,
    #[error("Redis: {0}")]
    Redis(String),
    #[error("auth startup refused: {0}")]
    Auth(String),
}

/// The leader-election probe result reported on `/health`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LeaderProbe {
    pub ok: Option<bool>,
    pub at: Option<DateTime<Utc>>,
}

/// Every pool of the process.
pub struct Pools {
    pub main: PgPool,
    pub worker: Option<PgPool>,
    pub audit: Option<PgPool>,
    pub log: Option<PgPool>,
    pub leader: Option<PgPool>,
}

impl std::fmt::Debug for Pools {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pools")
            .field("main", &"<pool>")
            .field("worker", &self.worker.is_some())
            .field("audit", &self.audit.is_some())
            .field("log", &self.log.is_some())
            .field("leader", &self.leader.is_some())
            .finish()
    }
}

/// Shared process state handed to every request.
pub struct AppState {
    pub config: Arc<CoreConfig>,
    pub pools: Pools,
    pub auth: AuthService,
    pub leader: Option<Arc<PgLeaderElection>>,
    pub leader_probe: RwLock<LeaderProbe>,
    pub workers: WorkerRegistry,
    /// Shared checkout money-path ports (P5).
    pub log_sink: Option<Arc<AccessLogSink>>,
    pub checkout: Arc<crate::routes::checkout::service::CheckoutPorts>,
    pub started_at: Instant,
}

impl std::fmt::Debug for AppState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppState")
            .field("release", &self.config.release)
            .field("plane", &self.config.execution_plane)
            .field("pools", &self.pools)
            .field(
                "read_replicas",
                &read_router().map_or(0, ReplicaRouter::len),
            )
            .field("leader", &self.leader.is_some())
            .field("workers", &self.workers.len())
            .finish()
    }
}

impl AppState {
    /// Open every pool and prepare the process for `serve`.
    pub async fn connect(config: CoreConfig) -> Result<Arc<Self>, StartupError> {
        // the historical compatibility note: plain HTTP is a development/test posture only. A production marker or a
        // non-loopback bind is refused before any pool opens. `PORT=0` is the explicit
        // test/embedder configuration and never binds a deployed listener.
        if config.port != 0 {
            crate::security::transport::check_process(
                config.mtls_required,
                config.release.as_deref(),
                &config.host,
            )
            .map_err(|error| StartupError::InsecureTransport(error.to_string()))?;
        }
        let master_key = config
            .master_key
            .clone()
            .ok_or(StartupError::MasterKeyMissing)?;
        let main = connect_pool(&config.database.primary).await?;
        // S-DB-01: refuse to serve a database outside the release window (`[N-1, N]`) before any
        // other pool, worker or listener exists.
        pg_db::assert_schema_compatible(&main).await?;
        // Execution-plane and provider-policy fence: a process must be wired to the database of
        // its own plane and stored provider integrations must satisfy the deployment × plane
        // policy. Strict in every posture (the old session/mTLS bypass was removed in schema 51).
        let policy_context = crate::security::plane_fence::policy_context(
            config.execution_plane,
            config.deployment_environment,
            config.testing_server_attested,
            config.allow_official_sandbox_on_live,
        );
        crate::security::plane_fence::assert_boot_fence_with_context(
            &main,
            config.execution_plane,
            &policy_context,
        )
        .await
        .map_err(|error| StartupError::PlaneFence(error.to_string()))?;
        let worker = match &config.database.worker {
            Some(spec) => Some(connect_pool(spec).await?),
            None => None,
        };
        let audit = match &config.database.audit {
            Some(spec) => Some(connect_pool(spec).await?),
            None => None,
        };
        let log = match &config.database.log {
            Some(spec) => Some(connect_pool(spec).await?),
            None => None,
        };

        // Read replicas (`DATABASE_REPLICA_URLS`) are best-effort: the TS adapter tolerates a
        // failing replica, so a replica that cannot be opened is logged and skipped instead of
        // failing the boot; its reads stay on the primary. The router is installed once per
        // process.
        let mut replica_nodes = Vec::with_capacity(config.database.replicas.len());
        for spec in &config.database.replicas {
            match connect_pool(spec).await {
                Ok(pool) => {
                    // A replica must serve the same execution plane as the primary: a sandbox
                    // process reading a Live standby would leak Live payments into the sandbox.
                    match crate::security::plane_fence::assert_boot_fence_with_context(
                        &pool,
                        config.execution_plane,
                        &policy_context,
                    )
                    .await
                    {
                        Ok(()) => replica_nodes.push(ReplicaNode {
                            pool,
                            state: Arc::new(ReplicaState::default()),
                        }),
                        Err(error) => {
                            return Err(StartupError::PlaneFence(format!("read replica: {error}")));
                        }
                    }
                }
                Err(error) => {
                    let endpoint = pg_db::EndpointIdentity::from_spec(spec)
                        .map_or_else(|| "configured".to_owned(), |endpoint| endpoint.display());
                    let detail = match &error {
                        DbError::Sqlx(inner) => pg_db::error_detail(inner),
                        _ => "invalid replica configuration".to_owned(),
                    };
                    warn!(
                        %endpoint,
                        error = %detail,
                        "read replica unavailable; its reads stay on the primary"
                    );
                }
            }
        }
        let configured_replicas = replica_nodes.len();
        let router = Arc::new(ReplicaRouter::new(main.clone(), replica_nodes));
        if router.has_replicas() {
            // Prime the watermarks in the background so the first request never pays the probe
            // (the TS adapter also monitors from boot); the request path keeps the same 150 ms
            // cadence.
            let primer = router.clone();
            tokio::spawn(async move {
                primer.refresh_if_stale().await;
            });
        }
        let _ = READ_ROUTER.set(router);
        if configured_replicas > 0 {
            info!(
                replicas = configured_replicas,
                "read replica routing enabled (lag-bounded reads fall back to the primary)"
            );
        }

        // The leader connection must be pinned to a single backend, so its pool is sized 1
        // (TS uses one dedicated `pg.Client`).
        let leader_spec = dedicated_leader_spec(config.database.leader_or_primary());
        let leader_pool = connect_pool(&leader_spec).await?;

        let mut probe = LeaderProbe::default();
        let leader = if config.workers_enabled {
            let election =
                PgLeaderElection::connect_with_url(leader_pool.clone(), &leader_spec.url)
                    .await
                    .map_err(|error| StartupError::Leader(error.to_string()))?;
            let result = election.probe_session_safety().await;
            probe = LeaderProbe {
                ok: Some(result.is_ok()),
                at: Some(Utc::now()),
            };
            match &result {
                Ok(()) => info!(
                    endpoint = leader_spec
                        .url
                        .split('@')
                        .next_back()
                        .unwrap_or("configured"),
                    "leader-election endpoint verified as session-safe"
                ),
                Err(error) => {
                    // `verifySessionSafety` throws in TS and the process exits.
                    return Err(StartupError::Leader(format!("{error}")));
                }
            }
            Some(Arc::new(election))
        } else {
            None
        };

        let redis_configured = config.redis_url.is_some();
        let redis = match &config.redis_url {
            Some(url) => match connect_redis(url, config.redis_tls.as_ref()).await {
                Ok(manager) => Some(manager),
                Err(error) => {
                    warn!(
                        error = %error,
                        "Redis unavailable at boot; session revocation will fail closed unless \
                         this is an explicit single-plane local development/test Live process"
                    );
                    None
                }
            },
            None => None,
        };

        // The realtime bus reuses the revocation connection for `PUBLISH` and opens its own RESP3
        // connection for the subscription. A Redis failure only disables the fast path; the SSE
        // handlers keep their database-poll fallback.
        let candidate = Arc::new(RealtimeBus::with_publisher_and_tls(
            config.redis_url.as_deref(),
            redis.clone(),
            config.redis_tls.clone(),
        ));
        let realtime = REALTIME_BUS.get_or_init(|| candidate.clone()).clone();

        let log_sink = log.as_ref().map(|pool| {
            AccessLogSink::spawn(
                pool.clone(),
                config.log_buffer_max,
                config.log_flush_interval_ms,
            )
        });

        let cooldown_redis = redis.clone();
        // Cross-plane revocation must never silently downgrade to durable-only rows on Sandbox or
        // staging/production. `try_new` enforces the boot policy and fails closed (or refuses
        // boot) when the shared revocation store cannot be established.
        let auth = AuthService::try_new(
            main.clone(),
            master_key,
            config.execution_plane,
            config.deployment_environment,
            redis,
            redis_configured,
        )
        .map_err(|error| StartupError::Auth(error.to_string()))?;
        let checkout = crate::routes::checkout::service::CheckoutPorts::new(main.clone());
        checkout.set_return_inquiry(crate::routes::checkout::return_cooldown::from_redis(
            redis_configured,
            cooldown_redis,
        ));
        spawn_transition_bridge(checkout.transitions.clone(), realtime);

        Ok(Arc::new(Self {
            config: Arc::new(config),
            pools: Pools {
                main,
                worker,
                audit,
                log,
                leader: Some(leader_pool),
            },
            auth,
            leader,
            leader_probe: RwLock::new(probe),
            workers: WorkerRegistry::new(),
            checkout,
            log_sink,
            started_at: Instant::now(),
        }))
    }

    /// Uptime in whole seconds.
    #[must_use]
    pub fn uptime_seconds(&self) -> u64 {
        self.started_at.elapsed().as_secs()
    }

    /// Build the `/health` payload (queue probe included).
    pub async fn health(&self, now: DateTime<Utc>) -> HealthPayload {
        crate::health::snapshot(self, now).await
    }

    /// Release every resource. Called once from the shutdown path.
    pub async fn close(&self) {
        realtime_bus().close().await;
        if let Some(sink) = &self.log_sink {
            info!(dropped = sink.dropped(), "access-log sink stopping");
        }
        if let Some(leader) = &self.leader {
            for key in leader.held() {
                let _ = leader.release(&key).await;
            }
        }
        if let Some(pool) = &self.pools.leader {
            pool.close().await;
        }
        if let Some(pool) = &self.pools.worker {
            pool.close().await;
        }
        if let Some(pool) = &self.pools.audit {
            pool.close().await;
        }
        if let Some(pool) = &self.pools.log {
            pool.close().await;
        }
        // Only the state the router was built for closes its replica pools; a hand-built test
        // state shares the process singleton but not the primary.
        if let Some(router) = read_router_for(&self.pools.main) {
            for node in &router.replicas {
                node.pool.close().await;
            }
        }
        self.pools.main.close().await;
    }
}

/// Bridge the flow engine's in-process `attempt:transition` sink to the realtime bus.
///
/// `PgTransitionSink` is the process fan-out the engine uses (the TS engine publishes to the
/// Redis-backed invalidation bus directly). The sink is deliberately storage-agnostic, so this is
/// where a transition processed by any route or worker becomes a Redis event for every core node
/// and the checkout/POS SSE streams.
fn spawn_transition_bridge(
    sink: Arc<pg_flow_engine::adapters::PgTransitionSink>,
    bus: Arc<RealtimeBus>,
) {
    tokio::spawn(async move {
        let mut transitions = sink.subscribe();
        loop {
            tokio::select! {
                () = bus.closed() => break,
                event = transitions.recv() => match event {
                    Ok(event) => {
                        bus.publish_attempt_transition(AttemptTransitionEvent {
                            attempt_id: event.attempt_id,
                            status: event.status.as_str().to_owned(),
                            substatus: event.substatus,
                            merchant_id: event.merchant_id,
                        })
                        .await;
                    }
                    // A slow bridge drops the oldest broadcasts; the database poll covers them.
                    Err(RecvError::Lagged(_)) => continue,
                    Err(RecvError::Closed) => break,
                },
            }
        }
    });
}

/// Force a leader pool of one connection on the configured URL.
#[must_use]
pub fn dedicated_leader_spec(spec: &PoolSpec) -> PoolSpec {
    let mut leader = spec.clone();
    leader.kind = PoolKind::Leader;
    leader.tuning.max_connections = 1;
    leader
}

async fn connect_redis(
    url: &str,
    tls: Option<&pg_redis::RedisTlsConfig>,
) -> Result<ConnectionManager, String> {
    let client = pg_redis::build_redis_client(url, tls).map_err(|error| error.to_string())?;
    match tokio::time::timeout(REDIS_CONNECT_TIMEOUT, client.get_connection_manager()).await {
        Ok(Ok(manager)) => Ok(manager),
        Ok(Err(error)) => Err(error.to_string()),
        Err(_) => Err("connect timed out".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pg_db::{PoolSpec, PoolTuning};

    #[test]
    fn leader_pool_is_single_connection() {
        let spec = PoolSpec {
            kind: PoolKind::Main,
            url: "postgresql://u@127.0.0.1:5432/app".to_owned(),
            tuning: PoolTuning::default(),
        };
        let leader = dedicated_leader_spec(&spec);
        assert_eq!(leader.kind, PoolKind::Leader);
        assert_eq!(leader.tuning.max_connections, 1);
        // The source spec is untouched.
        assert_eq!(spec.tuning.max_connections, 20);
    }
}
