//! Desktop (Tauri) self-update commands.
//!
//! The download is driven from Rust through `tauri-plugin-updater` — not from
//! a renderer callback — so its progress lives in the shared
//! [`crate::update::state`] handle and survives the settings page unmounting,
//! a tab switch, or a reload. The renderer is a pure subscriber: it kicks off
//! `perform_app_update`, then reflects whatever the `app_update_state`
//! event/snapshot reports, exactly like the standalone-server path.
//!
//! These mirror the server-mode axum handlers in
//! `web::handlers::app_update` (same command names, so the transport layer
//! routes `perform_app_update` / `restart_app` / `app_update_state` to the
//! right place per runtime), but drive the platform updater instead of the
//! in-place tarball swap.
//!
//! Every platform downloads first and switches over only when the user asks
//! for the restart. macOS and Linux put the new version in place at the end of
//! the download. Windows keeps the downloaded installer until the restart and
//! runs it then, because running it is what ends the app.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use semver::Version;
use serde::{Deserialize, Serialize};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::app_error::AppCommandError;
use crate::update::state::{self as update_state, AppUpdateState, AppUpdateStateHandle};
use crate::web::event_bridge::EventEmitter;

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UpdateChannel {
    Stable,
    Preview,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopUpdateCheck {
    current_version: String,
    update: Option<DesktopOffer>,
}

#[derive(Serialize)]
struct DesktopOffer {
    version: String,
    body: String,
    date: Option<String>,
}

#[tauri::command]
pub async fn check_desktop_update(
    app: tauri::AppHandle,
    channel: UpdateChannel,
) -> Result<DesktopUpdateCheck, AppCommandError> {
    let update = resolve(&app, channel, Arc::new(AtomicBool::new(false)))
        .await
        .map_err(AppCommandError::task_execution_failed)?;
    Ok(DesktopUpdateCheck {
        current_version: app.package_info().version.to_string(),
        update: update.map(|u| DesktopOffer {
            version: u.version,
            body: u.body.unwrap_or_default(),
            date: u.raw_json["pub_date"].as_str().map(str::to_owned),
        }),
    })
}

/// Current update snapshot, for the renderer to re-sync on mount.
#[tauri::command]
pub fn app_update_state(state: tauri::State<'_, AppUpdateStateHandle>) -> AppUpdateState {
    update_state::snapshot(state.inner())
}

/// Begin (or attach to) a download+install of the available update. Returns
/// immediately with the current snapshot; the work runs detached and reports
/// progress via the `app_update_state` event.
#[tauri::command]
pub async fn perform_app_update(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppUpdateStateHandle>,
    channel: Option<UpdateChannel>,
    expected_version: Option<String>,
) -> Result<AppUpdateState, AppCommandError> {
    // A stale renderer must check again, never silently install today's latest.
    let expected = expected_version
        .filter(|v| Version::parse(v).is_ok())
        .ok_or_else(|| AppCommandError::invalid_input("Missing or invalid expectedVersion"))?;
    let channel = channel.unwrap_or(UpdateChannel::Stable);
    let handle = state.inner().clone();
    let emitter = EventEmitter::from_app(&app);

    let (started, snap) = update_state::try_begin(&handle, &emitter);
    if !started {
        // Attaching never starts another download or changes its target.
        if let Some(version) = &snap.version {
            verify_expected(version, &expected).map_err(AppCommandError::invalid_input)?;
        }
        return Ok(snap);
    }

    tauri::async_runtime::spawn(async move {
        let result = run_download(app, handle.clone(), emitter.clone(), channel, expected).await;
        if let Err(message) = result {
            update_state::set_error(&handle, &emitter, message);
        }
    });

    Ok(snap)
}

/// Bound on the pre-download manifest re-check. `tauri-plugin-updater` applies
/// no timeout of its own, and `try_begin` has already flipped the shared state
/// to `Downloading` by the time we get here — so a black-holed network would
/// pin the UI at "downloading, 0 bytes" forever, with `try_begin` refusing
/// every retry until the app is restarted. Only the check is bounded; the
/// download itself must stay unbounded so a slow-but-progressing transfer is
/// never killed mid-stream.
const CHECK_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(20);

/// Whether the download stops short of installing and leaves that to the
/// restart, which is the case on Windows. There the install is the restart:
/// the plugin starts the installer and ends the app (see [`updater`]). Run at
/// the end of the download, it closed the app the moment the download
/// finished, without waiting for the user to restart.
///
/// `cfg!` rather than `#[cfg]`, so that both paths compile on every platform.
const INSTALL_AT_RESTART: bool = cfg!(windows);

/// A downloaded update that the restart installs ([`INSTALL_AT_RESTART`]).
struct StagedInstall {
    update: tauri_plugin_updater::Update,
    /// The package, already checked against the update's signature.
    bytes: Vec<u8>,
    /// Set once the app has shut down for the installer; see [`updater`].
    quit: Arc<AtomicBool>,
}

/// The update a download leaves for the restart. `update_state` keeps the
/// two from overlapping: a download stores it before it reports
/// `ReadyToRestart`, and only a restart claimed from `ReadyToRestart` takes it.
static STAGED_INSTALL: Mutex<Option<StagedInstall>> = Mutex::new(None);

fn staged_install() -> MutexGuard<'static, Option<StagedInstall>> {
    STAGED_INSTALL.lock().unwrap_or_else(|p| p.into_inner())
}

