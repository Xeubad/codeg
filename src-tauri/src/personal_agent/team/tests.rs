use chrono::Utc;
use sea_orm::{
    ActiveModelTrait, ActiveValue::NotSet, ColumnTrait, ConnectionTrait, Database,
    DatabaseConnection, DbBackend, EntityTrait, PaginatorTrait, QueryFilter, Set, Statement,
};
use sea_orm_migration::MigratorTrait;

use super::service::{
    accept_handoff_to_draft_plan, confirm_team_path_change, count_active_write_tasks,
    dedup_delegations, delete_team_member, enable_project_team, finish_subsession, get_handoff,
    get_project_team, list_handoffs, preview_team_template_upgrade, set_member_enabled,
    start_subsession, subsession_summary, swap_project_lead, upsert_handoff, upsert_team_member,
    validate_team_member_dispatch, DelegationItem, DelegationKind, EnableProjectTeamRequest,
    FinishSubsessionRequest, HandoffPlanStepInput, StartSubsessionRequest, UpsertHandoffRequest,
    UpsertTeamMemberRequest,
};
use super::templates::{
    default_team_templates, preview_template_upgrade_against, TemplateUpgradeAction,
    TEAM_TEMPLATE_VERSION,
};
use crate::db::entities::folder::{self, FolderKind};
use crate::db::entities::personal_agent::{self, BotKind};
use crate::db::entities::personal_agent_dispatch;
use crate::db::entities::personal_agent_plan::{self, PlanState};
use crate::db::entities::personal_agent_plan_step;
use crate::db::entities::plan_step_subsession::{SubsessionPhase, SubsessionStatus};
use crate::db::entities::project_handoff::{self, HandoffState};
use crate::db::entities::project_team;
use crate::db::entities::project_team_member;
use crate::db::entities::work_task::{self, WorkTaskStatus};
use crate::db::migration::Migrator;

async fn setup_memory_db() -> DatabaseConnection {
    let conn = Database::connect("sqlite::memory:").await.expect("sqlite");
    conn.execute(Statement::from_string(
        DbBackend::Sqlite,
        "PRAGMA foreign_keys=ON;".to_owned(),
    ))
    .await
    .expect("pragma");
    Migrator::up(&conn, None).await.expect("migrate");
    conn
}

