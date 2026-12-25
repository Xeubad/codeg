//! Dual-mode commands for 4-Layer Agent Memory & Member Experience Lifecycle.
//!
//! Shared business logic lives in `*_core` functions taking `&AppDatabase`;
//! Tauri desktop wrappers delegate directly to them.

#[cfg(feature = "tauri-runtime")]
use tauri::State;

use crate::app_error::AppCommandError;
use crate::db::AppDatabase;
use crate::personal_agent::experience::{
    self, ConfirmCandidateRequest, CreateCandidateRequest, CreateCandidateResult,
    EditExperienceRequest, ExperienceView, ListExperienceRequest, RecallRequest, RecallResult,
    TaskRecalledExperienceView,
};

// ── Shared `_core` functions (desktop + server) ─────────────────────────────

pub async fn experience_list_core(
    db: &AppDatabase,
    req: Option<ListExperienceRequest>,
) -> Result<Vec<ExperienceView>, AppCommandError> {
    experience::list_experiences(&db.conn, req.unwrap_or_default()).await
}

pub async fn experience_create_candidate_core(
    db: &AppDatabase,
    req: CreateCandidateRequest,
) -> Result<CreateCandidateResult, AppCommandError> {
    experience::create_candidate(&db.conn, req).await
}

pub async fn experience_confirm_core(
    db: &AppDatabase,
    id: i32,
    req: Option<ConfirmCandidateRequest>,
) -> Result<ExperienceView, AppCommandError> {
    experience::confirm_candidate(&db.conn, id, req.unwrap_or_default()).await
}

pub async fn experience_reject_core(
    db: &AppDatabase,
    id: i32,
) -> Result<ExperienceView, AppCommandError> {
    experience::reject_candidate(&db.conn, id).await
}

pub async fn experience_edit_core(
    db: &AppDatabase,
    experience_uid: String,
    req: EditExperienceRequest,
) -> Result<ExperienceView, AppCommandError> {
    experience::edit_experience(&db.conn, &experience_uid, req).await
}

pub async fn experience_revoke_core(
    db: &AppDatabase,
    experience_uid: String,
) -> Result<ExperienceView, AppCommandError> {
    experience::revoke_experience(&db.conn, &experience_uid).await
}

pub async fn experience_delete_core(
    db: &AppDatabase,
    experience_uid: String,
) -> Result<ExperienceView, AppCommandError> {
    experience::delete_experience(&db.conn, &experience_uid).await
}

pub async fn experience_recall_preview_core(
    db: &AppDatabase,
    mut req: RecallRequest,
) -> Result<RecallResult, AppCommandError> {
    // Preview never writes recall log entries.
    req.record_recall = false;
    experience::recall_for_task(&db.conn, req).await
}

pub async fn experience_task_used_core(
    db: &AppDatabase,
    dispatch_id: i32,
) -> Result<Vec<TaskRecalledExperienceView>, AppCommandError> {
    experience::list_task_recalled_experiences(&db.conn, dispatch_id).await
}

// ── Tauri desktop command wrappers ──────────────────────────────────────────

#[cfg(feature = "tauri-runtime")]
#[cfg_attr(feature = "tauri-runtime", tauri::command)]
pub async fn experience_list(
    db: State<'_, AppDatabase>,
    req: Option<ListExperienceRequest>,
) -> Result<Vec<ExperienceView>, AppCommandError> {
    experience_list_core(&db, req).await
}

#[cfg(feature = "tauri-runtime")]
#[cfg_attr(feature = "tauri-runtime", tauri::command)]
pub async fn experience_create_candidate(
    db: State<'_, AppDatabase>,
    req: CreateCandidateRequest,
) -> Result<CreateCandidateResult, AppCommandError> {
    experience_create_candidate_core(&db, req).await
}

#[cfg(feature = "tauri-runtime")]
#[cfg_attr(feature = "tauri-runtime", tauri::command)]
pub async fn experience_confirm(
    db: State<'_, AppDatabase>,
    id: i32,
    req: Option<ConfirmCandidateRequest>,
) -> Result<ExperienceView, AppCommandError> {
    experience_confirm_core(&db, id, req).await
}

#[cfg(feature = "tauri-runtime")]
#[cfg_attr(feature = "tauri-runtime", tauri::command)]
pub async fn experience_reject(
    db: State<'_, AppDatabase>,
    id: i32,
) -> Result<ExperienceView, AppCommandError> {
    experience_reject_core(&db, id).await
}

#[cfg(feature = "tauri-runtime")]
#[cfg_attr(feature = "tauri-runtime", tauri::command)]
pub async fn experience_edit(
    db: State<'_, AppDatabase>,
    experience_uid: String,
    req: EditExperienceRequest,
) -> Result<ExperienceView, AppCommandError> {
    experience_edit_core(&db, experience_uid, req).await
}

#[cfg(feature = "tauri-runtime")]
#[cfg_attr(feature = "tauri-runtime", tauri::command)]
pub async fn experience_revoke(
    db: State<'_, AppDatabase>,
    experience_uid: String,
) -> Result<ExperienceView, AppCommandError> {
    experience_revoke_core(&db, experience_uid).await
}

#[cfg(feature = "tauri-runtime")]
#[cfg_attr(feature = "tauri-runtime", tauri::command)]
pub async fn experience_delete(
    db: State<'_, AppDatabase>,
    experience_uid: String,
) -> Result<ExperienceView, AppCommandError> {
    experience_delete_core(&db, experience_uid).await
}

#[cfg(feature = "tauri-runtime")]
#[cfg_attr(feature = "tauri-runtime", tauri::command)]
pub async fn experience_recall_preview(
    db: State<'_, AppDatabase>,
    req: RecallRequest,
) -> Result<RecallResult, AppCommandError> {
    experience_recall_preview_core(&db, req).await
}

#[cfg(feature = "tauri-runtime")]
#[cfg_attr(feature = "tauri-runtime", tauri::command)]
pub async fn experience_task_used(
    db: State<'_, AppDatabase>,
    dispatch_id: i32,
) -> Result<Vec<TaskRecalledExperienceView>, AppCommandError> {
    experience_task_used_core(&db, dispatch_id).await
}
