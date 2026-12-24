use std::sync::Arc;

use axum::{extract::Extension, routing::post, Json, Router};
use serde::Deserialize;

use crate::app_error::{AppCommandError, AppErrorCode};
use crate::app_state::AppState;
use crate::commands::remote_access as cmd;
use crate::web::remote_access::{
    MobileCapabilitiesView, RemoteAccessConfig, RemoteAccessStatusView, ValidatedEndpoint,
};

pub async fn remote_access_status(
    Extension(state): Extension<Arc<AppState>>,
) -> Result<Json<RemoteAccessStatusView>, AppCommandError> {
    let data_dir = crate::paths::resolve_effective_data_dir(&state.data_dir);
    Ok(Json(cmd::remote_access_status_core(&state.db, &data_dir).await?))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigParams {
    pub config: RemoteAccessConfig,
}

pub async fn remote_access_validate(
    Json(params): Json<ConfigParams>,
) -> Result<Json<ValidatedEndpoint>, AppCommandError> {
    cmd::remote_access_validate_core(&params.config)
        .map(Json)
        .map_err(|e| AppCommandError::new(AppErrorCode::InvalidInput, e.to_string()))
}

pub async fn remote_access_save_config(
    Extension(state): Extension<Arc<AppState>>,
    Json(params): Json<ConfigParams>,
) -> Result<Json<RemoteAccessConfig>, AppCommandError> {
    Ok(Json(
        cmd::remote_access_save_config_core(&state.db, params.config).await?,
    ))
}

pub async fn remote_access_revoke_auth(
    Extension(state): Extension<Arc<AppState>>,
) -> Result<Json<String>, AppCommandError> {
    Ok(Json(cmd::remote_access_revoke_auth_core(&state.db).await?))
}

pub async fn remote_access_mobile_capabilities(
    Extension(state): Extension<Arc<AppState>>,
) -> Result<Json<MobileCapabilitiesView>, AppCommandError> {
    let data_dir = crate::paths::resolve_effective_data_dir(&state.data_dir);
    Ok(Json(cmd::remote_access_mobile_capabilities_core(&data_dir)))
}

/// Sub-router mounted onto the main API router so `web/router.rs` stays shallow.
pub fn router() -> Router {
    Router::new()
        .route("/remote_access_status", post(remote_access_status))
        .route("/remote_access_validate", post(remote_access_validate))
        .route("/remote_access_save_config", post(remote_access_save_config))
        .route("/remote_access_revoke_auth", post(remote_access_revoke_auth))
        .route(
            "/remote_access_mobile_capabilities",
            post(remote_access_mobile_capabilities),
        )
}
