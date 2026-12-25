use std::sync::Arc;

use axum::{extract::Extension, routing::post, Json, Router};
use serde::Deserialize;

use crate::app_error::AppCommandError;
use crate::app_state::AppState;
use crate::commands::dev_workbench as cmd;
use crate::personal_agent::workbench::{ProjectWorkbenchView, WorkbenchHomeView};

pub async fn dev_workbench_home(
    Extension(state): Extension<Arc<AppState>>,
) -> Result<Json<WorkbenchHomeView>, AppCommandError> {
    Ok(Json(cmd::dev_workbench_home_core(&state.db).await?))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectParams {
    pub folder_id: i32,
}

pub async fn dev_workbench_project(
    Extension(state): Extension<Arc<AppState>>,
    Json(params): Json<ProjectParams>,
) -> Result<Json<ProjectWorkbenchView>, AppCommandError> {
    Ok(Json(
        cmd::dev_workbench_project_core(&state.db, params.folder_id).await?,
    ))
}

/// Sub-router mounted onto the main API router so `web/router.rs` stays shallow.
pub fn router() -> Router {
    Router::new()
        .route("/dev_workbench_home", post(dev_workbench_home))
        .route("/dev_workbench_project", post(dev_workbench_project))
}
