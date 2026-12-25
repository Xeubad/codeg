//! Agent & Model Unified Management Center (Scheme C):
//! Fixed Model + Optional Magpie Routing Group, 4-Layer Priority Resolution,
//! Strict Budget/Capability Intersection, and Concurrent Project Isolation Guard.
//!
//! Hard invariants:
//! - Zero extra LLM / intent-classification calls.
//! - Works cleanly when Magpie is NOT installed or configured.
//! - Unconfigured layers remain explicitly unconfigured (`configured = false`,
//!   NEVER silently guessing a vendor or model).
//! - Saving/deleting scoped policies NEVER writes `agent_setting`, NEVER touches
//!   shared host CLI files, and NEVER mutates running dispatches or snapshots.
//! - Unobservable `native_cli` paths are NEVER labeled `verified_fixed` and
//!   reject concurrent heterogeneous model switching across projects.

use std::collections::{BTreeSet, HashMap};

use chrono::{DateTime, Utc};
use sea_orm::{
    ActiveModelTrait,
    ActiveValue::{NotSet, Set},
    ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, QueryOrder,
};
use serde::{Deserialize, Serialize};

use crate::app_error::AppCommandError;
use crate::db::entities::agent_model_policy::{
    self, FallbackPolicy, PolicyChannelKind, PolicyMode, PolicyPurpose, PolicyScopeKind,
};
use crate::db::entities::agent_setting;
use crate::db::entities::folder;
use crate::db::entities::model_provider;
use crate::db::entities::personal_agent::{self, BotKind};
use crate::db::entities::project_team;
use crate::db::entities::project_team_member;
use crate::db::error::DbError;
use crate::models::agent::AgentType;
use crate::models::model_provider::{parse_endpoints, parse_models};
use crate::personal_agent::clock;
use crate::personal_agent::messages::display_name as bot_display_name;
use crate::personal_agent::team::templates::default_team_templates;

fn now_utc() -> DateTime<Utc> {
    clock::now()
}

trait DbResultExt<T> {
    fn db(self) -> Result<T, AppCommandError>;
}

impl<T> DbResultExt<T> for Result<T, sea_orm::DbErr> {
    fn db(self) -> Result<T, AppCommandError> {
        self.map_err(|e| AppCommandError::from(DbError::from(e)))
    }
}

// ── Isolation & Observability Types ─────────────────────────────────────────

/// Runtime isolation capability for running an executor on a given channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IsolationMode {
    /// Per-session ACP configuration / launch env without shared config mutation.
    SessionLevel,
    /// Per-process environment injection isolated to each spawned subprocess.
    ProcessEnv,
    /// Relies on host-global / shared CLI config or unverified native routing;
    /// concurrent heterogeneous model switching across projects is unsafe.
    UnsupportedConcurrent,
}

/// How strongly codeg can guarantee & observe the actual model serving calls.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ObservableGuarantee {
    /// Explicit fixed model passed through an isolated per-session/process channel.
    VerifiedFixed,
    /// Explicitly delegated to a Magpie routing group; actual model is decided
    /// by the router per call and reported back in runtime receipts.
    RoutedGroup,
    /// Native CLI manages its own model selection/auth; final upstream model
    /// cannot be verified statically by codeg.
    UnverifiedNativeCli,
    /// Unconfigured or missing executor/model information.
    Unknown,
}

/// Result of assessing an `(agent_type, channel_kind)` pair's isolation boundary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IsolationAssessment {
    pub agent_type: Option<String>,
    pub channel_kind: PolicyChannelKind,
    pub isolation_mode: IsolationMode,
    pub supports_concurrent_heterogeneous_models: bool,
    pub mutates_global_agent_setting: bool,
    pub mutates_shared_cli_files: bool,
    pub default_observable_guarantee: ObservableGuarantee,
    pub reason: String,
}

/// Assess isolation & observability capability for `(agent_type, channel_kind)`.
///
/// - `direct_provider` / `magpie` with per-session ACP agents (`ClaudeCode`,
///   `Codex`, `OpenCode`, `Gemini`) -> `SessionLevel`.
/// - `direct_provider` / `magpie` with per-process gateway env agents
///   (`DeepSeek`, `Antigravity`) -> `ProcessEnv`.
/// - `native_cli` -> ALWAYS `UnsupportedConcurrent` + `UnverifiedNativeCli`
///   (never `VerifiedFixed`).
pub fn isolation_capability_of(
    agent_type: Option<&str>,
    channel_kind: PolicyChannelKind,
) -> IsolationAssessment {
    let normalized = agent_type
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let parsed = normalized.as_deref().and_then(AgentType::from_wire);

    match channel_kind {
        PolicyChannelKind::NativeCli => IsolationAssessment {
            agent_type: normalized,
            channel_kind,
            isolation_mode: IsolationMode::UnsupportedConcurrent,
            supports_concurrent_heterogeneous_models: false,
            mutates_global_agent_setting: false,
            mutates_shared_cli_files: false,
            default_observable_guarantee: ObservableGuarantee::UnverifiedNativeCli,
            reason: "native_cli relies on host CLI state; final upstream model cannot be verified and concurrent heterogeneous model switching is restricted".into(),
        },
        PolicyChannelKind::DirectProvider | PolicyChannelKind::Magpie => {
            let default_guarantee = match channel_kind {
                PolicyChannelKind::DirectProvider => ObservableGuarantee::VerifiedFixed,
                PolicyChannelKind::Magpie => ObservableGuarantee::RoutedGroup,
                PolicyChannelKind::NativeCli => ObservableGuarantee::UnverifiedNativeCli,
            };

            match parsed {
                Some(
                    AgentType::ClaudeCode
                    | AgentType::Codex
                    | AgentType::OpenCode
                    | AgentType::Gemini,
                ) => IsolationAssessment {
                    agent_type: normalized,
                    channel_kind,
                    isolation_mode: IsolationMode::SessionLevel,
                    supports_concurrent_heterogeneous_models: true,
                    mutates_global_agent_setting: false,
                    mutates_shared_cli_files: false,
                    default_observable_guarantee: default_guarantee,
                    reason: "per-session ACP configuration isolates model and provider per connection without touching global agent_setting or shared CLI files".into(),
                },
                Some(AgentType::DeepSeek | AgentType::Antigravity) => IsolationAssessment {
                    agent_type: normalized,
                    channel_kind,
                    isolation_mode: IsolationMode::ProcessEnv,
                    supports_concurrent_heterogeneous_models: true,
                    mutates_global_agent_setting: false,
                    mutates_shared_cli_files: false,
                    default_observable_guarantee: default_guarantee,
                    reason: "per-process environment injection isolates gateway and model per subprocess without mutating shared CLI files".into(),
                },
                Some(_) => IsolationAssessment {
                    agent_type: normalized,
                    channel_kind,
                    isolation_mode: IsolationMode::UnsupportedConcurrent,
                    supports_concurrent_heterogeneous_models: false,
                    mutates_global_agent_setting: false,
                    mutates_shared_cli_files: false,
                    default_observable_guarantee: ObservableGuarantee::Unknown,
                    reason: "executor does not expose verified per-session/per-process model provider isolation".into(),
                },
                None => IsolationAssessment {
                    agent_type: normalized,
                    channel_kind,
                    isolation_mode: IsolationMode::UnsupportedConcurrent,
                    supports_concurrent_heterogeneous_models: false,
                    mutates_global_agent_setting: false,
                    mutates_shared_cli_files: false,
                    default_observable_guarantee: ObservableGuarantee::Unknown,
                    reason: "executor agent_type is not specified; isolation capability cannot be verified yet".into(),
                },
            }
        }
    }
}

/// Outcome of verifying concurrent heterogeneous project execution on an executor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConcurrentIsolationCheck {
    pub allowed: bool,
    pub agent_type: String,
    pub project_a_folder_id: i32,
    pub project_b_folder_id: i32,
    pub project_a_model: Option<String>,
    pub project_b_model: Option<String>,
    pub isolation_mode: IsolationMode,
    pub reason: String,
}

// ── Resolution & Overview Types ─────────────────────────────────────────────

/// Layer identifier in the 4-layer (+ bot fallback) resolution hierarchy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResolutionLayerKind {
    ApprovedSnapshot,
    ProjectMember,
    ProjectDefault,
    GlobalTemplate,
    BotBrain,
    BotWork,
}

/// Frozen policy snapshot captured when a dispatch or plan step is approved.
/// Takes top priority over mutable scoped defaults so ongoing work is never
/// silently drifted by settings edits.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ApprovedPolicySnapshot {
    pub mode: PolicyMode,
    #[serde(default)]
    pub executor_agent_type: Option<String>,
    pub channel_kind: PolicyChannelKind,
    #[serde(default)]
    pub provider_id: Option<i32>,
    #[serde(default)]
    pub fixed_model: Option<String>,
    #[serde(default)]
    pub magpie_group: Option<String>,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
    #[serde(default)]
    pub capabilities: Option<Vec<String>>,
    #[serde(default = "default_fallback_policy")]
    pub fallback_policy: FallbackPolicy,
    #[serde(default)]
    pub budget_limit_usd: Option<f64>,
    #[serde(default)]
    pub max_tokens_per_task: Option<i64>,
}

fn default_fallback_policy() -> FallbackPolicy {
    FallbackPolicy::None
}

/// Input for [`resolve_effective_policy`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResolvePolicyRequest {
    pub purpose: PolicyPurpose,
    #[serde(default)]
    pub folder_id: Option<i32>,
    #[serde(default)]
    pub role_key: Option<String>,
    #[serde(default)]
    pub bot_id: Option<i32>,
    #[serde(default)]
    pub approved_snapshot: Option<ApprovedPolicySnapshot>,
}

/// Trace of a single layer inspected during resolution.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayerEvaluation {
    pub layer: ResolutionLayerKind,
    pub scope_id: i32,
    pub role_key: String,
    pub present: bool,
    pub won_selection: bool,
    pub mode: Option<PolicyMode>,
    pub executor_agent_type: Option<String>,
    pub channel_kind: Option<PolicyChannelKind>,
    pub provider_id: Option<i32>,
    pub fixed_model: Option<String>,
    pub magpie_group: Option<String>,
    pub reasoning_effort: Option<String>,
    pub capabilities: Option<Vec<String>>,
    pub fallback_policy: Option<FallbackPolicy>,
    pub budget_limit_usd: Option<f64>,
    pub max_tokens_per_task: Option<i64>,
}

/// Receipt preview distinguishing requested/selected model, approved policy
/// source, and statically observable actual model (`"unknown"` if unobservable).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyReceiptPreview {
    pub selected_model: Option<String>,
    pub approved_policy: String,
    pub observable_actual_model: String,
}

/// Final effective configuration produced by [`resolve_effective_policy`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EffectiveModelPolicy {
    pub purpose: PolicyPurpose,
    pub configured: bool,
    pub winning_scope: Option<ResolutionLayerKind>,
    pub mode: PolicyMode,
    pub executor_agent_type: Option<String>,
    pub channel_kind: Option<PolicyChannelKind>,
    pub provider_id: Option<i32>,
    pub provider_name: Option<String>,
    pub fixed_model: Option<String>,
    pub magpie_group: Option<String>,
    pub reasoning_effort: Option<String>,
    pub capabilities: Option<Vec<String>>,
    pub fallback_policy: FallbackPolicy,
    pub budget_cap_usd: Option<f64>,
    pub max_tokens_cap: Option<i64>,
    pub isolation_mode: IsolationMode,
    pub observable_guarantee: ObservableGuarantee,
    pub receipt_preview: PolicyReceiptPreview,
    pub layer_chain: Vec<LayerEvaluation>,
    pub warnings: Vec<String>,
}

