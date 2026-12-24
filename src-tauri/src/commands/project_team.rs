//! Dual-mode commands for Project Lead (Scheme B) teams, editable handoff cards,
//! and single-agent plan-step sub-sessions.
//!
//! Shared business logic lives in `*_core` functions taking `&AppDatabase`;
//! Tauri desktop wrappers delegate directly to them.

#[cfg(feature = "tauri-runtime")]
use tauri::State;

use crate::app_error::AppCommandError;
use crate::db::AppDatabase;
use crate::personal_agent::team::service::{
    self, AcceptHandoffDraftResult, EnableProjectTeamRequest, FinishSubsessionRequest,
    HandoffPlanStepInput, ProjectHandoffView, ProjectTeamMemberView, ProjectTeamView,
    StartSubsessionRequest, StepSubsessionSummary, SubsessionView, UpsertHandoffRequest,
    UpsertTeamMemberRequest,
};
use crate::personal_agent::team::templates::{
    default_team_templates, RoleTemplate, TemplateUpgradePreview,
};

// ── Shared `_core` functions (desktop + server) ─────────────────────────────

pub async fn project_team_templates_core() -> Result<Vec<RoleTemplate>, AppCommandError> {
    Ok(default_team_templates())
}

pub async fn project_team_get_core(
    db: &AppDatabase,
    folder_id: i32,
) -> Result<Option<ProjectTeamView>, AppCommandError> {
    service::get_project_team(&db.conn, folder_id).await
}

pub async fn project_team_list_core(
    db: &AppDatabase,
) -> Result<Vec<ProjectTeamView>, AppCommandError> {
    service::list_project_teams(&db.conn).await
}

pub async fn project_team_enable_core(
    db: &AppDatabase,
    req: EnableProjectTeamRequest,
) -> Result<ProjectTeamView, AppCommandError> {
    service::enable_project_team(&db.conn, req).await
}

pub async fn project_team_swap_lead_core(
    db: &AppDatabase,
    folder_id: i32,
    new_lead_bot_id: i32,
) -> Result<ProjectTeamView, AppCommandError> {
    service::swap_project_lead(&db.conn, folder_id, new_lead_bot_id).await
}

pub async fn project_team_member_upsert_core(
    db: &AppDatabase,
    req: UpsertTeamMemberRequest,
) -> Result<ProjectTeamMemberView, AppCommandError> {
    service::upsert_team_member(&db.conn, req).await
}

pub async fn project_team_member_set_enabled_core(
    db: &AppDatabase,
    folder_id: i32,
    member_id: i32,
    enabled: bool,
) -> Result<ProjectTeamMemberView, AppCommandError> {
    service::set_member_enabled(&db.conn, folder_id, member_id, enabled).await
}

pub async fn project_team_member_delete_core(
    db: &AppDatabase,
    folder_id: i32,
    member_id: i32,
) -> Result<bool, AppCommandError> {
    service::delete_team_member(&db.conn, folder_id, member_id).await
}

pub async fn project_team_preview_upgrade_core(
    db: &AppDatabase,
    folder_id: i32,
) -> Result<TemplateUpgradePreview, AppCommandError> {
    service::preview_team_template_upgrade(&db.conn, folder_id).await
}

pub async fn project_team_confirm_path_change_core(
    db: &AppDatabase,
    folder_id: i32,
) -> Result<ProjectTeamView, AppCommandError> {
    service::confirm_team_path_change(&db.conn, folder_id).await
}

pub async fn project_handoff_upsert_core(
    db: &AppDatabase,
    req: UpsertHandoffRequest,
) -> Result<ProjectHandoffView, AppCommandError> {
    service::upsert_handoff(&db.conn, req).await
}

pub async fn project_handoff_list_core(
    db: &AppDatabase,
    folder_id: Option<i32>,
) -> Result<Vec<ProjectHandoffView>, AppCommandError> {
    service::list_handoffs(&db.conn, folder_id).await
}

pub async fn project_handoff_accept_draft_core(
    db: &AppDatabase,
    handoff_id: i32,
    steps: Vec<HandoffPlanStepInput>,
) -> Result<AcceptHandoffDraftResult, AppCommandError> {
    service::accept_handoff_to_draft_plan(&db.conn, handoff_id, steps).await
}

pub async fn plan_step_subsession_start_core(
    db: &AppDatabase,
    req: StartSubsessionRequest,
) -> Result<SubsessionView, AppCommandError> {
    service::start_subsession(&db.conn, req).await
}

pub async fn plan_step_subsession_finish_core(
    db: &AppDatabase,
    req: FinishSubsessionRequest,
) -> Result<SubsessionView, AppCommandError> {
    service::finish_subsession(&db.conn, req).await
}

pub async fn plan_step_subsession_list_core(
    db: &AppDatabase,
    plan_id: i32,
    step_id: i32,
) -> Result<StepSubsessionSummary, AppCommandError> {
    service::subsession_summary(&db.conn, plan_id, step_id).await
}

// ── Tauri desktop command wrappers ──────────────────────────────────────────

#[cfg(feature = "tauri-runtime")]
#[cfg_attr(feature = "tauri-runtime", tauri::command)]
pub async fn project_team_templates() -> Result<Vec<RoleTemplate>, AppCommandError> {
    project_team_templates_core().await
}

