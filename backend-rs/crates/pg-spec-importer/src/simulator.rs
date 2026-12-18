//! The four verification layers and the deterministic in-process gateway.
//!
//! Port of `core-back/engine/specImporter/SpecSimulator.ts` (595 lines) and the flow-validation
//! rules of `specValidator.ts` are in [`crate::validator`]. Layer 3 drives the real
//! `pg-flow-engine` step executor against the spec's own `test_vectors` with a captured, in-memory
//! transport: no gateway host is contacted and no secret leaves the process.
//!
//! Determinism: the TS simulator uses the wall clock and `crypto.randomUUID`; the port pins a fixed
//! clock (epoch) and a counter RNG by default so a vector's captured requests are reproducible.
//! Callers that need the wall clock pass [`SimulateOptions::clock`]/[`SimulateOptions::rng`].

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use serde::Serialize;
use serde_json::{Map, Number, Value};

use pg_crypto::{encode_output, sha256, OutputEncoding};
use pg_flow_engine::clock::{CounterRng, FixedClock};
use pg_flow_engine::compute::{BuiltinComputeRegistry, ComputeRegistry};
use pg_flow_engine::crypto_profile::{profile_from_parts, CryptoProfile, CryptoProfileResolver};
use pg_flow_engine::ports::{
    Clock, EgressBody, EgressError, EgressPort, EgressRequest, EgressResponse, Rng,
};
use pg_flow_engine::schema::{
    Assertion, BranchStep, ComputeStep, IdempotencyConfig, IdempotencyMode, RenderStep, StatusRule,
    StepOutput, StepParameter, StepType, WaitStep,
};
use pg_flow_engine::step::{StepContext, StepExecutor, StepExecutorOptions, StepOutputs};
use pg_flow_engine::transform::{SecretResolver, TransformPipe};

use crate::schema::{
    js_json_stringify, js_normalise_value, CryptoProfileSpec, FlowStepSpec, IntegrationSpec,
    TestVectorSpec, SPEC_VERSION,
};
use crate::validator::{validate_spec_semantics, SpecDiagnostic};

/// One collision-check result (Layer 4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CollisionResult {
    pub gateway_exists: bool,
    pub rail_code_exists: bool,
    pub version_count: i64,
}

/// Layer 4: is the gateway / rail code already taken?
#[async_trait]
pub trait CollisionChecker: Send + Sync {
    async fn check(&self, spec: &IntegrationSpec) -> Result<CollisionResult, String>;
}

/// One simulated vector.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VectorOutcome {
    pub name: String,
    pub phase: String,
    pub passed: bool,
    /// The canonical status the flow reached.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    pub extractions: Map<String, Value>,
    pub requests: Vec<CapturedRequest>,
    pub errors: Vec<SpecDiagnostic>,
}

/// One outbound request the in-memory gateway captured.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CapturedRequest {
    pub method: String,
    pub url: String,
    pub headers: Map<String, Value>,
    pub body: String,
}

/// One verification layer result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VerificationLayer {
    pub layer: u8,
    pub name: String,
    pub passed: bool,
    pub error_count: usize,
    pub warning_count: usize,
}

/// The summary block of a verification report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VerificationSummary {
    pub gateway_code: Option<String>,
    pub rail_code: Option<String>,
    pub collection_mode: Option<String>,
    pub vector_count: usize,
    pub passed_vectors: usize,
    pub flow_phases: Vec<String>,
    pub error_count: usize,
    pub warning_count: usize,
}

/// One declared credential, echoed back for the portal form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RequiredCredentialSummary {
    pub key: String,
    pub is_secret: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encoding: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(rename = "type")]
    pub credential_type: String,
}

/// `VerificationReport`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VerificationReport {
    pub valid: bool,
    pub spec_version: Option<String>,
    pub layers: Vec<VerificationLayer>,
    pub summary: VerificationSummary,
    pub required_credentials: Vec<RequiredCredentialSummary>,
    pub vector_results: Vec<VectorOutcome>,
    pub errors: Vec<SpecDiagnostic>,
    pub warnings: Vec<SpecDiagnostic>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub collision: Option<CollisionResult>,
    /// A ready-to-paste message for the external AI when the spec is invalid.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ai_repair_prompt: Option<String>,
    /// The spec normalised by the schema (defaults applied), when Layer 1 passed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub normalized_spec: Option<IntegrationSpec>,
}

/// The simulator options.
#[derive(Default)]
pub struct SimulateOptions<'a> {
    /// Layer 4.
    pub collision_checker: Option<&'a dyn CollisionChecker>,
    /// Dummy (or sandbox) secret values used only to compute signatures offline.
    pub secrets: BTreeMap<String, String>,
    /// The compute operations; the three blueprint operations when absent.
    pub compute_registry: Option<Arc<dyn ComputeRegistry>>,
    /// The clock `NOW`/`format_date` see (fixed at the epoch by default).
    pub clock: Option<Arc<dyn Clock>>,
    /// The RNG `uuid`/`numeric_random` see (a counter by default).
    pub rng: Option<Arc<dyn Rng>>,
}

/// The four layers' static names.
const LAYER_NAMES: [&str; 4] = [
    "Schema & version",
    "Semantic & security guard",
    "Offline vector simulation",
    "Collision check",
];

