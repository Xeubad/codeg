use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

/// Memory layer of an [`Model`] row in the 4-layer agent memory architecture.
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
pub enum ExperienceLayer {
    #[sea_orm(string_value = "l1_global")]
    L1Global,
    #[sea_orm(string_value = "l2_project")]
    L2Project,
    #[sea_orm(string_value = "l3_member")]
    L3Member,
    #[sea_orm(string_value = "l4_task")]
    L4Task,
}

/// Lifecycle state of an [`Model`] row.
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
pub enum ExperienceStatus {
    #[sea_orm(string_value = "candidate")]
    Candidate,
    #[sea_orm(string_value = "confirmed")]
    Confirmed,
    #[sea_orm(string_value = "needs_review")]
    NeedsReview,
    #[sea_orm(string_value = "revoked")]
    Revoked,
    #[sea_orm(string_value = "deleted")]
    Deleted,
}

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "agent_experience")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i32,
    #[sea_orm(column_type = "Text")]
    pub experience_uid: String,
    pub version: i32,
    pub layer: ExperienceLayer,
    pub folder_id: Option<i32>,
    pub member_id: Option<i32>,
    pub bot_id: Option<i32>,
    #[sea_orm(column_type = "Text")]
    pub module_scope: String,
    #[sea_orm(column_type = "Text")]
    pub task_type: String,
    #[sea_orm(column_type = "Text")]
    pub keywords_json: String,
    #[sea_orm(column_type = "Text")]
    pub title: String,
    #[sea_orm(column_type = "Text")]
    pub body: String,
    #[sea_orm(column_type = "Text")]
    pub applicability: String,
    pub status: ExperienceStatus,
    pub source_task_id: Option<i32>,
    pub source_round: Option<i32>,
    #[sea_orm(column_type = "Text", nullable)]
    pub evidence_ref_json: Option<String>,
    pub cross_project_allowed: bool,
    pub private_marked: bool,
    pub superseded_by_version: Option<i32>,
    pub created_at: DateTimeUtc,
    pub updated_at: DateTimeUtc,
    pub revoked_at: Option<DateTimeUtc>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
