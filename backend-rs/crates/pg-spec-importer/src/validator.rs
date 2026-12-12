//! Layer 2 of the verification pipeline: the cross-field rules a JSON Schema cannot express.
//!
//! Port of `core-back/engine/specImporter/specValidator.ts` (595 lines). Everything is checked
//! offline against the spec: no network, no database. The diagnostic order, codes, messages and
//! `ai_fix_hint` text are the contract the external AI repairs against.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::net::IpAddr;
use std::sync::Arc;

use serde::Serialize;

use pg_flow_engine::clock::{CounterRng, FixedClock};
use pg_flow_engine::transform::{validate_transform_usage, TransformPipeline, TransformUsage};

use crate::schema::{FlowSpec, IntegrationSpec, StepOutputSpec, StepParameterSpec};

/// One diagnostic of the verification pipeline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpecDiagnostic {
    /// The JSON path of the offending value, e.g. `flows[0].steps[1].url_template`.
    pub path: String,
    /// A stable, machine-readable code (the AI repairs against it).
    pub code: String,
    pub message: String,
    pub ai_fix_hint: String,
}

/// `SpecSemanticResult`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct SpecSemanticResult {
    pub valid: bool,
    pub errors: Vec<SpecDiagnostic>,
    pub warnings: Vec<SpecDiagnostic>,
}

const MONETARY_STORES: [&str; 2] = ["SETTLED_AMOUNT", "PROVIDER_FEE"];

/// `\{\{?\s*([A-Za-z0-9_.-]+)\s*\}?\}`: the `{{path}}` / `{path}` placeholder scanner.
#[must_use]
pub fn url_placeholders(template: &str) -> Vec<String> {
    let chars: Vec<char> = template.chars().collect();
    let mut names: Vec<String> = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        if chars[index] == '{' {
            let double = chars.get(index + 1) == Some(&'{');
            let mut cursor = if double { index + 2 } else { index + 1 };
            // Optional whitespace after the brace.
            while matches!(chars.get(cursor), Some(character) if character.is_whitespace()) {
                cursor += 1;
            }
            let start = cursor;
            while matches!(chars.get(cursor), Some(character) if is_placeholder_char(*character)) {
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
                if !names.contains(&name) {
                    names.push(name);
                }
                index = tail + if double { 2 } else { 1 };
                continue;
            }
        }
        index += 1;
    }
    names
}

fn is_placeholder_char(character: char) -> bool {
    character.is_ascii_alphanumeric() || matches!(character, '_' | '.' | '-')
}

/// `isPrivateHost` of `specValidator.ts`.
#[must_use]
pub fn is_private_host(host: &str) -> bool {
    let normalized = host
        .trim()
        .to_lowercase()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_owned();
    if normalized.is_empty() {
        return true;
    }
    if normalized == "localhost"
        || normalized.ends_with(".local")
        || normalized.ends_with(".internal")
    {
        return true;
    }
    if let Ok(address) = normalized.parse::<IpAddr>() {
        return !pg_egress::is_public_ip(address);
    }
    false
}

/// The host of an absolute URL, lowercased (`new URL(value).hostname.toLowerCase()`).
fn url_host(value: &str) -> Option<String> {
    url::Url::parse(value)
        .ok()
        .and_then(|parsed| parsed.host_str().map(str::to_lowercase))
}

struct Diagnostics {
    errors: Vec<SpecDiagnostic>,
    warnings: Vec<SpecDiagnostic>,
}

impl Diagnostics {
    fn new() -> Self {
        Self {
            errors: Vec::new(),
            warnings: Vec::new(),
        }
    }

    fn fail(
        &mut self,
        path: impl Into<String>,
        code: &'static str,
        message: impl Into<String>,
        hint: impl Into<String>,
    ) {
        self.errors.push(SpecDiagnostic {
            path: path.into(),
            code: code.to_owned(),
            message: message.into(),
            ai_fix_hint: hint.into(),
        });
    }

    fn warn(
        &mut self,
        path: impl Into<String>,
        code: &'static str,
        message: impl Into<String>,
        hint: impl Into<String>,
    ) {
        self.warnings.push(SpecDiagnostic {
            path: path.into(),
            code: code.to_owned(),
            message: message.into(),
            ai_fix_hint: hint.into(),
        });
    }
}

fn join_or_none(values: &[String]) -> String {
    if values.is_empty() {
        "(none declared)".to_owned()
    } else {
        values.join(", ")
    }
}

