use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        if manager
            .has_column("personal_agent_plan_step", "work_snapshot")
            .await?
        {
            return Ok(());
        }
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

#[cfg(test)]
mod tests {
    use sea_orm::{ConnectOptions, ConnectionTrait, Database, DatabaseConnection, DbBackend, Statement};
    use sea_orm_migration::MigratorTrait;

    use crate::db::entities::personal_agent_plan::PlanState;
    use crate::db::entities::personal_agent_plan_step::{StepState, TargetKind};
    use crate::db::migration::Migrator;
    use crate::db::service::{personal_agent_plan_service as psvc, personal_agent_service as svc};
    use crate::db::AppDatabase;
    use crate::personal_agent::engine::PersonalAgentEngine;

    async fn count_query(conn: &DatabaseConnection, sql: &str) -> i64 {
        conn.query_one(Statement::from_string(DbBackend::Sqlite, sql.to_owned()))
            .await
            .unwrap_or_else(|e| panic!("{sql}: {e}"))
            .expect("count row")
            .try_get::<i64>("", "n")
            .expect("count value")
    }

    async fn plan_step_schema(conn: &DatabaseConnection) -> Vec<(String, String, i64)> {
        conn.query_all(Statement::from_string(
            DbBackend::Sqlite,
            "SELECT name, type, \"notnull\" FROM pragma_table_info('personal_agent_plan_step') \
             ORDER BY cid"
                .to_owned(),
        ))
        .await
        .expect("pragma_table_info")
        .into_iter()
        .map(|row| {
            (
                row.try_get::<String>("", "name").expect("col name"),
                row.try_get::<String>("", "type").expect("col type"),
                row.try_get::<i64>("", "notnull").expect("col notnull"),
            )
        })
        .collect()
    }

    #[tokio::test]
    async fn upgrades_pre_snapshot_rows_and_restarts_cleanly() {
        let conn = Database::connect("sqlite::memory:").await.expect("db");
        conn.execute(Statement::from_string(
            DbBackend::Sqlite,
            "PRAGMA foreign_keys=ON;".to_owned(),
        ))
        .await
        .expect("foreign_keys");

        let idx = <Migrator as MigratorTrait>::migrations()
            .iter()
            .position(|m| m.name().contains("m20261211_000001_plan_step_work_snapshot"))
            .expect("migration is registered");
        Migrator::up(&conn, Some(idx as u32))
            .await
            .expect("pre-snapshot migrations");

        let at = "'2026-12-10T00:00:00Z'";
        for sql in [
            format!(
                "INSERT INTO personal_agent (id, name, avatar, kind, created_at, updated_at, \
                 work_agent_type, work_agent_options, work_label_snapshot) VALUES \
                 (1, 'Primary', '{{}}', 'primary', {at}, {at}, 'claude_code', '{{}}', \
                  '{{\"agent\":\"Claude Code\",\"mode\":null,\"options\":[]}}'), \
                 (2, 'DocMember', '{{}}', 'worker', {at}, {at}, 'codex', '{{}}', \
                  '{{\"agent\":\"Codex\",\"mode\":null,\"options\":[]}}')"
            ),
            format!(
                "INSERT INTO personal_agent_plan (id, bot_id, title, state, created_at, updated_at) \
                 VALUES (10, 1, 'Legacy upgrade plan', 'running', {at}, {at})"
            ),
            format!(
                "INSERT INTO personal_agent_plan_step \
                 (id, plan_id, seq, title, target_kind, target_id, target_name, mode, \
                  project_id, deliverable, prompt, depends_on, state, confirmed, \
                  created_at, updated_at) VALUES \
                 (101, 10, 1, 'Own step', 'own', 1, 'Primary', 'chat', NULL, NULL, 'Do own', '[]', 'pending', TRUE, {at}, {at}), \
                 (102, 10, 2, 'Pure message', 'bot', 2, 'DocMember', NULL, NULL, NULL, 'Ask DocMember', '[]', 'pending', TRUE, {at}, {at}), \
                 (103, 10, 3, 'Legacy cross task', 'bot', 2, 'DocMember', 'task', NULL, 'change', 'Fix README', '[]', 'pending', TRUE, {at}, {at})"
            ),
        ] {
            conn.execute_unprepared(&sql)
                .await
                .unwrap_or_else(|e| panic!("{sql}: {e}"));
        }

        Migrator::up(&conn, None).await.expect("upgrade");
        // Idempotent second call.
        Migrator::up(&conn, None).await.expect("idempotent upgrade");

        let tmp = tempfile::tempdir().expect("tempdir");
        let engine = PersonalAgentEngine::new_for_test(
            AppDatabase { conn: conn.clone() },
            tmp.path().to_path_buf(),
        );
        let steps = psvc::steps_of(&conn, 10).await.expect("read steps");
        assert_eq!(steps.len(), 3);
        assert_eq!(steps[0].target_kind, TargetKind::Own);
        assert_eq!(steps[0].work_snapshot, None);
        assert_eq!(steps[1].target_kind, TargetKind::Bot);
        assert_eq!(steps[1].mode, None);
        assert_eq!(steps[1].work_snapshot, None);
        assert_eq!(steps[2].target_kind, TargetKind::Bot);
        assert_eq!(steps[2].mode.as_deref(), Some("task"));
        assert_eq!(steps[2].work_snapshot, None);

        let view = engine.plan_view(10).await.expect("plan view");
        assert_eq!(view.steps.len(), 3);
        assert_eq!(
            view.steps[2].agent_type, None,
            "must not fabricate historical agent defaults for legacy missing-snapshot rows"
        );
        assert_eq!(view.steps[2].work_model, None);
        assert_eq!(view.steps[2].work_snapshot_hash, None);

        // Simulate restart with a fresh engine over the same upgraded DB.
        let restarted = PersonalAgentEngine::new_for_test(
            AppDatabase { conn: conn.clone() },
            tmp.path().to_path_buf(),
        );
        let steps_after = psvc::steps_of(&conn, 10).await.expect("re-read steps");
        assert_eq!(steps_after.len(), 3);
        assert!(steps_after.iter().all(|s| s.work_snapshot.is_none()));
        let view_after = restarted.plan_view(10).await.expect("restarted plan view");
        assert_eq!(view_after.steps[2].agent_type, None);
        assert_eq!(view_after.steps[2].work_model, None);
    }