async fn insert_bot(conn: &DatabaseConnection, name: &str, kind: BotKind) -> personal_agent::Model {
    let now = Utc::now();
    personal_agent::ActiveModel {
        id: NotSet,
        name: Set(name.into()),
        avatar: Set("{}".into()),
        agent_type: Set(Some("claude_code".into())),
        agent_options: Set(Some("{}".into())),
        label_snapshot: Set(Some(
            r#"{"agent":"Claude Code","mode":null,"options":[]}"#.into(),
        )),
        settings: Set("{}".into()),
        workdir: Set(None),
        folder_id: Set(None),
        revision: Set(0),
        created_at: Set(now),
        updated_at: Set(now),
        kind: Set(kind),
        uid: Set(Some(format!("bot-{}", uuid::Uuid::new_v4()))),
        sort_order: Set(0),
        pinned_at: Set(None),
        section: Set(None),
        hidden: Set(false),
        muted: Set(false),
        unread_mark: Set(false),
        notify: Set(true),
        deleted_at: Set(None),
        work_agent_type: Set("claude_code".into()),
        work_agent_options: Set("{}".into()),
        work_label_snapshot: Set(r#"{"agent":"Claude Code","mode":null,"options":[]}"#.into()),
        work_instructions: Set(None),
        seed_persona: Set(None),
        seed_version: Set(0),
        workdir_ready: Set(false),
        legacy_assistant_id: Set(None),
        legacy_assistant_uid: Set(None),
    }
    .insert(conn)
    .await
    .expect("insert bot")
}

async fn bind_worker(conn: &DatabaseConnection, member_id: i32) -> i32 {
    let worker = insert_bot(conn, "Executor", BotKind::Worker).await;
    let mut member: project_team_member::ActiveModel =
        project_team_member::Entity::find_by_id(member_id)
            .one(conn)
            .await
            .unwrap()
            .unwrap()
            .into();
    member.bot_id = Set(Some(worker.id));
    member.update(conn).await.unwrap();
    worker.id
}

async fn insert_folder(
    conn: &DatabaseConnection,
    name: &str,
    path: &str,
    kind: FolderKind,
    parent_id: Option<i32>,
) -> folder::Model {
    let now = Utc::now();
    folder::ActiveModel {
        id: NotSet,
        name: Set(name.into()),
        path: Set(path.into()),
        git_branch: Set(Some("main".into())),
        default_agent_type: Set(None),
        last_opened_at: Set(now),
        created_at: Set(now),
        updated_at: Set(now),
        deleted_at: Set(None),
        is_open: Set(true),
        sort_order: Set(0),
        color: Set("inherit".into()),
        parent_id: Set(parent_id),
        kind: Set(kind),
        alias: Set(None),
        group_id: Set(None),
    }
    .insert(conn)
    .await
    .expect("insert folder")
}

async fn insert_work_task(
    conn: &DatabaseConnection,
    folder_id: i32,
    title: &str,
    status: WorkTaskStatus,
    dispatch_id: Option<i32>,
) -> work_task::Model {
    let now = Utc::now();
    work_task::ActiveModel {
        id: NotSet,
        folder_id: Set(folder_id),
        title: Set(title.into()),
        config: Set("{}".into()),
        status: Set(status),
        failure_reason: Set(None),
        last_error: Set(None),
        run_seq: Set(1),
        sort_order: Set(0),
        worktree_folder_id: Set(None),
        conversation_id: Set(None),
        connection_id: Set(None),
        base_branch: Set(Some("main".into())),
        base_sha: Set(None),
        work_branch: Set(None),
        merge_state: Set(None),
        pending_merge: Set(None),
        cleanup_state: Set(None),
        verdict: Set(None),
        result_summary: Set(None),
        files_changed: Set(None),
        additions: Set(None),
        deletions: Set(None),
        merge_commit: Set(None),
        completion_kind: Set(None),
        preflight: Set(None),
        archived_at: Set(None),
        scheduled_at: Set(None),
        deferred_at: Set(None),
        source_kind: Set(None),
        source_key: Set(None),
        source_meta: Set(None),
        delivery: Set(None),
        personal_agent_dispatch_id: Set(dispatch_id),
        writeback_drafts: Set(None),
        created_at: Set(now),
        updated_at: Set(now),
        started_at: Set(Some(now)),
        settled_at: Set(None),
        finished_at: Set(None),
        deleted_at: Set(None),
    }
    .insert(conn)
    .await
    .expect("insert work_task")
}

#[tokio::test]
async fn default_six_member_templates_selective_enable_custom_edits_and_non_destructive_delete() {
    let templates = default_team_templates();
    assert_eq!(templates.len(), 6);
    let keys: Vec<&str> = templates.iter().map(|t| t.role_key.as_str()).collect();
    assert_eq!(keys, vec!["aoi", "nagi", "mio", "rei", "yuki", "shion"]);
    let names: Vec<&str> = templates.iter().map(|t| t.display_name.as_str()).collect();
    assert_eq!(names, vec!["葵", "凪", "澪", "玲", "雪", "紫苑"]);

    // Verify zero hardcoded vendors/models or ~/.claude/agents references.
    for t in &templates {
        let joined = format!(
            "{} {} {} {}",
            t.display_name, t.duties, t.non_goals, t.work_instructions
        )
        .to_lowercase();
        for forbidden in [
            "claude",
            "anthropic",
            "openai",
            "gpt-",
            "gemini",
            "codex",
            ".claude/agents",
        ] {
            assert!(
                !joined.contains(forbidden),
                "template {} must not contain vendor/local ref '{}'",
                t.role_key,
                forbidden
            );
        }
    }

    let conn = setup_memory_db().await;
    let lead = insert_bot(&conn, "Lead", BotKind::Worker).await;
    let backend_bot = insert_bot(&conn, "Backend Bot", BotKind::Worker).await;
    let project_enabled = insert_folder(&conn, "app", "/tmp/proj-enabled", FolderKind::Regular, None).await;
    let project_untouched = insert_folder(&conn, "legacy", "/tmp/proj-legacy", FolderKind::Regular, None).await;

    // Selective enablement: request only 2 roles, never forces all 6.
    let team = enable_project_team(
        &conn,
        EnableProjectTeamRequest {
            folder_id: project_enabled.id,
            lead_bot_id: lead.id,
            role_keys: vec!["aoi".into(), "rei".into()],
            enabled: Some(true),
        },
    )
    .await
    .expect("enable selective team");
    assert_eq!(team.members.len(), 2);
    assert_eq!(team.members[0].role_key, "aoi");
    assert_eq!(team.members[1].role_key, "rei");
    assert!(!team.members[0].configured, "unmapped member starts 待配置");
    assert_eq!(team.members[0].bot_id, None);

    // Untouched old project is never auto-enabled.
    assert!(get_project_team(&conn, project_untouched.id)
        .await
        .expect("read untouched")
        .is_none());

    // Unconfigured member (`待配置`) is rejected by server-side dispatch check.
    let err = validate_team_member_dispatch(&conn, project_enabled.id, team.members[1].id)
        .await
        .expect_err("unconfigured member must fail");
    assert!(err.message.contains("待配置"), "unexpected error: {}", err.message);

    // Edit `aoi` with custom duties (marks custom_edited = true), and bind `rei` to backend_bot without changing template text.
    let edited_aoi = upsert_team_member(
        &conn,
        UpsertTeamMemberRequest {
            folder_id: project_enabled.id,
            member_id: Some(team.members[0].id),
            role_key: "aoi".into(),
            display_name: "葵".into(),
            nickname: Some("需求官".into()),
            avatar_json: None,
            duties: "自定义需求拆分与用户访谈整理".into(),
            non_goals: team.members[0].non_goals.clone(),
            work_instructions: team.members[0].work_instructions.clone(),
            bot_id: None,
            enabled: Some(true),
            sort_order: None,
            custom_edited: None,
        },
    )
    .await
    .expect("edit aoi");
    assert!(edited_aoi.custom_edited);

    let bound_rei = upsert_team_member(
        &conn,
        UpsertTeamMemberRequest {
            folder_id: project_enabled.id,
            member_id: Some(team.members[1].id),
            role_key: "rei".into(),
            display_name: team.members[1].display_name.clone(),
            nickname: None,
            avatar_json: None,
            duties: team.members[1].duties.clone(),
            non_goals: team.members[1].non_goals.clone(),
            work_instructions: team.members[1].work_instructions.clone(),
            bot_id: Some(backend_bot.id),
            enabled: Some(true),
            sort_order: None,
            custom_edited: None,
        },
    )
    .await
    .expect("bind rei");
    assert!(bound_rei.configured);
    assert!(!bound_rei.custom_edited, "binding bot_id alone must preserve template upgradability");

    // Simulate a v2 template upgrade preview: `aoi` (custom_edited) MUST be skipped; `rei` (unedited) gets Update; other 4 are AddMissing.
    let team_row = project_team::Entity::find_by_id(team.id)
        .one(&conn)
        .await
        .unwrap()
        .unwrap();
    let member_rows = project_team_member::Entity::find()
        .filter(project_team_member::Column::TeamId.eq(team.id))
        .all(&conn)
        .await
        .unwrap();
    let mut v2_templates = default_team_templates();
    for t in &mut v2_templates {
        t.template_version = TEAM_TEMPLATE_VERSION + 1;
        t.duties = format!("{} [v2]", t.duties);
    }
    let preview = preview_template_upgrade_against(
        &team_row,
        &member_rows,
        &v2_templates,
        TEAM_TEMPLATE_VERSION + 1,
    );
    assert!(preview.has_updates);
    let aoi_entry = preview.entries.iter().find(|e| e.role_key == "aoi").unwrap();
    assert_eq!(aoi_entry.action, TemplateUpgradeAction::SkipCustomEdited);
    assert!(aoi_entry.diffs.is_empty());
    let rei_entry = preview.entries.iter().find(|e| e.role_key == "rei").unwrap();
    assert_eq!(rei_entry.action, TemplateUpgradeAction::Update);
    assert!(!rei_entry.diffs.is_empty());
    let missing_count = preview
        .entries
        .iter()
        .filter(|e| e.action == TemplateUpgradeAction::AddMissing)
        .count();
    assert_eq!(missing_count, 4);

    // Built-in preview endpoint works without error.
    let v1_preview = preview_team_template_upgrade(&conn, project_enabled.id)
        .await
        .expect("v1 preview");
    assert!(!v1_preview.has_updates);

    // Disabling and deleting a team member NEVER deletes the global personal_agent row.
    let disabled = set_member_enabled(&conn, project_enabled.id, bound_rei.id, false)
        .await
        .expect("disable rei");
    assert!(!disabled.enabled);
    assert!(validate_team_member_dispatch(&conn, project_enabled.id, bound_rei.id)
        .await
        .is_err());

    let deleted = delete_team_member(&conn, project_enabled.id, bound_rei.id)
        .await
        .expect("delete rei");
    assert!(deleted);

    let global_bot = personal_agent::Entity::find_by_id(backend_bot.id)
        .one(&conn)
        .await
        .expect("query bot")
        .expect("global bot MUST remain alive");
    assert!(global_bot.deleted_at.is_none());
}

#[tokio::test]
async fn two_same_name_projects_are_strictly_isolated_by_folder_id_and_path_guard() {
    let conn = setup_memory_db().await;
    let lead_a = insert_bot(&conn, "Lead A", BotKind::Worker).await;
    let lead_b = insert_bot(&conn, "Lead B", BotKind::Worker).await;
    let worker_a = insert_bot(&conn, "Worker A", BotKind::Worker).await;
    let worker_b = insert_bot(&conn, "Worker B", BotKind::Worker).await;

    // Two distinct top-level projects sharing the exact same display name "acme".
    let folder_a = insert_folder(&conn, "acme", "/workspace/org-a/acme", FolderKind::Regular, None).await;
    let folder_b = insert_folder(&conn, "acme", "/workspace/org-b/acme", FolderKind::Regular, None).await;
    // Also create a worktree child folder and a chat folder to verify rejection.
    let wt_child = insert_folder(
        &conn,
        "acme-wt",
        "/workspace/org-a/acme-wt",
        FolderKind::Regular,
        Some(folder_a.id),
    )
    .await;
    let chat_folder = insert_folder(&conn, "chat", "/tmp/chat-1", FolderKind::Chat, None).await;

    assert!(enable_project_team(
        &conn,
        EnableProjectTeamRequest {
            folder_id: wt_child.id,
            lead_bot_id: lead_a.id,
            role_keys: vec!["rei".into()],
            enabled: Some(true),
        }
    )
    .await
    .is_err());
    assert!(enable_project_team(
        &conn,
        EnableProjectTeamRequest {
            folder_id: chat_folder.id,
            lead_bot_id: lead_a.id,
            role_keys: vec!["rei".into()],
            enabled: Some(true),
        }
    )
    .await
    .is_err());

    let team_a = enable_project_team(
        &conn,
        EnableProjectTeamRequest {
            folder_id: folder_a.id,
            lead_bot_id: lead_a.id,
            role_keys: vec!["rei".into()],
            enabled: Some(true),
        },
    )
    .await
    .expect("enable A");
    let team_b = enable_project_team(
        &conn,
        EnableProjectTeamRequest {
            folder_id: folder_b.id,
            lead_bot_id: lead_b.id,
            role_keys: vec!["rei".into()],
            enabled: Some(true),
        },
    )
    .await
    .expect("enable B");

    assert_ne!(team_a.id, team_b.id);
    assert_eq!(team_a.lead_bot_id, lead_a.id);
    assert_eq!(team_b.lead_bot_id, lead_b.id);

    let member_a = upsert_team_member(
        &conn,
        UpsertTeamMemberRequest {
            folder_id: folder_a.id,
            member_id: Some(team_a.members[0].id),
            role_key: "rei".into(),
            display_name: "玲".into(),
            nickname: Some("A-Backend".into()),
            avatar_json: None,
            duties: team_a.members[0].duties.clone(),
            non_goals: team_a.members[0].non_goals.clone(),
            work_instructions: team_a.members[0].work_instructions.clone(),
            bot_id: Some(worker_a.id),
            enabled: Some(true),
            sort_order: None,
            custom_edited: None,
        },
    )
    .await
    .expect("bind member A");

    let member_b = upsert_team_member(
        &conn,
        UpsertTeamMemberRequest {
            folder_id: folder_b.id,
            member_id: Some(team_b.members[0].id),
            role_key: "rei".into(),
            display_name: "玲".into(),
            nickname: Some("B-Backend".into()),
            avatar_json: None,
            duties: team_b.members[0].duties.clone(),
            non_goals: team_b.members[0].non_goals.clone(),
            work_instructions: team_b.members[0].work_instructions.clone(),
            bot_id: Some(worker_b.id),
            enabled: Some(true),
            sort_order: None,
            custom_edited: None,
        },
    )
    .await
    .expect("bind member B");

    // In-project dispatch validation succeeds for each project's own member.
    let ok_a = validate_team_member_dispatch(&conn, folder_a.id, member_a.id)
        .await
        .expect("A own member valid");
    assert_eq!(ok_a.bot_id, worker_a.id);
    let ok_b = validate_team_member_dispatch(&conn, folder_b.id, member_b.id)
        .await
        .expect("B own member valid");
    assert_eq!(ok_b.bot_id, worker_b.id);

    // Cross-project member usage MUST be rejected server-side.
    let cross_ab = validate_team_member_dispatch(&conn, folder_a.id, member_b.id)
        .await
        .expect_err("member B must not dispatch in folder A");
    assert!(cross_ab.message.contains("cross-project"), "{}", cross_ab.message);
    let cross_ba = validate_team_member_dispatch(&conn, folder_b.id, member_a.id)
        .await
        .expect_err("member A must not dispatch in folder B");
    assert!(cross_ba.message.contains("cross-project"), "{}", cross_ba.message);

    // Handoffs with the same handoff_uid in both same-name projects stay strictly isolated.
    let ha = upsert_handoff(
        &conn,
        UpsertHandoffRequest {
            folder_id: folder_a.id,
            handoff_uid: "ho-shared-uid".into(),
            version: Some(1),
            source_bot_id: None,
            source_row_id: None,
            target_lead_bot_id: None,
            title: "Project A Work".into(),
            goal: "Ship A".into(),
            constraints: vec!["only org-a".into()],
            non_goals: vec![],
            acceptance: vec!["A green".into()],
            allowed_materials: vec![],
            approval_scope: vec![],
            state: None,
        },
    )
    .await
    .expect("handoff A");
    let hb = upsert_handoff(
        &conn,
        UpsertHandoffRequest {
            folder_id: folder_b.id,
            handoff_uid: "ho-shared-uid".into(),
            version: Some(1),
            source_bot_id: None,
            source_row_id: None,
            target_lead_bot_id: None,
            title: "Project B Work".into(),
            goal: "Ship B".into(),
            constraints: vec!["only org-b".into()],
            non_goals: vec![],
            acceptance: vec!["B green".into()],
            allowed_materials: vec![],
            approval_scope: vec![],
            state: None,
        },
    )
    .await
    .expect("handoff B");
    assert_ne!(ha.id, hb.id);
    assert_eq!(ha.target_lead_bot_id, lead_a.id);
    assert_eq!(hb.target_lead_bot_id, lead_b.id);
    assert_eq!(list_handoffs(&conn, Some(folder_a.id)).await.unwrap().len(), 1);
    assert_eq!(list_handoffs(&conn, Some(folder_b.id)).await.unwrap().len(), 1);

    // Moving folder_a path triggers path_changed guard until explicitly confirmed.
    let mut active_folder: folder::ActiveModel = folder_a.clone().into();
    active_folder.path = Set("/workspace/org-a/acme-renamed".into());
    active_folder.update(&conn).await.unwrap();

    let view_changed = get_project_team(&conn, folder_a.id).await.unwrap().unwrap();
    assert!(view_changed.path_changed);
    assert!(validate_team_member_dispatch(&conn, folder_a.id, member_a.id)
        .await
        .is_err());

    let confirmed = confirm_team_path_change(&conn, folder_a.id)
        .await
        .expect("confirm path");
    assert!(!confirmed.path_changed);
    assert!(validate_team_member_dispatch(&conn, folder_a.id, member_a.id)
        .await
        .is_ok());
}

#[tokio::test]
async fn scheme_b_handoff_idempotent_draft_delta_and_lead_swap_preserves_history() {
    let conn = setup_memory_db().await;
    let global_pa = insert_bot(&conn, "Global PA", BotKind::Primary).await;
    let lead_1 = insert_bot(&conn, "Lead 1", BotKind::Worker).await;
    let lead_2 = insert_bot(&conn, "Lead 2", BotKind::Worker).await;
    let repo = tempfile::tempdir().unwrap();
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .current_dir(repo.path())
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", repo.path().join("empty-config"))
            .args(["-c", "user.name=test", "-c", "user.email=test@example.org"])
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    git(&["init", "-b", "main"]);
    git(&["commit", "--allow-empty", "-m", "initial"]);
    let sha = git(&["rev-parse", "HEAD"]);
    let folder = insert_folder(&conn, "codeg", repo.path().to_str().unwrap(), FolderKind::Regular, None).await;

    let team = enable_project_team(
        &conn,
        EnableProjectTeamRequest {
            folder_id: folder.id,
            lead_bot_id: lead_1.id,
            role_keys: vec!["aoi".into(), "rei".into()],
            enabled: Some(true),
        },
    )
    .await
    .expect("enable team");

    // Create handoff v1 from Global PA.
    let h1 = upsert_handoff(
        &conn,
        UpsertHandoffRequest {
            folder_id: folder.id,
            handoff_uid: "ho-feature-x".into(),
            version: Some(1),
            source_bot_id: Some(global_pa.id),
            source_row_id: Some(42),
            target_lead_bot_id: None,
            title: "Build Feature X".into(),
            goal: "Implement X cleanly".into(),
            constraints: vec!["no breaking changes".into(), "keep sqlite fast".into()],
            non_goals: vec!["no UI redesign".into()],
            acceptance: vec!["cargo test passes".into()],
            allowed_materials: vec!["docs/spec.md".into()],
            approval_scope: vec!["draft plan only".into()],
            state: Some(HandoffState::HandedOff),
        },
    )
    .await
    .expect("upsert v1");
    assert_eq!(h1.target_lead_bot_id, lead_1.id);
    assert!(h1.delta.is_none());

    // Duplicate upsert on same (folder_id, handoff_uid, version) reuses the exact same row (editable before accept).
    let h1_edited = upsert_handoff(
        &conn,
        UpsertHandoffRequest {
            folder_id: folder.id,
            handoff_uid: "ho-feature-x".into(),
            version: Some(1),
            source_bot_id: Some(global_pa.id),
            source_row_id: Some(42),
            target_lead_bot_id: None,
            title: "Build Feature X (Edited)".into(),
            goal: "Implement X cleanly".into(),
            constraints: vec!["no breaking changes".into(), "keep sqlite fast".into()],
            non_goals: vec!["no UI redesign".into()],
            acceptance: vec!["cargo test passes".into()],
            allowed_materials: vec!["docs/spec.md".into()],
            approval_scope: vec!["draft plan only".into()],
            state: None,
        },
    )
    .await
    .expect("idempotent edit v1");
    assert_eq!(h1_edited.id, h1.id);
    assert_eq!(h1_edited.title, "Build Feature X (Edited)");
    assert_eq!(
        project_handoff::Entity::find().count(&conn).await.unwrap(),
        1
    );

    let member_id = team.members[0].id;
    let step = |member_id| HandoffPlanStepInput {
        title: "Build".into(),
        prompt: "Build the project".into(),
        member_id,
        mode: Some("task".into()),
        deliverable: Some("change".into()),
        done_when: None,
        depends_on: vec![],
    };
    for (id, reason) in [(None, "member"), (Some(member_id), "unconfigured")] {
        let err = accept_handoff_to_draft_plan(&conn, h1.id, vec![step(id)])
            .await
            .expect_err("never fall back to lead");
        assert!(err.message.contains(reason), "{}", err.message);
    }
    assert_eq!(
        personal_agent_plan::Entity::find()
            .count(&conn)
            .await
            .unwrap(),
        0
    );
    let worker_id = bind_worker(&conn, member_id).await;
    set_member_enabled(&conn, folder.id, member_id, false)
        .await
        .unwrap();
    let disabled = accept_handoff_to_draft_plan(&conn, h1.id, vec![step(Some(member_id))])
        .await
        .expect_err("disabled members cannot accept work");
    assert!(disabled.message.contains("disabled"));
    set_member_enabled(&conn, folder.id, member_id, true)
        .await
        .unwrap();
    assert!(
        accept_handoff_to_draft_plan(&conn, h1.id, vec![step(Some(member_id)), step(None)])
            .await
            .is_err()
    );
    assert_eq!(
        personal_agent_plan::Entity::find()
            .count(&conn)
            .await
            .unwrap(),
        0
    );

    // Accept handoff -> creates Draft plan owned by Project Lead (Scheme B), 0 dispatches, 0 work tasks!
    let accepted = accept_handoff_to_draft_plan(
        &conn,
        h1.id,
        vec![HandoffPlanStepInput {
            title: "Backend schema & service".into(),
            prompt: "Implement backend migration and service".into(),
            member_id: Some(member_id),
            mode: Some("task".into()),
            deliverable: Some("change".into()),
            done_when: Some("unit tests pass".into()),
            depends_on: vec![],
        }],
    )
    .await
    .expect("accept draft");
    assert!(accepted.created);
    let saved = personal_agent_plan_step::Entity::find()
        .filter(personal_agent_plan_step::Column::PlanId.eq(accepted.plan_id))
        .one(&conn)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(saved.target_kind, personal_agent_plan_step::TargetKind::Bot);
    assert_eq!(saved.target_id, worker_id);
    git(&["switch", "-c", "different"]);
    assert_eq!(saved.base_branch.as_deref(), Some("main"));
    assert_eq!(saved.base_sha.as_deref(), Some(sha.as_str()));
    assert!(!saved.base_dirty);
    assert!(saved.prompt.starts_with("Implement backend migration and service"));
    assert!(saved.prompt.contains("no breaking changes"));
    assert!(saved.prompt.contains("keep sqlite fast"));
    assert!(saved.prompt.contains("no UI redesign"));
    assert_eq!(saved.done_when.as_deref(), Some("unit tests pass"));
    assert_eq!(accepted.plan_bot_id, lead_1.id, "Scheme B: owned by Project Lead, not Global PA");
    assert_ne!(accepted.plan_bot_id, global_pa.id);
    assert_eq!(accepted.plan_state, PlanState::Draft);
    assert_eq!(accepted.handoff.state, HandoffState::Accepted);
    assert_eq!(accepted.handoff.plan_id, Some(accepted.plan_id));
    assert_eq!(
        personal_agent_dispatch::Entity::find()
            .count(&conn)
            .await
            .unwrap(),
        0,
        "accepting handoff must NEVER auto-dispatch"
    );
    assert_eq!(work_task::Entity::find().count(&conn).await.unwrap(), 0);

    // Calling accept_handoff_to_draft_plan again is strictly idempotent: returns same plan_id, 0 duplicates.
    let accepted_again = accept_handoff_to_draft_plan(&conn, h1.id, vec![])
        .await
        .expect("idempotent re-accept");
    assert!(!accepted_again.created);
    assert_eq!(accepted_again.plan_id, accepted.plan_id);
    assert_eq!(
        personal_agent_plan::Entity::find().count(&conn).await.unwrap(),
        1
    );

    // Version 2 produces structured delta against version 1.
    let h2 = upsert_handoff(
        &conn,
        UpsertHandoffRequest {
            folder_id: folder.id,
            handoff_uid: "ho-feature-x".into(),
            version: Some(2),
            source_bot_id: Some(global_pa.id),
            source_row_id: Some(43),
            target_lead_bot_id: None,
            title: "Build Feature X (Edited)".into(),
            goal: "Implement X cleanly with delta audit".into(),
            constraints: vec!["no breaking changes".into(), "server mode parity".into()],
            non_goals: vec!["no UI redesign".into()],
            acceptance: vec!["cargo test passes".into(), "server check passes".into()],
            allowed_materials: vec!["docs/spec.md".into()],
            approval_scope: vec!["draft plan only".into()],
            state: Some(HandoffState::HandedOff),
        },
    )
    .await
    .expect("upsert v2");
    let delta = h2.delta.clone().expect("v2 must carry HandoffDelta");
    assert_eq!(delta.previous_version, 1);
    assert!(delta.changed_fields.contains(&"goal".to_string()));
    assert!(delta.changed_fields.contains(&"constraints".to_string()));
    assert!(delta.changed_fields.contains(&"acceptance".to_string()));
    assert_eq!(delta.added_constraints, vec!["server mode parity"]);
    assert_eq!(delta.removed_constraints, vec!["keep sqlite fast"]);
    assert_eq!(delta.added_acceptance, vec!["server check passes"]);
    assert_eq!(
        get_handoff(&conn, h2.id).await.unwrap().unwrap().delta,
        Some(delta)
    );

    // Swap Project Lead from lead_1 -> lead_2: historical plan keeps original bot_id == lead_1!
    let swapped = swap_project_lead(&conn, folder.id, lead_2.id)
        .await
        .expect("swap lead");
    assert_eq!(swapped.lead_bot_id, lead_2.id);

    let historical_plan = personal_agent_plan::Entity::find_by_id(accepted.plan_id)
        .one(&conn)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        historical_plan.bot_id, lead_1.id,
        "swapping Project Lead must NEVER steal or migrate historical plan bot_id"
    );
}