const DOWNLOAD_ROOT: &str = "https://github.com/Xeubad/codeg/releases/download/";
const RELEASES: &str = "https://api.github.com/repos/Xeubad/codeg/releases";

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    published_at: Option<String>,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
}

impl Release {
    fn preview(&self) -> Option<Version> {
        if self.draft
            || !self.prerelease
            || self.published_at.is_none()
            || !self.assets.iter().any(|a| a.name == "latest.json")
        {
            return None;
        }
        let v = Version::parse(self.tag_name.strip_prefix("preview-v")?).ok()?;
        let n = v.pre.as_str().strip_prefix("xeu.")?;
        (v.build.is_empty() && n.bytes().all(|b| b.is_ascii_digit())).then_some(v)
    }
}

async fn latest_preview() -> Result<Option<Version>, reqwest::Error> {
    let client = reqwest::Client::builder()
        .user_agent("codeg-xeu-desktop-updater")
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    let mut latest = None;
    // GitHub orders releases by creation time, not version. Never follow a
    // server-supplied pagination or asset URL.
    for page in 1u32.. {
        let releases = client
            .get(RELEASES)
            .query(&[("per_page", 100), ("page", page)])
            .header("Cache-Control", "no-cache")
            .send()
            .await?
            .error_for_status()?
            .json::<Vec<Release>>()
            .await?;
        latest = latest.max(releases.iter().filter_map(Release::preview).max());
        if releases.len() < 100 {
            break;
        }
    }
    Ok(latest)
}

fn verify_expected(actual: &str, expected: &str) -> Result<(), String> {
    if actual != expected {
        return Err(format!(
            "Update changed: expected {expected}, found {actual}"
        ));
    }
    Ok(())
}

fn validate_manifest(version: &str, url: &str, preview: Option<&Version>) -> Result<(), String> {
    let prefix = if let Some(tag) = preview {
        verify_expected(version, &tag.to_string())?;
        "preview-v"
    } else {
        "v"
    };
    let root = format!("{DOWNLOAD_ROOT}{prefix}{version}/");
    if !url
        .strip_prefix(&root)
        .is_some_and(|asset| !asset.is_empty() && !asset.contains(['/', '?', '#', '%']))
    {
        return Err("Unexpected update package URL".into());
    }
    Ok(())
}

fn newer(candidate: &Version, current: &Version) -> bool {
    candidate.cmp_precedence(current).is_gt()
}

type Candidate<T> = Result<Option<(Version, T)>, String>;

fn choose<T>(stable: Candidate<T>, preview: Candidate<T>) -> Candidate<T> {
    match (stable, preview) {
        (Ok(Some(s)), Ok(Some(p))) => Ok(Some(if newer(&p.0, &s.0) { p } else { s })),
        // A verified update is useful even when the other source failed.
        // Only two successful empty checks can mean "up to date".
        (Ok(Some(u)), _) | (_, Ok(Some(u))) => Ok(Some(u)),
        (Err(e), _) | (_, Err(e)) => Err(e),
        (Ok(None), Ok(None)) => Ok(None),
    }
}

async fn resolve(
    app: &tauri::AppHandle,
    channel: UpdateChannel,
    quit: Arc<AtomicBool>,
) -> Result<Option<Update>, String> {
    let stable = check_source(app, quit.clone(), UpdateChannel::Stable);
    let selected = match channel {
        UpdateChannel::Stable => stable.await,
        UpdateChannel::Preview => {
            let (s, p) = tokio::join!(stable, check_source(app, quit, UpdateChannel::Preview));
            choose(s, p)
        }
    }?;
    Ok(selected.map(|(_, update)| update))
}