/// Serialized view of a persisted `agent_model_policy` row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PolicyRowView {
    pub id: i32,
    pub scope_kind: PolicyScopeKind,
    pub scope_id: i32,
    pub role_key: String,
    pub purpose: PolicyPurpose,
    pub mode: PolicyMode,
    pub executor_agent_type: Option<String>,
    pub channel_kind: PolicyChannelKind,
    pub provider_id: Option<i32>,
    pub fixed_model: Option<String>,
    pub magpie_group: Option<String>,
    pub reasoning_effort: Option<String>,
    pub capabilities: Option<Vec<String>>,
    pub fallback_policy: FallbackPolicy,
    pub budget_limit_usd: Option<f64>,
    pub max_tokens_per_task: Option<i64>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Input for [`upsert_policy`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UpsertModelPolicyRequest {
    pub scope_kind: PolicyScopeKind,
    #[serde(default)]
    pub scope_id: i32,
    #[serde(default)]
    pub role_key: String,
    pub purpose: PolicyPurpose,
    pub mode: PolicyMode,
    #[serde(default)]
    pub executor_agent_type: Option<String>,
    #[serde(default = "default_channel_kind")]
    pub channel_kind: PolicyChannelKind,
    #[serde(default)]
    pub provider_id: Option<i32>,
    #[serde(default)]
    pub fixed_model: Option<String>,
    #[serde(default)]
    pub magpie_group: Option<String>,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
    #[serde(default)]
    pub capabilities: Option<Vec<String>>,
    #[serde(default = "default_fallback_policy")]
    pub fallback_policy: FallbackPolicy,
    #[serde(default)]
    pub budget_limit_usd: Option<f64>,
    #[serde(default)]
    pub max_tokens_per_task: Option<i64>,
}

fn default_channel_kind() -> PolicyChannelKind {
    PolicyChannelKind::DirectProvider
}

/// Input for [`delete_policy`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeleteModelPolicyRequest {
    #[serde(default)]
    pub id: Option<i32>,
    #[serde(default)]
    pub scope_kind: Option<PolicyScopeKind>,
    #[serde(default)]
    pub scope_id: Option<i32>,
    #[serde(default)]
    pub role_key: Option<String>,
    #[serde(default)]
    pub purpose: Option<PolicyPurpose>,
}

/// Provider summary exposed to the Agent & Model Management Center.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyProviderSummary {
    pub id: i32,
    pub name: String,
    pub preset_id: Option<String>,
    pub is_magpie: bool,
    pub protocols: Vec<String>,
    pub models: Vec<String>,
}

/// Kind of managed entry in the Agent & Model overview.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PolicyEntryKind {
    GlobalPa,
    GlobalTemplate,
    ProjectLead,
    ProjectMember,
}

/// One row in the Agent & Model Management Center (splits Brain and Work).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PolicyEntrySummary {
    pub entry_key: String,
    pub entry_kind: PolicyEntryKind,
    pub label: String,
    pub subtitle: Option<String>,
    pub folder_id: Option<i32>,
    pub folder_name: Option<String>,
    pub bot_id: Option<i32>,
    pub member_id: Option<i32>,
    pub role_key: Option<String>,
    pub brain_scope_kind: PolicyScopeKind,
    pub work_scope_kind: PolicyScopeKind,
    pub scope_id: i32,
    pub scope_role_key: String,
    pub brain_policy: Option<PolicyRowView>,
    pub work_policy: Option<PolicyRowView>,
    pub brain_effective: EffectiveModelPolicy,
    pub work_effective: EffectiveModelPolicy,
}

/// Project-scoped group (Project Lead + Project Members).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectPolicyGroup {
    pub folder_id: i32,
    pub folder_name: String,
    pub folder_path: String,
    pub team_enabled: bool,
    pub lead_bot_id: i32,
    pub lead: PolicyEntrySummary,
    pub members: Vec<PolicyEntrySummary>,
}

/// Complete payload returned by [`list_model_policy_overview`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelPolicyOverview {
    pub folder_id_filter: Option<i32>,
    pub global_pa: Option<PolicyEntrySummary>,
    pub global_templates: Vec<PolicyEntrySummary>,
    pub projects: Vec<ProjectPolicyGroup>,
    pub direct_providers: Vec<PolicyProviderSummary>,
    pub magpie_providers: Vec<PolicyProviderSummary>,
    pub magpie_available: bool,
    pub available_executors: Vec<String>,
}

// ── Internal Helpers ────────────────────────────────────────────────────────

fn clean_opt_string(v: Option<String>) -> Option<String> {
    v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn clean_capabilities(caps: Option<Vec<String>>) -> Option<Vec<String>> {
    caps.map(|list| {
        let mut set = BTreeSet::new();
        for item in list {
            let trimmed = item.trim();
            if !trimmed.is_empty() {
                set.insert(trimmed.to_string());
            }
        }
        set.into_iter().collect()
    })
}

fn parse_capabilities_json(raw: Option<&str>) -> Option<Vec<String>> {
    let s = raw.map(str::trim).filter(|s| !s.is_empty())?;
    let parsed: Vec<String> = serde_json::from_str(s).ok()?;
    clean_capabilities(Some(parsed))
}

fn serialize_capabilities(caps: Option<&[String]>) -> Option<String> {
    caps.and_then(|list| serde_json::to_string(list).ok())
}

fn to_policy_row_view(m: agent_model_policy::Model) -> PolicyRowView {
    let capabilities = parse_capabilities_json(m.capabilities_json.as_deref());
    PolicyRowView {
        id: m.id,
        scope_kind: m.scope_kind,
        scope_id: m.scope_id,
        role_key: m.role_key,
        purpose: m.purpose,
        mode: m.mode,
        executor_agent_type: m.executor_agent_type,
        channel_kind: m.channel_kind,
        provider_id: m.provider_id,
        fixed_model: m.fixed_model,
        magpie_group: m.magpie_group,
        reasoning_effort: m.reasoning_effort,
        capabilities,
        fallback_policy: m.fallback_policy,
        budget_limit_usd: m.budget_limit_usd,
        max_tokens_per_task: m.max_tokens_per_task,
        created_at: m.created_at,
        updated_at: m.updated_at,
    }
}

fn is_magpie_provider_row(p: &model_provider::Model) -> bool {
    if p.preset_id
        .as_deref()
        .is_some_and(|s| s.to_ascii_lowercase().contains("magpie"))
    {
        return true;
    }
    if p.name.to_ascii_lowercase().contains("magpie") {
        return true;
    }
    if p.api_url.to_ascii_lowercase().contains("magpie") {
        return true;
    }
    parse_endpoints(&p.endpoints_json)
        .iter()
        .any(|ep| ep.base_url.to_ascii_lowercase().contains("magpie"))
}

fn to_provider_summary(p: &model_provider::Model) -> PolicyProviderSummary {
    let endpoints = parse_endpoints(&p.endpoints_json);
    let protocols = endpoints
        .into_iter()
        .map(|e| e.protocol.as_str().to_string())
        .collect();
    let models = parse_models(p.models_json.as_deref())
        .into_iter()
        .map(|m| m.id)
        .collect();
    PolicyProviderSummary {
        id: p.id,
        name: p.name.clone(),
        preset_id: p.preset_id.clone(),
        is_magpie: is_magpie_provider_row(p),
        protocols,
        models,
    }
}

fn scope_label(layer: ResolutionLayerKind) -> &'static str {
    match layer {
        ResolutionLayerKind::ApprovedSnapshot => "approved_snapshot",
        ResolutionLayerKind::ProjectMember => "project_member",
        ResolutionLayerKind::ProjectDefault => "project_default",
        ResolutionLayerKind::GlobalTemplate => "global_template",
        ResolutionLayerKind::BotBrain => "bot_brain",
        ResolutionLayerKind::BotWork => "bot_work",
    }
}

fn mode_label(mode: PolicyMode) -> &'static str {
    match mode {
        PolicyMode::Inherit => "inherit",
        PolicyMode::Fixed => "fixed",
        PolicyMode::MagpieGroup => "magpie_group",
    }
}

/// Normalize `(scope_kind, scope_id, role_key)` for consistent unique keys.
fn normalize_scope_coordinates(
    scope_kind: PolicyScopeKind,
    scope_id: i32,
    role_key: &str,
    purpose: PolicyPurpose,
) -> Result<(i32, String), AppCommandError> {
    let trimmed_role = role_key.trim().to_string();
    match scope_kind {
        PolicyScopeKind::GlobalTemplate => Ok((0, trimmed_role)),
        PolicyScopeKind::ProjectDefault => {
            if scope_id <= 0 {
                return Err(AppCommandError::invalid_input(
                    "project_default policy requires a positive folder scope_id",
                ));
            }
            Ok((scope_id, String::new()))
        }
        PolicyScopeKind::ProjectMember => {
            if scope_id <= 0 {
                return Err(AppCommandError::invalid_input(
                    "project_member policy requires a positive folder scope_id",
                ));
            }
            if trimmed_role.is_empty() {
                return Err(AppCommandError::invalid_input(
                    "project_member policy requires a non-empty role_key",
                ));
            }
            Ok((scope_id, trimmed_role))
        }
        PolicyScopeKind::BotBrain => {
            if scope_id <= 0 {
                return Err(AppCommandError::invalid_input(
                    "bot_brain policy requires a positive bot scope_id",
                ));
            }
            if purpose != PolicyPurpose::Brain {
                return Err(AppCommandError::invalid_input(
                    "bot_brain policy must use purpose = 'brain'",
                ));
            }
            Ok((scope_id, String::new()))
        }
        PolicyScopeKind::BotWork => {
            if scope_id <= 0 {
                return Err(AppCommandError::invalid_input(
                    "bot_work policy requires a positive bot scope_id",
                ));
            }
            if purpose != PolicyPurpose::Work {
                return Err(AppCommandError::invalid_input(
                    "bot_work policy must use purpose = 'work'",
                ));
            }
            Ok((scope_id, String::new()))
        }
    }
}

// ── CRUD Operations (Strictly Scoped; Never Mutates Global agent_setting) ──

