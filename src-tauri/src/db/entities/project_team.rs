use sea_orm::entity::prelude::*;

/// Project-scoped team strictly bound to a single top-level regular `folder.id`.
#[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
#[sea_orm(table_name = "project_team")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i32,
    #[sea_orm(unique)]
    pub folder_id: i32,
    #[sea_orm(column_type = "Text")]
    pub folder_path_snapshot: String,
    pub enabled: bool,
    pub lead_bot_id: i32,
    pub template_version: i32,
    pub created_at: DateTimeUtc,
    pub updated_at: DateTimeUtc,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
