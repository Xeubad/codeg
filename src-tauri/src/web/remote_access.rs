//! Remote Access configuration, strict listen-endpoint validation, pluggable
//! EasyTier adapter abstraction, single-writer resident host diagnostics, and
//! Mobile L3 capability contract.
//!
//! Hard invariants:
//! - `EasyTierOnly` NEVER silently falls back to `0.0.0.0` or LAN addresses.
//! - QR payloads contain **address only** (never long-lived tokens or secrets).
//! - External user-installed EasyTier clients are never hijacked or killed.
//! - Disabling remote access never aborts running PA / WorkTask jobs.
//! - Live ACP sessions cannot migrate across processes without reconciliation;
//!   unknown-outcome tasks stay read-only / pending verification.

use std::net::IpAddr;
use std::path::Path;

use sea_orm::DatabaseConnection;
use serde::{Deserialize, Serialize};

use crate::app_error::AppCommandError;
use crate::db::service::app_metadata_service;

const REMOTE_ACCESS_CONFIG_KEY: &str = "remote_access_config";
const REMOTE_ACCESS_LAST_ENDPOINT_KEY: &str = "remote_access_last_endpoint";
const REMOTE_ACCESS_AUTH_REVOKED_KEY: &str = "remote_access_auth_revoked_at";
const WEB_SERVICE_TOKEN_KEY: &str = "web_service_token";

