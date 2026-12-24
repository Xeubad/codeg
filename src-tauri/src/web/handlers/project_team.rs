use std::sync::Arc;

use axum::{extract::Extension, routing::post, Json, Router};
use serde::Deserialize;

use crate::app_error::AppCommandError;
use crate::app_state::AppState;
use crate::commands::project_team as cmd;
use crate::personal_agent::team::service::{
    AcceptHandoffDraftResult, EnableProjectTeamRequest, FinishSubsessionRequest,
    HandoffPlanStepInput, ProjectHandoffView, ProjectTeamMemberView, ProjectTeamView,
    StartSubsessionRequest, StepSubsessionSummary, SubsessionView, UpsertHandoffRequest,
    UpsertTeamMemberRequest,
};
use crate::personal_agent::team::templates::{RoleTemplate, TemplateUpgradePreview};

pub async fn project_team_templates() -> Result<Json<Vec<RoleTemplate>>, AppCommandError> {
    Ok(Json(cmd::project_team_templates_core().await?))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderIdParams {
    pub folder_id: i32,
}

pub async fn project_team_get(
    Extension(state): Extension<Arc<AppState>>,
    Json(params): Json<FolderIdParams>,
) -> Result<Json<Option<ProjectTeamView>>, AppCommandError> {
    Ok(Json(
        cmd::project_team_get_core(&state.db, params.folder_id).await?,
    ))
}

pub async fn project_team_list(
    Extension(state): Extension<Arc<AppState>>,
) -> Result<Json<Vec<ProjectTeamView>>, AppCommandError> {
    Ok(Json(cmd::project_team_list_core(&state.db).await?))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnableParams {
    pub req: EnableProjectTeamRequest,
}

pub async fn project_team_enable(
    Extension(state): Extension<Arc<AppState>>,
    Json(params): Json<EnableParams>,
) -> Result<Json<ProjectTeamView>, AppCommandError> {
    Ok(Json(
        cmd::project_team_enable_core(&state.db, params.req).await?,
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SwapLeadParams {
    pub folder_id: i32,
    pub new_lead_bot_id: i32,
}

pub async fn project_team_swap_lead(
    Extension(state): Extension<Arc<AppState>>,
    Json(params): Json<SwapLeadParams>,
) -> Result<Json<ProjectTeamView>, AppCommandError> {
    Ok(Json(
        cmd::project_team_swap_lead_core(&state.db, params.folder_id, params.new_lead_bot_id)
            .await?,
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemberUpsertParams {
    pub req: UpsertTeamMemberRequest,
}

pub async fn project_team_member_upsert(
    Extension(state): Extension<Arc<AppState>>,
    Json(params): Json<MemberUpsertParams>,
) -> Result<Json<ProjectTeamMemberView>, AppCommandError> {
    Ok(Json(
        cmd::project_team_member_upsert_core(&state.db, params.req).await?,
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemberSetEnabledParams {
    pub folder_id: i32,
    pub member_id: i32,
    pub enabled: bool,
}

pub async fn project_team_member_set_enabled(
    Extension(state): Extension<Arc<AppState>>,
    Json(params): Json<MemberSetEnabledParams>,
) -> Result<Json<ProjectTeamMemberView>, AppCommandError> {
    Ok(Json(
        cmd::project_team_member_set_enabled_core(
            &state.db,
            params.folder_id,
            params.member_id,
            params.enabled,
        )
        .await?,
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemberDeleteParams {
    pub folder_id: i32,
    pub member_id: i32,
}

pub async fn project_team_member_delete(
    Extension(state): Extension<Arc<AppState>>,
    Json(params): Json<MemberDeleteParams>,
) -> Result<Json<bool>, AppCommandError> {
    Ok(Json(
        cmd::project_team_member_delete_core(&state.db, params.folder_id, params.member_id).await?,
    ))
}

pub async fn project_team_preview_upgrade(
    Extension(state): Extension<Arc<AppState>>,
    Json(params): Json<FolderIdParams>,
) -> Result<Json<TemplateUpgradePreview>, AppCommandError> {
    Ok(Json(
        cmd::project_team_preview_upgrade_core(&state.db, params.folder_id).await?,
    ))
}

pub async fn project_team_confirm_path_change(
    Extension(state): Extension<Arc<AppState>>,
    Json(params): Json<FolderIdParams>,
) -> Result<Json<ProjectTeamView>, AppCommandError> {
    Ok(Json(
        cmd::project_team_confirm_path_change_core(&state.db, params.folder_id).await?,
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HandoffUpsertParams {
    pub req: UpsertHandoffRequest,
}

pub async fn project_handoff_upsert(
    Extension(state): Extension<Arc<AppState>>,
    Json(params): Json<HandoffUpsertParams>,
) -> Result<Json<ProjectHandoffView>, AppCommandError> {
    Ok(Json(
        cmd::project_handoff_upsert_core(&state.db, params.req).await?,
    ))
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct HandoffListParams {
    #[serde(default)]
    pub folder_id: Option<i32>,
}

pub async fn project_handoff_list(
    Extension(state): Extension<Arc<AppState>>,
    Json(params): Json<HandoffListParams>,
) -> Result<Json<Vec<ProjectHandoffView>>, AppCommandError> {
    Ok(Json(
        cmd::project_handoff_list_core(&state.db, params.folder_id).await?,
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HandoffAcceptDraftParams {
    pub handoff_id: i32,
    #[serde(default)]
    pub steps: Vec<HandoffPlanStepInput>,
}

pub async fn project_handoff_accept_draft(
    Extension(state): Extension<Arc<AppState>>,
    Json(params): Json<HandoffAcceptDraftParams>,
) -> Result<Json<AcceptHandoffDraftResult>, AppCommandError> {
    Ok(Json(
        cmd::project_handoff_accept_draft_core(&state.db, params.handoff_id, params.steps).await?,
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubsessionStartParams {
    pub req: StartSubsessionRequest,
}

pub async fn plan_step_subsession_start(
    Extension(state): Extension<Arc<AppState>>,
    Json(params): Json<SubsessionStartParams>,
) -> Result<Json<SubsessionView>, AppCommandError> {
    Ok(Json(
        cmd::plan_step_subsession_start_core(&state.db, params.req).await?,
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubsessionFinishParams {
    pub req: FinishSubsessionRequest,
}

pub async fn plan_step_subsession_finish(
    Extension(state): Extension<Arc<AppState>>,
    Json(params): Json<SubsessionFinishParams>,
) -> Result<Json<SubsessionView>, AppCommandError> {
    Ok(Json(
        cmd::plan_step_subsession_finish_core(&state.db, params.req).await?,
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubsessionListParams {
    pub plan_id: i32,
    pub step_id: i32,
}

pub async fn plan_step_subsession_list(
    Extension(state): Extension<Arc<AppState>>,
    Json(params): Json<SubsessionListParams>,
) -> Result<Json<StepSubsessionSummary>, AppCommandError> {
    Ok(Json(
        cmd::plan_step_subsession_list_core(&state.db, params.plan_id, params.step_id).await?,
    ))
}

/// Sub-router mounted onto the main API router so `web/router.rs` stays shallow.
pub fn router() -> Router {
    Router::new()
        .route("/project_team_templates", post(project_team_templates))
        .route("/project_team_get", post(project_team_get))
        .route("/project_team_list", post(project_team_list))
        .route("/project_team_enable", post(project_team_enable))
        .route("/project_team_swap_lead", post(project_team_swap_lead))
        .route(
            "/project_team_member_upsert",
            post(project_team_member_upsert),
        )
        .route(
            "/project_team_member_set_enabled",
            post(project_team_member_set_enabled),
        )
        .route(
            "/project_team_member_delete",
            post(project_team_member_delete),
        )
        .route(
            "/project_team_preview_upgrade",
            post(project_team_preview_upgrade),
        )
        .route(
            "/project_team_confirm_path_change",
            post(project_team_confirm_path_change),
        )
        .route("/project_handoff_upsert", post(project_handoff_upsert))
        .route("/project_handoff_list", post(project_handoff_list))
        .route(
            "/project_handoff_accept_draft",
            post(project_handoff_accept_draft),
        )
        .route(
            "/plan_step_subsession_start",
            post(plan_step_subsession_start),
        )
        .route(
            "/plan_step_subsession_finish",
            post(plan_step_subsession_finish),
        )
        .route(
            "/plan_step_subsession_list",
            post(plan_step_subsession_list),
        )
}