fn contains(values: &[String], needle: &str) -> bool {
    values.iter().any(|value| value == needle)
}

fn push_unique(values: &mut Vec<String>, value: impl Into<String>) {
    let value = value.into();
    if !values.contains(&value) {
        values.push(value);
    }
}

/// Layer 2: every cross-field rule of the TS validator, in the same order.
#[must_use]
pub fn validate_spec_semantics(spec: &IntegrationSpec) -> SpecSemanticResult {
    let mut diagnostics = Diagnostics::new();

    // ---- identity / environment -------------------------------------------
    let environment_names: Vec<&str> = spec
        .environments
        .iter()
        .map(|entry| entry.env.as_str())
        .collect();
    if !environment_names.contains(&"LIVE") {
        diagnostics.warn(
            "environments",
            "MISSING_LIVE_ENVIRONMENT",
            "No LIVE environment is declared.",
            "Add an environments entry with env = \"LIVE\", its https base_urls and allowed_hosts.",
        );
    }
    for (index, environment) in spec.environments.iter().enumerate() {
        let path = format!("environments[{index}]");
        if environment.base_urls.is_empty() {
            diagnostics.fail(
                format!("{path}.base_urls"),
                "EMPTY_BASE_URLS",
                "The environment declares no base URL.",
                "Add at least one named base URL, e.g. { \"api\": \"https://sandbox.provider.ly\" }.",
            );
        }
        if environment.allowed_hosts.is_empty() {
            diagnostics.fail(
                format!("{path}.allowed_hosts"),
                "EMPTY_ALLOWED_HOSTS",
                "The environment declares no allowed host, so no outbound host can be pinned.",
                "Add every host used by base_urls to allowed_hosts (the engine refuses an unpinned host).",
            );
        }
        let allowed: BTreeSet<String> = environment
            .allowed_hosts
            .iter()
            .map(|host| host.to_lowercase())
            .collect();
        for (name, value) in &environment.base_urls {
            let Some(url) = value.as_str() else {
                continue;
            };
            let Some(host) = url_host(url) else {
                continue;
            };
            if !allowed.contains(&host) {
                diagnostics.fail(
                    format!("{path}.base_urls.{name}"),
                    "HOST_NOT_ALLOWED",
                    format!("The host '{host}' of base_urls.{name} is not in allowed_hosts."),
                    format!(
                        "Add \"{host}\" to allowed_hosts, or change base_urls.{name} to a host you list there."
                    ),
                );
            }
            if is_private_host(&host) {
                diagnostics.fail(
                    format!("{path}.base_urls.{name}"),
                    "PRIVATE_HOST_BLOCKED",
                    format!("The host '{host}' is private, loopback or internal and is blocked by the SSRF guard."),
                    "Use the provider's public https host; private, loopback and .internal hosts are never allowed.",
                );
            }
        }
        for (host_index, host) in environment.allowed_hosts.iter().enumerate() {
            if is_private_host(host) {
                diagnostics.fail(
                    format!("{path}.allowed_hosts[{host_index}]"),
                    "PRIVATE_HOST_BLOCKED",
                    format!("The allowed host '{host}' is private, loopback or internal."),
                    "Remove it and list only the provider's public https hosts.",
                );
            }
        }
    }

    // ---- auth covers every environment -------------------------------------
    for environment in &spec.environments {
        if !spec.auth.iter().any(|entry| entry.env == environment.env) {
            diagnostics.fail(
                "auth",
                "MISSING_AUTH_FOR_ENVIRONMENT",
                format!(
                    "No auth entry is declared for the {} environment.",
                    environment.env
                ),
                format!("Add an auth entry with env = \"{}\".", environment.env),
            );
        }
    }
    for (index, auth) in spec.auth.iter().enumerate() {
        let path = format!("auth[{index}]");
        if auth.method == "TOKEN_ENDPOINT" && auth.token_endpoint.is_none() {
            diagnostics.fail(
                format!("{path}.token_endpoint"),
                "TOKEN_ENDPOINT_MISSING",
                "The TOKEN_ENDPOINT auth method needs a token_endpoint.",
                "Add token_endpoint as an absolute https:// URL.",
            );
        }
        if auth.method == "TOKEN_ENDPOINT" {
            if let Some(endpoint) = &auth.token_endpoint {
                if let Some(host) = url_host(endpoint) {
                    if is_private_host(&host) {
                        diagnostics.fail(
                            format!("{path}.token_endpoint"),
                            "PRIVATE_HOST_BLOCKED",
                            format!("The token endpoint host '{host}' is private or loopback."),
                            "Use the provider's public https token endpoint.",
                        );
                    }
                }
            }
        }
        if auth.method == "REQUEST_SIGNATURE" && auth.signature_header.is_none() {
            diagnostics.warn(
                format!("{path}.signature_header"),
                "SIGNATURE_HEADER_MISSING",
                "REQUEST_SIGNATURE usually declares the header that carries the signature.",
                "Add signature_header (e.g. \"X-Signature\") and timestamp_header (e.g. \"X-Timestamp\").",
            );
        }
    }

    // ---- required credentials -----------------------------------------------
    let mut credential_keys: BTreeSet<String> = BTreeSet::new();
    for (index, credential) in spec.required_credentials.iter().enumerate() {
        if credential_keys.contains(&credential.key) {
            diagnostics.fail(
                format!("required_credentials[{index}].key"),
                "DUPLICATE_CREDENTIAL_KEY",
                format!("The credential key '{}' is declared twice.", credential.key),
                "Give every credential a unique key.",
            );
        }
        credential_keys.insert(credential.key.clone());
        if credential.is_secret
            && credential
                .encoding
                .as_deref()
                .is_some_and(|encoding| encoding != "UTF8")
            && credential.description.is_none()
        {
            diagnostics.warn(
                format!("required_credentials[{index}].description"),
                "CREDENTIAL_DESCRIPTION_MISSING",
                format!(
                    "The secret '{}' declares a {} encoding but no description.",
                    credential.key,
                    credential.encoding.as_deref().unwrap_or_default()
                ),
                "Add a short description so the admin knows which real value to paste.",
            );
        }
    }

    // ---- crypto profiles -----------------------------------------------------
    let mut profile_names: Vec<String> = Vec::new();
    for (index, profile) in spec.crypto_profiles.iter().enumerate() {
        let path = format!("crypto_profiles[{index}]");
        if contains(&profile_names, &profile.name) {
            diagnostics.fail(
                format!("{path}.name"),
                "DUPLICATE_CRYPTO_PROFILE",
                format!("The crypto profile '{}' is declared twice.", profile.name),
                "Give every crypto profile a unique name.",
            );
        }
        push_unique(&mut profile_names, profile.name.clone());
        if let Some(reference) = &profile.secret_key_ref {
            if !credential_keys.contains(reference) {
                diagnostics.warn(
                    format!("{path}.secret_key_ref"),
                    "SECRET_REF_NOT_DECLARED",
                    format!("The secret '{reference}' is not declared in required_credentials."),
                    format!(
                        "Add {{ \"key\": \"{reference}\", \"is_secret\": true }} to required_credentials so the portal renders an input for it."
                    ),
                );
            }
        }
        if profile.canonicalization_mode == "TEMPLATE_STRING" && profile.template_string.is_none() {
            diagnostics.fail(
                format!("{path}.template_string"),
                "TEMPLATE_STRING_MISSING",
                "The TEMPLATE_STRING canonicalization mode needs a template_string.",
                "Add template_string, e.g. \"{{MerchantId}}|{{Amount}}|{{TrxDateTime}}\".",
            );
        }
        if profile.algorithm == "RSA_SHA256" && profile.secret_key_encoding == "HEX" {
            diagnostics.warn(
                format!("{path}.secret_key_encoding"),
                "RSA_KEY_ENCODING",
                "An RSA key is usually PEM, not HEX.",
                "Set secret_key_encoding to \"UTF8\" (PEM) for RSA_SHA256.",
            );
        }
    }

    // ---- flows ---------------------------------------------------------------
    let pipeline =
        TransformPipeline::new(Arc::new(FixedClock::at(0)), Arc::new(CounterRng::new(1)));
    let mut step_ids: BTreeSet<String> = BTreeSet::new();
    for (flow_index, flow) in spec.flows.iter().enumerate() {
        validate_flow(
            spec,
            flow,
            flow_index,
            &mut diagnostics,
            &pipeline,
            &mut step_ids,
            &profile_names,
        );
    }

    if !spec.flows.iter().any(|flow| flow.phase == "INITIATE") {
        diagnostics.fail(
            "flows",
            "REQUIRED_PHASE_MISSING",
            "The INITIATE flow is required for every rail.",
            "Add a flows entry with phase = \"INITIATE\" and at least one step.",
        );
    }
    if matches!(spec.rail.collection_mode.as_str(), "OTP_PULL" | "HYBRID")
        && !spec.flows.iter().any(|flow| flow.phase == "SUBMIT")
    {
        diagnostics.fail(
            "flows",
            "SUBMIT_PHASE_MISSING",
            format!(
                "The {} collection mode needs a SUBMIT flow.",
                spec.rail.collection_mode
            ),
            "Add a flows entry with phase = \"SUBMIT\" that confirms the OTP / payment.",
        );
    }

    // ---- confirmation channels ----------------------------------------------
    let mut path_tokens: BTreeSet<String> = BTreeSet::new();
    for (index, channel) in spec.confirmation_channels.iter().enumerate() {
        let path = format!("confirmation_channels[{index}]");
        if path_tokens.contains(&channel.path_token) {
            diagnostics.fail(
                format!("{path}.path_token"),
                "DUPLICATE_PATH_TOKEN",
                format!("The path token '{}' is used twice.", channel.path_token),
                "Every inbound channel needs a unique path_token.",
            );
        }
        path_tokens.insert(channel.path_token.clone());
        if let Some(profile) = &channel.crypto_profile {
            if !contains(&profile_names, profile) {
                diagnostics.fail(
                    format!("{path}.crypto_profile"),
                    "UNKNOWN_CRYPTO_PROFILE",
                    format!("The crypto profile '{profile}' does not exist."),
                    format!("Use one of: {}.", join_or_none(&profile_names)),
                );
            }
        }
        if matches!(channel.verify_method.as_str(), "SHARED_TOKEN" | "IP_ONLY")
            && !channel.must_inquire
        {
            diagnostics.fail(
                format!("{path}.must_inquire"),
                "WEAK_VERIFICATION_REQUIRES_INQUIRY",
                "A SHARED_TOKEN or IP_ONLY channel must confirm through an inquiry (must_inquire = true).",
                "Set must_inquire to true so the platform asks the gateway instead of trusting the callback.",
            );
        }
        if channel.verify_method == "IP_ONLY" && channel.ip_allowlist.is_empty() {
            diagnostics.fail(
                format!("{path}.ip_allowlist"),
                "IP_ALLOWLIST_MISSING",
                "An IP_ONLY channel declares no ip_allowlist.",
                "Add the gateway's published callback CIDRs.",
            );
        }
    }

    // ---- test vectors --------------------------------------------------------
    if spec.test_vectors.is_empty() {
        diagnostics.fail(
            "test_vectors",
            "TEST_VECTORS_MISSING",
            "No test vector is supplied, so the spec cannot be proven offline.",
            "Add at least one test vector with a request, the gateway response from the docs, and the expected status / extractions.",
        );
    }
    for (index, vector) in spec.test_vectors.iter().enumerate() {
        let path = format!("test_vectors[{index}]");
        if !spec.flows.iter().any(|flow| flow.phase == vector.phase) {
            diagnostics.fail(
                format!("{path}.phase"),
                "VECTOR_PHASE_WITHOUT_FLOW",
                format!(
                    "The vector targets the {} phase but no {} flow exists.",
                    vector.phase, vector.phase
                ),
                format!(
                    "Use a phase that has a flow, or add the {} flow.",
                    vector.phase
                ),
            );
        }
        let has_expectation = vector.expect.status.is_some()
            || vector.expect.extractions.is_some()
            || vector.expect.signature.is_some()
            || vector.expect.wire_amount.is_some();
        if !has_expectation {
            diagnostics.fail(
                format!("{path}.expect"),
                "VECTOR_EXPECTATION_MISSING",
                "The vector expects nothing, so it proves nothing.",
                "Add expect.status and/or expect.extractions (and expect.signature for a signed request).",
            );
        }
        if let Some(signature) = &vector.expect.signature {
            if let Some(profile) = &signature.profile {
                if !contains(&profile_names, profile) {
                    diagnostics.fail(
                        format!("{path}.expect.signature.profile"),
                        "UNKNOWN_CRYPTO_PROFILE",
                        format!("The signature profile '{profile}' does not exist."),
                        format!("Use one of: {}.", join_or_none(&profile_names)),
                    );
                }
            }
        }
    }

    SpecSemanticResult {
        valid: diagnostics.errors.is_empty(),
        errors: diagnostics.errors,
        warnings: diagnostics.warnings,
    }
}