async fn check_source(
    app: &tauri::AppHandle,
    quit: Arc<AtomicBool>,
    channel: UpdateChannel,
) -> Candidate<Update> {
    // Bound each complete source independently, not the package transfer.
    tokio::time::timeout(CHECK_TIMEOUT, async {
        let current = &app.package_info().version;
        let preview = match channel {
            UpdateChannel::Stable => None,
            UpdateChannel::Preview => match latest_preview().await.map_err(|e| e.to_string())? {
                Some(v) if newer(&v, current) => Some(v),
                _ => return Ok(None),
            },
        };
        let updater = updater(app, quit, preview.as_ref()).map_err(|e| e.to_string())?;
        let Some(update) = updater.check().await.map_err(|e| e.to_string())? else {
            return if preview.is_some() {
                Err("Preview tag has no matching latest.json update".into())
            } else {
                Ok(None)
            };
        };
        validate_manifest(
            &update.version,
            update.download_url.as_str(),
            preview.as_ref(),
        )?;
        let version = Version::parse(&update.version).map_err(|e| e.to_string())?;
        Ok(Some((version, update)))
    })
    .await
    .map_err(|_| "Update check timed out".to_string())?
}

/// `app.updater()`, except that the app quits properly before a Windows
/// installer takes over.
///
/// On Windows a successful install never returns: the plugin launches the
/// installer and ends the process with `std::process::exit(0)` right away, so
/// no `RunEvent::Exit` arrives and the quit in `shut_down` never runs. The
/// agents would outlive the app, and with them the codeg-mcp companions they
/// run from the folder the installer is about to write, along with terminals
/// and office watches; the open workspace windows would not be remembered for
/// the relaunch either. The plugin calls this hook just before it launches the
/// installer, in place of its default one, which only did
/// `cleanup_before_exit`. `quit` records that it ran.
fn updater(
    app: &tauri::AppHandle,
    quit: Arc<AtomicBool>,
    preview: Option<&Version>,
) -> tauri_plugin_updater::Result<tauri_plugin_updater::Updater> {
    let quitting = app.clone();
    let mut builder = app.updater_builder().header("Cache-Control", "no-cache")?;
    if let Some(version) = preview {
        let endpoint = format!("{DOWNLOAD_ROOT}preview-v{version}/latest.json");
        builder = builder.endpoints(vec![endpoint.parse()?])?;
    }
    builder
        .version_comparator(|current, remote| newer(&remote.version, &current))
        .on_before_exit(move || {
            quit.store(true, Ordering::SeqCst);
            // `install` runs on a blocking thread (see `install_and_quit`),
            // where this is a plain call. On a runtime worker it would not
            // be, and `shut_down`'s `block_on`s would panic.
            tokio::task::block_in_place(|| crate::shut_down(&quitting));
            quitting.cleanup_before_exit();
        })
        .build()
}

/// Re-check and download the update, driving progress into the shared handle,
/// and install it unless that waits for the restart ([`INSTALL_AT_RESTART`]).
/// On success leaves the state at `ReadyToRestart`. Returns the error message
/// (already stringified) so the caller can record it.
async fn run_download(
    app: tauri::AppHandle,
    handle: AppUpdateStateHandle,
    emitter: EventEmitter,
    channel: UpdateChannel,
    expected: String,
) -> Result<(), String> {
    let quit = Arc::new(AtomicBool::new(false));
    let update = resolve(&app, channel, quit.clone())
        .await?
        .ok_or_else(|| "No update available".to_string())?;
    verify_expected(&update.version, &expected)?;
    let version = update.version.clone();

    let pe = Arc::new(update_state::ProgressEmitter::new(
        handle.clone(),
        emitter.clone(),
    ));
    let pe_chunk = pe.clone();
    let mut downloaded: u64 = 0;
    let on_chunk = move |chunk_len: usize, content_len: Option<u64>| {
        downloaded += chunk_len as u64;
        pe_chunk.downloading(downloaded, content_len);
    };
    if INSTALL_AT_RESTART {
        // Nothing gets installed until the restart, so there is no
        // `Installing` phase: the download runs to its end, then the restart
        // button takes over.
        let bytes = update
            .download(on_chunk, || {})
            .await
            .map_err(|e| e.to_string())?;
        *staged_install() = Some(StagedInstall {
            update,
            bytes,
            quit,
        });
    } else {
        let pe_finish = pe.clone();
        update
            .download_and_install(on_chunk, move || pe_finish.installing())
            .await
            .map_err(|e| e.to_string())?;
    }

    // The desktop app relaunches itself, so there is no supervisor trial or
    // restart-delay metadata to carry (those are server-only).
    update_state::set_ready(&handle, &emitter, Some(version), None, None, None);
    Ok(())
}

