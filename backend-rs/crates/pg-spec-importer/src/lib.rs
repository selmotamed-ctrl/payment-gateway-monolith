//! The Smart AI-Assisted Provider Onboarding kit: the unified integration spec.
//!
//! Port of `core-back/engine/specImporter/{specSchema,specValidator,SpecSimulator,
//! SpecMaterializer,TranscriptBuilder}.ts` (3,089 lines), per chapter 2 §28/§29 of the Rust/ntex
//! port plan.
//!
//! The vocabulary is the external, AI-authored document contract. Every closed list below is the
//! single source of truth for the transcript and the verifier, exactly like `specSchema.ts`.
//! Validation is a hand-written decoder that reproduces the Zod (v4) issue paths and messages the
//! TS `safeParse` produces, because the diagnostics are pasted back into the external AI.
//!
//! Money is never a float: the spec carries decimal strings and the transforms keep
//! [`rust_decimal::Decimal`].

#![forbid(unsafe_code)]

pub mod materializer;
pub mod schema;
pub mod simulator;
pub mod transcript;
pub mod validator;

pub use materializer::{
    materialize_spec, parse_import_request, ImportMode, MaterializationStore, MaterializeInput,
    MaterializePlan, MaterializeResult, NewAuth, NewChannel, NewCredentialEntry, NewCredentialSet,
    NewCryptoProfile, NewEnvironment, NewErrorMap, NewFlow, NewFlowStep, NewGateway,
    NewGatewayVersion, NewRail, NewRailField, NewRailRoute, NewSetting, NewStatusRule,
    SecretSealer, StoreError,
};
pub use schema::{
    decode_integration_spec, IntegrationSpec, SchemaIssue, SPEC_ACK_MODES,
    SPEC_TRANSFORM_OPERATIONS, SPEC_VERSION, SPEC_VERSIONS, SPEC_VERSION_1_1,
};
pub use simulator::{
    build_repair_prompt, simulate_spec, CollisionChecker, CollisionResult, SimulateOptions,
    SimulationSecretResolver, VectorOutcome, VerificationLayer, VerificationReport,
};
pub use transcript::{build_transcript_kit, RailKind, TranscriptKit};
pub use validator::{validate_spec_semantics, SpecDiagnostic, SpecSemanticResult};

/// The public base URL placeholder used by documentation and tests.
pub const CRATE_PURPOSE: &str =
    "Smart AI-assisted provider onboarding: integration-spec validation, offline simulation, transcript and DRAFT materialisation";
