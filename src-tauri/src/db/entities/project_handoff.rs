use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, EnumIter, DeriveActiveEnum, Serialize, Deserialize,
)]
#[sea_orm(rs_type = "String", db_type = "String(StringLen::None)")]
#[serde(rename_all = "snake_case")]
pub enum HandoffState {
    #[sea_orm(string_value = "draft")]
    Draft,
    #[sea_orm(string_value = "handed_off")]
    HandedOff,
    #[sea_orm(string_value = "accepted")]
    Accepted,
    #[sea_orm(string_value = "superseded")]
    Superseded,
    #[sea_orm(string_value = "canceled")]
    Canceled,
}

/// Editable, versioned Scheme B handoff card from a Global PA to a Project Lead.
#[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
#[sea_orm(table_name = "project_handoff")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i32,
    #[sea_orm(column_type = "Text")]
    pub handoff_uid: String,
    pub version: i32,
    pub folder_id: i32,
    pub source_bot_id: Option<i32>,
    pub source_row_id: Option<i32>,
    pub target_lead_bot_id: i32,
    #[sea_orm(column_type = "Text")]
    pub title: String,
    #[sea_orm(column_type = "Text")]
    pub goal: String,
    #[sea_orm(column_type = "Text")]
    pub constraints_json: String,
    #[sea_orm(column_type = "Text")]
    pub non_goals_json: String,
    #[sea_orm(column_type = "Text")]
    pub acceptance_json: String,
    #[sea_orm(column_type = "Text")]
    pub allowed_materials_json: String,
    #[sea_orm(column_type = "Text")]
    pub approval_scope_json: String,
    pub plan_id: Option<i32>,
    pub state: HandoffState,
    pub created_at: DateTimeUtc,
    pub updated_at: DateTimeUtc,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