/// `simulationSecretFor`: a stable, obviously-fake secret that satisfies the declared encoding.
#[must_use]
pub fn simulation_secret_for(key: &str, encoding: Option<&str>) -> String {
    let digest = sha256(format!("sim:{key}").as_bytes());
    match encoding {
        Some("HEX") => encode_output(&digest, OutputEncoding::HexLower),
        Some("BASE64") => encode_output(&digest, OutputEncoding::Base64),
        _ => {
            let value = format!("sim-{key}");
            let missing = 16usize.saturating_sub(value.encode_utf16().count());
            format!("{value}{}", "0".repeat(missing))
        }
    }
}

/// The secret resolver the offline executor uses.
pub struct SimulationSecretResolver {
    secrets: BTreeMap<String, String>,
}

impl SimulationSecretResolver {
    #[must_use]
    pub fn new(secrets: BTreeMap<String, String>) -> Self {
        Self { secrets }
    }
}

impl SecretResolver for SimulationSecretResolver {
    fn resolve_secret(&self, reference: &str) -> Result<Vec<u8>, String> {
        self.secrets
            .get(reference)
            .cloned()
            .map(String::into_bytes)
            .or_else(|| Some(simulation_secret_for(reference, None).into_bytes()))
            .ok_or_else(|| format!("The secret '{reference}' is not declared"))
    }
}

struct SimulationProfiles {
    by_id: BTreeMap<String, CryptoProfile>,
}

impl CryptoProfileResolver for SimulationProfiles {
    fn resolve(&self, id: &str) -> Option<CryptoProfile> {
        self.by_id.get(id).cloned()
    }
}

#[derive(Default)]
struct CaptureState {
    requests: Vec<CapturedRequest>,
}

/// The in-memory gateway: one fixed response body for every request, captured in order.
struct CaptureEgress {
    response_body: String,
    state: Mutex<CaptureState>,
}

#[async_trait]
impl EgressPort for CaptureEgress {
    async fn send(&self, request: EgressRequest) -> Result<EgressResponse, EgressError> {
        let body = match &request.body {
            None => String::new(),
            Some(EgressBody::Json(value)) => js_json_stringify(value),
            Some(EgressBody::Text(text)) => text.clone(),
            Some(EgressBody::Form(fields)) => url::form_urlencoded::Serializer::new(String::new())
                .extend_pairs(
                    fields
                        .iter()
                        .map(|(key, value)| (key.as_str(), value.as_str())),
                )
                .finish(),
            Some(EgressBody::Multipart(fields)) => fields
                .iter()
                .map(|(key, value)| format!("{key}={value}"))
                .collect::<Vec<_>>()
                .join("&"),
            Some(EgressBody::Bytes(bytes)) => String::from_utf8_lossy(bytes).into_owned(),
        };
        let mut headers = Map::new();
        for (key, value) in &request.headers {
            headers.insert(key.to_lowercase(), Value::String(value.clone()));
        }
        if let Ok(mut state) = self.state.lock() {
            state.requests.push(CapturedRequest {
                method: request.method.as_str().to_owned(),
                url: request.url.clone(),
                headers,
                body,
            });
        }
        let data = serde_json::from_str(&self.response_body)
            .unwrap_or_else(|_| Value::String(self.response_body.clone()));
        Ok(EgressResponse {
            status: 200,
            headers: BTreeMap::from([("content-type".to_owned(), "application/json".to_owned())]),
            raw_text: self.response_body.clone(),
            data,
            url: request.url,
        })
    }
}

/// `buildRepairPrompt`: the one-turn fix message the admin pastes into the external AI.
#[must_use]
pub fn build_repair_prompt(errors: &[SpecDiagnostic], vector_errors: &[SpecDiagnostic]) -> String {
    let all: Vec<&SpecDiagnostic> = errors.iter().chain(vector_errors.iter()).collect();
    if all.is_empty() {
        return String::new();
    }
    let mut lines = vec![
        "The integration-spec.json you produced failed the platform's verification.".to_owned(),
        "Fix ONLY the problems below and return the complete corrected integration-spec.json."
            .to_owned(),
        String::new(),
    ];
    for (index, error) in all.iter().enumerate() {
        let target = if error.path.is_empty() {
            "(root)"
        } else {
            error.path.as_str()
        };
        lines.push(format!(
            "{}. [{}] at {}\n   Problem: {}\n   Fix: {}",
            index + 1,
            error.code,
            target,
            error.message,
            error.ai_fix_hint
        ));
    }
    lines.push(String::new());
    lines.push(format!(
        "spec_version must stay \"{SPEC_VERSION}\". Do not invent new fields, auth methods, transform operations or parameter sources: the transcript lists the closed sets."
    ));
    lines.join("\n")
}

fn empty_layers(first_passed: bool) -> Vec<VerificationLayer> {
    LAYER_NAMES
        .iter()
        .enumerate()
        .map(|(index, name)| VerificationLayer {
            layer: u8::try_from(index + 1).unwrap_or(0),
            name: (*name).to_owned(),
            passed: first_passed && index == 0,
            error_count: 0,
            warning_count: 0,
        })
        .collect()
}