#[allow(clippy::too_many_arguments)]
fn validate_flow(
    spec: &IntegrationSpec,
    flow: &FlowSpec,
    flow_index: usize,
    diagnostics: &mut Diagnostics,
    pipeline: &TransformPipeline,
    step_ids: &mut BTreeSet<String>,
    profile_names: &[String],
) {
    let flow_path = format!("flows[{flow_index}]");
    if let Some(sub_mode) = &flow.sub_mode {
        if let Some(sub_modes) = &spec.rail.sub_modes {
            if !sub_modes.iter().any(|candidate| candidate == sub_mode) {
                diagnostics.fail(
                    format!("{flow_path}.sub_mode"),
                    "UNKNOWN_SUB_MODE",
                    format!("The sub_mode '{sub_mode}' is not listed in rail.sub_modes."),
                    format!(
                        "Use one of: {}, or add '{sub_mode}' to rail.sub_modes.",
                        sub_modes.join(", ")
                    ),
                );
            }
        }
    }

    let steps = &flow.steps;
    let mut indices: Vec<usize> = (0..steps.len()).collect();
    indices.sort_by_key(|index| steps[*index].order_index);
    // Stable sort like `Array.prototype.sort` on `order_index`.
    let mut saw_money = false;
    for (position, index) in indices.into_iter().enumerate() {
        let step = &steps[index];
        let path = format!("{flow_path}.steps[{position}]");
        let step_key = format!("{}:{}", flow.phase, step.id);
        if step_ids.contains(&step_key) {
            diagnostics.fail(
                format!("{path}.id"),
                "DUPLICATE_STEP_ID",
                format!(
                    "The step id '{}' is used twice in the {} phase.",
                    step.id, flow.phase
                ),
                "Give every step of a phase a unique id.",
            );
        }
        step_ids.insert(step_key);

        // The runtime projection of `PrismaFlowProvider` carries HTTP, COMPUTE and RENDER only.
        if !matches!(step.step_type.as_str(), "HTTP" | "COMPUTE" | "RENDER") {
            diagnostics.fail(
                format!("{path}.type"),
                "STEP_TYPE_NOT_IMPORTABLE",
                format!("The {} step type cannot be imported from a spec yet.", step.step_type),
                "Use an HTTP step (with an `assertions` list for ASSERT-like checks), a COMPUTE step, or a RENDER step. Add a WAIT / ASSERT / BRANCH step afterwards in the wizard's flow editor.",
            );
        }
        if step.step_type == "COMPUTE"
            && step.compute.as_ref().is_some_and(|compute| {
                compute
                    .transforms
                    .as_ref()
                    .is_some_and(|values| !values.is_empty())
            })
        {
            diagnostics.warn(
                format!("{path}.compute.transforms"),
                "COMPUTE_TRANSFORMS_NOT_PROJECTED",
                "A COMPUTE step's transforms are not projected onto the stored flow yet.",
                "Put the transforms on the step outputs instead, or add the COMPUTE transforms in the wizard afterwards.",
            );
        }
        if step.step_type == "RENDER"
            && step.render.as_ref().is_some_and(|render| {
                render
                    .values
                    .as_ref()
                    .is_some_and(|values| !values.is_empty())
            })
        {
            diagnostics.warn(
                format!("{path}.render.values"),
                "RENDER_VALUES_NOT_PROJECTED",
                "A RENDER step's custom values are not projected onto the stored flow yet.",
                "The render action is stored; set its values in the wizard afterwards if the defaults are not enough.",
            );
        }

        for parameter in &step.parameters {
            validate_parameter(spec, parameter, position, &path, diagnostics, profile_names);
        }

        if flow.phase == "VERIFY" && step.side_effect == "MOVES_MONEY" {
            diagnostics.fail(
                format!("{path}.side_effect"),
                "VERIFY_MONEY_STEP_FORBIDDEN",
                "The VERIFY flow is used by inquiry and must not move money.",
                "Move the money-moving step to SUBMIT (or CONFIRM) and keep VERIFY read-only.",
            );
        }

        if step.side_effect == "MOVES_MONEY" {
            saw_money = true;
            let idempotent =
                step.idempotency_config.mode != "NONE" && spec.settings.supports_idempotency_key;
            if step.retry_policy != "NEVER" && !idempotent {
                diagnostics.fail(
                    format!("{path}.retry_policy"),
                    "MOVES_MONEY_RETRY_NOT_NEVER",
                    "A MOVES_MONEY step must use retry_policy = \"NEVER\" unless the gateway proves an idempotency key.",
                    "Set retry_policy to \"NEVER\". If the gateway supports an idempotency key, set idempotency_config.mode to \"HEADER\" and settings.supports_idempotency_key to true.",
                );
            }
            if !step.point_of_no_return {
                diagnostics.warn(
                    format!("{path}.point_of_no_return"),
                    "MOVES_MONEY_PONR_MISSING",
                    "A MOVES_MONEY step usually declares point_of_no_return = true.",
                    "Set point_of_no_return to true so a timeout is treated as UNKNOWN and never retried.",
                );
            }
        }

        if step.step_type == "HTTP" {
            match &step.url_template {
                None => diagnostics.fail(
                    format!("{path}.url_template"),
                    "URL_TEMPLATE_MISSING",
                    "An HTTP step needs a url_template.",
                    "Add url_template, e.g. \"{api}/verify\" (the {api} placeholder is resolved from environments.base_urls).",
                ),
                Some(template) => {
                    let mut base_url_names: Vec<String> = Vec::new();
                    for environment in &spec.environments {
                        for name in environment.base_urls.keys() {
                            push_unique(&mut base_url_names, name.clone());
                        }
                    }
                    let mut path_parameters: Vec<String> = Vec::new();
                    for parameter in &step.parameters {
                        if parameter.place == "PATH" {
                            push_unique(&mut path_parameters, parameter.key.clone());
                        }
                    }
                    for placeholder in url_placeholders(template) {
                        if !contains(&base_url_names, &placeholder)
                            && !contains(&path_parameters, &placeholder)
                        {
                            diagnostics.fail(
                                format!("{path}.url_template"),
                                "UNKNOWN_URL_PLACEHOLDER",
                                format!(
                                    "The placeholder {{{placeholder}}} is neither a base URL name nor a PATH parameter."
                                ),
                                format!(
                                    "Use one of the base URL names ({}) or declare a PATH parameter with key \"{placeholder}\".",
                                    join_or_none(&base_url_names)
                                ),
                            );
                        }
                    }
                    let lower = template.to_ascii_lowercase();
                    if lower.starts_with("http://") || lower.starts_with("https://") {
                        match url::Url::parse(template) {
                            Ok(parsed) => {
                                if parsed.scheme() != "https" {
                                    diagnostics.fail(
                                        format!("{path}.url_template"),
                                        "INSECURE_URL_BLOCKED",
                                        "Only https:// URLs are allowed.",
                                        "Change the URL to https://.",
                                    );
                                }
                                if let Some(host) = parsed.host_str() {
                                    if is_private_host(host) {
                                        diagnostics.fail(
                                            format!("{path}.url_template"),
                                            "PRIVATE_HOST_BLOCKED",
                                            format!("The host '{host}' is private or loopback."),
                                            "Use the provider's public https host.",
                                        );
                                    }
                                }
                            }
                            Err(_) => diagnostics.fail(
                                format!("{path}.url_template"),
                                "INVALID_URL",
                                "The url_template is not a valid URL.",
                                "Use a base-URL placeholder (e.g. {api}/path) instead of a hand-written URL.",
                            ),
                        }
                    }
                }
            }
        }

        if step.step_type == "COMPUTE"
            && step
                .compute
                .as_ref()
                .is_none_or(|compute| compute.name.is_empty())
        {
            diagnostics.fail(
                format!("{path}.compute.name"),
                "COMPUTE_NAME_MISSING",
                "A COMPUTE step needs a registered compute operation name.",
                "Set compute.name to one of the engine's registered compute operations.",
            );
        }
        if step.step_type == "RENDER"
            && step
                .render
                .as_ref()
                .is_none_or(|render| render.action.is_empty())
        {
            diagnostics.fail(
                format!("{path}.render.action"),
                "RENDER_ACTION_MISSING",
                "A RENDER step needs a render action.",
                "Set render.action to one of the five ClientAction kinds.",
            );
        }

        // Transforms: the closed library with the monetary rule.
        let mut usages: Vec<TransformUsage> = Vec::new();
        for (parameter_index, parameter) in step.parameters.iter().enumerate() {
            usages.push(TransformUsage {
                path: format!("{path}.parameters[{parameter_index}].transforms"),
                pipes: parameter
                    .transforms
                    .clone()
                    .unwrap_or_default()
                    .into_iter()
                    .map(|pipe| pg_flow_engine::transform::TransformPipe {
                        op: pipe.op,
                        args: pipe.args.unwrap_or_default(),
                    })
                    .collect(),
                store_as: Some("STATE".to_owned()),
            });
        }
        for (output_index, output) in step.outputs.iter().enumerate() {
            usages.push(output_usage(output, &path, output_index));
        }
        for error in validate_transform_usage(pipeline, &usages) {
            diagnostics.fail(
                error.path.clone().unwrap_or_else(|| path.clone()),
                "INVALID_TRANSFORM",
                format!("{}: {}", error.op, error.message),
                "Use only an operation from the closed transform library, with the documented arguments.",
            );
        }
        for output in &step.outputs {
            if MONETARY_STORES.contains(&output.store_as.as_str())
                && output
                    .transforms
                    .as_ref()
                    .is_some_and(|pipes| pipes.iter().any(|pipe| pipe.op == "to_number"))
            {
                diagnostics.fail(
                    format!("{path}.outputs"),
                    "FLOAT_MONEY_FORBIDDEN",
                    "A monetary output cannot use to_number: money must stay an exact decimal.",
                    "Use scale / round / format_decimal instead of to_number for a settled amount or a fee.",
                );
            }
        }
    }

    if flow.phase == "SUBMIT" && !saw_money {
        diagnostics.warn(
            format!("{flow_path}.steps"),
            "SUBMIT_WITHOUT_MONEY_STEP",
            "The SUBMIT flow has no MOVES_MONEY step, so the confirmation moves no money.",
            "Mark the step that captures / confirms the payment as side_effect = \"MOVES_MONEY\".",
        );
    }
}

