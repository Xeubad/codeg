//! The desktop account in the running app: the one [`AccountService`], and
//! what it does through Tauri — the event to every desktop window, the system
//! browser, the main window brought forward.

use std::sync::{Arc, OnceLock};

use tauri::{AppHandle, Emitter, Manager};

use super::account::{AccountService, Config, Host, SystemClock};
use super::client::SrnApi;
use super::environment::Environment;
use super::page::PageLanguage;
use super::store::Keychain;
use super::types::{CheckTrigger, RemoteSignOut, SrnAccountChanged, SrnAccountState, SrnSignOutResult, ACCOUNT_CHANGED_EVENT};
use crate::models::system::AppLocale;

/// Fork boundary: the official Codeg/SpaceRing account is disabled on the
/// desktop local usage path. Startup no longer restores or refreshes the
/// keychain sign-in, window focus no longer checks online, and the `srn_*`
/// commands answer a fixed signed-out state without touching the keychain or
/// SpaceRing. The underlying client and the Web/remote sign-in routes stay
/// compiled and unchanged.
pub(crate) const OFFICIAL_ACCOUNT_DISABLED: bool = true;

/// Whether the desktop local path keeps the official account disabled.
pub(crate) fn official_account_disabled() -> bool {
    OFFICIAL_ACCOUNT_DISABLED
}

/// The fixed state the disabled desktop commands answer.
pub(crate) fn disabled_account_state() -> SrnAccountState {
    SrnAccountState::SignedOut { problem: None }
}

/// The fixed sign-out answer on the disabled desktop path.
pub(crate) fn disabled_sign_out_result() -> SrnSignOutResult {
    SrnSignOutResult {
        state: disabled_account_state(),
        remote: RemoteSignOut::NotSignedIn,
        manage_connections_url: None,
        problem: None,
    }
}

/// The app's account. Made on first use — from a command, the startup task
/// or a window's focus, whichever comes first — with this build's
/// environment and the OS keychain.
pub(crate) fn service(app: &AppHandle) -> Arc<AccountService> {
    static SERVICE: OnceLock<Arc<AccountService>> = OnceLock::new();
    SERVICE
        .get_or_init(|| {
            let env = Environment::current();
            let api = SrnApi::new(env.origin.clone());
            AccountService::new(
                env,
                api,
                Arc::new(Keychain),
                Arc::new(Desktop(app.clone())),
                Arc::new(SystemClock),
                Config {
                    official_account_disabled: OFFICIAL_ACCOUNT_DISABLED,
                    ..Config::default()
                },
            )
        })
        .clone()
}

/// At startup: reads the keychain, then checks online. In the background.
/// Disabled on the fork's desktop local path: nothing is read or called.
pub(crate) fn start(app: &AppHandle) {
    if official_account_disabled() {
        tracing::info!("[srn] desktop official account is disabled; startup skipped");
        return;
    }
    let account = service(app);
    tauri::async_runtime::spawn(async move { account.startup().await });
}

/// A window came to the front — the app returning to the foreground among
/// the ways that happens: the online check, if one is due.
/// Disabled on the fork's desktop local path.
pub(crate) fn window_focused(app: &AppHandle) {
    if official_account_disabled() {
        return;
    }
    let account = service(app);
    tauri::async_runtime::spawn(async move {
        let _ = account.check(CheckTrigger::Foreground).await;
    });
}

/// The interface language a command named, or else the saved one.
pub(crate) async fn page_language(app: &AppHandle, locale: Option<AppLocale>) -> PageLanguage {
    if let Some(locale) = locale {
        return PageLanguage::of(locale);
    }
    let Some(conn) = app
        .try_state::<crate::db::AppDatabase>()
        .map(|db| db.conn.clone())
    else {
        return PageLanguage::English;
    };
    crate::commands::system_settings::load_system_language_settings(&conn)
        .await
        .map(|settings| PageLanguage::of(settings.language))
        .unwrap_or(PageLanguage::English)
}

struct Desktop(AppHandle);

impl Host for Desktop {
    fn announce(&self, event: &SrnAccountChanged) {
        // Every desktop window — and nothing else. Not `emit_event`, which
        // also feeds the embedded web service's clients: a browser on Codeg
        // Web has an SRN session of its own, and this account is not its
        // business.
        if let Err(error) = self.0.emit(ACCOUNT_CHANGED_EVENT, event) {
            tracing::warn!("[srn] the account event was not sent: {error}");
        }
    }

    fn open_url(&self, url: &str) -> Result<(), ()> {
        use tauri_plugin_opener::OpenerExt;
        // The opener's error can quote the address; it is not kept.
        self.0.opener().open_url(url, None::<&str>).map_err(|_| ())
    }

    fn bring_to_front(&self) {
        // As a deep link does (`deep_link::handle_raw_urls`).
        crate::commands::windows::show_main_window(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_local_official_account_is_disabled() {
        assert!(official_account_disabled());
        assert!(matches!(
            disabled_account_state(),
            SrnAccountState::SignedOut { problem: None }
        ));
        let out = disabled_sign_out_result();
        assert!(matches!(
            out.state,
            SrnAccountState::SignedOut { problem: None }
        ));
        assert_eq!(out.remote, RemoteSignOut::NotSignedIn);
        assert!(out.manage_connections_url.is_none());
        assert!(out.problem.is_none());
    }
}