/// Runs the four verification layers and returns the report. Nothing is written to the database
/// and no gateway host is contacted.
pub async fn simulate_spec(input: &Value, options: &SimulateOptions<'_>) -> VerificationReport {
    // ---- Layer 1: schema & version ---------------------------------------
    let parsed = crate::schema::decode_integration_spec(input);
    let spec = match parsed {
        Ok(spec) => spec,
        Err(issues) => {
            let errors: Vec<SpecDiagnostic> = issues
                .into_iter()
                .map(|issue| SpecDiagnostic {
                    path: issue.path.clone(),
                    code: "SCHEMA_INVALID".to_owned(),
                    message: issue.message.clone(),
                    ai_fix_hint: issue.message_for_ai(),
                })
                .collect();
            return VerificationReport {
                valid: false,
                spec_version: None,
                layers: empty_layers(false),
                summary: VerificationSummary {
                    gateway_code: None,
                    rail_code: None,
                    collection_mode: None,
                    vector_count: 0,
                    passed_vectors: 0,
                    flow_phases: Vec::new(),
                    error_count: errors.len(),
                    warning_count: 0,
                },
                required_credentials: Vec::new(),
                vector_results: Vec::new(),
                errors: errors.clone(),
                warnings: Vec::new(),
                collision: None,
                ai_repair_prompt: Some(build_repair_prompt(&errors, &[])),
                normalized_spec: None,
            };
        }
    };

    // ---- Layer 2: semantics & security ------------------------------------
    let semantics = validate_spec_semantics(&spec);

    // ---- Layer 3: offline vectors -----------------------------------------
    let mut vector_results: Vec<VectorOutcome> = Vec::new();
    if semantics.valid {
        for vector in &spec.test_vectors {
            vector_results.push(simulate_vector(&spec, vector, options).await);
        }
    }
    let vector_errors: Vec<SpecDiagnostic> = vector_results
        .iter()
        .flat_map(|result| result.errors.iter().cloned())
        .collect();

    // ---- Layer 4: collision ------------------------------------------------
    let mut collision: Option<CollisionResult> = None;
    let mut collision_passed = true;
    let mut collision_error: Option<SpecDiagnostic> = None;
    if semantics.valid {
        if let Some(checker) = options.collision_checker {
            match checker.check(&spec).await {
                Ok(result) => collision = Some(result),
                Err(error) => {
                    // The route pre-checks the database before calling the simulator (a failure is
                    // a 500, like the TS throw). A direct library caller still must not see a fake
                    // Layer 4 pass when the checker fails.
                    collision_passed = false;
                    collision_error = Some(diagnostic(
                        "",
                        "COLLISION_CHECK_FAILED",
                        format!("The collision check could not run: {error}"),
                        "Retry the verification; if the database is unavailable the platform cannot prove the gateway and rail codes are free.",
                    ));
                }
            }
        }
    }

    let mut errors = semantics.errors.clone();
    errors.extend(vector_errors.iter().cloned());
    if let Some(error) = &collision_error {
        errors.push(error.clone());
    }
    let valid = semantics.valid && vector_errors.is_empty() && collision_passed;
    let passed_vectors = vector_results.iter().filter(|result| result.passed).count();
    let mut phases: Vec<String> = Vec::new();
    for flow in &spec.flows {
        if !phases.contains(&flow.phase) {
            phases.push(flow.phase.clone());
        }
    }

    VerificationReport {
        valid,
        spec_version: Some(spec.spec_version.clone()),
        layers: vec![
            VerificationLayer {
                layer: 1,
                name: LAYER_NAMES[0].to_owned(),
                passed: true,
                error_count: 0,
                warning_count: 0,
            },
            VerificationLayer {
                layer: 2,
                name: LAYER_NAMES[1].to_owned(),
                passed: semantics.valid,
                error_count: semantics.errors.len(),
                warning_count: semantics.warnings.len(),
            },
            VerificationLayer {
                layer: 3,
                name: LAYER_NAMES[2].to_owned(),
                passed: semantics.valid && vector_errors.is_empty(),
                error_count: vector_errors.len(),
                warning_count: 0,
            },
            VerificationLayer {
                layer: 4,
                name: LAYER_NAMES[3].to_owned(),
                passed: collision_passed,
                error_count: usize::from(collision_error.is_some()),
                warning_count: 0,
            },
        ],
        summary: VerificationSummary {
            gateway_code: Some(spec.gateway.code.clone()),
            rail_code: Some(spec.rail.code.clone()),
            collection_mode: Some(spec.rail.collection_mode.clone()),
            vector_count: spec.test_vectors.len(),
            passed_vectors,
            flow_phases: phases,
            error_count: errors.len(),
            warning_count: semantics.warnings.len(),
        },
        required_credentials: spec
            .required_credentials
            .iter()
            .map(|credential| RequiredCredentialSummary {
                key: credential.key.clone(),
                is_secret: credential.is_secret,
                encoding: credential.encoding.clone(),
                description: credential.description.clone(),
                credential_type: credential.credential_type.clone(),
            })
            .collect(),
        vector_results,
        errors,
        warnings: semantics.warnings,
        collision,
        ai_repair_prompt: (!valid).then(|| {
            let mut prompt_errors = vector_errors.clone();
            if let Some(error) = &collision_error {
                prompt_errors.push(error.clone());
            }
            build_repair_prompt(&semantics.errors, &prompt_errors)
        }),
        normalized_spec: Some(spec),
    }
}

