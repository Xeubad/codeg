//! Dual-mode commands for Remote Access, EasyTier Adapter, Listen Endpoint
//! Validation, Resident Host Diagnostics, and Mobile L3 Capabilities.

use std::path::Path;

#[cfg(feature = "tauri-runtime")]
use tauri::{AppHandle, Manager, State};

use crate::app_error::AppCommandError;
use crate::db::AppDatabase;
use crate::web::remote_access::{
    self, MobileCapabilitiesView, RemoteAccessConfig, RemoteAccessStatusView, RemoteEndpointError,
    ValidatedEndpoint,
};

// ── Shared `_core` functions (desktop + server) ─────────────────────────────

pub async fn remote_access_status_core(
    db: &AppDatabase,
    data_dir: &Path,
) -> Result<RemoteAccessStatusView, AppCommandError> {
    remote_access::build_remote_access_status(&db.conn, data_dir).await
}

pub fn remote_access_validate_core(
    config: &RemoteAccessConfig,
) -> Result<ValidatedEndpoint, RemoteEndpointError> {
    let interfaces = remote_access::list_host_interfaces();
    remote_access::validate_listen_endpoint(config, &interfaces)
}

pub async fn remote_access_save_config_core(
    db: &AppDatabase,
    config: RemoteAccessConfig,
) -> Result<RemoteAccessConfig, AppCommandError> {
    remote_access::save_remote_access_config(&db.conn, &config).await
}

pub async fn remote_access_revoke_auth_core(db: &AppDatabase) -> Result<String, AppCommandError> {
    remote_access::revoke_remote_access_auth(&db.conn).await
}

pub fn remote_access_mobile_capabilities_core(data_dir: &Path) -> MobileCapabilitiesView {
    let host = remote_access::resident_host_status(data_dir, "codeg.db");
    remote_access::mobile_capabilities(host.writable)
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
pub async fn remote_access_status(
    app: AppHandle,
    db: State<'_, AppDatabase>,
) -> Result<RemoteAccessStatusView, AppCommandError> {
    let data_dir = resolve_data_dir(&app)?;
    remote_access_status_core(&db, &data_dir).await
}

#[cfg(feature = "tauri-runtime")]
#[cfg_attr(feature = "tauri-runtime", tauri::command)]
pub async fn remote_access_validate(
    config: RemoteAccessConfig,
) -> Result<ValidatedEndpoint, AppCommandError> {
    remote_access_validate_core(&config).map_err(|e| {
        AppCommandError::new(crate::app_error::AppErrorCode::InvalidInput, e.to_string())
    })
}

#[cfg(feature = "tauri-runtime")]
#[cfg_attr(feature = "tauri-runtime", tauri::command)]
pub async fn remote_access_save_config(
    db: State<'_, AppDatabase>,
    config: RemoteAccessConfig,
) -> Result<RemoteAccessConfig, AppCommandError> {
    remote_access_save_config_core(&db, config).await
}

#[cfg(feature = "tauri-runtime")]
#[cfg_attr(feature = "tauri-runtime", tauri::command)]
pub async fn remote_access_revoke_auth(
    db: State<'_, AppDatabase>,
) -> Result<String, AppCommandError> {
    remote_access_revoke_auth_core(&db).await
}

#[cfg(feature = "tauri-runtime")]
#[cfg_attr(feature = "tauri-runtime", tauri::command)]
pub async fn remote_access_mobile_capabilities(
    app: AppHandle,
) -> Result<MobileCapabilitiesView, AppCommandError> {
    let data_dir = resolve_data_dir(&app)?;
    Ok(remote_access_mobile_capabilities_core(&data_dir))
}