    #[tokio::test]
    async fn upgrades_file_backed_sqlite_db_across_close_reopen_and_idempotent_remigration() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let db_path = tmp.path().join("legacy-codeg.db");
        let db_url = format!(
            "sqlite://{}?mode=rwc",
            db_path.to_string_lossy().replace('\\', "/")
        );

        let idx = <Migrator as MigratorTrait>::migrations()
            .iter()
            .position(|m| m.name().contains("m20261211_000001_plan_step_work_snapshot"))
            .expect("migration is registered");

        // Phase 1: Build exact pre-migration schema on disk, seed legacy rows,
        // run the real upgrade, and fully close/drop all connections.
        {
            let mut opts = ConnectOptions::new(db_url.clone());
            opts.max_connections(1)
                .min_connections(1)
                .sqlx_logging(false);
            let conn = Database::connect(opts).await.expect("open legacy file db");
            conn.execute(Statement::from_string(
                DbBackend::Sqlite,
                "PRAGMA foreign_keys=ON;".to_owned(),
            ))
            .await
            .expect("foreign_keys");

            Migrator::up(&conn, Some(idx as u32))
                .await
                .expect("pre-snapshot migrations");

            assert_eq!(
                count_query(
                    &conn,
                    "SELECT COUNT(*) AS n FROM pragma_table_info('personal_agent_plan_step') \
                     WHERE name = 'work_snapshot'"
                )
                .await,
                0,
                "work_snapshot column must not exist before this migration"
            );

            let at = "'2026-12-10T00:00:00Z'";
            for sql in [
                format!(
                    "INSERT INTO personal_agent (id, name, avatar, kind, created_at, updated_at, \
                     work_agent_type, work_agent_options, work_label_snapshot) VALUES \
                     (1, 'Primary', '{{}}', 'primary', {at}, {at}, 'claude_code', '{{}}', \
                      '{{\"agent\":\"Claude Code\",\"mode\":null,\"options\":[]}}'), \
                     (2, 'DocMember', '{{}}', 'worker', {at}, {at}, 'codex', \
                      '{{\"config_values\":{{\"model\":\"gpt-5.3-codex\"}}}}', \
                      '{{\"agent\":\"Codex\",\"mode\":null,\"options\":[{{\"id\":\"model\",\"kind\":\"select\",\"name\":\"Model\",\"value_label\":\"gpt-5.3-codex\"}}]}}')"
                ),
                format!(
                    "INSERT INTO personal_agent_plan (id, bot_id, title, state, created_at, updated_at) \
                     VALUES (10, 1, 'Legacy file-backed plan', 'running', {at}, {at})"
                ),
                format!(
                    "INSERT INTO personal_agent_plan_step \
                     (id, plan_id, seq, title, target_kind, target_id, target_name, mode, \
                      project_id, deliverable, prompt, depends_on, state, confirmed, \
                      created_at, updated_at) VALUES \
                     (101, 10, 1, 'Own task step', 'own', 1, 'Primary', 'task', NULL, NULL, 'Run own task', '[]', 'pending', FALSE, {at}, {at}), \
                     (102, 10, 2, 'Pure bot message', 'bot', 2, 'DocMember', NULL, NULL, NULL, 'Ask DocMember', '[]', 'pending', FALSE, {at}, {at}), \
                     (103, 10, 3, 'Legacy cross task', 'bot', 2, 'DocMember', 'task', NULL, 'change', 'Fix README', '[]', 'pending', TRUE, {at}, {at})"
                ),
            ] {
                conn.execute_unprepared(&sql)
                    .await
                    .unwrap_or_else(|e| panic!("{sql}: {e}"));
            }

            Migrator::up(&conn, None)
                .await
                .expect("upgrade file-backed db");

            conn.close()
                .await
                .expect("close initial file-backed db connection");
        }