#[tokio::test]
async fn subsession_orchestration_guards_token_sum_and_three_way_delegation_dedup() {
    let conn = setup_memory_db().await;
    let lead = insert_bot(&conn, "Lead", BotKind::Worker).await;
    let folder = insert_folder(&conn, "repo", "/tmp/repo", FolderKind::Regular, None).await;

    let team = enable_project_team(
        &conn,
        EnableProjectTeamRequest {
            folder_id: folder.id,
            lead_bot_id: lead.id,
            role_keys: vec!["rei".into()],
            enabled: Some(true),
        },
    )
    .await
    .expect("enable team");

    let h = upsert_handoff(
        &conn,
        UpsertHandoffRequest {
            folder_id: folder.id,
            handoff_uid: "ho-subsession".into(),
            version: Some(1),
            source_bot_id: None,
            source_row_id: None,
            target_lead_bot_id: Some(lead.id),
            title: "Plan for subsessions".into(),
            goal: "Verify subsession lifecycle".into(),
            constraints: vec![],
            non_goals: vec![],
            acceptance: vec![],
            allowed_materials: vec![],
            approval_scope: vec![],
            state: None,
        },
    )
    .await
    .unwrap();
    let member_id = team.members[0].id;
    bind_worker(&conn, member_id).await;
    let draft = accept_handoff_to_draft_plan(
        &conn,
        h.id,
        vec![
            HandoffPlanStepInput {
                title: "Step 1".into(),
                prompt: "Work 1".into(),
                member_id: Some(member_id),
                mode: Some("task".into()),
                deliverable: None,
                done_when: None,
                depends_on: vec![],
            },
            HandoffPlanStepInput {
                title: "Step 2".into(),
                prompt: "Work 2".into(),
                member_id: Some(member_id),
                mode: Some("task".into()),
                deliverable: None,
                done_when: None,
                depends_on: vec![],
            },
            HandoffPlanStepInput {
                title: "Step 3".into(),
                prompt: "Work 3".into(),
                member_id: Some(member_id),
                mode: Some("task".into()),
                deliverable: None,
                done_when: None,
                depends_on: vec![],
            },
        ],
    )
    .await
    .unwrap();

    let steps = personal_agent_plan_step::Entity::find()
        .filter(personal_agent_plan_step::Column::PlanId.eq(draft.plan_id))
        .all(&conn)
        .await
        .unwrap();
    assert_eq!(steps.len(), 3);
    let step1 = &steps[0];
    let step2 = &steps[1];
    let step3 = &steps[2];

    // Phase 1: investigate -> done (0 extra WorkTasks created)
    let sub_inv = start_subsession(
        &conn,
        StartSubsessionRequest {
            plan_id: draft.plan_id,
            step_id: step1.id,
            dispatch_id: Some(901),
            member_id: None,
            phase: SubsessionPhase::Investigate,
            conversation_id: Some(11),
        },
    )
    .await
    .expect("start investigate");
    finish_subsession(
        &conn,
        FinishSubsessionRequest {
            id: sub_inv.id,
            status: SubsessionStatus::Done,
            summary: Some("Located root module".into()),
            diff_ref: None,
            command_results: Some(vec![serde_json::json!({"cmd": "rg foo", "exit": 0})]),
            unverified: Some(vec![]),
            input_tokens: 1_200,
            output_tokens: 350,
        },
    )
    .await
    .expect("finish investigate");

    // Phase 2: implement -> enforce 1 writer per worktree on same dispatch_id!
    let sub_imp = start_subsession(
        &conn,
        StartSubsessionRequest {
            plan_id: draft.plan_id,
            step_id: step1.id,
            dispatch_id: Some(901),
            member_id: None,
            phase: SubsessionPhase::Implement,
            conversation_id: Some(12),
        },
    )
    .await
    .expect("start implement 1");

    let conflict = start_subsession(
        &conn,
        StartSubsessionRequest {
            plan_id: draft.plan_id,
            step_id: step1.id,
            dispatch_id: Some(901),
            member_id: None,
            phase: SubsessionPhase::Implement,
            conversation_id: Some(13),
        },
    )
    .await
    .expect_err("second running implement on same dispatch must be rejected");
    assert!(
        conflict.message.contains("worktree_writer_conflict"),
        "{}",
        conflict.message
    );

    // Parallel write capacity check (default max 2 per project):
    // Slot 1 is held by sub_imp (dispatch 901). Start Slot 2 on step2 (dispatch 902).
    let sub_imp2 = start_subsession(
        &conn,
        StartSubsessionRequest {
            plan_id: draft.plan_id,
            step_id: step2.id,
            dispatch_id: Some(902),
            member_id: None,
            phase: SubsessionPhase::Implement,
            conversation_id: Some(14),
        },
    )
    .await
    .expect("start implement 2 within limit");
    assert_eq!(count_active_write_tasks(&conn, folder.id).await.unwrap(), 2);

    // 3rd parallel implement on step3 (dispatch 903) MUST be refused.
    let cap_err = start_subsession(
        &conn,
        StartSubsessionRequest {
            plan_id: draft.plan_id,
            step_id: step3.id,
            dispatch_id: Some(903),
            member_id: None,
            phase: SubsessionPhase::Implement,
            conversation_id: Some(15),
        },
    )
    .await
    .expect_err("3rd parallel write must fail capacity check");
    assert!(
        cap_err.message.contains("parallel_write_limit_exceeded"),
        "{}",
        cap_err.message
    );

    // Finish both implement subsessions, then run verify phase.
    finish_subsession(
        &conn,
        FinishSubsessionRequest {
            id: sub_imp.id,
            status: SubsessionStatus::Done,
            summary: Some("Implemented fix".into()),
            diff_ref: Some("abc1234".into()),
            command_results: None,
            unverified: None,
            input_tokens: 4_500,
            output_tokens: 1_100,
        },
    )
    .await
    .unwrap();
    finish_subsession(
        &conn,
        FinishSubsessionRequest {
            id: sub_imp2.id,
            status: SubsessionStatus::Done,
            summary: Some("Done step 2".into()),
            diff_ref: None,
            command_results: None,
            unverified: None,
            input_tokens: 500,
            output_tokens: 200,
        },
    )
    .await
    .unwrap();

    // Verify phase: fail twice with identical summary -> 3rd attempt blocked by loop detection!
    for attempt in 1..=2 {
        let v = start_subsession(
            &conn,
            StartSubsessionRequest {
                plan_id: draft.plan_id,
                step_id: step1.id,
                dispatch_id: Some(901),
                member_id: None,
                phase: SubsessionPhase::Verify,
                conversation_id: Some(20 + attempt),
            },
        )
        .await
        .expect("start verify");
        finish_subsession(
            &conn,
            FinishSubsessionRequest {
                id: v.id,
                status: SubsessionStatus::Failed,
                summary: Some("linker error: unresolved symbol foo".into()),
                diff_ref: None,
                command_results: None,
                unverified: Some(vec!["cargo test".into()]),
                input_tokens: 800,
                output_tokens: 250,
            },
        )
        .await
        .expect("finish verify failure");
    }

    let loop_err = start_subsession(
        &conn,
        StartSubsessionRequest {
            plan_id: draft.plan_id,
            step_id: step1.id,
            dispatch_id: Some(901),
            member_id: None,
            phase: SubsessionPhase::Verify,
            conversation_id: Some(23),
        },
    )
    .await
    .expect_err("3rd blind retry after 2 identical failures must be blocked");
    assert!(
        loop_err.message.contains("loop_detected: 2 identical failures"),
        "{}",
        loop_err.message
    );

    // Zero extra WorkTasks were created by sub-sessions.
    assert_eq!(work_task::Entity::find().count(&conn).await.unwrap(), 0);

    // Also verify count_active_write_tasks counts active work_task rows directly.
    insert_work_task(&conn, folder.id, "WT 1", WorkTaskStatus::Running, None).await;
    insert_work_task(&conn, folder.id, "WT 2", WorkTaskStatus::Queued, None).await;
    assert_eq!(count_active_write_tasks(&conn, folder.id).await.unwrap(), 2);

    // Total token sum across ALL subsessions on step1 (1200+4500+800+800 = 7300 in, 350+1100+250+250 = 1950 out).
    let summary = subsession_summary(&conn, draft.plan_id, step1.id)
        .await
        .expect("subsession summary");
    assert_eq!(summary.subsessions.len(), 4);
    assert_eq!(summary.total_input_tokens, 7_300);
    assert_eq!(summary.total_output_tokens, 1_950);
    assert_eq!(summary.total_tokens, 9_250);

    // 3-way DelegationKind dedup strictly by (kind, stable_id), NEVER by name!
    let deduped = dedup_delegations(vec![
        DelegationItem {
            kind: DelegationKind::NativeSubagent,
            stable_id: "id-1".into(),
            name: "Rei".into(),
            detail: None,
        },
        DelegationItem {
            kind: DelegationKind::SessionDelegation,
            stable_id: "id-1".into(),
            name: "Rei".into(), // Same name AND same id string, DIFFERENT kind -> MUST KEEP!
            detail: None,
        },
        DelegationItem {
            kind: DelegationKind::ProjectTeamDispatch,
            stable_id: "id-1".into(),
            name: "Rei".into(), // 3rd kind -> MUST KEEP!
            detail: None,
        },
        DelegationItem {
            kind: DelegationKind::ProjectTeamDispatch,
            stable_id: "id-2".into(),
            name: "Rei".into(), // Same kind & same name, DIFFERENT stable_id -> MUST KEEP!
            detail: None,
        },
        DelegationItem {
            kind: DelegationKind::ProjectTeamDispatch,
            stable_id: "id-1".into(),
            name: "Different Display Name".into(), // Same (kind, stable_id) -> MUST DEDUP!
            detail: None,
        },
    ]);
    assert_eq!(deduped.len(), 4);
    assert_eq!(deduped[0].kind, DelegationKind::NativeSubagent);
    assert_eq!(deduped[1].kind, DelegationKind::SessionDelegation);
    assert_eq!(deduped[2].kind, DelegationKind::ProjectTeamDispatch);
    assert_eq!(deduped[2].stable_id, "id-1");
    assert_eq!(deduped[2].name, "Rei");
    assert_eq!(deduped[3].stable_id, "id-2");
}

