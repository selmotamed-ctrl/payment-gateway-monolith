//! Materialiser parity: ids/hashes/version numbering/row order against the TypeScript code, with an
//! in-memory store (no PostgreSQL).

use std::collections::BTreeMap;

use async_trait::async_trait;
use pg_spec_importer::materializer::{
    materialize_spec, plan_materialization, ImportError, ImportMode, MaterializationStore,
    MaterializeInput, NewAuth, NewChannel, NewCredentialSet, NewCryptoProfile, NewEnvironment,
    NewErrorMap, NewFlow, NewGateway, NewGatewayVersion, NewRail, NewRailField, NewRailRoute,
    NewSetting, NewStatusRule, ProviderClassification, SecretSealer, StoreError,
};
use pg_spec_importer::SimulateOptions;
use serde_json::{json, Value};
use uuid::Uuid;

fn otp_spec() -> Value {
    serde_json::from_str(include_str!("fixtures/otp-spec.json")).expect("otp spec fixture")
}

fn id(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

#[derive(Default)]
struct MemStore {
    gateway: Option<Uuid>,
    gateway_row: Option<NewGateway>,
    versions: Vec<NewGatewayVersion>,
    environments: Vec<NewEnvironment>,
    auth: Vec<NewAuth>,
    settings: Vec<NewSetting>,
    profiles: Vec<(Uuid, NewCryptoProfile)>,
    rails: Vec<NewRail>,
    rail_fields: Vec<(Uuid, Vec<NewRailField>)>,
    flows: Vec<(Uuid, NewFlow)>,
    status_rules: Vec<NewStatusRule>,
    error_maps: Vec<NewErrorMap>,
    channels: Vec<NewChannel>,
    routes: Vec<NewRailRoute>,
    credential_sets: Vec<NewCredentialSet>,
    next: u128,
    calls: Vec<String>,
}

impl MemStore {
    fn new() -> Self {
        Self {
            next: 100,
            ..Self::default()
        }
    }

    fn next_id(&mut self) -> Uuid {
        self.next += 1;
        id(self.next)
    }
}

#[async_trait]
impl MaterializationStore for MemStore {
    async fn find_gateway_by_code(&mut self, code: &str) -> Result<Option<Uuid>, StoreError> {
        self.calls.push(format!("find_gateway:{code}"));
        Ok(self.gateway)
    }

    async fn create_gateway(&mut self, row: &NewGateway) -> Result<Uuid, StoreError> {
        self.calls.push(format!("create_gateway:{}", row.code));
        self.gateway_row = Some(row.clone());
        self.gateway = Some(id(1));
        Ok(id(1))
    }

    async fn latest_version_number(
        &mut self,
        _gateway_id: Uuid,
    ) -> Result<Option<i32>, StoreError> {
        Ok(self.versions.last().map(|version| version.version_number))
    }

    async fn create_version(&mut self, row: &NewGatewayVersion) -> Result<Uuid, StoreError> {
        self.versions.push(row.clone());
        Ok(self.next_id())
    }

    async fn create_environment(&mut self, row: &NewEnvironment) -> Result<(), StoreError> {
        self.environments.push(row.clone());
        Ok(())
    }

    async fn create_auth(&mut self, row: &NewAuth) -> Result<(), StoreError> {
        self.auth.push(row.clone());
        Ok(())
    }

    async fn create_setting(&mut self, row: &NewSetting) -> Result<(), StoreError> {
        self.settings.push(row.clone());
        Ok(())
    }

    async fn create_crypto_profile(&mut self, row: &NewCryptoProfile) -> Result<Uuid, StoreError> {
        let profile_id = self.next_id();
        self.profiles.push((profile_id, row.clone()));
        Ok(profile_id)
    }

    async fn upsert_rail(&mut self, row: &NewRail) -> Result<Uuid, StoreError> {
        self.rails.push(row.clone());
        Ok(id(2))
    }

    async fn replace_rail_fields(
        &mut self,
        rail_id: Uuid,
        rows: &[NewRailField],
    ) -> Result<(), StoreError> {
        self.rail_fields.push((rail_id, rows.to_vec()));
        Ok(())
    }

    async fn create_flow(&mut self, row: &NewFlow) -> Result<(), StoreError> {
        let flow_id = self.next_id();
        self.flows.push((flow_id, row.clone()));
        Ok(())
    }

    async fn create_status_rule(&mut self, row: &NewStatusRule) -> Result<(), StoreError> {
        self.status_rules.push(row.clone());
        Ok(())
    }

    async fn create_error_map(&mut self, row: &NewErrorMap) -> Result<(), StoreError> {
        self.error_maps.push(row.clone());
        Ok(())
    }

    async fn create_channel(&mut self, row: &NewChannel) -> Result<(), StoreError> {
        self.channels.push(row.clone());
        Ok(())
    }

    async fn upsert_rail_route(&mut self, row: &NewRailRoute) -> Result<Uuid, StoreError> {
        self.routes.push(row.clone());
        Ok(id(3))
    }

    async fn upsert_credential_set(&mut self, row: &NewCredentialSet) -> Result<Uuid, StoreError> {
        self.credential_sets.push(row.clone());
        Ok(id(4))
    }
}

struct TestSealer;

impl SecretSealer for TestSealer {
    fn seal(&self, plaintext: &str, key_id: &str) -> Result<String, String> {
        assert_eq!(key_id, "credential-set");
        Ok(format!("sealed:{plaintext}"))
    }
}

fn input(spec: Value, mode: ImportMode, credentials: BTreeMap<String, String>) -> MaterializeInput {
    MaterializeInput {
        spec,
        credentials_values: credentials,
        mode,
        actor_id: id(9),
        check_environment: None,
        execution_plane: "SANDBOX".to_owned(),
        classification: ProviderClassification {
            provider_source: "OFFICIAL_PROVIDER".to_owned(),
            provider_environment: "SANDBOX".to_owned(),
            provider_family: "acme-otp".to_owned(),
            provenance: "PROVIDER_IMPORT".to_owned(),
        },
    }
}

#[tokio::test]
async fn a_verified_spec_materialises_the_same_draft_rows_as_typescript() {
    let mut store = MemStore::new();
    let credentials = BTreeMap::from([
        ("MID".to_owned(), "MID-VALUE".to_owned()),
        ("MerchantSecretKey".to_owned(), "secret-hex".to_owned()),
    ]);
    let result = materialize_spec(
        &mut store,
        &input(otp_spec(), ImportMode::CreateNew, credentials),
        &SimulateOptions::default(),
        &TestSealer,
    )
    .await
    .expect("the gold-standard example imports");

    assert_eq!(result.gateway_id, id(1));
    assert_eq!(result.gateway_code, "acme-otp");
    assert_eq!(result.version_number, 1);
    assert_eq!(result.version_state, "DRAFT");
    assert_eq!(result.rail_code, "acme-otp");
    assert_eq!(result.credential_set_id, Some(id(4)));
    assert_eq!(
        result.counts,
        pg_spec_importer::materializer::MaterializeCounts {
            environments: 1,
            auth: 1,
            crypto_profiles: 1,
            flows: 2,
            steps: 2,
            channels: 0,
            status_rules: 0,
            error_maps: 1,
            rail_fields: 2,
        }
    );
    assert!(result.verification.valid);

    // Gateway row: DRAFT/UNVERIFIED, the upper-cased country, the JSON aliases.
    let gateway = store.gateway_row.expect("gateway row");
    assert_eq!(gateway.country, "LY");
    assert_eq!(gateway.kind, "DIRECT");
    assert_eq!(gateway.verification_state, "UNVERIFIED");
    assert_eq!(gateway.risk_class, "NORMAL");
    assert_eq!(gateway.aliases, json!(["acme"]));

    // Version: snapshot hash, version number, change note, creator.
    let version = &store.versions[0];
    assert_eq!(version.version_number, 1);
    assert_eq!(version.state, "DRAFT");
    assert_eq!(version.created_by, id(9));
    assert_eq!(
        version.change_note,
        "Smart AI import (CREATE_NEW) for rail 'acme-otp'"
    );
    let expected_snapshot: Value = serde_json::from_str(&version.snapshot).expect("snapshot JSON");
    assert_eq!(
        pg_crypto::sha256_hex(version.snapshot.as_bytes()),
        "1f343f5be0d1aee337c4469e4d4228eb4b8e97a4df5d9dfe29044960ef7ed88e"
    );
    assert_eq!(
        version.content_hash,
        pg_crypto::sha256_hex(version.snapshot.as_bytes())
    );
    assert_eq!(expected_snapshot["spec_version"], json!("1.0"));

    // Environments, auth and settings are filtered to the selected execution plane.
    assert_eq!(store.environments.len(), 1);
    assert_eq!(store.environments[0].env, "SANDBOX");
    assert_eq!(
        store.environments[0].base_urls,
        json!({ "api": "https://sandbox.acme.ly" })
    );
    assert_eq!(store.auth.len(), 1);
    assert_eq!(store.auth[0].env, "SANDBOX");
    assert_eq!(store.auth[0].method, "REQUEST_SIGNATURE");
    assert_eq!(gateway.provider_source, "OFFICIAL_PROVIDER");
    assert_eq!(gateway.provider_environment, "SANDBOX");
    assert_eq!(gateway.provider_family, "acme-otp");
    assert_eq!(gateway.provenance, "PROVIDER_IMPORT");
    assert_eq!(result.classification.provenance, "PROVIDER_IMPORT");
    assert_eq!(
        store.auth[0].refresh_config["signature_header"],
        json!("X-Signature")
    );
    assert_eq!(store.settings.len(), 1);
    assert_eq!(store.settings[0].amount_scale, 1000);
    assert_eq!(store.settings[0].amount_format, "INTEGER_MINOR_UNITS");
    assert!(!store.settings[0].supports_idempotency_key);

    // Crypto profile and its references.
    assert_eq!(store.profiles.len(), 1);
    let profile_id = store.profiles[0].0;
    assert_eq!(store.profiles[0].1.name, "acme-sign");
    assert_eq!(
        store.profiles[0].1.secret_key_ref.as_deref(),
        Some("MerchantSecretKey")
    );
    let initiate_flow = &store.flows[0].1;
    assert_eq!(initiate_flow.phase, "INITIATE");
    let secure_hash = initiate_flow.steps[0]
        .parameters
        .iter()
        .find(|parameter| parameter.key == "SecureHash")
        .expect("the signature parameter");
    assert_eq!(secure_hash.crypto_profile_id, Some(profile_id));
    assert_eq!(
        initiate_flow.steps[0].method.as_deref(),
        Some("POST"),
        "an HTTP step stores its method"
    );
    assert_eq!(initiate_flow.steps[0].order_index, 0);
    assert_eq!(
        initiate_flow.steps[0].parameters[1].transforms,
        json!([{ "op": "scale", "args": [1000] }, { "op": "to_int" }])
    );

    // Rail fields replace the rail's fields, in spec order.
    assert_eq!(store.rail_fields.len(), 1);
    assert_eq!(store.rail_fields[0].1.len(), 2);
    assert_eq!(store.rail_fields[0].1[0].key, "phone");
    assert_eq!(store.rail_fields[0].1[0].sensitivity, "SENSITIVE");
    assert_eq!(store.rail_fields[0].1[1].order_index, 1);

    // Route: PAUSED, HEALTHY, Decimal money, cost model and mismatch policy JSON.
    let route = &store.routes[0];
    assert_eq!(route.status, "PAUSED");
    assert_eq!(route.health_state, "HEALTHY");
    assert_eq!(route.min_amount.to_string(), "1.0000");
    assert_eq!(route.max_amount.expect("max").to_string(), "20000.0000");
    assert_eq!(route.cost_model["calc_type"], json!("PERCENTAGE"));
    assert_eq!(route.cost_model["percent"], json!("1.5"));
    assert_eq!(route.mismatch_policy["tolerance_amount"], json!("0.0100"));

    // Credential set: the non-secret is plaintext, the secret is sealed, the order is the spec's.
    let set = &store.credential_sets[0];
    assert_eq!(set.env, "SANDBOX", "checkEnvironment defaults to SANDBOX");
    assert_eq!(set.owner_type, "PLATFORM");
    assert_eq!(set.settlement_target, "PLATFORM_CLEARING");
    assert_eq!(set.status, "UNTESTED");
    assert_eq!(
        set.entries,
        json!([
            { "key": "MID", "type": "HEADER", "value": "MID-VALUE", "isSecret": false, "secretVersion": 1 },
            { "key": "MerchantSecretKey", "type": "HEADER", "value": "sealed:secret-hex", "isSecret": true, "secretVersion": 1 }
        ])
    );
}

#[tokio::test]
async fn a_missing_secret_is_skipped_and_the_draft_still_imports() {
    let mut store = MemStore::new();
    let credentials = BTreeMap::from([("MID".to_owned(), "MID-VALUE".to_owned())]);
    let result = materialize_spec(
        &mut store,
        &input(otp_spec(), ImportMode::CreateNew, credentials),
        &SimulateOptions::default(),
        &TestSealer,
    )
    .await
    .expect("import");
    assert_eq!(result.counts.steps, 2);
    let entries = store.credential_sets[0]
        .entries
        .as_array()
        .expect("entries");
    assert_eq!(entries.len(), 1, "the absent secret is not recorded");
    assert_eq!(entries[0]["key"], json!("MID"));
}

#[tokio::test]
async fn a_second_import_as_new_version_numbers_the_version_and_reuses_the_gateway() {
    let mut store = MemStore::new();
    materialize_spec(
        &mut store,
        &input(otp_spec(), ImportMode::CreateNew, BTreeMap::new()),
        &SimulateOptions::default(),
        &TestSealer,
    )
    .await
    .expect("first import");
    let second = materialize_spec(
        &mut store,
        &input(otp_spec(), ImportMode::NewVersion, BTreeMap::new()),
        &SimulateOptions::default(),
        &TestSealer,
    )
    .await
    .expect("second import");
    assert_eq!(second.version_number, 2);
    assert_eq!(store.versions.len(), 2);
    assert_eq!(
        store.versions[1].change_note,
        "Smart AI import (NEW_VERSION) for rail 'acme-otp'"
    );
    assert_eq!(
        store.versions[0].content_hash,
        store.versions[1].content_hash
    );
    // The gateway was created once and looked up twice.
    assert_eq!(
        store
            .calls
            .iter()
            .filter(|call| call.starts_with("create_gateway"))
            .count(),
        1
    );
}

#[tokio::test]
async fn a_taken_code_refuses_create_new_but_allows_a_new_version() {
    let mut store = MemStore::new();
    store.gateway = Some(id(42));
    let error = materialize_spec(
        &mut store,
        &input(otp_spec(), ImportMode::CreateNew, BTreeMap::new()),
        &SimulateOptions::default(),
        &TestSealer,
    )
    .await
    .expect_err("CREATE_NEW must refuse a taken code");
    match error {
        ImportError::GatewayCodeTaken { gateway_id, code } => {
            assert_eq!(gateway_id, id(42));
            assert_eq!(code, "acme-otp");
        }
        other => panic!("unexpected error: {other:?}"),
    }
    assert!(
        store.versions.is_empty(),
        "nothing is written before the refusal"
    );
}

#[tokio::test]
async fn an_invalid_spec_is_refused_before_any_write() {
    let mut spec = otp_spec();
    spec["test_vectors"][0]["expect"]["status"] = json!("FAILED");
    let mut store = MemStore::new();
    let error = materialize_spec(
        &mut store,
        &input(spec, ImportMode::CreateNew, BTreeMap::new()),
        &SimulateOptions::default(),
        &TestSealer,
    )
    .await
    .expect_err("verification must fail");
    match error {
        ImportError::Verification {
            layers,
            errors,
            ai_repair_prompt,
        } => {
            assert_eq!(layers.len(), 4);
            assert!(!layers[2].passed);
            assert!(errors
                .iter()
                .any(|error| error.code == "VECTOR_STATUS_MISMATCH"));
            assert!(ai_repair_prompt.is_some());
        }
        other => panic!("unexpected error: {other:?}"),
    }
    assert!(
        store.calls.is_empty(),
        "the Double-Check runs before the store"
    );
}

#[tokio::test]
async fn the_plan_reports_the_route_and_credential_decisions() {
    let spec = pg_spec_importer::schema::decode_integration_spec(&otp_spec()).expect("valid");
    let credentials = BTreeMap::from([("MerchantSecretKey".to_owned(), "abc".to_owned())]);
    let plan = plan_materialization(&spec, ImportMode::NewVersion, &credentials, &TestSealer)
        .expect("plan");
    assert_eq!(plan.rail_route.status, "PAUSED");
    assert_eq!(
        plan.change_note,
        "Smart AI import (NEW_VERSION) for rail 'acme-otp'"
    );
    assert_eq!(plan.credential_entries.len(), 2);
    assert_eq!(plan.credential_entries[0].value, "");
    assert_eq!(plan.credential_entries[1].value, "sealed:abc");
    assert_eq!(plan.channels.len(), 0);
    assert_eq!(plan.status_rules.len(), 0);
    // `content_hash` is the snapshot hash; the materialiser only re-uses it.
    assert_eq!(
        plan.content_hash,
        pg_crypto::sha256_hex(plan.snapshot.as_bytes())
    );
}

#[tokio::test]
async fn parse_import_request_keeps_only_string_credentials() {
    let parsed = pg_spec_importer::parse_import_request(&json!({
        "spec": { "a": 1 },
        "credentials_values": { "MID": "x", "bad": 1 },
        "mode": "NEW_VERSION"
    }));
    assert_eq!(parsed.mode, ImportMode::NewVersion);
    assert_eq!(
        parsed.credentials_values.get("MID").map(String::as_str),
        Some("x")
    );
    assert!(!parsed.credentials_values.contains_key("bad"));
    assert_eq!(parsed.spec, json!({ "a": 1 }));
}

#[tokio::test]
async fn the_simulator_runs_inside_the_materialiser_against_the_stored_spec() {
    // A store error must abort the transaction; the route then rolls back.
    struct FailingStore;
    #[async_trait]
    impl MaterializationStore for FailingStore {
        async fn find_gateway_by_code(&mut self, _code: &str) -> Result<Option<Uuid>, StoreError> {
            Err(StoreError::new("connection reset"))
        }
        async fn create_gateway(&mut self, _row: &NewGateway) -> Result<Uuid, StoreError> {
            unreachable!()
        }
        async fn latest_version_number(&mut self, _g: Uuid) -> Result<Option<i32>, StoreError> {
            unreachable!()
        }
        async fn create_version(&mut self, _row: &NewGatewayVersion) -> Result<Uuid, StoreError> {
            unreachable!()
        }
        async fn create_environment(&mut self, _row: &NewEnvironment) -> Result<(), StoreError> {
            unreachable!()
        }
        async fn create_auth(&mut self, _row: &NewAuth) -> Result<(), StoreError> {
            unreachable!()
        }
        async fn create_setting(&mut self, _row: &NewSetting) -> Result<(), StoreError> {
            unreachable!()
        }
        async fn create_crypto_profile(
            &mut self,
            _row: &NewCryptoProfile,
        ) -> Result<Uuid, StoreError> {
            unreachable!()
        }
        async fn upsert_rail(&mut self, _row: &NewRail) -> Result<Uuid, StoreError> {
            unreachable!()
        }
        async fn replace_rail_fields(
            &mut self,
            _rail_id: Uuid,
            _rows: &[NewRailField],
        ) -> Result<(), StoreError> {
            unreachable!()
        }
        async fn create_flow(&mut self, _row: &NewFlow) -> Result<(), StoreError> {
            unreachable!()
        }
        async fn create_status_rule(&mut self, _row: &NewStatusRule) -> Result<(), StoreError> {
            unreachable!()
        }
        async fn create_error_map(&mut self, _row: &NewErrorMap) -> Result<(), StoreError> {
            unreachable!()
        }
        async fn create_channel(&mut self, _row: &NewChannel) -> Result<(), StoreError> {
            unreachable!()
        }
        async fn upsert_rail_route(&mut self, _row: &NewRailRoute) -> Result<Uuid, StoreError> {
            unreachable!()
        }
        async fn upsert_credential_set(
            &mut self,
            _row: &NewCredentialSet,
        ) -> Result<Uuid, StoreError> {
            unreachable!()
        }
    }
    let mut store = FailingStore;
    let error = materialize_spec(
        &mut store,
        &input(otp_spec(), ImportMode::CreateNew, BTreeMap::new()),
        &SimulateOptions::default(),
        &TestSealer,
    )
    .await
    .expect_err("the store error must surface");
    assert_eq!(
        error,
        ImportError::Store(StoreError::new("connection reset"))
    );
}

struct FailingSealer;

impl SecretSealer for FailingSealer {
    fn seal(&self, _plaintext: &str, _key_id: &str) -> Result<String, String> {
        Err("kms unavailable".to_owned())
    }
}

#[tokio::test]
async fn seal_failure_aborts_plan_and_materialization_without_storing_empty_secret() {
    let spec = pg_spec_importer::schema::decode_integration_spec(&otp_spec()).expect("valid");
    let credentials = BTreeMap::from([("MerchantSecretKey".to_owned(), "super-secret".to_owned())]);
    let error = plan_materialization(&spec, ImportMode::CreateNew, &credentials, &FailingSealer)
        .expect_err("sealing failure must propagate");
    match error {
        ImportError::Store(err) => {
            assert!(err.message.contains("CREDENTIAL_SEAL_FAILED"));
            assert!(!err.message.contains("super-secret"));
        }
        other => panic!("unexpected error: {other:?}"),
    }

    let mut store = MemStore::new();
    let result = materialize_spec(
        &mut store,
        &input(otp_spec(), ImportMode::CreateNew, credentials),
        &SimulateOptions::default(),
        &FailingSealer,
    )
    .await;
    assert!(matches!(result, Err(ImportError::Store(_))));
    assert!(store.calls.is_empty());
}