async fn simulate_vector(
    spec: &IntegrationSpec,
    vector: &TestVectorSpec,
    options: &SimulateOptions<'_>,
) -> VectorOutcome {
    let mut errors: Vec<SpecDiagnostic> = Vec::new();
    let index = spec
        .test_vectors
        .iter()
        .position(|candidate| std::ptr::eq(candidate, vector))
        .unwrap_or(0);
    let mut base_urls: BTreeMap<String, String> = BTreeMap::new();
    for environment in &spec.environments {
        for (name, value) in &environment.base_urls {
            if let Some(url) = value.as_str() {
                base_urls.insert(name.clone(), url.to_owned());
            }
        }
    }

    let mut profile_ids: BTreeMap<String, String> = BTreeMap::new();
    let mut profiles: BTreeMap<String, CryptoProfile> = BTreeMap::new();

    for (profile_index, profile) in spec.crypto_profiles.iter().enumerate() {
        let id = format!("sim-profile-{profile_index}:{}", profile.name);
        profile_ids.insert(profile.name.clone(), id.clone());
        let config = to_crypto_profile(profile);
        profiles.insert(id, config);
    }

    let mut secrets: BTreeMap<String, String> = BTreeMap::new();
    for credential in &spec.required_credentials {
        let value = options
            .secrets
            .get(&credential.key)
            .cloned()
            .unwrap_or_else(|| {
                simulation_secret_for(&credential.key, credential.encoding.as_deref())
            });
        secrets.insert(credential.key.clone(), value);
    }

    let response_body = match &vector.response {
        Value::String(text) => text.clone(),
        value => serde_json::to_string(value).unwrap_or_default(),
    };
    let egress = Arc::new(CaptureEgress {
        response_body,
        state: Mutex::new(CaptureState::default()),
    });

    let clock: Arc<dyn Clock> = options
        .clock
        .clone()
        .unwrap_or_else(|| Arc::new(FixedClock::at(0)));
    let rng: Arc<dyn Rng> = options
        .rng
        .clone()
        .unwrap_or_else(|| Arc::new(CounterRng::new(1)));
    let compute: Arc<dyn ComputeRegistry> = options
        .compute_registry
        .clone()
        .unwrap_or_else(|| Arc::new(BuiltinComputeRegistry::new(clock.clone(), rng.clone())));

    let allowed_hosts: Vec<String> = spec
        .environments
        .iter()
        .flat_map(|environment| environment.allowed_hosts.clone())
        .collect();
    let literal_secrets: Vec<String> = secrets.values().cloned().collect();
    let executor = StepExecutor::new(egress.clone(), clock.clone(), rng.clone())
        .with_options(StepExecutorOptions {
            allowed_hosts: Some(allowed_hosts.clone()),
            allow_any_host: false,
            allow_insecure_http: false,
            fake_rails_hosts: Vec::new(),
            literal_secrets,
            pan_field_names: spec
                .rail_fields
                .iter()
                .filter(|field| field.sensitivity == "PAN")
                .map(|field| field.key.clone())
                .collect(),
            max_response_bytes: 2_097_152,
            max_json_depth: 64,
            default_timeout_ms: 15_000,
            egress_policy: None,
            resolver: None,
            sandbox_plane_pinned: false,
            provider_source: None,
            provider_environment: None,
        })
        .with_compute(compute)
        .with_crypto_profiles(Arc::new(SimulationProfiles { by_id: profiles }))
        .with_secrets(Arc::new(SimulationSecretResolver::new(secrets.clone())));

    // The vector's phase must have a flow.
    let Some(flow) = spec
        .flows
        .iter()
        .find(|candidate| candidate.phase == vector.phase)
    else {
        errors.push(diagnostic(
            format!("test_vectors[{index}]"),
            "VECTOR_PHASE_WITHOUT_FLOW",
            format!(
                "No {} flow exists for the vector '{}'.",
                vector.phase, vector.name
            ),
            format!("Add a flows entry with phase = \"{}\".", vector.phase),
        ));
        return VectorOutcome {
            name: vector.name.clone(),
            phase: vector.phase.clone(),
            passed: false,
            status: None,
            extractions: Map::new(),
            requests: Vec::new(),
            errors,
        };
    };

    // The attempt the flow sees (spread order: vector.request wins).
    let amount = vector
        .request
        .get("amount")
        .and_then(Value::as_str)
        .unwrap_or("100.0000")
        .to_owned();
    let currency = vector
        .request
        .get("currency")
        .and_then(Value::as_str)
        .unwrap_or("LYD")
        .to_owned();
    let mut attempt = Map::new();
    attempt.insert(
        "id".to_owned(),
        Value::String(format!("sim-attempt-{index}")),
    );
    attempt.insert(
        "reference".to_owned(),
        Value::String(format!("SIM-{}", index + 1)),
    );
    attempt.insert("totalChargedAmount".to_owned(), Value::String(amount));
    attempt.insert(
        "requestedAmount".to_owned(),
        attempt
            .get("totalChargedAmount")
            .cloned()
            .unwrap_or(Value::Null),
    );
    attempt.insert("currency".to_owned(), Value::String(currency));
    attempt.insert("env".to_owned(), Value::String("SANDBOX".to_owned()));
    for (key, value) in &vector.request {
        attempt.insert(key.clone(), value.clone());
    }

    let mut state: Map<String, Value> = vector.request.clone();
    let mut public_outputs: Map<String, Value> = Map::new();
    let mut derived: Map<String, Value> = Map::new();
    let mut previous_response: Option<Value> = None;
    let mut final_status = "SUCCEEDED".to_owned();

    let mut steps: Vec<&FlowStepSpec> = flow.steps.iter().collect();
    steps.sort_by_key(|step| step.order_index);

    // `pathParameters` is computed across every step before the loop, like TS.
    let mut path_parameters: BTreeMap<String, String> = BTreeMap::new();
    for step in &steps {
        for parameter in &step.parameters {
            if parameter.place == "PATH" {
                if let Some(selector) = &parameter.selector {
                    if let Some(value) = attempt
                        .get(selector)
                        .or_else(|| vector.request.get(selector))
                    {
                        path_parameters.insert(parameter.key.clone(), js_string(Some(value)));
                    }
                }
            }
        }
    }

    for step in &steps {
        let flow_step = to_flow_step(step, &base_urls, &profile_ids, &path_parameters);
        let mut context = StepContext {
            phase: pg_flow_engine::schema::FlowPhase::parse(&flow.phase),
            gateway_meta: {
                let mut meta = Map::new();
                meta.insert("code".to_owned(), Value::String(spec.gateway.code.clone()));
                meta.insert("name".to_owned(), Value::String(spec.gateway.name.clone()));
                meta
            },
            route_meta: Map::new(),
            credentials: secrets
                .iter()
                .map(|(key, value)| (key.clone(), Value::String(value.clone())))
                .collect(),
            attempt: attempt.clone(),
            customer_fields: vector.request.clone(),
            state: state.clone(),
            previous_response: previous_response.clone(),
            urls: base_urls
                .iter()
                .map(|(key, value)| (key.clone(), Value::String(value.clone())))
                .collect(),
            client_context: Map::new(),
            constants: Map::new(),
            template_values: vector.request.clone(),
            pan_field_names: spec
                .rail_fields
                .iter()
                .filter(|field| field.sensitivity == "PAN")
                .map(|field| field.key.clone())
                .collect(),
        };
        let result = match executor.execute(&flow_step, &mut context).await {
            Ok(result) => result,
            Err(error) => {
                errors.push(diagnostic(
                    format!("test_vectors[{index}]"),
                    "VECTOR_STEP_FAILED",
                    format!("The step '{}' failed: {}", step.id, error.message),
                    format!(
                        "Fix the step '{}' so it can build its request from the vector: {}.",
                        step.id, error.message
                    ),
                ));
                return VectorOutcome {
                    name: vector.name.clone(),
                    phase: vector.phase.clone(),
                    passed: false,
                    status: None,
                    extractions: state,
                    requests: captured(&egress),
                    errors,
                };
            }
        };
        for (key, value) in &result.output.state {
            state.insert(key.clone(), value.clone());
        }
        for (key, value) in &result.output.public {
            public_outputs.insert(key.clone(), value.clone());
        }
        // Record every value under the DECLARED output name, whatever its store.
        for declared in &flow_step.outputs {
            if let Some(value) = output_value(&result.output, declared) {
                derived.insert(declared.name.clone(), value);
            }
        }
        if let Some(value) = result.output.settled_amount.as_ref() {
            derived.insert(
                "settledAmount".to_owned(),
                Value::String(decimal_to_spec_string(value)),
            );
        }
        if let Some(value) = result.output.provider_fee.as_ref() {
            derived.insert(
                "providerFee".to_owned(),
                Value::String(decimal_to_spec_string(value)),
            );
        }
        if let Some(value) = &result.output.provider_reference {
            derived.insert("providerReference".to_owned(), Value::String(value.clone()));
        }
        if let Some(value) = &result.output.network_reference {
            derived.insert("networkReference".to_owned(), Value::String(value.clone()));
        }
        previous_response = result.response;
        let status = result.status.as_str().to_owned();
        if matches!(
            status.as_str(),
            "UNKNOWN" | "FAILED" | "VERIFYING" | "AWAITING_CUSTOMER"
        ) {
            final_status = status;
            break;
        }
    }
    // The engine's `initiate` phase always moves a non-failed/non-unknown attempt to
    // AWAITING_CUSTOMER after its INITIATE steps complete (even when a notification/redirect step
    // itself mapped a 2xx pending response to SUCCEEDED so that later render steps can run).
    if final_status == "SUCCEEDED" && flow.phase == "INITIATE" {
        final_status = "AWAITING_CUSTOMER".to_owned();
    }

    // ---- expectations ------------------------------------------------------
    if let Some(expected) = &vector.expect.status {
        if *expected != final_status {
            errors.push(diagnostic(
                format!("test_vectors[{index}].expect.status"),
                "VECTOR_STATUS_MISMATCH",
                format!("The flow reached {final_status} but the vector expects {expected}."),
                format!(
                    "The status_rules of the {} flow do not map the documented response to {expected}. Check the selector and the value of the status_rules.",
                    vector.phase
                ),
            ));
        }
    }
    for (key, expected) in vector.expect.extractions.iter().flatten() {
        let actual = if state.contains_key(key) {
            state.get(key).cloned()
        } else if public_outputs.contains_key(key) {
            public_outputs.get(key).cloned()
        } else {
            derived.get(key).cloned()
        };
        let equal = if expected.is_object() || expected.is_array() {
            js_json_stringify(&js_normalise_value(actual.as_ref().unwrap_or(&Value::Null)))
                == js_json_stringify(expected)
        } else {
            js_string(actual.as_ref()) == js_string(Some(expected))
        };
        if !equal {
            errors.push(diagnostic(
                format!("test_vectors[{index}].expect.extractions.{key}"),
                "VECTOR_EXTRACTION_MISMATCH",
                format!(
                    "The extraction '{key}' is {} but the vector expects {}.",
                    json_display(actual.as_ref()),
                    json_display(Some(expected))
                ),
                format!(
                    "The selector for '{key}' does not point at the documented field. Fix the step output selector (the documented response is {}).",
                    truncate_chars(&serde_json::to_string(&vector.response).unwrap_or_default(), 200)
                ),
            ));
        }
    }
    let requests = captured(&egress);
    if let Some(signature) = &vector.expect.signature {
        let found = match &signature.header {
            Some(header) => {
                let lower = header.to_lowercase();
                requests.iter().any(|request| {
                    request
                        .headers
                        .get(&lower)
                        .and_then(Value::as_str)
                        .is_some_and(|value| value == signature.expected)
                })
            }
            None => requests.iter().any(|request| {
                request
                    .headers
                    .values()
                    .filter_map(Value::as_str)
                    .any(|value| value == signature.expected)
                    || request.body.contains(&signature.expected)
            }),
        };
        if !found {
            let captured_text = serde_json::to_string(
                &requests
                    .iter()
                    .map(|request| {
                        serde_json::json!({ "headers": request.headers, "body": request.body })
                    })
                    .collect::<Vec<_>>(),
            )
            .unwrap_or_default();
            errors.push(diagnostic(
                format!("test_vectors[{index}].expect.signature"),
                "VECTOR_SIGNATURE_MISMATCH",
                format!("No outbound request carried the expected signature {}.", signature.expected),
                format!(
                    "The crypto profile recipe does not reproduce the provider's documented signature. Check the canonicalization_mode, the included_fields / excluded_fields and the output_encoding. The captured requests were: {}.",
                    truncate_chars(&captured_text, 600)
                ),
            ));
        }
    }
    if let Some(wire_amount) = &vector.expect.wire_amount {
        let found = requests.iter().any(|request| {
            request
                .headers
                .values()
                .filter_map(Value::as_str)
                .any(|value| value == wire_amount)
                || format!("{} {}", request.url, request.body).contains(wire_amount)
        });
        if !found {
            errors.push(diagnostic(
                format!("test_vectors[{index}].expect.wire_amount"),
                "VECTOR_WIRE_AMOUNT_MISMATCH",
                format!("No outbound request carried the expected wire amount {wire_amount}."),
                format!(
                    "The amount pipeline does not produce {wire_amount}. Check settings.amount_scale and the scale / round / format_decimal transforms on the amount parameter."
                ),
            ));
        }
    }

    let mut extractions = derived;
    for (key, value) in public_outputs {
        extractions.insert(key, value);
    }
    for (key, value) in state {
        extractions.insert(key, value);
    }
    VectorOutcome {
        name: vector.name.clone(),
        phase: vector.phase.clone(),
        passed: errors.is_empty(),
        status: Some(final_status),
        extractions,
        requests,
        errors,
    }
}

