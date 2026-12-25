use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "agent_experience_recall_log")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i32,
    pub dispatch_id: i32,
    pub conversation_id: Option<i32>,
    #[sea_orm(column_type = "Text")]
    pub experience_uid: String,
    pub version: i32,
    pub tokens_estimated: i64,
    pub recalled_at: DateTimeUtc,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
