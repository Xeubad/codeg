//! Dual-mode commands for Agent & Model Unified Management Center (Scheme C).
//!
//! Shared business logic lives in `*_core` functions taking `&AppDatabase`;
//! Tauri desktop wrappers delegate directly to them.

#[cfg(feature = "tauri-runtime")]
use tauri::State;

use crate::app_error::AppCommandError;
use crate::db::AppDatabase;
use crate::personal_agent::model_policy::{
    self, DeleteModelPolicyRequest, EffectiveModelPolicy, ModelPolicyOverview, PolicyRowView,
    ResolvePolicyRequest, UpsertModelPolicyRequest,
};

// ── Shared `_core` functions (desktop + server) ─────────────────────────────

pub async fn model_policy_overview_core(
    db: &AppDatabase,
    folder_id: Option<i32>,
) -> Result<ModelPolicyOverview, AppCommandError> {
    model_policy::list_model_policy_overview(&db.conn, folder_id).await
}

pub async fn model_policy_upsert_core(
    db: &AppDatabase,
    req: UpsertModelPolicyRequest,
) -> Result<PolicyRowView, AppCommandError> {
    model_policy::upsert_policy(&db.conn, req).await
}

pub async fn model_policy_delete_core(
    db: &AppDatabase,
    req: DeleteModelPolicyRequest,
) -> Result<bool, AppCommandError> {
    model_policy::delete_policy(&db.conn, req).await
}

pub async fn model_policy_resolve_effective_core(
    db: &AppDatabase,
    req: ResolvePolicyRequest,
) -> Result<EffectiveModelPolicy, AppCommandError> {
    model_policy::resolve_effective_policy(&db.conn, req).await
}

// ── Tauri desktop command wrappers ──────────────────────────────────────────

#[cfg(feature = "tauri-runtime")]
#[cfg_attr(feature = "tauri-runtime", tauri::command)]
pub async fn model_policy_overview(
    db: State<'_, AppDatabase>,
    folder_id: Option<i32>,
) -> Result<ModelPolicyOverview, AppCommandError> {
    model_policy_overview_core(&db, folder_id).await
}

#[cfg(feature = "tauri-runtime")]
#[cfg_attr(feature = "tauri-runtime", tauri::command)]
pub async fn model_policy_upsert(
    db: State<'_, AppDatabase>,
    req: UpsertModelPolicyRequest,
) -> Result<PolicyRowView, AppCommandError> {
    model_policy_upsert_core(&db, req).await
}

#[cfg(feature = "tauri-runtime")]
#[cfg_attr(feature = "tauri-runtime", tauri::command)]
pub async fn model_policy_delete(
    db: State<'_, AppDatabase>,
    req: DeleteModelPolicyRequest,
) -> Result<bool, AppCommandError> {
    model_policy_delete_core(&db, req).await
}

#[cfg(feature = "tauri-runtime")]
#[cfg_attr(feature = "tauri-runtime", tauri::command)]
pub async fn model_policy_resolve_effective(
    db: State<'_, AppDatabase>,
    req: ResolvePolicyRequest,
) -> Result<EffectiveModelPolicy, AppCommandError> {
    model_policy_resolve_effective_core(&db, req).await
}