fn captured(egress: &Arc<CaptureEgress>) -> Vec<CapturedRequest> {
    egress
        .state
        .lock()
        .map(|state| state.requests.clone())
        .unwrap_or_default()
}

fn diagnostic(
    path: impl Into<String>,
    code: &'static str,
    message: impl Into<String>,
    hint: impl Into<String>,
) -> SpecDiagnostic {
    SpecDiagnostic {
        path: path.into(),
        code: code.to_owned(),
        message: message.into(),
        ai_fix_hint: hint.into(),
    }
}

fn to_crypto_profile(profile: &CryptoProfileSpec) -> CryptoProfile {
    profile_from_parts(
        &profile.algorithm,
        &profile.canonicalization_mode,
        profile.secret_key_ref.as_deref(),
        Some(&profile.secret_key_encoding),
        Some(&profile.output_encoding),
        &profile.included_fields,
        &profile.excluded_fields,
        profile.template_string.as_deref(),
    )
    .unwrap_or_else(|_| {
        profile_from_parts(
            "SHA256",
            "RAW_BODY",
            None,
            Some("UTF8"),
            Some("HEX_LOWER"),
            &[],
            &[],
            None,
        )
        .unwrap_or_else(|_| unreachable!("the SHA256/RAW_BODY recipe is always valid"))
    })
}