        // Phase 2: Verify persisted SQLite file on disk, reopen via a brand-new
        // connection, and boot a fresh PersonalAgentEngine in an isolated dir.
        let file_meta = std::fs::metadata(&db_path).expect("sqlite db file exists on disk");
        assert!(file_meta.is_file());
        assert!(
            file_meta.len() > 0,
            "upgraded sqlite db file must be non-empty"
        );

        let conn2 = Database::connect(&db_url)
            .await
            .expect("reopen file-backed db");
        conn2
            .execute(Statement::from_string(
                DbBackend::Sqlite,
                "PRAGMA foreign_keys=ON;".to_owned(),
            ))
            .await
            .expect("foreign_keys on reopened db");

        let reopened_dir = tmp.path().join("pa-reopened");
        std::fs::create_dir_all(&reopened_dir).expect("create reopened pa workdir");
        let engine = PersonalAgentEngine::new_for_test(
            AppDatabase {
                conn: conn2.clone(),
            },
            reopened_dir,
        );

        // Verify all historical rows and plan ownership survived intact.
        let primary = svc::get_bot_any(&conn2, 1)
            .await
            .expect("read primary")
            .expect("primary exists");
        assert_eq!(primary.name, "Primary");
        let worker = svc::get_bot_any(&conn2, 2)
            .await
            .expect("read worker")
            .expect("worker exists");
        assert_eq!(worker.name, "DocMember");
        assert_eq!(worker.work_agent_type, "codex");

        let plan = psvc::get(&conn2, 10)
            .await
            .expect("read plan")
            .expect("plan exists");
        assert_eq!(plan.bot_id, primary.id);
        assert_eq!(plan.title, "Legacy file-backed plan");
        assert_eq!(plan.state, PlanState::Running);

        let steps = psvc::steps_of(&conn2, 10).await.expect("read steps");
        assert_eq!(steps.len(), 3);
        assert!(
            steps.iter().all(|s| s.work_snapshot.is_none()),
            "all 3 legacy steps must have work_snapshot == None"
        );
        assert_eq!(steps[0].target_kind, TargetKind::Own);
        assert_eq!(steps[0].mode.as_deref(), Some("task"));
        assert_eq!(steps[1].target_kind, TargetKind::Bot);
        assert_eq!(steps[1].mode, None);
        assert_eq!(steps[2].target_kind, TargetKind::Bot);
        assert_eq!(steps[2].mode.as_deref(), Some("task"));
        assert_eq!(steps[2].deliverable.as_deref(), Some("change"));
        assert!(steps[2].confirmed);

        // Verify plan_view / step_view does not fabricate defaults for the legacy
        // cross-assistant step and refuses a whole-plan approval_version.
        let view = engine.plan_view(10).await.expect("plan view");
        assert_eq!(view.steps.len(), 3);
        assert_eq!(view.steps[0].target_kind, TargetKind::Own);
        assert_eq!(view.steps[0].mode.as_deref(), Some("task"));
        let own_approval_version = view.steps[0].approval_version.clone();
        assert!(
            own_approval_version.is_some(),
            "legacy self task step must preserve its approval_version"
        );
        assert_eq!(view.steps[1].target_kind, TargetKind::Bot);
        assert_eq!(view.steps[1].mode, None);
        let msg_approval_version = view.steps[1].approval_version.clone();
        assert!(
            msg_approval_version.is_some(),
            "legacy pure bot message step must preserve its approval_version"
        );
        assert_eq!(
            view.steps[2].agent_type, None,
            "must not fabricate agent_type for missing-snapshot legacy cross-assistant step"
        );
        assert_eq!(
            view.steps[2].work_model, None,
            "must not fabricate work_model from live worker config before bounce"
        );
        assert_eq!(view.steps[2].work_snapshot_hash, None);
        assert_eq!(view.steps[2].approval_version, None);
        assert_eq!(
            view.approval_version, None,
            "plan with missing-snapshot cross-assistant step must not expose approval_version"
        );

