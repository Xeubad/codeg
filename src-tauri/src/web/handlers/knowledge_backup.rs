use std::sync::Arc;

use axum::{extract::Extension, routing::post, Json, Router};
use serde::Deserialize;

use crate::app_error::AppCommandError;
use crate::app_state::AppState;
use crate::commands::knowledge_backup as cmd;
use crate::personal_agent::knowledge_backup::{
    KnowledgeExportRequest, KnowledgeExportResult, KnowledgeImportPreview, KnowledgeImportRequest,
    KnowledgeImportResult, KnowledgePreviewRequest,
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportParams {
    pub req: KnowledgeExportRequest,
}

pub async fn knowledge_backup_export(
    Extension(state): Extension<Arc<AppState>>,
    Json(params): Json<ExportParams>,
) -> Result<Json<KnowledgeExportResult>, AppCommandError> {
    let data_dir = crate::paths::resolve_effective_data_dir(&state.data_dir);
    Ok(Json(
        cmd::knowledge_backup_export_core(&state.db, &data_dir, params.req).await?,
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewParams {
    pub req: KnowledgePreviewRequest,
}

pub async fn knowledge_backup_preview(
    Extension(state): Extension<Arc<AppState>>,
    Json(params): Json<PreviewParams>,
) -> Result<Json<KnowledgeImportPreview>, AppCommandError> {
    Ok(Json(
        cmd::knowledge_backup_preview_core(&state.db, params.req).await?,
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportParams {
    pub req: KnowledgeImportRequest,
}

pub async fn knowledge_backup_import(
    Extension(state): Extension<Arc<AppState>>,
    Json(params): Json<ImportParams>,
) -> Result<Json<KnowledgeImportResult>, AppCommandError> {
    let data_dir = crate::paths::resolve_effective_data_dir(&state.data_dir);
    Ok(Json(
        cmd::knowledge_backup_import_core(&state.db, &data_dir, params.req).await?,
    ))
}

/// Sub-router mounted onto the main API router so `web/router.rs` stays shallow.
pub fn router() -> Router {
    Router::new()
        .route("/knowledge_backup_export", post(knowledge_backup_export))
        .route("/knowledge_backup_preview", post(knowledge_backup_preview))
        .route("/knowledge_backup_import", post(knowledge_backup_import))
}
