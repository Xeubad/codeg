use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        if !manager
            .has_column("personal_agent_plan_step", "base_branch")
            .await?
        {
            manager
                .alter_table(
                    Table::alter()
                        .table(PersonalAgentPlanStep::Table)
                        .add_column(
                            ColumnDef::new(PersonalAgentPlanStep::BaseBranch)
                                .text()
                                .null(),
                        )
                        .to_owned(),
                )
                .await?;
        }
        if !manager
            .has_column("personal_agent_plan_step", "base_sha")
            .await?
        {
            manager
                .alter_table(
                    Table::alter()
                        .table(PersonalAgentPlanStep::Table)
                        .add_column(ColumnDef::new(PersonalAgentPlanStep::BaseSha).text().null())
                        .to_owned(),
                )
                .await?;
        }
        if !manager
            .has_column("personal_agent_plan_step", "base_dirty")
            .await?
        {
            manager
                .alter_table(
                    Table::alter()
                        .table(PersonalAgentPlanStep::Table)
                        .add_column(
                            ColumnDef::new(PersonalAgentPlanStep::BaseDirty)
                                .boolean()
                                .not_null()
                                .default(false),
                        )
                        .to_owned(),
                )
                .await?;
        }
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for (name, col) in [
            ("base_dirty", PersonalAgentPlanStep::BaseDirty),
            ("base_sha", PersonalAgentPlanStep::BaseSha),
            ("base_branch", PersonalAgentPlanStep::BaseBranch),
        ] {
            if manager.has_column("personal_agent_plan_step", name).await? {
                manager
                    .alter_table(
                        Table::alter()
                            .table(PersonalAgentPlanStep::Table)
                            .drop_column(col)
                            .to_owned(),
                    )
                    .await?;
            }
        }
        Ok(())
    }
}

#[derive(DeriveIden)]
enum PersonalAgentPlanStep {
    Table,
    BaseBranch,
    BaseSha,
    BaseDirty,
}

#[cfg(test)]
mod tests {
    use sea_orm::{ConnectionTrait, Database, DbBackend, Statement};
    use sea_orm_migration::MigratorTrait;

    use crate::db::migration::Migrator;
    use crate::db::service::personal_agent_plan_service as psvc;

    #[tokio::test]
    async fn adds_git_baseline_columns_idempotently_with_safe_defaults() {
        let conn = Database::connect("sqlite::memory:").await.expect("db");
        conn.execute(Statement::from_string(
            DbBackend::Sqlite,
            "PRAGMA foreign_keys=ON;".to_owned(),
        ))
        .await
        .expect("foreign_keys");

        let idx = <Migrator as MigratorTrait>::migrations()
            .iter()
            .position(|m| m.name().contains("m20261219_000001_plan_step_git_baseline"))
            .expect("migration is registered");
        Migrator::up(&conn, Some(idx as u32))
            .await
            .expect("pre-baseline migrations");

        let at = "'2026-12-18T00:00:00Z'";
        for sql in [
            format!(
                "INSERT INTO personal_agent (id, name, avatar, kind, created_at, updated_at, \
                 work_agent_type, work_agent_options, work_label_snapshot) \
                 VALUES (1, 'Primary', '{{}}', 'primary', {at}, {at}, 'claude_code', '{{}}', \
                 '{{\"agent\":\"Claude Code\",\"mode\":null,\"options\":[]}}')"
            ),
            format!(
                "INSERT INTO personal_agent_plan (id, bot_id, title, state, created_at, updated_at) \
                 VALUES (10, 1, 'Pre-baseline plan', 'draft', {at}, {at})"
            ),
            format!(
                "INSERT INTO personal_agent_plan_step \
                 (id, plan_id, seq, title, target_kind, target_id, target_name, mode, \
                  project_id, deliverable, prompt, depends_on, state, confirmed, \
                  created_at, updated_at) VALUES \
                 (101, 10, 1, 'Task step', 'own', 1, 'Primary', 'task', NULL, 'change', 'Fix', '[]', 'pending', FALSE, {at}, {at})"
            ),
        ] {
            conn.execute_unprepared(&sql)
                .await
                .unwrap_or_else(|e| panic!("{sql}: {e}"));
        }

        Migrator::up(&conn, None).await.expect("upgrade");
        Migrator::up(&conn, None).await.expect("idempotent upgrade");

        let steps = psvc::steps_of(&conn, 10).await.expect("read steps");
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0].base_branch, None);
        assert_eq!(steps[0].base_sha, None);
        assert!(!steps[0].base_dirty);
    }
}