        // Trigger advance_plan -> start_step -> send_step via a plan-level goal
        // update (leaves all step rows untouched during apply_update, then runs
        // advance_plan(10)). Step 3 is marked confirmed=true with work_snapshot=None
        // and must bounce back to Pending + !confirmed with 0 dispatches.
        let update_outcome = engine
            .plan_update_call(&serde_json::json!({
                "plan_id": 10,
                "goal": "Verify reopened legacy plan"
            }))
            .await;
        assert!(
            update_outcome.ok,
            "plan_update_call should succeed and drive advance_plan: {}",
            update_outcome.text
        );

        let steps_after_advance = psvc::steps_of(&conn2, 10)
            .await
            .expect("steps after advance");
        assert_eq!(steps_after_advance.len(), 3);

        // Legacy self task and pure bot message steps preserve existing metadata.
        assert_eq!(steps_after_advance[0].target_kind, TargetKind::Own);
        assert_eq!(steps_after_advance[0].mode.as_deref(), Some("task"));
        assert_eq!(steps_after_advance[0].state, StepState::Pending);
        assert_eq!(steps_after_advance[0].work_snapshot, None);
        assert_eq!(steps_after_advance[0].dispatch_id, None);

        assert_eq!(steps_after_advance[1].target_kind, TargetKind::Bot);
        assert_eq!(steps_after_advance[1].mode, None);
        assert_eq!(steps_after_advance[1].state, StepState::Pending);
        assert_eq!(steps_after_advance[1].work_snapshot, None);
        assert_eq!(steps_after_advance[1].message_id, None);

        // Legacy cross-assistant step must NOT launch silently: bounced back to
        // Pending + !confirmed with missing-snapshot reason and 0 dispatches.
        assert_eq!(
            steps_after_advance[2].state,
            StepState::Pending,
            "missing-snapshot cross-assistant step must bounce back to Pending"
        );
        assert!(
            !steps_after_advance[2].confirmed,
            "missing-snapshot cross-assistant step must be unconfirmed after bounce"
        );
        assert_eq!(steps_after_advance[2].dispatch_id, None);
        assert_eq!(steps_after_advance[2].work_snapshot, None);
        let bounce_reason = steps_after_advance[2]
            .error
            .as_deref()
            .expect("bounce reason must be recorded on step");
        assert!(
            bounce_reason.contains("no recorded work config snapshot"),
            "unexpected bounce reason: {bounce_reason}"
        );
        assert!(
            bounce_reason.contains("DocMember"),
            "bounce reason should name the target assistant: {bounce_reason}"
        );

        assert_eq!(
            count_query(&conn2, "SELECT COUNT(*) AS n FROM personal_agent_dispatch").await,
            0,
            "legacy missing-snapshot cross-assistant step must produce 0 dispatches"
        );

        let view_after_advance = engine.plan_view(10).await.expect("plan view after advance");
        assert_eq!(view_after_advance.steps[0].target_kind, TargetKind::Own);
        assert_eq!(view_after_advance.steps[0].mode.as_deref(), Some("task"));
        assert_eq!(
            view_after_advance.steps[0].approval_version,
            own_approval_version
        );
        assert_eq!(view_after_advance.steps[1].target_kind, TargetKind::Bot);
        assert_eq!(view_after_advance.steps[1].mode, None);
        assert_eq!(
            view_after_advance.steps[1].approval_version,
            msg_approval_version
        );

        // Phase 3: Re-run Migrator::up on the reopened file DB and confirm
        // strict idempotency (Ok(()), work_snapshot column count/schema and rows unchanged).
        let work_snapshot_cols_before = count_query(
            &conn2,
            "SELECT COUNT(*) AS n FROM pragma_table_info('personal_agent_plan_step') \
             WHERE name = 'work_snapshot'",
        )
        .await;
        assert_eq!(work_snapshot_cols_before, 1);
        let schema_before = plan_step_schema(&conn2).await;

        Migrator::up(&conn2, None)
            .await
            .expect("idempotent second migration on reopened file db");

        let work_snapshot_cols_after = count_query(
            &conn2,
            "SELECT COUNT(*) AS n FROM pragma_table_info('personal_agent_plan_step') \
             WHERE name = 'work_snapshot'",
        )
        .await;
        assert_eq!(work_snapshot_cols_after, 1);
        assert_eq!(plan_step_schema(&conn2).await, schema_before);

        let steps_after_remigrate = psvc::steps_of(&conn2, 10)
            .await
            .expect("steps after idempotent remigration");
        assert_eq!(steps_after_remigrate, steps_after_advance);

        drop(engine);
        conn2
            .close()
            .await
            .expect("close reopened file-backed db connection");
    }
}