/// Upsert a scoped model policy row.
///
/// Guarantees:
/// - NEVER writes `agent_setting` global config.
/// - NEVER touches shared host CLI files.
/// - NEVER mutates active running dispatches or frozen snapshots.
pub async fn upsert_policy(
    conn: &DatabaseConnection,
    req: UpsertModelPolicyRequest,
) -> Result<PolicyRowView, AppCommandError> {
    let (scope_id, role_key) =
        normalize_scope_coordinates(req.scope_kind, req.scope_id, &req.role_key, req.purpose)?;

    let executor_agent_type = clean_opt_string(req.executor_agent_type);
    if let Some(ref wire) = executor_agent_type {
        if AgentType::from_wire(wire).is_none() {
            return Err(AppCommandError::invalid_input(format!(
                "unknown executor_agent_type: {wire}"
            )));
        }
    }

    let fixed_model = clean_opt_string(req.fixed_model);
    let magpie_group = clean_opt_string(req.magpie_group);
    let reasoning_effort = clean_opt_string(req.reasoning_effort);
    let capabilities = clean_capabilities(req.capabilities);

    match req.mode {
        PolicyMode::Fixed => {
            if fixed_model.is_none() {
                return Err(AppCommandError::invalid_input(
                    "mode='fixed' requires a non-empty fixed_model",
                ));
            }
        }
        PolicyMode::MagpieGroup => {
            if magpie_group.is_none() {
                return Err(AppCommandError::invalid_input(
                    "mode='magpie_group' requires a non-empty magpie_group",
                ));
            }
            if req.channel_kind != PolicyChannelKind::Magpie {
                return Err(AppCommandError::invalid_input(
                    "mode='magpie_group' requires channel_kind='magpie'",
                ));
            }
        }
        PolicyMode::Inherit => {}
    }

    if let Some(limit) = req.budget_limit_usd {
        if !limit.is_finite() || limit < 0.0 {
            return Err(AppCommandError::invalid_input(
                "budget_limit_usd must be a finite non-negative number",
            ));
        }
    }
    if let Some(max_tokens) = req.max_tokens_per_task {
        if max_tokens <= 0 {
            return Err(AppCommandError::invalid_input(
                "max_tokens_per_task must be greater than 0",
            ));
        }
    }

    let capabilities_json = serialize_capabilities(capabilities.as_deref());
    let now = now_utc();

    let existing = agent_model_policy::Entity::find()
        .filter(agent_model_policy::Column::ScopeKind.eq(req.scope_kind))
        .filter(agent_model_policy::Column::ScopeId.eq(scope_id))
        .filter(agent_model_policy::Column::RoleKey.eq(role_key.clone()))
        .filter(agent_model_policy::Column::Purpose.eq(req.purpose))
        .one(conn)
        .await
        .db()?;

    let saved = if let Some(row) = existing {
        let mut active: agent_model_policy::ActiveModel = row.into();
        active.mode = Set(req.mode);
        active.executor_agent_type = Set(executor_agent_type);
        active.channel_kind = Set(req.channel_kind);
        active.provider_id = Set(req.provider_id);
        active.fixed_model = Set(fixed_model);
        active.magpie_group = Set(magpie_group);
        active.reasoning_effort = Set(reasoning_effort);
        active.capabilities_json = Set(capabilities_json);
        active.fallback_policy = Set(req.fallback_policy);
        active.budget_limit_usd = Set(req.budget_limit_usd);
        active.max_tokens_per_task = Set(req.max_tokens_per_task);
        active.updated_at = Set(now);
        active.update(conn).await.db()?
    } else {
        agent_model_policy::ActiveModel {
            id: NotSet,
            scope_kind: Set(req.scope_kind),
            scope_id: Set(scope_id),
            role_key: Set(role_key),
            purpose: Set(req.purpose),
            mode: Set(req.mode),
            executor_agent_type: Set(executor_agent_type),
            channel_kind: Set(req.channel_kind),
            provider_id: Set(req.provider_id),
            fixed_model: Set(fixed_model),
            magpie_group: Set(magpie_group),
            reasoning_effort: Set(reasoning_effort),
            capabilities_json: Set(capabilities_json),
            fallback_policy: Set(req.fallback_policy),
            budget_limit_usd: Set(req.budget_limit_usd),
            max_tokens_per_task: Set(req.max_tokens_per_task),
            created_at: Set(now),
            updated_at: Set(now),
        }
        .insert(conn)
        .await
        .db()?
    };

    Ok(to_policy_row_view(saved))
}

/// Delete a scoped model policy by `id` or by `(scope_kind, scope_id, role_key, purpose)`.
/// Returns `true` if a row was deleted.
pub async fn delete_policy(
    conn: &DatabaseConnection,
    req: DeleteModelPolicyRequest,
) -> Result<bool, AppCommandError> {
    if let Some(id) = req.id {
        let res = agent_model_policy::Entity::delete_by_id(id)
            .exec(conn)
            .await
            .db()?;
        return Ok(res.rows_affected > 0);
    }

    let (Some(scope_kind), Some(purpose)) = (req.scope_kind, req.purpose) else {
        return Err(AppCommandError::invalid_input(
            "delete_policy requires either id or (scope_kind, purpose)",
        ));
    };
    let (scope_id, role_key) = normalize_scope_coordinates(
        scope_kind,
        req.scope_id.unwrap_or(0),
        req.role_key.as_deref().unwrap_or(""),
        purpose,
    )?;

    let res = agent_model_policy::Entity::delete_many()
        .filter(agent_model_policy::Column::ScopeKind.eq(scope_kind))
        .filter(agent_model_policy::Column::ScopeId.eq(scope_id))
        .filter(agent_model_policy::Column::RoleKey.eq(role_key))
        .filter(agent_model_policy::Column::Purpose.eq(purpose))
        .exec(conn)
        .await
        .db()?;

    Ok(res.rows_affected > 0)
}

// ── 4-Layer Resolution Engine ───────────────────────────────────────────────

#[derive(Clone)]
struct LayerInput {
    layer: ResolutionLayerKind,
    mode: PolicyMode,
    executor_agent_type: Option<String>,
    channel_kind: PolicyChannelKind,
    provider_id: Option<i32>,
    fixed_model: Option<String>,
    magpie_group: Option<String>,
    reasoning_effort: Option<String>,
    capabilities: Option<Vec<String>>,
    fallback_policy: FallbackPolicy,
    budget_limit_usd: Option<f64>,
    max_tokens_per_task: Option<i64>,
}

impl LayerInput {
    fn from_row(layer: ResolutionLayerKind, row: &agent_model_policy::Model) -> Self {
        Self {
            layer,
            mode: row.mode,
            executor_agent_type: clean_opt_string(row.executor_agent_type.clone()),
            channel_kind: row.channel_kind,
            provider_id: row.provider_id,
            fixed_model: clean_opt_string(row.fixed_model.clone()),
            magpie_group: clean_opt_string(row.magpie_group.clone()),
            reasoning_effort: clean_opt_string(row.reasoning_effort.clone()),
            capabilities: parse_capabilities_json(row.capabilities_json.as_deref()),
            fallback_policy: row.fallback_policy,
            budget_limit_usd: row.budget_limit_usd,
            max_tokens_per_task: row.max_tokens_per_task,
        }
    }

    fn from_snapshot(snap: &ApprovedPolicySnapshot) -> Self {
        Self {
            layer: ResolutionLayerKind::ApprovedSnapshot,
            mode: snap.mode,
            executor_agent_type: clean_opt_string(snap.executor_agent_type.clone()),
            channel_kind: snap.channel_kind,
            provider_id: snap.provider_id,
            fixed_model: clean_opt_string(snap.fixed_model.clone()),
            magpie_group: clean_opt_string(snap.magpie_group.clone()),
            reasoning_effort: clean_opt_string(snap.reasoning_effort.clone()),
            capabilities: clean_capabilities(snap.capabilities.clone()),
            fallback_policy: snap.fallback_policy,
            budget_limit_usd: snap.budget_limit_usd,
            max_tokens_per_task: snap.max_tokens_per_task,
        }
    }

    fn defines_selection(&self) -> bool {
        match self.mode {
            PolicyMode::Inherit => false,
            PolicyMode::Fixed => self.fixed_model.is_some(),
            PolicyMode::MagpieGroup => self.magpie_group.is_some(),
        }
    }
}