#[tokio::test]
async fn file_backed_sqlite_migration_m20261219_000002_is_idempotent() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("project_team_migration_test.db");
    let url = format!("sqlite://{}?mode=rwc", db_path.display());
    let conn = Database::connect(&url).await.expect("connect file sqlite");
    conn.execute(Statement::from_string(
        DbBackend::Sqlite,
        "PRAGMA foreign_keys=ON;".to_owned(),
    ))
    .await
    .expect("pragma");

    let idx = <Migrator as MigratorTrait>::migrations()
        .iter()
        .position(|m| m.name().contains("m20261219_000002_project_team_and_handoff"))
        .expect("m20261219_000002_project_team_and_handoff must be registered");

    // Upgrade up to the migration strictly before 000002.
    Migrator::up(&conn, Some(idx as u32))
        .await
        .expect("pre-team migrations");

    // Apply 000002 and re-run idempotently.
    Migrator::up(&conn, None).await.expect("apply 000002");
    Migrator::up(&conn, None)
        .await
        .expect("idempotent re-apply 000002");

    // Verify all 4 tables exist and support writes on the file-backed SQLite DB.
    let lead = insert_bot(&conn, "Disk Lead", BotKind::Worker).await;
    let folder = insert_folder(&conn, "disk-app", "/tmp/disk-app", FolderKind::Regular, None).await;
    let team = enable_project_team(
        &conn,
        EnableProjectTeamRequest {
            folder_id: folder.id,
            lead_bot_id: lead.id,
            role_keys: vec!["aoi".into()],
            enabled: Some(true),
        },
    )
    .await
    .expect("enable team on file db");
    assert_eq!(team.members.len(), 1);

    let handoff = upsert_handoff(
        &conn,
        UpsertHandoffRequest {
            folder_id: folder.id,
            handoff_uid: "disk-ho-1".into(),
            version: Some(1),
            source_bot_id: None,
            source_row_id: None,
            target_lead_bot_id: Some(lead.id),
            title: "Disk Handoff".into(),
            goal: "Verify file DB persistence".into(),
            constraints: vec![],
            non_goals: vec![],
            acceptance: vec![],
            allowed_materials: vec![],
            approval_scope: vec![],
            state: None,
        },
    )
    .await
    .expect("insert handoff on file db");

    let member_id = team.members[0].id;
    bind_worker(&conn, member_id).await;
    let draft = accept_handoff_to_draft_plan(
        &conn,
        handoff.id,
        vec![HandoffPlanStepInput {
            title: "Disk Step".into(),
            prompt: "Run disk verification".into(),
            member_id: Some(member_id),
            mode: Some("task".into()),
            deliverable: None,
            done_when: None,
            depends_on: vec![],
        }],
    )
    .await
    .expect("accept handoff on file db");
    let step = personal_agent_plan_step::Entity::find()
        .filter(personal_agent_plan_step::Column::PlanId.eq(draft.plan_id))
        .one(&conn)
        .await
        .unwrap()
        .unwrap();
    let sub = start_subsession(
        &conn,
        StartSubsessionRequest {
            plan_id: draft.plan_id,
            step_id: step.id,
            dispatch_id: None,
            member_id: None,
            phase: SubsessionPhase::Investigate,
            conversation_id: None,
        },
    )
    .await
    .expect("insert subsession on file db");
    finish_subsession(
        &conn,
        FinishSubsessionRequest {
            id: sub.id,
            status: SubsessionStatus::Done,
            summary: Some("ok".into()),
            diff_ref: None,
            command_results: None,
            unverified: None,
            input_tokens: 100,
            output_tokens: 50,
        },
    )
    .await
    .expect("finish subsession on file db");

    let summary = subsession_summary(&conn, draft.plan_id, step.id)
        .await
        .expect("summary on file db");
    assert_eq!(summary.total_tokens, 150);
}