/// Relaunch into the freshly-installed bytes. Flips the shared snapshot to
/// `Restarting` first so the UI (and any other window) reflects it, then
/// restarts after a short flush delay. `restart()` never returns.
///
/// On Windows the install happens here instead ([`INSTALL_AT_RESTART`]); see
/// [`install_and_quit`].
#[tauri::command]
pub async fn restart_app(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppUpdateStateHandle>,
) -> Result<(), AppCommandError> {
    let handle = state.inner().clone();
    let emitter = EventEmitter::from_app(&app);
    // Atomically claim the relaunch (flips to `Restarting`) only if an update is
    // genuinely staged — same authority check as the server `restart_impl`.
    // Guards a stale window / direct IPC call from relaunching during
    // idle/error/downloading/installing, and serializes concurrent clicks.
    if !update_state::try_claim_restart(&handle, &emitter) {
        return Err(AppCommandError::invalid_input(
            "No staged update to restart into",
        ));
    }
    if INSTALL_AT_RESTART {
        return install_and_quit(app, handle, emitter).await;
    }
    // Off the main thread on purpose: from here `restart()` goes through
    // `RunEvent::ExitRequested` and `RunEvent::Exit`. At `Exit` the
    // single-instance plugin removes its socket, and on macOS
    // `crate::relaunch` takes the restart over. On the main thread tauri
    // relaunches straight away, without either event, and on macOS (tauri
    // 2.12.2+ relaunches through LaunchServices and waits for the launch) the
    // new instance finds the old one still listening, hands it its arguments
    // and quits — nothing is left running.
    //
    // On macOS the new instance must also not be a plain child of this one.
    // A codeg started at login runs as the job of
    // `~/Library/LaunchAgents/codeg.plist`, and when the job's process exits,
    // launchd sends SIGTERM to everything left in its process group. tauri
    // 2.11 spawned the new instance as such a child, and it died there,
    // still in `exec` while Gatekeeper checked the bundle the update had just
    // put in place: the kernel logged "ASP: Sleep interrupted" and "Security
    // policy would not allow process", nothing came back, and the macOS 27
    // Dock showed codeg as running in the background. `crate::relaunch`
    // launches it through LaunchServices (`open -n`), which makes it a job of
    // its own, from a relauncher in a process group of its own, and only once
    // this process is gone — earlier, the Dock gives it a second icon.
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        tracing::info!("[update] relaunching into the installed update");
        app.restart();
    });
    Ok(())
}