fn resolve_from_cache(
    req: &ResolvePolicyRequest,
    policy_map: &HashMap<(PolicyScopeKind, i32, String, PolicyPurpose), agent_model_policy::Model>,
    provider_map: &HashMap<i32, PolicyProviderSummary>,
    magpie_available: bool,
) -> EffectiveModelPolicy {
    let role_key = req
        .role_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    // Build ordered candidate slots strictly following:
    // ApprovedSnapshot > ProjectMember > ProjectDefault > GlobalTemplate > BotFallback (bot_brain/bot_work)
    let mut slots: Vec<(ResolutionLayerKind, i32, String, Option<LayerInput>)> = Vec::new();

    if let Some(ref snap) = req.approved_snapshot {
        slots.push((
            ResolutionLayerKind::ApprovedSnapshot,
            0,
            String::new(),
            Some(LayerInput::from_snapshot(snap)),
        ));
    }

    if let (Some(fid), Some(ref rk)) = (req.folder_id, &role_key) {
        let found = policy_map
            .get(&(PolicyScopeKind::ProjectMember, fid, rk.clone(), req.purpose))
            .map(|r| LayerInput::from_row(ResolutionLayerKind::ProjectMember, r));
        slots.push((ResolutionLayerKind::ProjectMember, fid, rk.clone(), found));
    }

    if let Some(fid) = req.folder_id {
        let found = policy_map
            .get(&(
                PolicyScopeKind::ProjectDefault,
                fid,
                String::new(),
                req.purpose,
            ))
            .map(|r| LayerInput::from_row(ResolutionLayerKind::ProjectDefault, r));
        slots.push((
            ResolutionLayerKind::ProjectDefault,
            fid,
            String::new(),
            found,
        ));
    }

    if let Some(ref rk) = role_key {
        let found = policy_map
            .get(&(PolicyScopeKind::GlobalTemplate, 0, rk.clone(), req.purpose))
            .map(|r| LayerInput::from_row(ResolutionLayerKind::GlobalTemplate, r));
        slots.push((ResolutionLayerKind::GlobalTemplate, 0, rk.clone(), found));
    } else if req.folder_id.is_some() {
        // Generic global template fallback (role_key = "") when resolving a project default.
        let found = policy_map
            .get(&(
                PolicyScopeKind::GlobalTemplate,
                0,
                String::new(),
                req.purpose,
            ))
            .map(|r| LayerInput::from_row(ResolutionLayerKind::GlobalTemplate, r));
        slots.push((
            ResolutionLayerKind::GlobalTemplate,
            0,
            String::new(),
            found,
        ));
    }

    if let Some(bid) = req.bot_id {
        let (scope_kind, layer_kind) = match req.purpose {
            PolicyPurpose::Brain => (PolicyScopeKind::BotBrain, ResolutionLayerKind::BotBrain),
            PolicyPurpose::Work => (PolicyScopeKind::BotWork, ResolutionLayerKind::BotWork),
        };
        let found = policy_map
            .get(&(scope_kind, bid, String::new(), req.purpose))
            .map(|r| LayerInput::from_row(layer_kind, r));
        slots.push((layer_kind, bid, String::new(), found));
    }

    // If neither folder_id nor role_key was set, still include generic global template
    // after bot-level policy as a final fallback.
    if req.folder_id.is_none() && role_key.is_none() {
        let found = policy_map
            .get(&(
                PolicyScopeKind::GlobalTemplate,
                0,
                String::new(),
                req.purpose,
            ))
            .map(|r| LayerInput::from_row(ResolutionLayerKind::GlobalTemplate, r));
        slots.push((
            ResolutionLayerKind::GlobalTemplate,
            0,
            String::new(),
            found,
        ));
    }

    // 1. Pick winning layer for model selection (highest-priority layer that is NOT inherit).
    let mut winning_idx: Option<usize> = None;
    for (idx, (_, _, _, input_opt)) in slots.iter().enumerate() {
        if let Some(input) = input_opt {
            if input.defines_selection() {
                winning_idx = Some(idx);
                break;
            }
        }
    }

    // 2. Strict intersection / minimum across ALL applicable present layers.
    let mut budget_cap_usd: Option<f64> = None;
    let mut max_tokens_cap: Option<i64> = None;
    let mut capabilities_intersection: Option<BTreeSet<String>> = None;

    for (_, _, _, input_opt) in &slots {
        let Some(input) = input_opt else { continue };
        if let Some(limit) = input.budget_limit_usd {
            budget_cap_usd = Some(match budget_cap_usd {
                Some(cur) => cur.min(limit),
                None => limit,
            });
        }
        if let Some(max_tok) = input.max_tokens_per_task {
            max_tokens_cap = Some(match max_tokens_cap {
                Some(cur) => cur.min(max_tok),
                None => max_tok,
            });
        }
        if let Some(ref caps) = input.capabilities {
            let incoming: BTreeSet<String> = caps.iter().cloned().collect();
            capabilities_intersection = Some(match capabilities_intersection {
                Some(cur) => cur.intersection(&incoming).cloned().collect(),
                None => incoming,
            });
        }
    }

    let effective_capabilities: Option<Vec<String>> =
        capabilities_intersection.map(|set| set.into_iter().collect());

    // 3. Build layer evaluation chain for inspection UI & auditing.
    let layer_chain: Vec<LayerEvaluation> = slots
        .iter()
        .enumerate()
        .map(|(idx, (layer, scope_id, rk, input_opt))| match input_opt {
            Some(input) => LayerEvaluation {
                layer: *layer,
                scope_id: *scope_id,
                role_key: rk.clone(),
                present: true,
                won_selection: winning_idx == Some(idx),
                mode: Some(input.mode),
                executor_agent_type: input.executor_agent_type.clone(),
                channel_kind: Some(input.channel_kind),
                provider_id: input.provider_id,
                fixed_model: input.fixed_model.clone(),
                magpie_group: input.magpie_group.clone(),
                reasoning_effort: input.reasoning_effort.clone(),
                capabilities: input.capabilities.clone(),
                fallback_policy: Some(input.fallback_policy),
                budget_limit_usd: input.budget_limit_usd,
                max_tokens_per_task: input.max_tokens_per_task,
            },
            None => LayerEvaluation {
                layer: *layer,
                scope_id: *scope_id,
                role_key: rk.clone(),
                present: false,
                won_selection: false,
                mode: None,
                executor_agent_type: None,
                channel_kind: None,
                provider_id: None,
                fixed_model: None,
                magpie_group: None,
                reasoning_effort: None,
                capabilities: None,
                fallback_policy: None,
                budget_limit_usd: None,
                max_tokens_per_task: None,
            },
        })
        .collect();

    let mut warnings: Vec<String> = Vec::new();
    if effective_capabilities.as_ref().is_some_and(Vec::is_empty) {
        warnings.push(
            "capabilities_empty_intersection: stricter layer policies intersected to an empty capability set"
                .into(),
        );
    }

    // 4. Fill inherited auxiliary fields (executor_agent_type, reasoning_effort) if the
    // winning layer omitted them, walking downward from the winner.
    let Some(win_i) = winning_idx else {
        warnings.push(
            "policy_unconfigured: no layer specifies a fixed model or routing group; staying explicitly unconfigured"
                .into(),
        );
        return EffectiveModelPolicy {
            purpose: req.purpose,
            configured: false,
            winning_scope: None,
            mode: PolicyMode::Inherit,
            executor_agent_type: None,
            channel_kind: None,
            provider_id: None,
            provider_name: None,
            fixed_model: None,
            magpie_group: None,
            reasoning_effort: None,
            capabilities: effective_capabilities,
            fallback_policy: FallbackPolicy::None,
            budget_cap_usd,
            max_tokens_cap,
            isolation_mode: IsolationMode::UnsupportedConcurrent,
            observable_guarantee: ObservableGuarantee::Unknown,
            receipt_preview: PolicyReceiptPreview {
                selected_model: None,
                approved_policy: "unconfigured".into(),
                observable_actual_model: "unknown".into(),
            },
            layer_chain,
            warnings,
        };
    };

    let winner = slots[win_i].3.as_ref().expect("winning slot present");

    let executor_agent_type = winner.executor_agent_type.clone().or_else(|| {
        slots[win_i + 1..]
            .iter()
            .filter_map(|(_, _, _, opt)| opt.as_ref()?.executor_agent_type.clone())
            .next()
    });
    let reasoning_effort = winner.reasoning_effort.clone().or_else(|| {
        slots[win_i + 1..]
            .iter()
            .filter_map(|(_, _, _, opt)| opt.as_ref()?.reasoning_effort.clone())
            .next()
    });

    let provider_summary = winner.provider_id.and_then(|pid| provider_map.get(&pid));
    let provider_name = provider_summary.map(|p| p.name.clone());
    if let Some(pid) = winner.provider_id {
        if provider_summary.is_none() {
            warnings.push(format!(
                "provider_not_found: referenced model_provider #{pid} no longer exists"
            ));
        }
    }

    if winner.channel_kind == PolicyChannelKind::Magpie && !magpie_available {
        warnings.push(
            "magpie_not_configured: policy targets a Magpie channel/group, but no Magpie provider is configured"
                .into(),
        );
    }

    // 5. Isolation & observable guarantee assessment.
    let assessment =
        isolation_capability_of(executor_agent_type.as_deref(), winner.channel_kind);

    let observable_guarantee = match winner.channel_kind {
        // Native CLI can NEVER be labeled VerifiedFixed.
        PolicyChannelKind::NativeCli => {
            warnings.push(
                "unverified_native_cli: native CLI model selection cannot be verified statically and restricts concurrent heterogeneous models"
                    .into(),
            );
            ObservableGuarantee::UnverifiedNativeCli
        }
        PolicyChannelKind::DirectProvider => match (winner.mode, assessment.isolation_mode) {
            (PolicyMode::Fixed, IsolationMode::SessionLevel | IsolationMode::ProcessEnv) => {
                ObservableGuarantee::VerifiedFixed
            }
            _ => {
                warnings.push(format!(
                    "isolation_unverified: {}",
                    assessment.reason
                ));
                ObservableGuarantee::Unknown
            }
        },
        PolicyChannelKind::Magpie => match (winner.mode, assessment.isolation_mode) {
            (PolicyMode::MagpieGroup, IsolationMode::SessionLevel | IsolationMode::ProcessEnv) => {
                ObservableGuarantee::RoutedGroup
            }
            (PolicyMode::Fixed, IsolationMode::SessionLevel | IsolationMode::ProcessEnv) => {
                ObservableGuarantee::VerifiedFixed
            }
            _ => {
                warnings.push(format!(
                    "isolation_unverified: {}",
                    assessment.reason
                ));
                ObservableGuarantee::Unknown
            }
        },
    };

    let selected_model = match winner.mode {
        PolicyMode::Fixed => winner.fixed_model.clone(),
        PolicyMode::MagpieGroup => winner
            .magpie_group
            .as_ref()
            .map(|g| format!("magpie:{g}")),
        PolicyMode::Inherit => None,
    };

    let approved_policy = format!(
        "{}:{}:{}",
        scope_label(winner.layer),
        mode_label(winner.mode),
        selected_model.as_deref().unwrap_or("none")
    );

    let observable_actual_model = match observable_guarantee {
        ObservableGuarantee::VerifiedFixed => winner
            .fixed_model
            .clone()
            .unwrap_or_else(|| "unknown".into()),
        ObservableGuarantee::RoutedGroup
        | ObservableGuarantee::UnverifiedNativeCli
        | ObservableGuarantee::Unknown => "unknown".into(),
    };

    EffectiveModelPolicy {
        purpose: req.purpose,
        configured: true,
        winning_scope: Some(winner.layer),
        mode: winner.mode,
        executor_agent_type,
        channel_kind: Some(winner.channel_kind),
        provider_id: winner.provider_id,
        provider_name,
        fixed_model: winner.fixed_model.clone(),
        magpie_group: winner.magpie_group.clone(),
        reasoning_effort,
        capabilities: effective_capabilities,
        fallback_policy: winner.fallback_policy,
        budget_cap_usd,
        max_tokens_cap,
        isolation_mode: assessment.isolation_mode,
        observable_guarantee,
        receipt_preview: PolicyReceiptPreview {
            selected_model,
            approved_policy,
            observable_actual_model,
        },
        layer_chain,
        warnings,
    }
}

async fn load_resolution_cache(
    conn: &DatabaseConnection,
) -> Result<
    (
        HashMap<(PolicyScopeKind, i32, String, PolicyPurpose), agent_model_policy::Model>,
        Vec<PolicyProviderSummary>,
        HashMap<i32, PolicyProviderSummary>,
    ),
    AppCommandError,
> {
    let rows = agent_model_policy::Entity::find()
        .order_by_asc(agent_model_policy::Column::Id)
        .all(conn)
        .await
        .db()?;
    let mut policy_map = HashMap::with_capacity(rows.len());
    for row in rows {
        policy_map.insert(
            (row.scope_kind, row.scope_id, row.role_key.clone(), row.purpose),
            row,
        );
    }

    let providers = model_provider::Entity::find()
        .order_by_asc(model_provider::Column::Id)
        .all(conn)
        .await
        .db()?;
    let summaries: Vec<PolicyProviderSummary> =
        providers.iter().map(to_provider_summary).collect();
    let provider_map: HashMap<i32, PolicyProviderSummary> =
        summaries.iter().cloned().map(|p| (p.id, p)).collect();

    Ok((policy_map, summaries, provider_map))
}

/// Resolve the effective model policy for a given scope & purpose with zero
/// external model calls.
pub async fn resolve_effective_policy(
    conn: &DatabaseConnection,
    req: ResolvePolicyRequest,
) -> Result<EffectiveModelPolicy, AppCommandError> {
    let (policy_map, summaries, provider_map) = load_resolution_cache(conn).await?;
    let magpie_available = summaries.iter().any(|p| p.is_magpie);
    Ok(resolve_from_cache(
        &req,
        &policy_map,
        &provider_map,
        magpie_available,
    ))
}

/// Verify whether two projects (`project_a`, `project_b`) can run concurrently
/// on `agent_type` without colliding on shared CLI config or mutating global
/// `agent_setting` rows.
///
/// Rejects concurrent heterogeneous model switching when
/// `isolation_mode == IsolationMode::UnsupportedConcurrent`.
pub async fn check_concurrent_project_isolation(
    conn: &DatabaseConnection,
    project_a: i32,
    project_b: i32,
    agent_type: &str,
) -> Result<ConcurrentIsolationCheck, AppCommandError> {
    let wire = agent_type.trim();
    if AgentType::from_wire(wire).is_none() {
        return Err(AppCommandError::invalid_input(format!(
            "unknown agent_type: {wire}"
        )));
    }

    let (policy_map, summaries, provider_map) = load_resolution_cache(conn).await?;
    let magpie_available = summaries.iter().any(|p| p.is_magpie);

    let eff_a = resolve_from_cache(
        &ResolvePolicyRequest {
            purpose: PolicyPurpose::Work,
            folder_id: Some(project_a),
            role_key: None,
            bot_id: None,
            approved_snapshot: None,
        },
        &policy_map,
        &provider_map,
        magpie_available,
    );
    let eff_b = resolve_from_cache(
        &ResolvePolicyRequest {
            purpose: PolicyPurpose::Work,
            folder_id: Some(project_b),
            role_key: None,
            bot_id: None,
            approved_snapshot: None,
        },
        &policy_map,
        &provider_map,
        magpie_available,
    );

    let channel_a = eff_a.channel_kind.unwrap_or(PolicyChannelKind::NativeCli);
    let channel_b = eff_b.channel_kind.unwrap_or(PolicyChannelKind::NativeCli);

    let assess_a = isolation_capability_of(Some(wire), channel_a);
    let assess_b = isolation_capability_of(Some(wire), channel_b);

    let model_a = eff_a.receipt_preview.selected_model.clone();
    let model_b = eff_b.receipt_preview.selected_model.clone();

    let combined_mode = if assess_a.isolation_mode == IsolationMode::UnsupportedConcurrent
        || assess_b.isolation_mode == IsolationMode::UnsupportedConcurrent
    {
        IsolationMode::UnsupportedConcurrent
    } else if assess_a.isolation_mode == IsolationMode::ProcessEnv
        || assess_b.isolation_mode == IsolationMode::ProcessEnv
    {
        IsolationMode::ProcessEnv
    } else {
        IsolationMode::SessionLevel
    };

    let heterogeneous = project_a != project_b
        && (model_a != model_b
            || eff_a.provider_id != eff_b.provider_id
            || channel_a != channel_b);

    if combined_mode == IsolationMode::UnsupportedConcurrent && heterogeneous {
        return Err(AppCommandError::invalid_input(format!(
            "concurrent_isolation_unsupported: cannot run heterogeneous models concurrently on {wire} for projects #{project_a} ({:?}) and #{project_b} ({:?}) when isolation_mode is unsupported_concurrent",
            model_a, model_b
        )));
    }

    Ok(ConcurrentIsolationCheck {
        allowed: true,
        agent_type: wire.to_string(),
        project_a_folder_id: project_a,
        project_b_folder_id: project_b,
        project_a_model: model_a,
        project_b_model: model_b,
        isolation_mode: combined_mode,
        reason: if combined_mode == IsolationMode::UnsupportedConcurrent {
            "homogeneous or same-project execution permitted; heterogeneous switching remains blocked".into()
        } else {
            "isolated per-session/process execution verified; no global agent_setting or shared CLI file mutation required".into()
        },
    })
}

