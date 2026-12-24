use std::sync::Arc;

use axum::{extract::Extension, routing::post, Json, Router};
use serde::Deserialize;

use crate::app_error::AppCommandError;
use crate::app_state::AppState;
use crate::commands::model_policy as cmd;
use crate::personal_agent::model_policy::{
    DeleteModelPolicyRequest, EffectiveModelPolicy, ModelPolicyOverview, PolicyRowView,
    ResolvePolicyRequest, UpsertModelPolicyRequest,
};

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct OverviewParams {
    #[serde(default)]
    pub folder_id: Option<i32>,
}

pub async fn model_policy_overview(
    Extension(state): Extension<Arc<AppState>>,
    Json(params): Json<OverviewParams>,
) -> Result<Json<ModelPolicyOverview>, AppCommandError> {
    Ok(Json(
        cmd::model_policy_overview_core(&state.db, params.folder_id).await?,
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpsertParams {
    pub req: UpsertModelPolicyRequest,
}

pub async fn model_policy_upsert(
    Extension(state): Extension<Arc<AppState>>,
    Json(params): Json<UpsertParams>,
) -> Result<Json<PolicyRowView>, AppCommandError> {
    Ok(Json(
        cmd::model_policy_upsert_core(&state.db, params.req).await?,
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteParams {
    pub req: DeleteModelPolicyRequest,
}

pub async fn model_policy_delete(
    Extension(state): Extension<Arc<AppState>>,
    Json(params): Json<DeleteParams>,
) -> Result<Json<bool>, AppCommandError> {
    Ok(Json(
        cmd::model_policy_delete_core(&state.db, params.req).await?,
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolveEffectiveParams {
    pub req: ResolvePolicyRequest,
}

pub async fn model_policy_resolve_effective(
    Extension(state): Extension<Arc<AppState>>,
    Json(params): Json<ResolveEffectiveParams>,
) -> Result<Json<EffectiveModelPolicy>, AppCommandError> {
    Ok(Json(
        cmd::model_policy_resolve_effective_core(&state.db, params.req).await?,
    ))
}

/// Sub-router mounted onto the main API router so `web/router.rs` stays shallow.
pub fn router() -> Router {
    Router::new()
        .route("/model_policy_overview", post(model_policy_overview))
        .route("/model_policy_upsert", post(model_policy_upsert))
        .route("/model_policy_delete", post(model_policy_delete))
        .route(
            "/model_policy_resolve_effective",
            post(model_policy_resolve_effective),
        )
}
