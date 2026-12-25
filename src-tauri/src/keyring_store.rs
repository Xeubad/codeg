//! Device-local credential storage (`0600` `tokens.json` with in-process cache).
//!
//! Both desktop (`codeg-xeu`) and server/CLI modes store tokens and named
//! secrets in `<data_dir>/tokens.json` rather than the OS login keychain.
//! Fork desktop builds are ad-hoc signed (`APPLE_SIGNING_IDENTITY="-"`), so
//! every release changes the binary's CDHash; relying on macOS Keychain ACLs
//! would force repeated authorization prompts on every upgrade. Keeping the
//! hardened `0600` file store across all modes avoids OS keychain prompts
//! while keeping credentials isolated per `CODEG_DATA_DIR` / `BUNDLE_ID`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::SystemTime;

fn token_key(account_id: &str) -> String {
    format!("github-token:{}", account_id)
}

fn channel_token_key(channel_id: i32) -> String {
    format!("chat-channel:{}", channel_id)
}

/// Namespace for secrets that are not tokens of an account or a channel. The
/// prefix keeps them from ever colliding with a `github-token:<id>` whose id
/// happens to look like a secret name.
fn secret_key(name: &str) -> String {
    format!("secret:{}", name)
}

/// Metadata fingerprint of `tokens.json` used to validate the in-process cache.
/// Any external write, rename, deletion, or mode drift invalidates the cache.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FileStamp {
    Missing,
    Present {
        len: u64,
        modified: Option<SystemTime>,
        #[cfg(unix)]
        dev: u64,
        #[cfg(unix)]
        ino: u64,
        #[cfg(unix)]
        ctime_sec: i64,
        #[cfg(unix)]
        ctime_nsec: i64,
        #[cfg(unix)]
        mode: u32,
    },
}

impl FileStamp {
    fn is_cacheable(self) -> bool {
        match self {
            Self::Missing => true,
            #[cfg(unix)]
            Self::Present { mode, .. } => mode == 0o600,
            #[cfg(not(unix))]
            Self::Present { .. } => true,
        }
    }
}

struct CachedTokens {
    path: PathBuf,
    stamp: FileStamp,
    tokens: HashMap<String, String>,
}

fn store_cache() -> &'static Mutex<Option<CachedTokens>> {
    static CACHE: OnceLock<Mutex<Option<CachedTokens>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

#[cfg(test)]
static DISK_READ_COUNT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn file_stamp(path: &Path) -> std::io::Result<FileStamp> {
    match std::fs::metadata(path) {
        Ok(meta) => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::{MetadataExt, PermissionsExt};
                Ok(FileStamp::Present {
                    len: meta.len(),
                    modified: meta.modified().ok(),
                    dev: meta.dev(),
                    ino: meta.ino(),
                    ctime_sec: meta.ctime(),
                    ctime_nsec: meta.ctime_nsec(),
                    mode: meta.permissions().mode() & 0o777,
                })
            }
            #[cfg(not(unix))]
            {
                Ok(FileStamp::Present {
                    len: meta.len(),
                    modified: meta.modified().ok(),
                })
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(FileStamp::Missing),
        Err(err) => Err(err),
    }
}

fn tokens_file_path() -> PathBuf {
    tokens_file_path_for(std::env::var("CODEG_DATA_DIR").ok().as_deref())
}

/// Resolve the on-disk `tokens.json` path given an explicit
/// `CODEG_DATA_DIR` value (or `None` / empty to fall back to the platform
/// default). Always returns an absolute path so subprocess credential
/// helpers — which inherit our env but run in git's CWD, not ours —
/// don't end up looking for `tokens.json` in the user's repo. Factored
/// out so tests can exercise path resolution without poking at process
/// env state.
fn tokens_file_path_for(env_value: Option<&str>) -> PathBuf {
    let dir = env_value
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            #[cfg(feature = "tauri-runtime")]
            let default_dir = crate::paths::BUNDLE_ID;
            #[cfg(not(feature = "tauri-runtime"))]
            let default_dir = "codeg";

            dirs::data_dir()
                .map(|d| d.join(default_dir))
                .unwrap_or_else(|| PathBuf::from(".codeg-data"))
        });
    crate::git_credential::absolutize(&dir).join("tokens.json")
}