/// `resolveTemplate` of the simulator: `{{name}}`/`{name}` replaced by a path parameter or base URL.
fn resolve_template(
    template: &str,
    base_urls: &BTreeMap<String, String>,
    path_parameters: &BTreeMap<String, String>,
) -> String {
    let chars: Vec<char> = template.chars().collect();
    let mut out = String::new();
    let mut index = 0;
    while index < chars.len() {
        if chars[index] == '{' {
            let double = chars.get(index + 1) == Some(&'{');
            let mut cursor = if double { index + 2 } else { index + 1 };
            while matches!(chars.get(cursor), Some(character) if character.is_whitespace()) {
                cursor += 1;
            }
            let start = cursor;
            while matches!(chars.get(cursor), Some(character) if is_template_char(*character)) {
                cursor += 1;
            }
            let name: String = chars[start..cursor].iter().collect();
            let mut tail = cursor;
            while matches!(chars.get(tail), Some(character) if character.is_whitespace()) {
                tail += 1;
            }
            let closed = if double {
                chars.get(tail) == Some(&'}') && chars.get(tail + 1) == Some(&'}')
            } else {
                chars.get(tail) == Some(&'}')
            };
            if closed && !name.is_empty() {
                if let Some(value) = path_parameters.get(&name) {
                    out.push_str(&percent_encode(value));
                } else if let Some(base) = base_urls.get(&name) {
                    out.push_str(base);
                } else {
                    out.extend(chars[index..=tail + usize::from(double)].iter());
                }
                index = tail + if double { 2 } else { 1 };
                continue;
            }
        }
        out.push(chars[index]);
        index += 1;
    }
    out
}

