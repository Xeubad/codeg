use std::sync::Arc;

use axum::{extract::Extension, routing::post, Json, Router};
use serde::Deserialize;

use crate::app_error::AppCommandError;
use crate::app_state::AppState;
use crate::commands::experience as cmd;
use crate::personal_agent::experience::{
    ConfirmCandidateRequest, CreateCandidateRequest, CreateCandidateResult, EditExperienceRequest,
    ExperienceView, ListExperienceRequest, RecallRequest, RecallResult, TaskRecalledExperienceView,
};

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ListParams {
    #[serde(default)]
    pub req: Option<ListExperienceRequest>,
}

pub async fn experience_list(
    Extension(state): Extension<Arc<AppState>>,
    Json(params): Json<ListParams>,
) -> Result<Json<Vec<ExperienceView>>, AppCommandError> {
    Ok(Json(cmd::experience_list_core(&state.db, params.req).await?))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateCandidateParams {
    pub req: CreateCandidateRequest,
}

pub async fn experience_create_candidate(
    Extension(state): Extension<Arc<AppState>>,
    Json(params): Json<CreateCandidateParams>,
) -> Result<Json<CreateCandidateResult>, AppCommandError> {
    Ok(Json(
        cmd::experience_create_candidate_core(&state.db, params.req).await?,
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfirmParams {
    pub id: i32,
    #[serde(default)]
    pub req: Option<ConfirmCandidateRequest>,
}

pub async fn experience_confirm(
    Extension(state): Extension<Arc<AppState>>,
    Json(params): Json<ConfirmParams>,
) -> Result<Json<ExperienceView>, AppCommandError> {
    Ok(Json(
        cmd::experience_confirm_core(&state.db, params.id, params.req).await?,
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RejectParams {
    pub id: i32,
}

pub async fn experience_reject(
    Extension(state): Extension<Arc<AppState>>,
    Json(params): Json<RejectParams>,
) -> Result<Json<ExperienceView>, AppCommandError> {
    Ok(Json(cmd::experience_reject_core(&state.db, params.id).await?))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditParams {
    pub experience_uid: String,
    pub req: EditExperienceRequest,
}

pub async fn experience_edit(
    Extension(state): Extension<Arc<AppState>>,
    Json(params): Json<EditParams>,
) -> Result<Json<ExperienceView>, AppCommandError> {
    Ok(Json(
        cmd::experience_edit_core(&state.db, params.experience_uid, params.req).await?,
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExperienceUidParams {
    pub experience_uid: String,
}

pub async fn experience_revoke(
    Extension(state): Extension<Arc<AppState>>,
    Json(params): Json<ExperienceUidParams>,
) -> Result<Json<ExperienceView>, AppCommandError> {
    Ok(Json(
        cmd::experience_revoke_core(&state.db, params.experience_uid).await?,
    ))
}

pub async fn experience_delete(
    Extension(state): Extension<Arc<AppState>>,
    Json(params): Json<ExperienceUidParams>,
) -> Result<Json<ExperienceView>, AppCommandError> {
    Ok(Json(
        cmd::experience_delete_core(&state.db, params.experience_uid).await?,
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecallPreviewParams {
    pub req: RecallRequest,
}

pub async fn experience_recall_preview(
    Extension(state): Extension<Arc<AppState>>,
    Json(params): Json<RecallPreviewParams>,
) -> Result<Json<RecallResult>, AppCommandError> {
    Ok(Json(
        cmd::experience_recall_preview_core(&state.db, params.req).await?,
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskUsedParams {
    pub dispatch_id: i32,
}

pub async fn experience_task_used(
    Extension(state): Extension<Arc<AppState>>,
    Json(params): Json<TaskUsedParams>,
) -> Result<Json<Vec<TaskRecalledExperienceView>>, AppCommandError> {
    Ok(Json(
        cmd::experience_task_used_core(&state.db, params.dispatch_id).await?,
    ))
}

/// Sub-router mounted onto the main API router so `web/router.rs` stays shallow.
pub fn router() -> Router {
    Router::new()
        .route("/experience_list", post(experience_list))
        .route(
            "/experience_create_candidate",
            post(experience_create_candidate),
        )
        .route("/experience_confirm", post(experience_confirm))
        .route("/experience_reject", post(experience_reject))
        .route("/experience_edit", post(experience_edit))
        .route("/experience_revoke", post(experience_revoke))
        .route("/experience_delete", post(experience_delete))
        .route(
            "/experience_recall_preview",
            post(experience_recall_preview),
        )
        .route("/experience_task_used", post(experience_task_used))
}