/// Read the token map, first tightening a pre-existing file to `0600`.
/// Stores written before the permission hardening landed sit at the umask
/// default (usually 0644) inside a bind-mounted `/data` volume; tightening on
/// every read is idempotent and cheap, and doing it BEFORE the read means no
/// code path ever handles token bytes from a world-readable file it could have
/// fixed. Best-effort: if chmod fails the read will usually fail too, and a
/// read-only mount is not made worse by proceeding.
///
/// An unreadable or corrupt store is an error rather than an empty map.
/// Callers that WRITE secrets back need the distinction: "there is no entry"
/// and "the file would not open" lead to opposite decisions on the way out —
/// write nothing, versus refuse to write at all — and collapsing them turns a
/// transient read failure into a permanent deletion.
fn read_tokens_at_checked(path: &Path) -> Result<HashMap<String, String>, String> {
    #[cfg(unix)]
    if path.exists() {
        use std::os::unix::fs::PermissionsExt;
        if let Err(err) = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)) {
            // Keep reading (a read-only mount is not made worse), but make the
            // failed hardening observable instead of silently world-readable.
            tracing::warn!(
                "[tokens] could not tighten {} to 0600: {err}",
                path.display()
            );
        }
    }
    match std::fs::read_to_string(path) {
        Ok(raw) => {
            serde_json::from_str(&raw).map_err(|e| format!("token store is not readable JSON: {e}"))
        }
        // A store that was never written is legitimately empty.
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(HashMap::new()),
        Err(err) => Err(format!("token store read error: {err}")),
    }
}

/// Persist the token map without ever exposing a wide-permission file, even
/// transiently. A plain `fs::write` + chmod leaves a window (and a permanent
/// 0644 file if the process dies between the two), so on Unix the content goes
/// into a same-directory temp file created with mode `0600`, is fsynced, and
/// then atomically renamed over the store. The explicit `set_permissions`
/// after creation pins the bits exactly even under an exotic umask (umask can
/// only clear bits at open time; chmod is not masked).
fn write_tokens_at(path: &Path, tokens: &HashMap<String, String>) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "token store path has no parent directory".to_string())?;
    std::fs::create_dir_all(parent)
        .map_err(|e| format!("failed to create token store directory: {e}"))?;
    let json = serde_json::to_string_pretty(tokens)
        .map_err(|e| format!("failed to serialize tokens: {e}"))?;

    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        use std::sync::atomic::{AtomicU64, Ordering};
        static TMP_SEQ: AtomicU64 = AtomicU64::new(0);
        let tmp = parent.join(format!(
            ".tokens.json.tmp-{}-{}",
            std::process::id(),
            TMP_SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp)
            .map_err(|e| format!("failed to create token store temp file: {e}"))?;
        let write_result = file
            .write_all(json.as_bytes())
            .and_then(|()| file.set_permissions(std::fs::Permissions::from_mode(0o600)))
            .and_then(|()| file.sync_all())
            .map_err(|e| format!("failed to write token store: {e}"))
            .and_then(|()| {
                std::fs::rename(&tmp, path)
                    .map_err(|e| format!("failed to persist token store: {e}"))
            });
        if write_result.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        write_result
    }

    #[cfg(not(unix))]
    {
        std::fs::write(path, json).map_err(|e| format!("failed to write token store: {e}"))
    }
}

fn read_cached_locked(
    cache: &mut Option<CachedTokens>,
    path: &Path,
) -> Result<HashMap<String, String>, String> {
    if let Ok(stamp) = file_stamp(path) {
        if stamp.is_cacheable() {
            if let Some(entry) = cache.as_ref() {
                if entry.path == path && entry.stamp == stamp {
                    return Ok(entry.tokens.clone());
                }
            }
        }
    }

    #[cfg(test)]
    DISK_READ_COUNT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let tokens = read_tokens_at_checked(path)?;
    if let Ok(stamp) = file_stamp(path) {
        if stamp.is_cacheable() {
            *cache = Some(CachedTokens {
                path: path.to_path_buf(),
                stamp,
                tokens: tokens.clone(),
            });
        } else {
            *cache = None;
        }
    } else {
        *cache = None;
    }
    Ok(tokens)
}

fn read_cached_checked(path: &Path) -> Result<HashMap<String, String>, String> {
    let mut cache = store_cache().lock().unwrap_or_else(|e| e.into_inner());
    read_cached_locked(&mut cache, path)
}

fn set_entry(key: String, value: String) -> Result<(), String> {
    let path = tokens_file_path();
    let mut cache = store_cache().lock().unwrap_or_else(|e| e.into_inner());
    let mut tokens = read_cached_locked(&mut cache, &path)?;
    tokens.insert(key, value);
    write_tokens_at(&path, &tokens)?;
    *cache = file_stamp(&path)
        .ok()
        .filter(|stamp| stamp.is_cacheable())
        .map(|stamp| CachedTokens {
            path,
            stamp,
            tokens,
        });
    Ok(())
}

fn delete_entry(key: &str) -> Result<(), String> {
    let path = tokens_file_path();
    let mut cache = store_cache().lock().unwrap_or_else(|e| e.into_inner());
    let mut tokens = read_cached_locked(&mut cache, &path)?;
    if tokens.remove(key).is_none() {
        return Ok(());
    }
    write_tokens_at(&path, &tokens)?;
    *cache = file_stamp(&path)
        .ok()
        .filter(|stamp| stamp.is_cacheable())
        .map(|stamp| CachedTokens {
            path,
            stamp,
            tokens,
        });
    Ok(())
}