// ── Overview Builder ────────────────────────────────────────────────────────

/// Build the Agent & Model Unified Management Center overview payload, grouping
/// Global PA, Global Role Templates, and Project Leads + Project Members
/// (filterable by `folder_id_filter`), with resolved Brain & Work summaries and
/// available Direct + optional Magpie providers.
pub async fn list_model_policy_overview(
    conn: &DatabaseConnection,
    folder_id_filter: Option<i32>,
) -> Result<ModelPolicyOverview, AppCommandError> {
    let (policy_map, all_providers, provider_map) = load_resolution_cache(conn).await?;

    let mut direct_providers = Vec::new();
    let mut magpie_providers = Vec::new();
    for p in all_providers {
        if p.is_magpie {
            magpie_providers.push(p);
        } else {
            direct_providers.push(p);
        }
    }
    let magpie_available = !magpie_providers.is_empty();

    // Available executors: standard ACP/gateway executors + any enabled in agent_setting.
    let mut executor_set: Vec<String> = vec![
        "claude_code".into(),
        "codex".into(),
        "open_code".into(),
        "gemini".into(),
        "deepseek".into(),
        "antigravity".into(),
    ];
    let agent_settings = agent_setting::Entity::find()
        .order_by_asc(agent_setting::Column::SortOrder)
        .all(conn)
        .await
        .db()?;
    for setting in agent_settings {
        if setting.enabled && !executor_set.contains(&setting.agent_type) {
            executor_set.push(setting.agent_type);
        }
    }

    // 1. Global Personal Agent (primary bot).
    let primary_bot = personal_agent::Entity::find()
        .filter(personal_agent::Column::Kind.eq(BotKind::Primary))
        .filter(personal_agent::Column::DeletedAt.is_null())
        .one(conn)
        .await
        .db()?;

    let global_pa = primary_bot.map(|bot| {
        let brain_policy = policy_map
            .get(&(
                PolicyScopeKind::BotBrain,
                bot.id,
                String::new(),
                PolicyPurpose::Brain,
            ))
            .cloned()
            .map(to_policy_row_view);
        let work_policy = policy_map
            .get(&(
                PolicyScopeKind::BotWork,
                bot.id,
                String::new(),
                PolicyPurpose::Work,
            ))
            .cloned()
            .map(to_policy_row_view);
        let brain_effective = resolve_from_cache(
            &ResolvePolicyRequest {
                purpose: PolicyPurpose::Brain,
                folder_id: None,
                role_key: None,
                bot_id: Some(bot.id),
                approved_snapshot: None,
            },
            &policy_map,
            &provider_map,
            magpie_available,
        );
        let work_effective = resolve_from_cache(
            &ResolvePolicyRequest {
                purpose: PolicyPurpose::Work,
                folder_id: None,
                role_key: None,
                bot_id: Some(bot.id),
                approved_snapshot: None,
            },
            &policy_map,
            &provider_map,
            magpie_available,
        );
        let label = bot_display_name(&bot);
        PolicyEntrySummary {
            entry_key: format!("global_pa:{}", bot.id),
            entry_kind: PolicyEntryKind::GlobalPa,
            label,
            subtitle: Some("Global Personal Agent".into()),
            folder_id: None,
            folder_name: None,
            bot_id: Some(bot.id),
            member_id: None,
            role_key: None,
            brain_scope_kind: PolicyScopeKind::BotBrain,
            work_scope_kind: PolicyScopeKind::BotWork,
            scope_id: bot.id,
            scope_role_key: String::new(),
            brain_policy,
            work_policy,
            brain_effective,
            work_effective,
        }
    });

    // 2. Global Role Templates (built-in 6 templates + any custom template keys in DB).
    let mut template_entries = Vec::new();
    let mut seen_template_keys = BTreeSet::new();
    for tmpl in default_team_templates() {
        seen_template_keys.insert(tmpl.role_key.clone());
        let brain_policy = policy_map
            .get(&(
                PolicyScopeKind::GlobalTemplate,
                0,
                tmpl.role_key.clone(),
                PolicyPurpose::Brain,
            ))
            .cloned()
            .map(to_policy_row_view);
        let work_policy = policy_map
            .get(&(
                PolicyScopeKind::GlobalTemplate,
                0,
                tmpl.role_key.clone(),
                PolicyPurpose::Work,
            ))
            .cloned()
            .map(to_policy_row_view);
        let brain_effective = resolve_from_cache(
            &ResolvePolicyRequest {
                purpose: PolicyPurpose::Brain,
                folder_id: None,
                role_key: Some(tmpl.role_key.clone()),
                bot_id: None,
                approved_snapshot: None,
            },
            &policy_map,
            &provider_map,
            magpie_available,
        );
        let work_effective = resolve_from_cache(
            &ResolvePolicyRequest {
                purpose: PolicyPurpose::Work,
                folder_id: None,
                role_key: Some(tmpl.role_key.clone()),
                bot_id: None,
                approved_snapshot: None,
            },
            &policy_map,
            &provider_map,
            magpie_available,
        );
        template_entries.push(PolicyEntrySummary {
            entry_key: format!("global_template:{}", tmpl.role_key),
            entry_kind: PolicyEntryKind::GlobalTemplate,
            label: tmpl.display_name,
            subtitle: Some(tmpl.role_title),
            folder_id: None,
            folder_name: None,
            bot_id: None,
            member_id: None,
            role_key: Some(tmpl.role_key.clone()),
            brain_scope_kind: PolicyScopeKind::GlobalTemplate,
            work_scope_kind: PolicyScopeKind::GlobalTemplate,
            scope_id: 0,
            scope_role_key: tmpl.role_key,
            brain_policy,
            work_policy,
            brain_effective,
            work_effective,
        });
    }

    // Include any extra custom global_template keys persisted in DB.
    let mut extra_keys: BTreeSet<String> = BTreeSet::new();
    for (scope_kind, _, rk, _) in policy_map.keys() {
        if *scope_kind == PolicyScopeKind::GlobalTemplate
            && !rk.is_empty()
            && !seen_template_keys.contains(rk)
        {
            extra_keys.insert(rk.clone());
        }
    }
    for rk in extra_keys {
        let brain_policy = policy_map
            .get(&(
                PolicyScopeKind::GlobalTemplate,
                0,
                rk.clone(),
                PolicyPurpose::Brain,
            ))
            .cloned()
            .map(to_policy_row_view);
        let work_policy = policy_map
            .get(&(
                PolicyScopeKind::GlobalTemplate,
                0,
                rk.clone(),
                PolicyPurpose::Work,
            ))
            .cloned()
            .map(to_policy_row_view);
        let brain_effective = resolve_from_cache(
            &ResolvePolicyRequest {
                purpose: PolicyPurpose::Brain,
                folder_id: None,
                role_key: Some(rk.clone()),
                bot_id: None,
                approved_snapshot: None,
            },
            &policy_map,
            &provider_map,
            magpie_available,
        );
        let work_effective = resolve_from_cache(
            &ResolvePolicyRequest {
                purpose: PolicyPurpose::Work,
                folder_id: None,
                role_key: Some(rk.clone()),
                bot_id: None,
                approved_snapshot: None,
            },
            &policy_map,
            &provider_map,
            magpie_available,
        );
        template_entries.push(PolicyEntrySummary {
            entry_key: format!("global_template:{rk}"),
            entry_kind: PolicyEntryKind::GlobalTemplate,
            label: rk.clone(),
            subtitle: None,
            folder_id: None,
            folder_name: None,
            bot_id: None,
            member_id: None,
            role_key: Some(rk.clone()),
            brain_scope_kind: PolicyScopeKind::GlobalTemplate,
            work_scope_kind: PolicyScopeKind::GlobalTemplate,
            scope_id: 0,
            scope_role_key: rk,
            brain_policy,
            work_policy,
            brain_effective,
            work_effective,
        });
    }

    // 3. Project Teams (Project Lead + Project Members), optionally filtered by folder_id.
    let mut team_query = project_team::Entity::find().order_by_asc(project_team::Column::Id);
    if let Some(fid) = folder_id_filter {
        team_query = team_query.filter(project_team::Column::FolderId.eq(fid));
    }
    let teams = team_query.all(conn).await.db()?;

    let mut projects = Vec::with_capacity(teams.len());
    for team in teams {
        let folder_row = folder::Entity::find_by_id(team.folder_id)
            .one(conn)
            .await
            .db()?;
        let folder_name = folder_row
            .as_ref()
            .map(|f| f.name.clone())
            .unwrap_or_else(|| format!("Project #{}", team.folder_id));
        let folder_path = folder_row
            .as_ref()
            .map(|f| f.path.clone())
            .unwrap_or_else(|| team.folder_path_snapshot.clone());

        let lead_bot = personal_agent::Entity::find_by_id(team.lead_bot_id)
            .one(conn)
            .await
            .db()?;
        let lead_label = lead_bot
            .as_ref()
            .map(bot_display_name)
            .unwrap_or_else(|| format!("Lead #{}", team.lead_bot_id));

        let lead_brain_policy = policy_map
            .get(&(
                PolicyScopeKind::ProjectDefault,
                team.folder_id,
                String::new(),
                PolicyPurpose::Brain,
            ))
            .cloned()
            .map(to_policy_row_view);
        let lead_work_policy = policy_map
            .get(&(
                PolicyScopeKind::ProjectDefault,
                team.folder_id,
                String::new(),
                PolicyPurpose::Work,
            ))
            .cloned()
            .map(to_policy_row_view);
        let lead_brain_effective = resolve_from_cache(
            &ResolvePolicyRequest {
                purpose: PolicyPurpose::Brain,
                folder_id: Some(team.folder_id),
                role_key: None,
                bot_id: Some(team.lead_bot_id),
                approved_snapshot: None,
            },
            &policy_map,
            &provider_map,
            magpie_available,
        );
        let lead_work_effective = resolve_from_cache(
            &ResolvePolicyRequest {
                purpose: PolicyPurpose::Work,
                folder_id: Some(team.folder_id),
                role_key: None,
                bot_id: Some(team.lead_bot_id),
                approved_snapshot: None,
            },
            &policy_map,
            &provider_map,
            magpie_available,
        );

        let lead = PolicyEntrySummary {
            entry_key: format!("project_lead:{}", team.folder_id),
            entry_kind: PolicyEntryKind::ProjectLead,
            label: lead_label,
            subtitle: Some(format!("{folder_name} · Project Default")),
            folder_id: Some(team.folder_id),
            folder_name: Some(folder_name.clone()),
            bot_id: Some(team.lead_bot_id),
            member_id: None,
            role_key: None,
            brain_scope_kind: PolicyScopeKind::ProjectDefault,
            work_scope_kind: PolicyScopeKind::ProjectDefault,
            scope_id: team.folder_id,
            scope_role_key: String::new(),
            brain_policy: lead_brain_policy,
            work_policy: lead_work_policy,
            brain_effective: lead_brain_effective,
            work_effective: lead_work_effective,
        };

        let member_rows = project_team_member::Entity::find()
            .filter(project_team_member::Column::TeamId.eq(team.id))
            .order_by_asc(project_team_member::Column::SortOrder)
            .order_by_asc(project_team_member::Column::Id)
            .all(conn)
            .await
            .db()?;

        let mut members = Vec::with_capacity(member_rows.len());
        for member in member_rows {
            let brain_policy = policy_map
                .get(&(
                    PolicyScopeKind::ProjectMember,
                    team.folder_id,
                    member.role_key.clone(),
                    PolicyPurpose::Brain,
                ))
                .cloned()
                .map(to_policy_row_view);
            let work_policy = policy_map
                .get(&(
                    PolicyScopeKind::ProjectMember,
                    team.folder_id,
                    member.role_key.clone(),
                    PolicyPurpose::Work,
                ))
                .cloned()
                .map(to_policy_row_view);
            let brain_effective = resolve_from_cache(
                &ResolvePolicyRequest {
                    purpose: PolicyPurpose::Brain,
                    folder_id: Some(team.folder_id),
                    role_key: Some(member.role_key.clone()),
                    bot_id: member.bot_id,
                    approved_snapshot: None,
                },
                &policy_map,
                &provider_map,
                magpie_available,
            );
            let work_effective = resolve_from_cache(
                &ResolvePolicyRequest {
                    purpose: PolicyPurpose::Work,
                    folder_id: Some(team.folder_id),
                    role_key: Some(member.role_key.clone()),
                    bot_id: member.bot_id,
                    approved_snapshot: None,
                },
                &policy_map,
                &provider_map,
                magpie_available,
            );
            let label = member
                .nickname
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| member.display_name.clone());
            members.push(PolicyEntrySummary {
                entry_key: format!("project_member:{}:{}", team.folder_id, member.role_key),
                entry_kind: PolicyEntryKind::ProjectMember,
                label,
                subtitle: Some(member.role_key.clone()),
                folder_id: Some(team.folder_id),
                folder_name: Some(folder_name.clone()),
                bot_id: member.bot_id,
                member_id: Some(member.id),
                role_key: Some(member.role_key.clone()),
                brain_scope_kind: PolicyScopeKind::ProjectMember,
                work_scope_kind: PolicyScopeKind::ProjectMember,
                scope_id: team.folder_id,
                scope_role_key: member.role_key,
                brain_policy,
                work_policy,
                brain_effective,
                work_effective,
            });
        }

        projects.push(ProjectPolicyGroup {
            folder_id: team.folder_id,
            folder_name,
            folder_path,
            team_enabled: team.enabled,
            lead_bot_id: team.lead_bot_id,
            lead,
            members,
        });
    }

    Ok(ModelPolicyOverview {
        folder_id_filter,
        global_pa,
        global_templates: template_entries,
        projects,
        direct_providers,
        magpie_providers,
        magpie_available,
        available_executors: executor_set,
    })
}

