use sea_orm::entity::prelude::*;

/// A role member within a `project_team`. `bot_id = None` denotes `待配置`.
#[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
#[sea_orm(table_name = "project_team_member")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i32,
    pub team_id: i32,
    #[sea_orm(column_type = "Text")]
    pub role_key: String,
    #[sea_orm(column_type = "Text")]
    pub display_name: String,
    #[sea_orm(column_type = "Text", nullable)]
    pub nickname: Option<String>,
    #[sea_orm(column_type = "Text", nullable)]
    pub avatar_json: Option<String>,
    #[sea_orm(column_type = "Text")]
    pub duties: String,
    #[sea_orm(column_type = "Text")]
    pub non_goals: String,
    #[sea_orm(column_type = "Text")]
    pub work_instructions: String,
    pub bot_id: Option<i32>,
    pub enabled: bool,
    pub template_version: i32,
    pub custom_edited: bool,
    pub sort_order: i32,
    pub created_at: DateTimeUtc,
    pub updated_at: DateTimeUtc,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