fn output_usage(output: &StepOutputSpec, path: &str, output_index: usize) -> TransformUsage {
    TransformUsage {
        path: format!("{path}.outputs[{output_index}].transforms"),
        pipes: output
            .transforms
            .clone()
            .unwrap_or_default()
            .into_iter()
            .map(|pipe| pg_flow_engine::transform::TransformPipe {
                op: pipe.op,
                args: pipe.args.unwrap_or_default(),
            })
            .collect(),
        store_as: Some(output.store_as.clone()),
    }
}

fn validate_parameter(
    spec: &IntegrationSpec,
    parameter: &StepParameterSpec,
    position: usize,
    path: &str,
    diagnostics: &mut Diagnostics,
    profile_names: &[String],
) {
    // PREVIOUS_RESPONSE cannot be read before the first request has run.
    if parameter.source == "PREVIOUS_RESPONSE" && position == 0 {
        diagnostics.fail(
            format!("{path}.parameters"),
            "PREVIOUS_RESPONSE_ON_FIRST_STEP",
            "The first step of a phase cannot read PREVIOUS_RESPONSE: there is no previous response yet.",
            "Remove the PREVIOUS_RESPONSE parameter from the first step, or move that step after the request that produces the value.",
        );
    }
    if parameter.source == "CRYPTO_SIGNATURE" {
        match &parameter.crypto_profile {
            None => diagnostics.fail(
                format!("{path}.parameters"),
                "CRYPTO_PROFILE_MISSING",
                "A CRYPTO_SIGNATURE parameter must name the crypto profile it uses.",
                "Set crypto_profile to the `name` of one of the crypto_profiles.",
            ),
            Some(profile) if !contains(profile_names, profile) => diagnostics.fail(
                format!("{path}.parameters"),
                "UNKNOWN_CRYPTO_PROFILE",
                format!("The crypto profile '{profile}' does not exist."),
                format!("Use one of: {}.", join_or_none(profile_names)),
            ),
            Some(_) => {}
        }
    }
    let selector_missing = parameter
        .selector
        .as_deref()
        .is_none_or(|selector| selector.is_empty());
    if !matches!(
        parameter.source.as_str(),
        "CONSTANT" | "NOW" | "RANDOM" | "COMPUTED" | "CRYPTO_SIGNATURE"
    ) && selector_missing
    {
        diagnostics.warn(
            format!("{path}.parameters"),
            "SELECTOR_MISSING",
            format!(
                "The parameter '{}' of source {} has no selector.",
                parameter.key, parameter.source
            ),
            "Add a selector (e.g. \"amount\", \"customer.phone\", \"process_id\").",
        );
    }
    let _ = spec;
}