#[cfg(feature = "tauri-runtime")]
#[cfg_attr(feature = "tauri-runtime", tauri::command)]
pub async fn project_team_get(
    db: State<'_, AppDatabase>,
    folder_id: i32,
) -> Result<Option<ProjectTeamView>, AppCommandError> {
    project_team_get_core(&db, folder_id).await
}

#[cfg(feature = "tauri-runtime")]
#[cfg_attr(feature = "tauri-runtime", tauri::command)]
pub async fn project_team_list(
    db: State<'_, AppDatabase>,
) -> Result<Vec<ProjectTeamView>, AppCommandError> {
    project_team_list_core(&db).await
}

#[cfg(feature = "tauri-runtime")]
#[cfg_attr(feature = "tauri-runtime", tauri::command)]
pub async fn project_team_enable(
    db: State<'_, AppDatabase>,
    req: EnableProjectTeamRequest,
) -> Result<ProjectTeamView, AppCommandError> {
    project_team_enable_core(&db, req).await
}

#[cfg(feature = "tauri-runtime")]
#[cfg_attr(feature = "tauri-runtime", tauri::command)]
pub async fn project_team_swap_lead(
    db: State<'_, AppDatabase>,
    folder_id: i32,
    new_lead_bot_id: i32,
) -> Result<ProjectTeamView, AppCommandError> {
    project_team_swap_lead_core(&db, folder_id, new_lead_bot_id).await
}

#[cfg(feature = "tauri-runtime")]
#[cfg_attr(feature = "tauri-runtime", tauri::command)]
pub async fn project_team_member_upsert(
    db: State<'_, AppDatabase>,
    req: UpsertTeamMemberRequest,
) -> Result<ProjectTeamMemberView, AppCommandError> {
    project_team_member_upsert_core(&db, req).await
}

#[cfg(feature = "tauri-runtime")]
#[cfg_attr(feature = "tauri-runtime", tauri::command)]
pub async fn project_team_member_set_enabled(
    db: State<'_, AppDatabase>,
    folder_id: i32,
    member_id: i32,
    enabled: bool,
) -> Result<ProjectTeamMemberView, AppCommandError> {
    project_team_member_set_enabled_core(&db, folder_id, member_id, enabled).await
}

#[cfg(feature = "tauri-runtime")]
#[cfg_attr(feature = "tauri-runtime", tauri::command)]
pub async fn project_team_member_delete(
    db: State<'_, AppDatabase>,
    folder_id: i32,
    member_id: i32,
) -> Result<bool, AppCommandError> {
    project_team_member_delete_core(&db, folder_id, member_id).await
}

#[cfg(feature = "tauri-runtime")]
#[cfg_attr(feature = "tauri-runtime", tauri::command)]
pub async fn project_team_preview_upgrade(
    db: State<'_, AppDatabase>,
    folder_id: i32,
) -> Result<TemplateUpgradePreview, AppCommandError> {
    project_team_preview_upgrade_core(&db, folder_id).await
}

#[cfg(feature = "tauri-runtime")]
#[cfg_attr(feature = "tauri-runtime", tauri::command)]
pub async fn project_team_confirm_path_change(
    db: State<'_, AppDatabase>,
    folder_id: i32,
) -> Result<ProjectTeamView, AppCommandError> {
    project_team_confirm_path_change_core(&db, folder_id).await
}

#[cfg(feature = "tauri-runtime")]
#[cfg_attr(feature = "tauri-runtime", tauri::command)]
pub async fn project_handoff_upsert(
    db: State<'_, AppDatabase>,
    req: UpsertHandoffRequest,
) -> Result<ProjectHandoffView, AppCommandError> {
    project_handoff_upsert_core(&db, req).await
}

#[cfg(feature = "tauri-runtime")]
#[cfg_attr(feature = "tauri-runtime", tauri::command)]
pub async fn project_handoff_list(
    db: State<'_, AppDatabase>,
    folder_id: Option<i32>,
) -> Result<Vec<ProjectHandoffView>, AppCommandError> {
    project_handoff_list_core(&db, folder_id).await
}

#[cfg(feature = "tauri-runtime")]
#[cfg_attr(feature = "tauri-runtime", tauri::command)]
pub async fn project_handoff_accept_draft(
    db: State<'_, AppDatabase>,
    handoff_id: i32,
    steps: Vec<HandoffPlanStepInput>,
) -> Result<AcceptHandoffDraftResult, AppCommandError> {
    project_handoff_accept_draft_core(&db, handoff_id, steps).await
}

#[cfg(feature = "tauri-runtime")]
#[cfg_attr(feature = "tauri-runtime", tauri::command)]
pub async fn plan_step_subsession_start(
    db: State<'_, AppDatabase>,
    req: StartSubsessionRequest,
) -> Result<SubsessionView, AppCommandError> {
    plan_step_subsession_start_core(&db, req).await
}

#[cfg(feature = "tauri-runtime")]
#[cfg_attr(feature = "tauri-runtime", tauri::command)]
pub async fn plan_step_subsession_finish(
    db: State<'_, AppDatabase>,
    req: FinishSubsessionRequest,
) -> Result<SubsessionView, AppCommandError> {
    plan_step_subsession_finish_core(&db, req).await
}

#[cfg(feature = "tauri-runtime")]
#[cfg_attr(feature = "tauri-runtime", tauri::command)]
pub async fn plan_step_subsession_list(
    db: State<'_, AppDatabase>,
    plan_id: i32,
    step_id: i32,
) -> Result<StepSubsessionSummary, AppCommandError> {
    plan_step_subsession_list_core(&db, plan_id, step_id).await
}