/// The restart on Windows: runs the installer the download left, which ends
/// the app and, once it has installed the new version, starts it (the plugin
/// passes it `/R`). Returns only if that failed, with the state at `Error`.
async fn install_and_quit(
    app: tauri::AppHandle,
    handle: AppUpdateStateHandle,
    emitter: EventEmitter,
) -> Result<(), AppCommandError> {
    let Some(StagedInstall {
        update,
        bytes,
        quit,
    }) = staged_install().take()
    else {
        let message = "No downloaded update to install";
        update_state::set_error(&handle, &emitter, message);
        return Err(AppCommandError::invalid_input(message));
    };
    // Lets the windows show `Restarting` before the app shuts down.
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    tracing::info!("[update] starting the installer");
    // On a blocking thread: it writes the installer out and shuts the app
    // down, and if the installer starts it ends the process right there.
    let outcome = tauri::async_runtime::spawn_blocking(move || update.install(bytes)).await;
    let message = match outcome {
        Ok(Ok(())) => "The installer did not take over".to_string(),
        Ok(Err(err)) => err.to_string(),
        Err(err) => err.to_string(),
    };
    if quit.load(Ordering::SeqCst) {
        // The installer failed to start after the app had already shut down
        // for it: its agents, terminals and web service are gone. Come back up
        // as the version still installed rather than carry on half torn down.
        tracing::error!("[update] the installer did not start: {message}; relaunching");
        app.restart();
    }
    tracing::error!("[update] the update could not be installed: {message}");
    update_state::set_error(&handle, &emitter, message.clone());
    Err(AppCommandError::task_execution_failed(message))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    fn release(tag: &str) -> Release {
        serde_json::from_value(serde_json::json!({
            "tag_name": tag, "draft": false, "prerelease": true,
            "published_at": "2026-12-19T00:00:00Z",
            "assets": [{"name": "latest.json", "browser_download_url": "https://invalid.test"}]
        }))
        .unwrap()
    }

    #[test]
    fn only_published_preview_manifests_with_canonical_tags_qualify() {
        let tag = "preview-v0.52.0-xeu.5";
        assert_eq!(release(tag).preview(), Some(version("0.52.0-xeu.5")));
        for tag in [
            "v0.52.0-xeu.5",
            "preview-v0.52-xeu.5",
            "preview-v0.52.0-beta-xeu.5",
            "preview-v0.52.0-xeu.05",
            "preview-v0.52.0-xeu.5.1",
            "preview-v0.52.0-xeu.5+build",
            "preview-v0.52.0-xeu.5/other",
        ] {
            assert_eq!(release(tag).preview(), None, "{tag}");
        }
        let mut r = release(tag);
        r.draft = true;
        assert_eq!(r.preview(), None);
        r.draft = false;
        r.prerelease = false;
        assert_eq!(r.preview(), None);
        r.prerelease = true;
        r.assets.clear();
        assert_eq!(r.preview(), None);
        let mut r = release(tag);
        r.published_at = None;
        assert_eq!(r.preview(), None);
    }

    #[test]
    fn preview_prefers_highest_semver_and_stable_on_ties() {
        let stable = || Ok(Some((version("0.52.0-xeu.9"), "stable")));
        let preview = |v| Ok(Some((version(v), "preview")));
        for (v, winner) in [
            ("0.52.0-xeu.10", "preview"),
            ("0.52.0-xeu.9", "stable"),
            ("0.51.9-xeu.99", "stable"),
        ] {
            assert_eq!(choose(stable(), preview(v)).unwrap().unwrap().1, winner);
        }
        assert_eq!(choose(stable(), Ok(None)).unwrap().unwrap().1, "stable");
        assert!(choose::<()>(Ok(None), Ok(None)).unwrap().is_none());
        assert!(choose::<()>(Ok(None), Err("offline".into())).is_err());
        assert!(choose::<()>(Err("offline".into()), Ok(None)).is_err());
        assert!(choose(stable(), Err("timeout".into())).unwrap().is_some());
    }

    #[test]
    fn never_downgrades_or_updates_for_build_metadata_alone() {
        let current = version("0.52.0-xeu.10");
        assert!(!newer(&version("0.52.0-xeu.9"), &current));
        assert!(!newer(&current, &current));
        assert!(!newer(&version("0.52.0-xeu.10+build"), &current));
        assert!(newer(&version("0.52.0"), &current));
    }

    #[test]
    fn desktop_contract_is_camel_case_and_rejects_custom_channels() {
        assert!(serde_json::from_str::<UpdateChannel>(r#""https://invalid.test""#).is_err());
        let check = DesktopUpdateCheck {
            current_version: "1.0.0".into(),
            update: None,
        };
        assert_eq!(
            serde_json::to_value(check).unwrap(),
            serde_json::json!({"currentVersion": "1.0.0", "update": null})
        );
    }

    #[test]
    fn rejects_stale_offers_and_foreign_or_mismatched_packages() {
        let v = "0.52.0-xeu.5";
        let url = format!("{DOWNLOAD_ROOT}preview-v{v}/codeg.deb");
        assert!(validate_manifest(v, &url, Some(&version(v))).is_ok());
        assert!(validate_manifest(v, &url, Some(&version("0.52.0-xeu.6"))).is_err());
        assert!(validate_manifest(v, &url, None).is_err());
        assert!(validate_manifest(v, "https://invalid.test/app", None).is_err());
        assert!(validate_manifest(v, &format!("{DOWNLOAD_ROOT}v{v}/app"), None).is_ok());
        assert!(verify_expected(v, v).is_ok());
        assert!(verify_expected(v, "0.52.0-xeu.6").is_err());
        assert!(verify_expected(v, "").is_err());
    }
}