// ── Unit & Integration Tests ────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use chrono::Utc;
    use sea_orm::{
        ActiveModelTrait, ActiveValue::NotSet, ConnectionTrait, Database, DatabaseConnection,
        DbBackend, EntityTrait, QueryOrder, Set, Statement,
    };
    use sea_orm_migration::MigratorTrait;

    use super::*;
    use crate::db::entities::folder::{self, FolderKind};
    use crate::db::entities::personal_agent::{self, BotKind};
    use crate::db::entities::personal_agent_dispatch::{self, DispatchMode, DispatchState};
    use crate::db::migration::Migrator;
    use crate::personal_agent::team::service::{enable_project_team, EnableProjectTeamRequest};

    async fn setup_memory_db() -> DatabaseConnection {
        let conn = Database::connect("sqlite::memory:").await.expect("sqlite");
        conn.execute(Statement::from_string(
            DbBackend::Sqlite,
            "PRAGMA foreign_keys=ON;".to_owned(),
        ))
        .await
        .expect("pragma");
        Migrator::up(&conn, None).await.expect("migrate");
        conn
    }

    async fn insert_bot(
        conn: &DatabaseConnection,
        name: &str,
        kind: BotKind,
    ) -> personal_agent::Model {
        let now = Utc::now();
        personal_agent::ActiveModel {
            id: NotSet,
            name: Set(name.into()),
            avatar: Set("{}".into()),
            agent_type: Set(Some("claude_code".into())),
            agent_options: Set(Some("{}".into())),
            label_snapshot: Set(Some(
                r#"{"agent":"Claude Code","mode":null,"options":[]}"#.into(),
            )),
            settings: Set("{}".into()),
            workdir: Set(None),
            folder_id: Set(None),
            revision: Set(0),
            created_at: Set(now),
            updated_at: Set(now),
            kind: Set(kind),
            uid: Set(Some(format!("bot-{}", uuid::Uuid::new_v4()))),
            sort_order: Set(0),
            pinned_at: Set(None),
            section: Set(None),
            hidden: Set(false),
            muted: Set(false),
            unread_mark: Set(false),
            notify: Set(true),
            deleted_at: Set(None),
            work_agent_type: Set("claude_code".into()),
            work_agent_options: Set("{}".into()),
            work_label_snapshot: Set(r#"{"agent":"Claude Code","mode":null,"options":[]}"#.into()),
            work_instructions: Set(None),
            seed_persona: Set(None),
            seed_version: Set(0),
            workdir_ready: Set(false),
            legacy_assistant_id: Set(None),
            legacy_assistant_uid: Set(None),
        }
        .insert(conn)
        .await
        .expect("insert bot")
    }

    async fn insert_folder(conn: &DatabaseConnection, name: &str, path: &str) -> folder::Model {
        let now = Utc::now();
        folder::ActiveModel {
            id: NotSet,
            name: Set(name.into()),
            path: Set(path.into()),
            git_branch: Set(Some("main".into())),
            default_agent_type: Set(None),
            last_opened_at: Set(now),
            created_at: Set(now),
            updated_at: Set(now),
            is_open: Set(true),
            sort_order: Set(0),
            color: Set("blue".into()),
            parent_id: Set(None),
            kind: Set(FolderKind::Regular),
            alias: Set(None),
            group_id: Set(None),
            deleted_at: Set(None),
        }
        .insert(conn)
        .await
        .expect("insert folder")
    }

    async fn insert_direct_provider(
        conn: &DatabaseConnection,
        name: &str,
        preset_id: Option<&str>,
        url: &str,
    ) -> model_provider::Model {
        let now = Utc::now();
        model_provider::ActiveModel {
            id: NotSet,
            name: Set(name.into()),
            api_url: Set(url.into()),
            api_key: Set("sk-test-secret".into()),
            agent_types_json: Set("[]".into()),
            agent_type: Set(String::new()),
            model: Set(None),
            endpoints_json: Set(format!(
                r#"[{{"protocol":"anthropic_messages","baseUrl":"{url}"}}]"#
            )),
            models_json: Set(Some(
                r#"[{"id":"deepseek-reasoner"},{"id":"gpt-5.4"}]"#.into(),
            )),
            preset_id: Set(preset_id.map(str::to_string)),
            created_at: Set(now),
            updated_at: Set(now),
        }
        .insert(conn)
        .await
        .expect("insert provider")
    }

    async fn insert_agent_setting(
        conn: &DatabaseConnection,
        agent_type: &str,
        model: &str,
    ) -> agent_setting::Model {
        let now = Utc::now();
        agent_setting::ActiveModel {
            id: NotSet,
            agent_type: Set(agent_type.into()),
            registry_id: Set(agent_type.into()),
            enabled: Set(true),
            sort_order: Set(0),
            installed_version: Set(None),
            env_json: Set(None),
            model_provider_id: Set(None),
            model_provider_protocol: Set(None),
            model_provider_model: Set(Some(model.into())),
            created_at: Set(now),
            updated_at: Set(now),
        }
        .insert(conn)
        .await
        .expect("insert agent_setting")
    }

    #[tokio::test]
    async fn four_layer_priority_and_strict_budget_capability_intersection() {
        let conn = setup_memory_db().await;
        let provider =
            insert_direct_provider(&conn, "DeepSeek Direct", Some("deepseek"), "https://api.deepseek.com")
                .await;
        let folder = insert_folder(&conn, "alpha", "/tmp/alpha").await;
        let bot = insert_bot(&conn, "ReiBot", BotKind::Worker).await;

        // Unconfigured stays explicitly unconfigured — never silently guesses a model!
        let unconfigured = resolve_effective_policy(
            &conn,
            ResolvePolicyRequest {
                purpose: PolicyPurpose::Work,
                folder_id: Some(folder.id),
                role_key: Some("rei".into()),
                bot_id: Some(bot.id),
                approved_snapshot: None,
            },
        )
        .await
        .unwrap();
        assert!(!unconfigured.configured);
        assert_eq!(unconfigured.winning_scope, None);
        assert_eq!(unconfigured.fixed_model, None);
        assert_eq!(unconfigured.observable_guarantee, ObservableGuarantee::Unknown);
        assert_eq!(unconfigured.receipt_preview.observable_actual_model, "unknown");

        // Layer 5 fallback: bot_work
        upsert_policy(
            &conn,
            UpsertModelPolicyRequest {
                scope_kind: PolicyScopeKind::BotWork,
                scope_id: bot.id,
                role_key: String::new(),
                purpose: PolicyPurpose::Work,
                mode: PolicyMode::Fixed,
                executor_agent_type: Some("claude_code".into()),
                channel_kind: PolicyChannelKind::DirectProvider,
                provider_id: Some(provider.id),
                fixed_model: Some("bot-fallback-model".into()),
                magpie_group: None,
                reasoning_effort: Some("low".into()),
                capabilities: Some(vec!["read".into(), "write".into(), "shell".into(), "net".into()]),
                fallback_policy: FallbackPolicy::None,
                budget_limit_usd: Some(20.0),
                max_tokens_per_task: Some(500_000),
            },
        )
        .await
        .unwrap();

        let from_bot = resolve_effective_policy(
            &conn,
            ResolvePolicyRequest {
                purpose: PolicyPurpose::Work,
                folder_id: Some(folder.id),
                role_key: Some("rei".into()),
                bot_id: Some(bot.id),
                approved_snapshot: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(from_bot.winning_scope, Some(ResolutionLayerKind::BotWork));
        assert_eq!(from_bot.fixed_model.as_deref(), Some("bot-fallback-model"));

        // Layer 4: GlobalTemplate beats BotWork
        upsert_policy(
            &conn,
            UpsertModelPolicyRequest {
                scope_kind: PolicyScopeKind::GlobalTemplate,
                scope_id: 0,
                role_key: "rei".into(),
                purpose: PolicyPurpose::Work,
                mode: PolicyMode::Fixed,
                executor_agent_type: Some("claude_code".into()),
                channel_kind: PolicyChannelKind::DirectProvider,
                provider_id: Some(provider.id),
                fixed_model: Some("deepseek-chat".into()),
                magpie_group: None,
                reasoning_effort: Some("medium".into()),
                capabilities: Some(vec!["read".into(), "write".into(), "shell".into()]),
                fallback_policy: FallbackPolicy::ExplicitOnly,
                budget_limit_usd: Some(10.0),
                max_tokens_per_task: Some(200_000),
            },
        )
        .await
        .unwrap();

        let from_tmpl = resolve_effective_policy(
            &conn,
            ResolvePolicyRequest {
                purpose: PolicyPurpose::Work,
                folder_id: Some(folder.id),
                role_key: Some("rei".into()),
                bot_id: Some(bot.id),
                approved_snapshot: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(
            from_tmpl.winning_scope,
            Some(ResolutionLayerKind::GlobalTemplate)
        );
        assert_eq!(from_tmpl.fixed_model.as_deref(), Some("deepseek-chat"));
        assert_eq!(from_tmpl.budget_cap_usd, Some(10.0));
        assert_eq!(from_tmpl.max_tokens_cap, Some(200_000));

        // Layer 3: ProjectDefault beats GlobalTemplate and tightens budget/capabilities
        upsert_policy(
            &conn,
            UpsertModelPolicyRequest {
                scope_kind: PolicyScopeKind::ProjectDefault,
                scope_id: folder.id,
                role_key: String::new(),
                purpose: PolicyPurpose::Work,
                mode: PolicyMode::Fixed,
                executor_agent_type: Some("codex".into()),
                channel_kind: PolicyChannelKind::DirectProvider,
                provider_id: Some(provider.id),
                fixed_model: Some("gpt-5.4".into()),
                magpie_group: None,
                reasoning_effort: Some("high".into()),
                capabilities: Some(vec!["read".into(), "write".into()]),
                fallback_policy: FallbackPolicy::None,
                budget_limit_usd: Some(4.5),
                max_tokens_per_task: Some(120_000),
            },
        )
        .await
        .unwrap();

        let from_proj = resolve_effective_policy(
            &conn,
            ResolvePolicyRequest {
                purpose: PolicyPurpose::Work,
                folder_id: Some(folder.id),
                role_key: Some("rei".into()),
                bot_id: Some(bot.id),
                approved_snapshot: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(
            from_proj.winning_scope,
            Some(ResolutionLayerKind::ProjectDefault)
        );
        assert_eq!(from_proj.fixed_model.as_deref(), Some("gpt-5.4"));
        assert_eq!(from_proj.budget_cap_usd, Some(4.5));
        assert_eq!(from_proj.max_tokens_cap, Some(120_000));
        assert_eq!(
            from_proj.capabilities,
            Some(vec!["read".to_string(), "write".to_string()])
        );

        // Layer 2: ProjectMember beats ProjectDefault for model, but CANNOT loosen
        // ProjectDefault's tighter budget/token/capability caps!
        upsert_policy(
            &conn,
            UpsertModelPolicyRequest {
                scope_kind: PolicyScopeKind::ProjectMember,
                scope_id: folder.id,
                role_key: "rei".into(),
                purpose: PolicyPurpose::Work,
                mode: PolicyMode::Fixed,
                executor_agent_type: Some("claude_code".into()),
                channel_kind: PolicyChannelKind::DirectProvider,
                provider_id: Some(provider.id),
                fixed_model: Some("deepseek-reasoner".into()),
                magpie_group: None,
                reasoning_effort: Some("high".into()),
                capabilities: Some(vec!["read".into(), "write".into(), "shell".into()]),
                fallback_policy: FallbackPolicy::ExplicitOnly,
                budget_limit_usd: Some(50.0), // looser than 4.5 -> must clamp to 4.5
                max_tokens_per_task: Some(900_000), // looser than 120_000 -> must clamp to 120_000
            },
        )
        .await
        .unwrap();

        let from_member = resolve_effective_policy(
            &conn,
            ResolvePolicyRequest {
                purpose: PolicyPurpose::Work,
                folder_id: Some(folder.id),
                role_key: Some("rei".into()),
                bot_id: Some(bot.id),
                approved_snapshot: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(
            from_member.winning_scope,
            Some(ResolutionLayerKind::ProjectMember)
        );
        assert_eq!(from_member.fixed_model.as_deref(), Some("deepseek-reasoner"));
        assert_eq!(from_member.budget_cap_usd, Some(4.5));
        assert_eq!(from_member.max_tokens_cap, Some(120_000));
        assert_eq!(
            from_member.capabilities,
            Some(vec!["read".to_string(), "write".to_string()])
        );
        assert_eq!(
            from_member.observable_guarantee,
            ObservableGuarantee::VerifiedFixed
        );
        assert_eq!(
            from_member.receipt_preview.observable_actual_model,
            "deepseek-reasoner"
        );

        // Layer 1: ApprovedSnapshot beats ProjectMember and further tightens caps.
        let from_snap = resolve_effective_policy(
            &conn,
            ResolvePolicyRequest {
                purpose: PolicyPurpose::Work,
                folder_id: Some(folder.id),
                role_key: Some("rei".into()),
                bot_id: Some(bot.id),
                approved_snapshot: Some(ApprovedPolicySnapshot {
                    mode: PolicyMode::Fixed,
                    executor_agent_type: Some("codex".into()),
                    channel_kind: PolicyChannelKind::DirectProvider,
                    provider_id: Some(provider.id),
                    fixed_model: Some("gpt-5.4-snapshot".into()),
                    magpie_group: None,
                    reasoning_effort: Some("high".into()),
                    capabilities: Some(vec!["read".into()]),
                    fallback_policy: FallbackPolicy::None,
                    budget_limit_usd: Some(2.0),
                    max_tokens_per_task: Some(80_000),
                }),
            },
        )
        .await
        .unwrap();
        assert_eq!(
            from_snap.winning_scope,
            Some(ResolutionLayerKind::ApprovedSnapshot)
        );
        assert_eq!(from_snap.fixed_model.as_deref(), Some("gpt-5.4-snapshot"));
        assert_eq!(from_snap.budget_cap_usd, Some(2.0));
        assert_eq!(from_snap.max_tokens_cap, Some(80_000));
        assert_eq!(from_snap.capabilities, Some(vec!["read".to_string()]));
        assert_eq!(from_snap.layer_chain.len(), 5);
        assert!(from_snap.layer_chain[0].won_selection);
    }

    #[tokio::test]
    async fn works_cleanly_with_zero_magpie_providers_configured() {
        let conn = setup_memory_db().await;
        let deepseek_provider =
            insert_direct_provider(&conn, "DeepSeek API", Some("deepseek"), "https://api.deepseek.com")
                .await;
        let openai_provider =
            insert_direct_provider(&conn, "OpenAI Direct", Some("openai"), "https://api.openai.com/v1")
                .await;
        let pa = insert_bot(&conn, "Codeg PA", BotKind::Primary).await;

        upsert_policy(
            &conn,
            UpsertModelPolicyRequest {
                scope_kind: PolicyScopeKind::BotBrain,
                scope_id: pa.id,
                role_key: String::new(),
                purpose: PolicyPurpose::Brain,
                mode: PolicyMode::Fixed,
                executor_agent_type: Some("claude_code".into()),
                channel_kind: PolicyChannelKind::DirectProvider,
                provider_id: Some(deepseek_provider.id),
                fixed_model: Some("deepseek-reasoner".into()),
                magpie_group: None,
                reasoning_effort: Some("high".into()),
                capabilities: None,
                fallback_policy: FallbackPolicy::None,
                budget_limit_usd: Some(5.0),
                max_tokens_per_task: None,
            },
        )
        .await
        .unwrap();

        upsert_policy(
            &conn,
            UpsertModelPolicyRequest {
                scope_kind: PolicyScopeKind::BotWork,
                scope_id: pa.id,
                role_key: String::new(),
                purpose: PolicyPurpose::Work,
                mode: PolicyMode::Fixed,
                executor_agent_type: Some("codex".into()),
                channel_kind: PolicyChannelKind::DirectProvider,
                provider_id: Some(openai_provider.id),
                fixed_model: Some("gpt-5.4".into()),
                magpie_group: None,
                reasoning_effort: Some("medium".into()),
                capabilities: None,
                fallback_policy: FallbackPolicy::ExplicitOnly,
                budget_limit_usd: Some(12.0),
                max_tokens_per_task: Some(250_000),
            },
        )
        .await
        .unwrap();

        let overview = list_model_policy_overview(&conn, None).await.unwrap();
        assert!(!overview.magpie_available);
        assert!(overview.magpie_providers.is_empty());
        assert_eq!(overview.direct_providers.len(), 2);

        let global_pa = overview.global_pa.expect("global pa present");
        assert!(global_pa.brain_effective.configured);
        assert_eq!(
            global_pa.brain_effective.fixed_model.as_deref(),
            Some("deepseek-reasoner")
        );
        assert_eq!(
            global_pa.brain_effective.observable_guarantee,
            ObservableGuarantee::VerifiedFixed
        );
        assert!(global_pa.brain_effective.warnings.is_empty());

        assert!(global_pa.work_effective.configured);
        assert_eq!(global_pa.work_effective.fixed_model.as_deref(), Some("gpt-5.4"));
        assert_eq!(
            global_pa.work_effective.observable_guarantee,
            ObservableGuarantee::VerifiedFixed
        );
        assert!(global_pa.work_effective.warnings.is_empty());
    }

    #[tokio::test]
    async fn isolated_projects_on_same_cli_never_mutate_agent_setting_or_running_dispatch() {
        let conn = setup_memory_db().await;
        let provider =
            insert_direct_provider(&conn, "Gateway", Some("deepseek"), "https://api.example.com")
                .await;
        let global_setting =
            insert_agent_setting(&conn, "claude_code", "original-global-model").await;

        let lead = insert_bot(&conn, "Lead", BotKind::Worker).await;
        let folder_a = insert_folder(&conn, "proj-a", "/tmp/proj-a").await;
        let folder_b = insert_folder(&conn, "proj-b", "/tmp/proj-b").await;

        enable_project_team(
            &conn,
            EnableProjectTeamRequest {
                folder_id: folder_a.id,
                lead_bot_id: lead.id,
                role_keys: vec!["rei".into()],
                enabled: Some(true),
            },
        )
        .await
        .unwrap();
        enable_project_team(
            &conn,
            EnableProjectTeamRequest {
                folder_id: folder_b.id,
                lead_bot_id: lead.id,
                role_keys: vec!["rei".into()],
                enabled: Some(true),
            },
        )
        .await
        .unwrap();

        // Configure Project A on claude_code -> deepseek-reasoner
        upsert_policy(
            &conn,
            UpsertModelPolicyRequest {
                scope_kind: PolicyScopeKind::ProjectDefault,
                scope_id: folder_a.id,
                role_key: String::new(),
                purpose: PolicyPurpose::Work,
                mode: PolicyMode::Fixed,
                executor_agent_type: Some("claude_code".into()),
                channel_kind: PolicyChannelKind::DirectProvider,
                provider_id: Some(provider.id),
                fixed_model: Some("deepseek-reasoner".into()),
                magpie_group: None,
                reasoning_effort: None,
                capabilities: None,
                fallback_policy: FallbackPolicy::None,
                budget_limit_usd: Some(5.0),
                max_tokens_per_task: None,
            },
        )
        .await
        .unwrap();

        // Record a running dispatch for Project A with frozen approved policy snapshot.
        let frozen_snapshot = ApprovedPolicySnapshot {
            mode: PolicyMode::Fixed,
            executor_agent_type: Some("claude_code".into()),
            channel_kind: PolicyChannelKind::DirectProvider,
            provider_id: Some(provider.id),
            fixed_model: Some("deepseek-reasoner".into()),
            magpie_group: None,
            reasoning_effort: None,
            capabilities: None,
            fallback_policy: FallbackPolicy::None,
            budget_limit_usd: Some(5.0),
            max_tokens_per_task: None,
        };
        let now = Utc::now();
        let dispatch_a = personal_agent_dispatch::ActiveModel {
            id: NotSet,
            mode: Set(DispatchMode::Task),
            work_snapshot: Set(serde_json::to_string(&frozen_snapshot).unwrap()),
            folder_id: Set(Some(folder_a.id)),
            deliverable: Set(None),
            title: Set("Project A task".into()),
            prompt: Set("Implement feature A".into()),
            work_task_id: Set(None),
            conversation_id: Set(None),
            connection_id: Set(None),
            state: Set(DispatchState::Running),
            result_excerpt: Set(None),
            error: Set(None),
            origin_batch_id: Set(None),
            source_batch_id: Set(None),
            on_done: Set(None),
            turns: Set(1),
            followup: Set(None),
            created_at: Set(now),
            updated_at: Set(now),
            finished_at: Set(None),
            round_op_id: Set(None),
            bot_id: Set(Some(lead.id)),
            origin_bot_id: Set(None),
            origin_row_id: Set(None),
            thread_id: Set(None),
            for_input: Set(None),
            done_when: Set(None),
            pr_fix: Set(None),
            is_check: Set(false),
            replaces_id: Set(None),
            replaces_run_seq: Set(None),
            replaced_by: Set(None),
            bundle_version: Set(None),
            delivered_version: Set(None),
            sending_version: Set(None),
            sending_op: Set(None),
            sending_run_seq: Set(None),
            send_failed_version: Set(None),
            notes: Set(None),
        }
        .insert(&conn)
        .await
        .expect("insert dispatch");

        // Now mutate Project B on the SAME CLI (claude_code) to a completely different model (gpt-5.4).
        upsert_policy(
            &conn,
            UpsertModelPolicyRequest {
                scope_kind: PolicyScopeKind::ProjectDefault,
                scope_id: folder_b.id,
                role_key: String::new(),
                purpose: PolicyPurpose::Work,
                mode: PolicyMode::Fixed,
                executor_agent_type: Some("claude_code".into()),
                channel_kind: PolicyChannelKind::DirectProvider,
                provider_id: Some(provider.id),
                fixed_model: Some("gpt-5.4".into()),
                magpie_group: None,
                reasoning_effort: None,
                capabilities: None,
                fallback_policy: FallbackPolicy::None,
                budget_limit_usd: Some(8.0),
                max_tokens_per_task: None,
            },
        )
        .await
        .unwrap();

        // 1. Project A's running dispatch snapshot is untouched in DB.
        let reloaded_dispatch = personal_agent_dispatch::Entity::find_by_id(dispatch_a.id)
            .one(&conn)
            .await
            .unwrap()
            .unwrap();
        let reloaded_snap: ApprovedPolicySnapshot =
            serde_json::from_str(&reloaded_dispatch.work_snapshot).unwrap();
        assert_eq!(reloaded_snap, frozen_snapshot);

        // 2. Project A's next-turn effective config is untouched.
        let eff_a = resolve_effective_policy(
            &conn,
            ResolvePolicyRequest {
                purpose: PolicyPurpose::Work,
                folder_id: Some(folder_a.id),
                role_key: None,
                bot_id: None,
                approved_snapshot: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(eff_a.fixed_model.as_deref(), Some("deepseek-reasoner"));

        // 3. Project B resolves to its own fixed model.
        let eff_b = resolve_effective_policy(
            &conn,
            ResolvePolicyRequest {
                purpose: PolicyPurpose::Work,
                folder_id: Some(folder_b.id),
                role_key: None,
                bot_id: None,
                approved_snapshot: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(eff_b.fixed_model.as_deref(), Some("gpt-5.4"));

        // 4. Global `agent_setting` table is 100% untouched.
        let all_settings = agent_setting::Entity::find()
            .order_by_asc(agent_setting::Column::Id)
            .all(&conn)
            .await
            .unwrap();
        assert_eq!(all_settings.len(), 1);
        assert_eq!(all_settings[0].id, global_setting.id);
        assert_eq!(
            all_settings[0].model_provider_model.as_deref(),
            Some("original-global-model")
        );

        // 5. Concurrent project isolation check allows distinct fixed models on claude_code.
        let check =
            check_concurrent_project_isolation(&conn, folder_a.id, folder_b.id, "claude_code")
                .await
                .expect("session-level isolation allows concurrent heterogeneous models");
        assert!(check.allowed);
        assert_eq!(check.isolation_mode, IsolationMode::SessionLevel);
        assert_eq!(check.project_a_model.as_deref(), Some("deepseek-reasoner"));
        assert_eq!(check.project_b_model.as_deref(), Some("gpt-5.4"));
    }

    #[tokio::test]
    async fn native_cli_cannot_be_verified_fixed_and_rejects_concurrent_heterogeneous_switching() {
        let conn = setup_memory_db().await;
        let folder_a = insert_folder(&conn, "native-a", "/tmp/native-a").await;
        let folder_b = insert_folder(&conn, "native-b", "/tmp/native-b").await;

        let assess = isolation_capability_of(Some("claude_code"), PolicyChannelKind::NativeCli);
        assert_eq!(assess.isolation_mode, IsolationMode::UnsupportedConcurrent);
        assert!(!assess.supports_concurrent_heterogeneous_models);
        assert_eq!(
            assess.default_observable_guarantee,
            ObservableGuarantee::UnverifiedNativeCli
        );

        upsert_policy(
            &conn,
            UpsertModelPolicyRequest {
                scope_kind: PolicyScopeKind::ProjectDefault,
                scope_id: folder_a.id,
                role_key: String::new(),
                purpose: PolicyPurpose::Work,
                mode: PolicyMode::Fixed,
                executor_agent_type: Some("claude_code".into()),
                channel_kind: PolicyChannelKind::NativeCli,
                provider_id: None,
                fixed_model: Some("model-alpha".into()),
                magpie_group: None,
                reasoning_effort: None,
                capabilities: None,
                fallback_policy: FallbackPolicy::None,
                budget_limit_usd: None,
                max_tokens_per_task: None,
            },
        )
        .await
        .unwrap();

        upsert_policy(
            &conn,
            UpsertModelPolicyRequest {
                scope_kind: PolicyScopeKind::ProjectDefault,
                scope_id: folder_b.id,
                role_key: String::new(),
                purpose: PolicyPurpose::Work,
                mode: PolicyMode::Fixed,
                executor_agent_type: Some("claude_code".into()),
                channel_kind: PolicyChannelKind::NativeCli,
                provider_id: None,
                fixed_model: Some("model-beta".into()),
                magpie_group: None,
                reasoning_effort: None,
                capabilities: None,
                fallback_policy: FallbackPolicy::None,
                budget_limit_usd: None,
                max_tokens_per_task: None,
            },
        )
        .await
        .unwrap();

        let eff_a = resolve_effective_policy(
            &conn,
            ResolvePolicyRequest {
                purpose: PolicyPurpose::Work,
                folder_id: Some(folder_a.id),
                role_key: None,
                bot_id: None,
                approved_snapshot: None,
            },
        )
        .await
        .unwrap();
        assert_ne!(
            eff_a.observable_guarantee,
            ObservableGuarantee::VerifiedFixed
        );
        assert_eq!(
            eff_a.observable_guarantee,
            ObservableGuarantee::UnverifiedNativeCli
        );
        assert_eq!(eff_a.isolation_mode, IsolationMode::UnsupportedConcurrent);
        assert_eq!(eff_a.receipt_preview.observable_actual_model, "unknown");
        assert!(eff_a
            .warnings
            .iter()
            .any(|w| w.contains("unverified_native_cli")));

        // Concurrent heterogeneous switching MUST be rejected!
        let err =
            check_concurrent_project_isolation(&conn, folder_a.id, folder_b.id, "claude_code")
                .await
                .expect_err("must reject concurrent heterogeneous native_cli models");
        assert!(
            err.to_string().contains("concurrent_isolation_unsupported"),
            "unexpected error: {err}"
        );
    }

    #[tokio::test]
    async fn file_backed_sqlite_migration_is_idempotent_and_persists_policies() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join("agent_model_policy_test.db");
        let url = format!("sqlite://{}?mode=rwc", db_path.display());

        let conn = Database::connect(&url).await.expect("connect file sqlite");
        Migrator::up(&conn, None).await.expect("first migrate up");
        // Re-running Migrator::up is idempotent.
        Migrator::up(&conn, None).await.expect("second migrate up");

        let saved = upsert_policy(
            &conn,
            UpsertModelPolicyRequest {
                scope_kind: PolicyScopeKind::GlobalTemplate,
                scope_id: 0,
                role_key: "rei".into(),
                purpose: PolicyPurpose::Work,
                mode: PolicyMode::Fixed,
                executor_agent_type: Some("codex".into()),
                channel_kind: PolicyChannelKind::DirectProvider,
                provider_id: None,
                fixed_model: Some("gpt-5.4".into()),
                magpie_group: None,
                reasoning_effort: Some("high".into()),
                capabilities: Some(vec!["read".into(), "write".into()]),
                fallback_policy: FallbackPolicy::None,
                budget_limit_usd: Some(6.0),
                max_tokens_per_task: Some(150_000),
            },
        )
        .await
        .expect("upsert policy");
        assert_eq!(saved.fixed_model.as_deref(), Some("gpt-5.4"));

        // Upserting same unique key updates in place instead of duplicating.
        let updated = upsert_policy(
            &conn,
            UpsertModelPolicyRequest {
                scope_kind: PolicyScopeKind::GlobalTemplate,
                scope_id: 0,
                role_key: "rei".into(),
                purpose: PolicyPurpose::Work,
                mode: PolicyMode::Fixed,
                executor_agent_type: Some("codex".into()),
                channel_kind: PolicyChannelKind::DirectProvider,
                provider_id: None,
                fixed_model: Some("deepseek-reasoner".into()),
                magpie_group: None,
                reasoning_effort: Some("high".into()),
                capabilities: Some(vec!["read".into()]),
                fallback_policy: FallbackPolicy::ExplicitOnly,
                budget_limit_usd: Some(3.0),
                max_tokens_per_task: Some(100_000),
            },
        )
        .await
        .expect("update policy");
        assert_eq!(updated.id, saved.id);
        assert_eq!(updated.fixed_model.as_deref(), Some("deepseek-reasoner"));

        let deleted = delete_policy(
            &conn,
            DeleteModelPolicyRequest {
                id: Some(updated.id),
                scope_kind: None,
                scope_id: None,
                role_key: None,
                purpose: None,
            },
        )
        .await
        .expect("delete policy");
        assert!(deleted);
    }
}
