use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, EnumIter, DeriveActiveEnum, Serialize, Deserialize,
)]
#[sea_orm(rs_type = "String", db_type = "String(StringLen::None)")]
#[serde(rename_all = "snake_case")]
pub enum SubsessionPhase {
    #[sea_orm(string_value = "investigate")]
    Investigate,
    #[sea_orm(string_value = "implement")]
    Implement,
    #[sea_orm(string_value = "verify")]
    Verify,
    #[sea_orm(string_value = "review")]
    Review,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, EnumIter, DeriveActiveEnum, Serialize, Deserialize,
)]
#[sea_orm(rs_type = "String", db_type = "String(StringLen::None)")]
#[serde(rename_all = "snake_case")]
pub enum SubsessionStatus {
    #[sea_orm(string_value = "running")]
    Running,
    #[sea_orm(string_value = "done")]
    Done,
    #[sea_orm(string_value = "failed")]
    Failed,
    #[sea_orm(string_value = "canceled")]
    Canceled,
}

/// Short verifiable sub-session phase inside a single plan step / dispatch.
#[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
#[sea_orm(table_name = "plan_step_subsession")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i32,
    pub plan_id: i32,
    pub step_id: i32,
    pub dispatch_id: Option<i32>,
    pub member_id: Option<i32>,
    pub phase: SubsessionPhase,
    pub conversation_id: Option<i32>,
    pub status: SubsessionStatus,
    #[sea_orm(column_type = "Text", nullable)]
    pub summary: Option<String>,
    #[sea_orm(column_type = "Text", nullable)]
    pub diff_ref: Option<String>,
    #[sea_orm(column_type = "Text", nullable)]
    pub command_results_json: Option<String>,
    #[sea_orm(column_type = "Text", nullable)]
    pub unverified_json: Option<String>,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub created_at: DateTimeUtc,
    pub updated_at: DateTimeUtc,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