fn is_template_char(character: char) -> bool {
    character.is_ascii_alphanumeric() || matches!(character, '_' | '.' | '-')
}

/// `encodeURIComponent`: keeps `A-Za-z0-9-_.!~*'()` and percent-encodes the rest.
fn percent_encode(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        let keep = byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
            );
        if keep {
            out.push(char::from(byte));
        } else {
            out.push('%');
            out.push_str(&format!("{byte:02X}"));
        }
    }
    out
}

#[allow(clippy::too_many_lines)]
fn to_flow_step(
    step: &FlowStepSpec,
    base_urls: &BTreeMap<String, String>,
    profile_ids: &BTreeMap<String, String>,
    path_parameters: &BTreeMap<String, String>,
) -> pg_flow_engine::schema::FlowStep {
    let step_type = StepType::parse(&step.step_type).unwrap_or(StepType::Http);
    let idempotency_mode = match step.idempotency_config.mode.as_str() {
        "HEADER" => IdempotencyMode::Header,
        "BODY_FIELD" => IdempotencyMode::BodyField,
        _ => IdempotencyMode::None,
    };
    pg_flow_engine::schema::FlowStep {
        id: step.id.clone(),
        step_type,
        order_index: u32::try_from(step.order_index.max(0)).unwrap_or(0),
        method: step
            .method
            .as_deref()
            .and_then(pg_flow_engine::schema::HttpMethod::parse),
        url_template: step
            .url_template
            .as_deref()
            .map(|template| resolve_template(template, base_urls, path_parameters)),
        content_type: step.content_type.clone(),
        xml_template: step.xml_template.clone(),
        timeout_ms: step.timeout_ms.and_then(|value| u64::try_from(value).ok()),
        side_effect: pg_flow_engine::schema::SideEffect::parse(&step.side_effect)
            .unwrap_or(pg_flow_engine::schema::SideEffect::ReadOnly),
        retry_policy: pg_flow_engine::schema::RetryPolicy::parse(&step.retry_policy)
            .unwrap_or(pg_flow_engine::schema::RetryPolicy::Safe),
        point_of_no_return: step.point_of_no_return,
        idempotency_config: IdempotencyConfig {
            mode: idempotency_mode,
            key_name: step.idempotency_config.key_name.clone(),
            source_template: step.idempotency_config.source_template.clone(),
        },
        parameters: step
            .parameters
            .iter()
            .map(|parameter| StepParameter {
                place: pg_flow_engine::schema::ParameterPlace::parse(&parameter.place)
                    .unwrap_or(pg_flow_engine::schema::ParameterPlace::Body),
                key: parameter.key.clone(),
                source: pg_flow_engine::schema::ParameterSource::parse(&parameter.source)
                    .unwrap_or(pg_flow_engine::schema::ParameterSource::Attempt),
                selector: parameter.selector.clone(),
                constant_value: parameter.constant_value.clone(),
                crypto_profile_id: parameter
                    .crypto_profile
                    .as_ref()
                    .and_then(|name| profile_ids.get(name).cloned()),
                transforms: pipes(&parameter.transforms),
            })
            .collect(),
        outputs: step
            .outputs
            .iter()
            .map(|output| StepOutput {
                name: output.name.clone(),
                selector: output.selector.clone(),
                transforms: pipes(&output.transforms),
                store_as: pg_flow_engine::schema::OutputStore::parse(&output.store_as)
                    .unwrap_or(pg_flow_engine::schema::OutputStore::State),
                required: output.required,
            })
            .collect(),
        success_check: Vec::new(),
        status_rules: step
            .status_rules
            .iter()
            .map(|rule| StatusRule {
                selector: rule.selector.clone(),
                op: pg_flow_engine::schema::AssertionOp::parse(&rule.op)
                    .unwrap_or(pg_flow_engine::schema::AssertionOp::Equals),
                value: rule.value.clone(),
                canonical_status: pg_flow_engine::schema::CanonicalStepStatus::parse(
                    &rule.canonical_status,
                )
                .unwrap_or(pg_flow_engine::schema::CanonicalStepStatus::Failed),
                canonical_substatus: rule.canonical_substatus.clone(),
                canonical_error: rule.canonical_error.clone(),
            })
            .collect(),
        compute: step.compute.as_ref().map(|compute| ComputeStep {
            name: compute.name.clone(),
            input: None,
            transforms: pipes(&compute.transforms),
        }),
        render: step.render.as_ref().map(|render| RenderStep {
            action: pg_flow_engine::schema::ClientAction::parse(&render.action)
                .unwrap_or(pg_flow_engine::schema::ClientAction::ShowOtpForm),
            values: render.values.clone().unwrap_or_default(),
            transforms: Vec::new(),
        }),
        wait: step.wait.as_ref().map(|wait| WaitStep {
            duration_ms: wait.duration_ms.and_then(|value| u64::try_from(value).ok()),
            event: None,
            timeout_ms: wait.timeout_ms.and_then(|value| u64::try_from(value).ok()),
        }),
        assertions: step
            .assertions
            .as_ref()
            .map(|assertions| {
                assertions
                    .iter()
                    .map(|assertion| Assertion {
                        selector: assertion.selector.clone(),
                        op: pg_flow_engine::schema::AssertionOp::parse(&assertion.op)
                            .unwrap_or(pg_flow_engine::schema::AssertionOp::Equals),
                        value: assertion.value.clone(),
                    })
                    .collect()
            })
            .unwrap_or_default(),
        branch: step.branch.as_ref().map(|branch| BranchStep {
            selector: branch.selector.clone(),
            op: pg_flow_engine::schema::AssertionOp::parse(&branch.op)
                .unwrap_or(pg_flow_engine::schema::AssertionOp::Equals),
            value: branch.value.clone(),
            then_step_id: branch.then_step_id.clone(),
            else_step_id: branch.else_step_id.clone(),
        }),
        max_attempts: None,
        retry_delay_ms: None,
    }
}

