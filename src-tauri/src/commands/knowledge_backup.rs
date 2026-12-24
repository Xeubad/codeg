//! Dual-mode commands for Encrypted Personal Knowledge Backup & Migration.

use std::path::Path;

#[cfg(feature = "tauri-runtime")]
use tauri::{AppHandle, Manager, State};

use crate::app_error::AppCommandError;
use crate::db::AppDatabase;
use crate::personal_agent::knowledge_backup::{
    self, KnowledgeExportRequest, KnowledgeExportResult, KnowledgeImportPreview,
    KnowledgeImportRequest, KnowledgeImportResult, KnowledgePreviewRequest,
};

// ── Shared `_core` functions (desktop + server) ─────────────────────────────

pub async fn knowledge_backup_export_core(
    db: &AppDatabase,
    data_dir: &Path,
    req: KnowledgeExportRequest,
) -> Result<KnowledgeExportResult, AppCommandError> {
    knowledge_backup::export_knowledge_package(&db.conn, data_dir, req).await
}

pub async fn knowledge_backup_preview_core(
    db: &AppDatabase,
    req: KnowledgePreviewRequest,
) -> Result<KnowledgeImportPreview, AppCommandError> {
    knowledge_backup::preview_knowledge_package(&db.conn, req).await
}

pub async fn knowledge_backup_import_core(
    db: &AppDatabase,
    data_dir: &Path,
    req: KnowledgeImportRequest,
) -> Result<KnowledgeImportResult, AppCommandError> {
    knowledge_backup::import_knowledge_package(&db.conn, data_dir, req).await
}

// ── Tauri desktop command wrappers ──────────────────────────────────────────

#[cfg(feature = "tauri-runtime")]
fn resolve_data_dir(app: &AppHandle) -> Result<std::path::PathBuf, AppCommandError> {
    let fallback = app
        .path()
        .app_data_dir()
        .map_err(|e| AppCommandError::io_error("Resolve app data dir").with_detail(e.to_string()))?;
    Ok(crate::paths::resolve_effective_data_dir(&fallback))
}

#[cfg(feature = "tauri-runtime")]
#[cfg_attr(feature = "tauri-runtime", tauri::command)]
pub async fn knowledge_backup_export(
    app: AppHandle,
    db: State<'_, AppDatabase>,
    req: KnowledgeExportRequest,
) -> Result<KnowledgeExportResult, AppCommandError> {
    let data_dir = resolve_data_dir(&app)?;
    knowledge_backup_export_core(&db, &data_dir, req).await
}

#[cfg(feature = "tauri-runtime")]
#[cfg_attr(feature = "tauri-runtime", tauri::command)]
pub async fn knowledge_backup_preview(
    db: State<'_, AppDatabase>,
    req: KnowledgePreviewRequest,
) -> Result<KnowledgeImportPreview, AppCommandError> {
    knowledge_backup_preview_core(&db, req).await
}

#[cfg(feature = "tauri-runtime")]
#[cfg_attr(feature = "tauri-runtime", tauri::command)]
pub async fn knowledge_backup_import(
    app: AppHandle,
    db: State<'_, AppDatabase>,
    req: KnowledgeImportRequest,
) -> Result<KnowledgeImportResult, AppCommandError> {
    let data_dir = resolve_data_dir(&app)?;
    knowledge_backup_import_core(&db, &data_dir, req).await
}
