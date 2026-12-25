use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

/// Scope layer of an [`Model`] row in the 4-layer model-policy hierarchy.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    EnumIter,
    DeriveActiveEnum,
    Serialize,
    Deserialize,
)]
#[sea_orm(rs_type = "String", db_type = "String(StringLen::None)")]
#[serde(rename_all = "snake_case")]
pub enum PolicyScopeKind {
    #[sea_orm(string_value = "global_template")]
    GlobalTemplate,
    #[sea_orm(string_value = "project_default")]
    ProjectDefault,
    #[sea_orm(string_value = "project_member")]
    ProjectMember,
    #[sea_orm(string_value = "bot_brain")]
    BotBrain,
    #[sea_orm(string_value = "bot_work")]
    BotWork,
}

/// Whether the policy applies to the assistant's conversational brain or its
/// dispatched work sessions.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    EnumIter,
    DeriveActiveEnum,
    Serialize,
    Deserialize,
)]
#[sea_orm(rs_type = "String", db_type = "String(StringLen::None)")]
#[serde(rename_all = "snake_case")]
pub enum PolicyPurpose {
    #[sea_orm(string_value = "brain")]
    Brain,
    #[sea_orm(string_value = "work")]
    Work,
}

/// Selection mode (Scheme C): inherit from lower layer, pin an explicit fixed
/// model, or delegate routing to an optional Magpie routing group.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    EnumIter,
    DeriveActiveEnum,
    Serialize,
    Deserialize,
)]
#[sea_orm(rs_type = "String", db_type = "String(StringLen::None)")]
#[serde(rename_all = "snake_case")]
pub enum PolicyMode {
    #[sea_orm(string_value = "inherit")]
    Inherit,
    #[sea_orm(string_value = "fixed")]
    Fixed,
    #[sea_orm(string_value = "magpie_group")]
    MagpieGroup,
}

/// Model transport channel backing the executor.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    EnumIter,
    DeriveActiveEnum,
    Serialize,
    Deserialize,
)]
#[sea_orm(rs_type = "String", db_type = "String(StringLen::None)")]
#[serde(rename_all = "snake_case")]
pub enum PolicyChannelKind {
    #[sea_orm(string_value = "direct_provider")]
    DirectProvider,
    #[sea_orm(string_value = "magpie")]
    Magpie,
    #[sea_orm(string_value = "native_cli")]
    NativeCli,
}

/// Allowed fallback behaviour when the primary model/channel cannot serve a call.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    EnumIter,
    DeriveActiveEnum,
    Serialize,
    Deserialize,
)]
#[sea_orm(rs_type = "String", db_type = "String(StringLen::None)")]
#[serde(rename_all = "snake_case")]
pub enum FallbackPolicy {
    #[sea_orm(string_value = "none")]
    None,
    #[sea_orm(string_value = "explicit_only")]
    ExplicitOnly,
    #[sea_orm(string_value = "approved_group")]
    ApprovedGroup,
}

/// Scoped model & executor policy row. Saving or editing rows here NEVER
/// mutates global `agent_setting` rows, shared CLI files, or running dispatches.
#[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
#[sea_orm(table_name = "agent_model_policy")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i32,
    pub scope_kind: PolicyScopeKind,
    pub scope_id: i32,
    #[sea_orm(column_type = "Text")]
    pub role_key: String,
    pub purpose: PolicyPurpose,
    pub mode: PolicyMode,
    #[sea_orm(column_type = "Text", nullable)]
    pub executor_agent_type: Option<String>,
    pub channel_kind: PolicyChannelKind,
    pub provider_id: Option<i32>,
    #[sea_orm(column_type = "Text", nullable)]
    pub fixed_model: Option<String>,
    #[sea_orm(column_type = "Text", nullable)]
    pub magpie_group: Option<String>,
    #[sea_orm(column_type = "Text", nullable)]
    pub reasoning_effort: Option<String>,
    #[sea_orm(column_type = "Text", nullable)]
    pub capabilities_json: Option<String>,
    pub fallback_policy: FallbackPolicy,
    pub budget_limit_usd: Option<f64>,
    pub max_tokens_per_task: Option<i64>,
    pub created_at: DateTimeUtc,
    pub updated_at: DateTimeUtc,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