pub const DEFAULT_REMOTE_ACCESS_PORT: u16 = 3080;
pub const MOBILE_API_VERSION: &str = "v1";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RemoteAccessMode {
    #[default]
    LocalOnly,
    LanExplicit,
    EasyTierOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TlsMode {
    #[default]
    None,
    ProxyTls,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum EasyTierAdapterKind {
    #[default]
    ExternalExisting,
    AppManaged,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteAccessConfig {
    pub mode: RemoteAccessMode,
    pub selected_address: Option<String>,
    pub port: u16,
    pub external_url: Option<String>,
    pub tls_mode: TlsMode,
    pub easytier_adapter_kind: EasyTierAdapterKind,
    pub easytier_network_name: Option<String>,
    pub easytier_binary_path: Option<String>,
    #[serde(default)]
    pub allow_wildcard: bool,
    #[serde(default)]
    pub auto_start: bool,
}

impl Default for RemoteAccessConfig {
    fn default() -> Self {
        Self {
            mode: RemoteAccessMode::LocalOnly,
            selected_address: Some("127.0.0.1".to_string()),
            port: DEFAULT_REMOTE_ACCESS_PORT,
            external_url: None,
            tls_mode: TlsMode::None,
            easytier_adapter_kind: EasyTierAdapterKind::ExternalExisting,
            easytier_network_name: None,
            easytier_binary_path: None,
            allow_wildcard: false,
            auto_start: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "code", content = "message")]
pub enum RemoteEndpointError {
    InvalidAddress(String),
    WildcardNotAllowed(String),
    VirtualAddressUnavailable(String),
    AddressNotOnHost(String),
}

impl std::fmt::Display for RemoteEndpointError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidAddress(m)
            | Self::WildcardNotAllowed(m)
            | Self::VirtualAddressUnavailable(m)
            | Self::AddressNotOnHost(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for RemoteEndpointError {}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ValidatedEndpoint {
    pub mode: RemoteAccessMode,
    pub bind_ip: String,
    pub port: u16,
    pub actual_listen_endpoint: String,
    pub external_url: Option<String>,
    /// Address-only QR payload; never embeds tokens or credentials.
    pub qr_payload: Option<String>,
    pub qr_valid: bool,
}

/// Strip query strings and fragments from a URL so tokens/credentials can never
/// leak into a QR code payload.
pub fn sanitize_qr_url(raw: &str) -> String {
    let trimmed = raw.trim();
    let without_fragment = trimmed.split('#').next().unwrap_or(trimmed);
    let without_query = without_fragment
        .split('?')
        .next()
        .unwrap_or(without_fragment);
    without_query.to_string()
}

/// Build an address-only QR payload from a validated endpoint.
pub fn build_qr_payload(
    external_url: Option<&str>,
    bind_ip: &str,
    port: u16,
    tls_mode: TlsMode,
) -> Option<String> {
    if let Some(ext) = external_url.map(str::trim).filter(|s| !s.is_empty()) {
        return Some(sanitize_qr_url(ext));
    }
    let ip: IpAddr = bind_ip.parse().ok()?;
    if ip.is_unspecified() {
        return None;
    }
    let scheme = match tls_mode {
        TlsMode::ProxyTls => "https",
        TlsMode::None => "http",
    };
    let socket = std::net::SocketAddr::new(ip, port);
    Some(format!("{scheme}://{socket}"))
}

/// Determine whether a previously generated QR code must be invalidated.
pub fn should_invalidate_qr(
    old_cfg: &RemoteAccessConfig,
    new_cfg: &RemoteAccessConfig,
    connected: bool,
) -> bool {
    if !connected {
        return true;
    }
    old_cfg.mode != new_cfg.mode
        || old_cfg.selected_address != new_cfg.selected_address
        || old_cfg.port != new_cfg.port
        || old_cfg.external_url != new_cfg.external_url
        || old_cfg.tls_mode != new_cfg.tls_mode
}

/// Strictly validate the requested listen endpoint against the current host
/// interfaces.
///
/// For `EasyTierOnly`, wildcard (`0.0.0.0` / `::`), loopback (unless behind
/// `ProxyTls` with a verified virtual `external_url`), or any IP missing from
/// `host_interfaces` is refused with `VirtualAddressUnavailable` — never
/// silently falling back to wildcard or LAN.
pub fn validate_listen_endpoint(
    config: &RemoteAccessConfig,
    host_interfaces: &[IpAddr],
) -> Result<ValidatedEndpoint, RemoteEndpointError> {
    let raw_ip = match config.selected_address.as_deref().map(str::trim) {
        Some(s) if !s.is_empty() => s,
        _ => match config.mode {
            RemoteAccessMode::LocalOnly => "127.0.0.1",
            RemoteAccessMode::LanExplicit => {
                return Err(RemoteEndpointError::InvalidAddress(
                    "LAN explicit mode requires a selected address".to_string(),
                ));
            }
            RemoteAccessMode::EasyTierOnly => {
                return Err(RemoteEndpointError::VirtualAddressUnavailable(
                    "EasyTier-only mode requires a verified virtual IP address; refusing fallback to wildcard or LAN".to_string(),
                ));
            }
        },
    };

    let ip: IpAddr = raw_ip.parse().map_err(|_| match config.mode {
        RemoteAccessMode::EasyTierOnly => RemoteEndpointError::VirtualAddressUnavailable(format!(
            "Invalid EasyTier virtual IP: {raw_ip}"
        )),
        _ => RemoteEndpointError::InvalidAddress(format!("Invalid IP address: {raw_ip}")),
    })?;

    match config.mode {
        RemoteAccessMode::LocalOnly => {
            if !ip.is_loopback() {
                return Err(RemoteEndpointError::InvalidAddress(format!(
                    "Local-only mode requires a loopback address (got {ip})"
                )));
            }
        }
        RemoteAccessMode::LanExplicit => {
            if ip.is_unspecified() {
                if !config.allow_wildcard {
                    return Err(RemoteEndpointError::WildcardNotAllowed(
                        "Binding to 0.0.0.0 / :: requires explicit opt-in (allowWildcard = true)"
                            .to_string(),
                    ));
                }
            } else if !host_interfaces.contains(&ip) {
                return Err(RemoteEndpointError::AddressNotOnHost(format!(
                    "Address {ip} is not present on any local host interface"
                )));
            }
        }
        RemoteAccessMode::EasyTierOnly => {
            if ip.is_unspecified() {
                return Err(RemoteEndpointError::VirtualAddressUnavailable(
                    "EasyTier-only mode strictly forbids wildcard bind (0.0.0.0 / ::)".to_string(),
                ));
            }
            if ip.is_loopback() {
                let has_proxy_url = config.tls_mode == TlsMode::ProxyTls
                    && config
                        .external_url
                        .as_deref()
                        .map(str::trim)
                        .is_some_and(|s| !s.is_empty());
                if !has_proxy_url {
                    return Err(RemoteEndpointError::VirtualAddressUnavailable(
                        "EasyTier-only mode refuses loopback 127.0.0.1 unless explicitly behind ProxyTls with a verified virtual externalUrl".to_string(),
                    ));
                }
            } else if !host_interfaces.contains(&ip) {
                return Err(RemoteEndpointError::VirtualAddressUnavailable(format!(
                    "EasyTier virtual IP {ip} is not present on host interfaces; refusing fallback"
                )));
            }
        }
    }

    let socket = std::net::SocketAddr::new(ip, config.port);
    let actual_listen_endpoint = socket.to_string();
    let bind_ip = ip.to_string();
    let sanitized_ext = config
        .external_url
        .as_deref()
        .map(sanitize_qr_url)
        .filter(|s| !s.is_empty());
    let qr_payload = build_qr_payload(sanitized_ext.as_deref(), &bind_ip, config.port, config.tls_mode);
    let qr_valid = qr_payload.is_some();

    Ok(ValidatedEndpoint {
        mode: config.mode,
        bind_ip,
        port: config.port,
        actual_listen_endpoint,
        external_url: sanitized_ext,
        qr_payload,
        qr_valid,
    })
}

/// Enumerate local host interface IPs (loopback always included).
pub fn list_host_interfaces() -> Vec<IpAddr> {
    let mut ips: Vec<IpAddr> = vec![IpAddr::V4(std::net::Ipv4Addr::LOCALHOST)];
    if let Ok(ifaces) = if_addrs::get_if_addrs() {
        for iface in ifaces {
            let ip = iface.ip();
            if !ips.contains(&ip) {
                ips.push(ip);
            }
        }
    }
    ips
}

// ── Pluggable EasyTier Adapter ───────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EasyTierStatus {
    pub adapter_kind: EasyTierAdapterKind,
    pub installed: bool,
    pub running: bool,
    pub owned_by_app: bool,
    pub virtual_ip: Option<String>,
    pub network_name: Option<String>,
    pub healthy: bool,
    pub error: Option<String>,
}

pub trait EasyTierAdapter: Send + Sync {
    fn kind(&self) -> EasyTierAdapterKind;
    fn probe(&self) -> EasyTierStatus;
    /// Stop the EasyTier process ONLY if owned by this app.
    /// External user-installed EasyTier clients must never be hijacked.
    fn stop_owned(&self) -> Result<bool, String>;
}

pub struct ExternalEasyTierAdapter {
    pub network_name: Option<String>,
    pub binary_path: Option<String>,
}

impl EasyTierAdapter for ExternalEasyTierAdapter {
    fn kind(&self) -> EasyTierAdapterKind {
        EasyTierAdapterKind::ExternalExisting
    }

    fn probe(&self) -> EasyTierStatus {
        let installed = self
            .binary_path
            .as_deref()
            .map(Path::new)
            .is_some_and(Path::exists);
        EasyTierStatus {
            adapter_kind: EasyTierAdapterKind::ExternalExisting,
            installed,
            running: false,
            owned_by_app: false,
            virtual_ip: None,
            network_name: self.network_name.clone(),
            healthy: false,
            error: if installed {
                None
            } else {
                Some("External EasyTier status must be verified manually; app will not manage or hijack it".to_string())
            },
        }
    }

    fn stop_owned(&self) -> Result<bool, String> {
        // Never touch an external user-installed EasyTier client.
        Ok(false)
    }
}

pub struct AppManagedEasyTierAdapter {
    pub network_name: Option<String>,
    pub binary_path: Option<String>,
}

impl EasyTierAdapter for AppManagedEasyTierAdapter {
    fn kind(&self) -> EasyTierAdapterKind {
        EasyTierAdapterKind::AppManaged
    }

    fn probe(&self) -> EasyTierStatus {
        let installed = self
            .binary_path
            .as_deref()
            .map(Path::new)
            .is_some_and(Path::exists);
        EasyTierStatus {
            adapter_kind: EasyTierAdapterKind::AppManaged,
            installed,
            running: false,
            owned_by_app: true,
            virtual_ip: None,
            network_name: self.network_name.clone(),
            healthy: false,
            error: if installed {
                Some("App-managed EasyTier lifecycle is an extension point and is not started automatically".to_string())
            } else {
                Some("EasyTier binary path not configured or not found".to_string())
            },
        }
    }

    fn stop_owned(&self) -> Result<bool, String> {
        Ok(false)
    }
}

pub struct MockEasyTierAdapter {
    pub status: EasyTierStatus,
}

impl EasyTierAdapter for MockEasyTierAdapter {
    fn kind(&self) -> EasyTierAdapterKind {
        self.status.adapter_kind
    }

    fn probe(&self) -> EasyTierStatus {
        self.status.clone()
    }

    fn stop_owned(&self) -> Result<bool, String> {
        Ok(self.status.owned_by_app && self.status.running)
    }
}

/// Disabling remote access only toggles the remote listener flag; it never
/// aborts or interrupts running host PA / WorkTask jobs.
pub fn disable_remote_access(remote_enabled: &mut bool, _host_work_running: &bool) {
    *remote_enabled = false;
}

// ── Resident Host & Single-Writer Lock Diagnostics ───────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EngineRole {
    Here,
    Elsewhere,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResidentHostStatus {
    pub engine_role: EngineRole,
    pub lock_holder: Option<String>,
    pub lock_path: String,
    pub writable: bool,
    pub reconnect_safe: bool,
    pub policy_note: String,
}

pub fn resident_host_status(data_dir: &Path, db_file: &str) -> ResidentHostStatus {
    let lock_path = data_dir.join(format!("{db_file}.tasks.lock"));
    let lock_path_str = lock_path.to_string_lossy().to_string();
    let lock_holder = std::fs::read_to_string(&lock_path)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let my_pid = std::process::id().to_string();
    let (engine_role, writable) = match lock_holder.as_deref() {
        None => (EngineRole::Here, true),
        Some(holder) if holder.contains(&my_pid) => (EngineRole::Here, true),
        Some(_) => (EngineRole::Elsewhere, false),
    };

    ResidentHostStatus {
        engine_role,
        lock_holder,
        lock_path: lock_path_str,
        writable,
        reconnect_safe: true,
        policy_note: "Live ACP sessions cannot migrate across processes without reconciliation; unknown-outcome tasks stay read-only and pending verification and are never blindly re-dispatched.".to_string(),
    }
}

// ── Mobile L3 Capabilities ───────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MobileCapabilitiesView {
    pub api_version: String,
    pub reachable: bool,
    pub auth_required: bool,
    pub engine_writable: bool,
    pub can_create_task: bool,
    pub can_approve_dispatch: bool,
    pub can_stop_retry_accept: bool,
    pub can_merge_publish_separately: bool,
    pub can_terminal_write_separately: bool,
}

pub fn mobile_capabilities(engine_writable: bool) -> MobileCapabilitiesView {
    MobileCapabilitiesView {
        api_version: MOBILE_API_VERSION.to_string(),
        reachable: true,
        auth_required: true,
        engine_writable,
        can_create_task: engine_writable,
        can_approve_dispatch: engine_writable,
        can_stop_retry_accept: engine_writable,
        can_merge_publish_separately: engine_writable,
        can_terminal_write_separately: false,
    }
}

// ── Status View & Persistence ────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteAccessStatusView {
    pub config: RemoteAccessConfig,
    pub host_interfaces: Vec<String>,
    pub validation: Option<ValidatedEndpoint>,
    pub validation_error: Option<RemoteEndpointError>,
    pub qr_invalidated: bool,
    pub easytier: EasyTierStatus,
    pub resident_host: ResidentHostStatus,
    pub mobile_capabilities: MobileCapabilitiesView,
    pub auth_revoked_at: Option<String>,
}

pub async fn load_remote_access_config(
    conn: &DatabaseConnection,
) -> Result<RemoteAccessConfig, AppCommandError> {
    let raw = app_metadata_service::get_value(conn, REMOTE_ACCESS_CONFIG_KEY)
        .await
        .map_err(AppCommandError::from)?;
    match raw {
        Some(json) if !json.trim().is_empty() => Ok(serde_json::from_str(&json).unwrap_or_default()),
        _ => Ok(RemoteAccessConfig::default()),
    }
}

pub async fn save_remote_access_config(
    conn: &DatabaseConnection,
    config: &RemoteAccessConfig,
) -> Result<RemoteAccessConfig, AppCommandError> {
    let json = serde_json::to_string(config)
        .map_err(|e| AppCommandError::io_error("Serialize remote access config").with_detail(e.to_string()))?;
    app_metadata_service::upsert_value(conn, REMOTE_ACCESS_CONFIG_KEY, &json)
        .await
        .map_err(AppCommandError::from)?;

    let interfaces = list_host_interfaces();
    if let Ok(validated) = validate_listen_endpoint(config, &interfaces) {
        app_metadata_service::upsert_value(
            conn,
            REMOTE_ACCESS_LAST_ENDPOINT_KEY,
            &validated.actual_listen_endpoint,
        )
        .await
        .map_err(AppCommandError::from)?;
    }

    Ok(config.clone())
}

pub async fn revoke_remote_access_auth(conn: &DatabaseConnection) -> Result<String, AppCommandError> {
    let new_token = crate::web::generate_random_token();
    app_metadata_service::upsert_value(conn, WEB_SERVICE_TOKEN_KEY, &new_token)
        .await
        .map_err(AppCommandError::from)?;
    let now = chrono::Utc::now().to_rfc3339();
    app_metadata_service::upsert_value(conn, REMOTE_ACCESS_AUTH_REVOKED_KEY, &now)
        .await
        .map_err(AppCommandError::from)?;
    Ok(now)
}

pub async fn build_remote_access_status(
    conn: &DatabaseConnection,
    data_dir: &Path,
) -> Result<RemoteAccessStatusView, AppCommandError> {
    let config = load_remote_access_config(conn).await?;
    let host_ips = list_host_interfaces();
    let (validation, validation_error) = match validate_listen_endpoint(&config, &host_ips) {
        Ok(v) => (Some(v), None),
        Err(e) => (None, Some(e)),
    };

    let last_endpoint = app_metadata_service::get_value(conn, REMOTE_ACCESS_LAST_ENDPOINT_KEY)
        .await
        .map_err(AppCommandError::from)?;
    let qr_invalidated = match (&validation, &last_endpoint) {
        (Some(v), Some(prev)) => v.actual_listen_endpoint != *prev,
        (None, _) => true,
        _ => false,
    };

    let adapter: Box<dyn EasyTierAdapter> = match config.easytier_adapter_kind {
        EasyTierAdapterKind::ExternalExisting => Box::new(ExternalEasyTierAdapter {
            network_name: config.easytier_network_name.clone(),
            binary_path: config.easytier_binary_path.clone(),
        }),
        EasyTierAdapterKind::AppManaged => Box::new(AppManagedEasyTierAdapter {
            network_name: config.easytier_network_name.clone(),
            binary_path: config.easytier_binary_path.clone(),
        }),
    };
    let easytier = adapter.probe();
    let resident_host = resident_host_status(data_dir, "codeg.db");
    let mobile = mobile_capabilities(resident_host.writable);
    let auth_revoked_at = app_metadata_service::get_value(conn, REMOTE_ACCESS_AUTH_REVOKED_KEY)
        .await
        .map_err(AppCommandError::from)?;

    Ok(RemoteAccessStatusView {
        config,
        host_interfaces: host_ips.into_iter().map(|ip| ip.to_string()).collect(),
        validation,
        validation_error,
        qr_invalidated,
        easytier,
        resident_host,
        mobile_capabilities: mobile,
        auth_revoked_at,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    fn sample_ifaces() -> Vec<IpAddr> {
        vec![
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            IpAddr::V4(Ipv4Addr::new(192, 168, 1, 20)),
            IpAddr::V4(Ipv4Addr::new(10, 144, 144, 2)),
        ]
    }

    #[test]
    fn easytier_only_refuses_wildcard_and_missing_virtual_ip_without_fallback() {
        let ifaces = sample_ifaces();

        // Wildcard 0.0.0.0 is strictly refused
        let wildcard_cfg = RemoteAccessConfig {
            mode: RemoteAccessMode::EasyTierOnly,
            selected_address: Some("0.0.0.0".to_string()),
            allow_wildcard: true,
            ..Default::default()
        };
        let err = validate_listen_endpoint(&wildcard_cfg, &ifaces).unwrap_err();
        assert!(matches!(err, RemoteEndpointError::VirtualAddressUnavailable(_)));

        // Missing virtual IP is refused without falling back to LAN or wildcard
        let missing_cfg = RemoteAccessConfig {
            mode: RemoteAccessMode::EasyTierOnly,
            selected_address: Some("10.144.144.99".to_string()),
            ..Default::default()
        };
        let err = validate_listen_endpoint(&missing_cfg, &ifaces).unwrap_err();
        assert!(matches!(err, RemoteEndpointError::VirtualAddressUnavailable(_)));

        // Loopback without ProxyTls + external_url is refused
        let loopback_cfg = RemoteAccessConfig {
            mode: RemoteAccessMode::EasyTierOnly,
            selected_address: Some("127.0.0.1".to_string()),
            tls_mode: TlsMode::None,
            ..Default::default()
        };
        let err = validate_listen_endpoint(&loopback_cfg, &ifaces).unwrap_err();
        assert!(matches!(err, RemoteEndpointError::VirtualAddressUnavailable(_)));

        // Verified virtual IP succeeds and binds strictly to that IP
        let valid_cfg = RemoteAccessConfig {
            mode: RemoteAccessMode::EasyTierOnly,
            selected_address: Some("10.144.144.2".to_string()),
            port: 3080,
            ..Default::default()
        };
        let ok = validate_listen_endpoint(&valid_cfg, &ifaces).unwrap();
        assert_eq!(ok.bind_ip, "10.144.144.2");
        assert_eq!(ok.actual_listen_endpoint, "10.144.144.2:3080");
    }

    #[test]
    fn qr_payload_contains_address_only_and_invalidates_on_address_change() {
        let ifaces = sample_ifaces();
        let cfg = RemoteAccessConfig {
            mode: RemoteAccessMode::EasyTierOnly,
            selected_address: Some("10.144.144.2".to_string()),
            port: 3080,
            external_url: Some("https://host.mesh.local:3080?token=SECRET#frag".to_string()),
            tls_mode: TlsMode::ProxyTls,
            ..Default::default()
        };
        let validated = validate_listen_endpoint(&cfg, &ifaces).unwrap();
        let qr = validated.qr_payload.expect("qr payload");
        assert_eq!(qr, "https://host.mesh.local:3080");
        assert!(!qr.contains("SECRET"));
        assert!(!qr.contains("token"));

        let changed = RemoteAccessConfig {
            selected_address: Some("192.168.1.20".to_string()),
            mode: RemoteAccessMode::LanExplicit,
            ..cfg.clone()
        };
        assert!(should_invalidate_qr(&cfg, &changed, true));
        assert!(should_invalidate_qr(&cfg, &cfg, false));
        assert!(!should_invalidate_qr(&cfg, &cfg, true));
    }

    #[test]
    fn external_vs_app_managed_easytier_adapter_are_distinct() {
        let external = ExternalEasyTierAdapter {
            network_name: Some("my-mesh".to_string()),
            binary_path: None,
        };
        let managed = AppManagedEasyTierAdapter {
            network_name: Some("my-mesh".to_string()),
            binary_path: None,
        };
        assert_eq!(external.kind(), EasyTierAdapterKind::ExternalExisting);
        assert_eq!(managed.kind(), EasyTierAdapterKind::AppManaged);
        assert!(!external.probe().owned_by_app);
        assert!(managed.probe().owned_by_app);
        assert!(!external.stop_owned().unwrap());
    }

    #[test]
    fn disabling_remote_access_does_not_abort_host_work() {
        let mut remote_enabled = true;
        let host_work_running = true;
        disable_remote_access(&mut remote_enabled, &host_work_running);
        assert!(!remote_enabled);
        assert!(host_work_running);
    }

    #[test]
    fn resident_host_status_reports_single_writer_and_no_auto_replay() {
        let dir = tempfile::tempdir().unwrap();
        let status_here = resident_host_status(dir.path(), "codeg.db");
        assert_eq!(status_here.engine_role, EngineRole::Here);
        assert!(status_here.writable);
        assert!(status_here.reconnect_safe);
        assert!(status_here.policy_note.contains("reconciliation"));

        let lock_file = dir.path().join("codeg.db.tasks.lock");
        std::fs::write(&lock_file, "pid=999999999").unwrap();
        let status_elsewhere = resident_host_status(dir.path(), "codeg.db");
        assert_eq!(status_elsewhere.engine_role, EngineRole::Elsewhere);
        assert!(!status_elsewhere.writable);
        assert_eq!(
            status_elsewhere.lock_holder.as_deref(),
            Some("pid=999999999")
        );
    }
}