// ── Forge / Git account tokens ──

pub fn set_token(account_id: &str, token: &str) -> Result<(), String> {
    set_entry(token_key(account_id), token.to_string())
}

pub fn get_token(account_id: &str) -> Option<String> {
    read_cached_checked(&tokens_file_path())
        .ok()?
        .get(&token_key(account_id))
        .cloned()
}

pub fn delete_token(account_id: &str) -> Result<(), String> {
    delete_entry(&token_key(account_id))
}

// ── Chat channel token helpers ──

pub fn set_channel_token(channel_id: i32, token: &str) -> Result<(), String> {
    set_entry(channel_token_key(channel_id), token.to_string())
}

pub fn get_channel_token(channel_id: i32) -> Option<String> {
    read_cached_checked(&tokens_file_path())
        .ok()?
        .get(&channel_token_key(channel_id))
        .cloned()
}

pub fn delete_channel_token(channel_id: i32) -> Result<(), String> {
    delete_entry(&channel_token_key(channel_id))
}

// ── Named secrets ──
// Credentials that belong to a feature rather than to an account: config-sync
// WebDAV password, snapshot passphrase, and web service sealing key.

pub fn set_secret(name: &str, value: &str) -> Result<(), String> {
    set_entry(secret_key(name), value.to_string())
}

/// `Ok(None)` is "nothing stored under that name"; `Err` is "the store would not
/// open". Unlike [`get_token`], which collapses both into `None`, a secret's
/// reader has to keep them apart: an empty value means "delete this entry" when
/// it travels back through [`set_secret`]/[`delete_secret`], so an unreadable
/// store read as "absent" would erase the secret at the next save.
pub fn get_secret(name: &str) -> Result<Option<String>, String> {
    Ok(read_cached_checked(&tokens_file_path())?
        .get(&secret_key(name))
        .cloned())
}

