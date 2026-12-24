//! Dual-mode commands for the Herdr-style Dev Workbench deterministic summary.
//!
//! Shared business logic lives in `*_core` functions taking `&AppDatabase`;
//! Tauri desktop wrappers delegate directly to them.

#[cfg(feature = "tauri-runtime")]
use tauri::State;

#[cfg(feature = "tauri-runtime")]
pub mod terminal;

use crate::app_error::AppCommandError;
use crate::db::AppDatabase;
use crate::personal_agent::workbench::{
    self, ProjectWorkbenchView, WorkbenchHomeView,
};

// ── Shared `_core` functions (desktop + server) ─────────────────────────────

pub async fn dev_workbench_home_core(
    db: &AppDatabase,
) -> Result<WorkbenchHomeView, AppCommandError> {
    workbench::build_workbench_home(&db.conn).await
}

pub async fn dev_workbench_project_core(
    db: &AppDatabase,
    folder_id: i32,
) -> Result<ProjectWorkbenchView, AppCommandError> {
    workbench::build_project_workbench(&db.conn, folder_id).await
}

// ── Tauri desktop command wrappers ──────────────────────────────────────────

#[cfg(feature = "tauri-runtime")]
#[cfg_attr(feature = "tauri-runtime", tauri::command)]
pub async fn dev_workbench_home(
    db: State<'_, AppDatabase>,
) -> Result<WorkbenchHomeView, AppCommandError> {
    dev_workbench_home_core(&db).await
}

#[cfg(feature = "tauri-runtime")]
#[cfg_attr(feature = "tauri-runtime", tauri::command)]
pub async fn dev_workbench_project(
    db: State<'_, AppDatabase>,
    folder_id: i32,
) -> Result<ProjectWorkbenchView, AppCommandError> {
    dev_workbench_project_core(&db, folder_id).await
}
