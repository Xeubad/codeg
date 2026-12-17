use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .alter_table(
                Table::alter()
                    .table(PersonalAgentPlanStep::Table)
                    // The work config a cross-assistant step was approved
                    // with (its work agent and options, its standing
                    // instructions). The step goes out on that config and
                    // not a silently changed one: if it differs when the
                    // step comes up, the step waits for the owner to
                    // confirm it again. NULL = a row from before this
                    // column, or a step with no work config of another
                    // assistant's to bind.
                    .add_column(
                        ColumnDef::new(PersonalAgentPlanStep::WorkSnapshot)
                            .text()
                            .null(),
                    )
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .alter_table(
                Table::alter()
                    .table(PersonalAgentPlanStep::Table)
                    .drop_column(PersonalAgentPlanStep::WorkSnapshot)
                    .to_owned(),
            )
            .await
    }
}

#[derive(DeriveIden)]
enum PersonalAgentPlanStep {
    Table,
    WorkSnapshot,
}