pub fn delete_secret(name: &str) -> Result<(), String> {
    delete_entry(&secret_key(name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;

    #[test]
    fn test_tokens_file_path_absolutizes_relative_env() {
        // Regression: a relative `CODEG_DATA_DIR=data` previously made
        // `tokens.json` resolve against the helper subprocess's CWD (i.e.
        // git's repo dir), even after we'd absolutized the path used for
        // the database. The token store must always land on an absolute
        // path so DB lookup and token lookup point at the same root.
        let cwd = std::env::current_dir().expect("cwd");
        let resolved = tokens_file_path_for(Some("data"));
        assert!(
            resolved.is_absolute(),
            "tokens path must be absolute, got: {}",
            resolved.display()
        );
        assert_eq!(resolved, cwd.join("data").join("tokens.json"));
    }

    #[test]
    fn test_tokens_file_path_absolute_env_unchanged() {
        let data_dir = std::env::current_dir().expect("cwd").join("codeg-data");
        let data_dir_str = data_dir.to_string_lossy().to_string();
        let resolved = tokens_file_path_for(Some(&data_dir_str));
        assert_eq!(resolved, data_dir.join("tokens.json"));
    }

    #[test]
    fn test_tokens_file_path_default_when_unset_or_empty() {
        // No env var (or empty env var) → derived from `dirs::data_dir()`
        // joined with the desktop bundle id (in desktop builds) or `codeg`
        // (in server builds).
        let unset = tokens_file_path_for(None);
        let empty = tokens_file_path_for(Some(""));
        assert_eq!(unset, empty);
        assert!(unset.is_absolute());
        assert!(unset.ends_with("tokens.json"));
        #[cfg(feature = "tauri-runtime")]
        assert_eq!(
            unset.parent().and_then(|p| p.file_name()).and_then(|n| n.to_str()),
            Some(crate::paths::BUNDLE_ID)
        );
        #[cfg(not(feature = "tauri-runtime"))]
        assert_eq!(
            unset.parent().and_then(|p| p.file_name()).and_then(|n| n.to_str()),
            Some("codeg")
        );
    }

    #[cfg(unix)]
    fn mode_bits(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).expect("metadata").permissions().mode() & 0o777
    }

    /// A fresh store must be 0600 from its very first byte on disk — there is
    /// no window where a parallel reader could see a wide-permission file,
    /// because the temp file is created with the final mode and only then
    /// renamed into place.
    #[test]
    #[cfg(unix)]
    fn test_write_tokens_creates_0600() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("tokens.json");
        let mut tokens = HashMap::new();
        tokens.insert("github-token:a".to_string(), "secret".to_string());
        write_tokens_at(&path, &tokens).expect("write");
        assert_eq!(mode_bits(&path), 0o600);
        assert_eq!(
            read_tokens_at_checked(&path)
                .unwrap()
                .get("github-token:a")
                .unwrap(),
            "secret"
        );
        // No temp residue left behind.
        let leftovers: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().starts_with(".tokens.json.tmp"))
            .collect();
        assert!(leftovers.is_empty(), "temp files must not survive a write");
    }

    /// Overwriting a legacy wide-permission store must end 0600: the rename
    /// replaces the inode, so the old 0644 bits die with the old file.
    #[test]
    #[cfg(unix)]
    fn test_write_tokens_replaces_legacy_wide_file_with_0600() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("tokens.json");
        std::fs::write(&path, "{}").expect("seed legacy file");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        let mut tokens = HashMap::new();
        tokens.insert("github-token:b".to_string(), "s2".to_string());
        write_tokens_at(&path, &tokens).expect("write");
        assert_eq!(mode_bits(&path), 0o600);
    }

    /// Reading an existing legacy store tightens it to 0600 before the bytes
    /// are consumed, so a process that only ever reads (never re-saves) still
    /// heals the file.
    #[test]
    #[cfg(unix)]
    fn test_read_tokens_tightens_existing_file() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("tokens.json");
        std::fs::write(&path, r#"{"github-token:c":"s3"}"#).expect("seed");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        let tokens = read_tokens_at_checked(&path).expect("read");
        assert_eq!(tokens.get("github-token:c").unwrap(), "s3");
        assert_eq!(mode_bits(&path), 0o600);
    }

    #[test]
    fn test_file_store_roundtrip_caching_and_invalidation() {
        let dir_a = tempfile::tempdir().expect("dir_a");
        let dir_b = tempfile::tempdir().expect("dir_b");

        temp_env::with_vars([("CODEG_DATA_DIR", Some(dir_a.path()))], || {
            // Deleting a missing key must not materialize an empty file.
            delete_token("missing").expect("delete missing");
            assert!(!dir_a.path().join("tokens.json").exists());

            set_token("acc-1", "tok-1").expect("set token");
            set_channel_token(42, "ch-tok").expect("set channel");
            set_secret("config-sync-webdav-password", "pw-1").expect("set secret");

            let tokens_path = dir_a.path().join("tokens.json");
            assert!(tokens_path.exists());
            #[cfg(unix)]
            assert_eq!(mode_bits(&tokens_path), 0o600);

            // Repeated reads with unchanged file on disk must hit the cache.
            DISK_READ_COUNT.store(0, Ordering::SeqCst);
            assert_eq!(get_token("acc-1").as_deref(), Some("tok-1"));
            assert_eq!(get_channel_token(42).as_deref(), Some("ch-tok"));
            assert_eq!(
                get_secret("config-sync-webdav-password").expect("get secret").as_deref(),
                Some("pw-1")
            );
            assert_eq!(
                DISK_READ_COUNT.load(Ordering::SeqCst),
                0,
                "writes prime the cache so subsequent reads do not re-read disk"
            );

            // External replacement invalidates the cache immediately.
            let mut replaced = HashMap::new();
            replaced.insert(token_key("acc-1"), "tok-external".to_string());
            write_tokens_at(&tokens_path, &replaced).expect("external write");
            assert_eq!(get_token("acc-1").as_deref(), Some("tok-external"));
            assert_eq!(DISK_READ_COUNT.load(Ordering::SeqCst), 1);
            assert_eq!(get_token("acc-1").as_deref(), Some("tok-external"));
            assert_eq!(
                DISK_READ_COUNT.load(Ordering::SeqCst),
                1,
                "subsequent read after reload hits cache again"
            );

            // Deleting removes only the target entry.
            delete_token("acc-1").expect("delete token");
            assert_eq!(get_token("acc-1"), None);
        });

        // Switching CODEG_DATA_DIR isolates stores cleanly.
        temp_env::with_vars([("CODEG_DATA_DIR", Some(dir_b.path()))], || {
            assert_eq!(get_token("acc-1"), None);
            assert_eq!(
                get_secret("config-sync-webdav-password").expect("empty store"),
                None
            );

            // Corrupt JSON must fail both reads and writes rather than wiping.
            let corrupt_path = dir_b.path().join("tokens.json");
            std::fs::write(&corrupt_path, "{not-valid-json").expect("seed corrupt");
            assert!(get_secret("config-sync-webdav-password").is_err());
            assert!(set_secret("config-sync-webdav-password", "new").is_err());
            assert!(delete_secret("config-sync-webdav-password").is_err());
            assert_eq!(
                std::fs::read_to_string(&corrupt_path).unwrap(),
                "{not-valid-json",
                "a corrupt token file must not be overwritten"
            );
        });
    }
}