fn pipes(transforms: &Option<Vec<crate::schema::TransformPipeSpec>>) -> Vec<TransformPipe> {
    transforms
        .clone()
        .unwrap_or_default()
        .into_iter()
        .map(|pipe| TransformPipe {
            op: pipe.op,
            args: pipe.args.unwrap_or_default(),
        })
        .collect()
}

fn output_value(output: &StepOutputs, declared: &StepOutput) -> Option<Value> {
    match declared.store_as {
        pg_flow_engine::schema::OutputStore::State => output.state.get(&declared.name).cloned(),
        pg_flow_engine::schema::OutputStore::Public => output.public.get(&declared.name).cloned(),
        pg_flow_engine::schema::OutputStore::SettledAmount => output
            .settled_amount
            .as_ref()
            .map(|value| Value::String(decimal_to_spec_string(value))),
        pg_flow_engine::schema::OutputStore::ProviderFee => output
            .provider_fee
            .as_ref()
            .map(|value| Value::String(decimal_to_spec_string(value))),
        pg_flow_engine::schema::OutputStore::ProviderRef => {
            output.provider_reference.clone().map(Value::String)
        }
        pg_flow_engine::schema::OutputStore::NetworkRef => {
            output.network_reference.clone().map(Value::String)
        }
    }
}

/// The TS monetary outputs are decimal strings produced by the transform pipeline (e.g.
/// `"100.0000"`); the Rust pipeline keeps [`rust_decimal::Decimal`].
fn decimal_to_spec_string(value: &rust_decimal::Decimal) -> String {
    value.to_string()
}

/// `String(value)` of JavaScript, for the extraction equality check.
#[must_use]
pub fn js_string(value: Option<&Value>) -> String {
    match value {
        None => "undefined".to_owned(),
        Some(Value::Null) => "null".to_owned(),
        Some(Value::Bool(flag)) => flag.to_string(),
        Some(Value::Number(number)) => js_number_string(number),
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| match item {
                Value::Null => String::new(),
                other => js_string(Some(other)),
            })
            .collect::<Vec<_>>()
            .join(","),
        Some(Value::Object(_)) => "[object Object]".to_owned(),
    }
}

fn js_number_string(number: &Number) -> String {
    if let Some(int) = number.as_i64() {
        return int.to_string();
    }
    if let Some(float) = number.as_f64() {
        if float.fract() == 0.0 && float.abs() < 9_007_199_254_740_992.0 {
            return format!("{}", float as i64);
        }
        return format!("{float}");
    }
    number.to_string()
}

fn json_display(value: Option<&Value>) -> String {
    match value {
        None => "undefined".to_owned(),
        Some(value) => serde_json::to_string(value).unwrap_or_else(|_| "null".to_owned()),
    }
}

fn truncate_chars(value: &str, limit: usize) -> String {
    value.chars().take(limit).collect()
}
