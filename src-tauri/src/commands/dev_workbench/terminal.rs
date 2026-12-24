//! Desktop-only task terminals. A viewer never owns or respawns the child.
use crate::app_error::AppCommandError as Error;
use crate::commands::folders::{get_folder_core, resolve_worktree_folder_core};
use crate::db::{service::work_task_service, AppDatabase};
use crate::terminal::manager::{SpawnOptions, TerminalManager};
use crate::web::event_bridge::EventEmitter;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
#[cfg(target_os = "macos")]
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::State;

#[derive(Clone, Copy, Debug, Deserialize, Hash, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    folder_id: i32,
    work_task_id: i32,
    expect_run_seq: i32,
    expect_worktree_folder_id: i32,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    folder_id: i32,
    work_task_id: i32,
    run_seq: i32,
    worktree_folder_id: i32,
    worktree_path: String,
    terminal_id: String,
    generation: String,
    alive: bool,
}

#[derive(Default)]
pub struct TaskTerminals(Mutex<HashMap<Target, Session>>);

fn stale() -> Error {
    Error::invalid_input("Task run or worktree changed. Refresh the project.")
        .with_i18n("DevWorkbench.rightPane.taskChanged", Default::default())
}

impl Target {
    async fn path(self, db: &AppDatabase) -> Result<String, Error> {
        let task = work_task_service::get_model(&db.conn, self.work_task_id).await?;
        if task.folder_id != self.folder_id
            || task.run_seq != self.expect_run_seq
            || task.worktree_folder_id != Some(self.expect_worktree_folder_id)
        {
            return Err(stale());
        }
        let root = get_folder_core(db, self.folder_id).await?;
        let wt = get_folder_core(db, self.expect_worktree_folder_id).await?;
        if wt.parent_id != Some(root.parent_id.unwrap_or(root.id))
            || wt.id == root.id
            || !Path::new(&wt.path).is_dir()
        {
            return Err(stale());
        }
        let branch = task.work_branch.as_ref().ok_or_else(stale)?;
        let found = resolve_worktree_folder_core(db, root.path.clone(), branch.clone()).await?;
        let path = std::fs::canonicalize(&wt.path).map_err(Error::io)?;
        if found.folder_id != Some(wt.id)
            || path == std::fs::canonicalize(root.path).map_err(Error::io)?
            || !path.join(".git").is_file()
        {
            return Err(stale());
        }
        // Git lookup may outlive the run that requested it.
        let live = work_task_service::get_model(&db.conn, self.work_task_id).await?;
        if live.run_seq != task.run_seq
            || live.folder_id != task.folder_id
            || live.worktree_folder_id != task.worktree_folder_id
            || live.work_branch != task.work_branch
        {
            return Err(stale());
        }
        path.into_os_string().into_string().map_err(|_| stale())
    }
}

impl TaskTerminals {
    // Serialize lookup and allocation. Only the explicit create command supplies a spawn.
    fn session(
        &self,
        manager: &TerminalManager,
        target: Target,
        path: String,
        spawn: Option<(SpawnOptions, EventEmitter)>,
    ) -> Result<Option<Session>, Error> {
        let mut sessions = self.0.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(previous) = sessions.get_mut(&target) {
            let snapshot = manager.snapshot(&previous.terminal_id);
            if previous.worktree_path != path
                || (snapshot.exists && snapshot.generation.as_ref() != Some(&previous.generation))
            {
                return Err(stale());
            }
            previous.alive = snapshot.alive;
            if snapshot.alive || (spawn.is_none() && snapshot.exists) {
                return Ok(Some(previous.clone()));
            }
            sessions.remove(&target);
        }
        let Some((mut options, emitter)) = spawn else {
            return Ok(None);
        };
        options.terminal_id = uuid::Uuid::new_v4().to_string();
        options.working_dir = path.clone();
        let terminal_id = manager
            .spawn_with_id(options, emitter)
            .map_err(|err| Error::task_execution_failed(err.to_string()))?;
        let snapshot = manager.snapshot(&terminal_id);
        let session = Session {
            folder_id: target.folder_id,
            work_task_id: target.work_task_id,
            run_seq: target.expect_run_seq,
            worktree_folder_id: target.expect_worktree_folder_id,
            worktree_path: path,
            terminal_id,
            generation: snapshot.generation.ok_or_else(stale)?,
            alive: snapshot.alive,
        };
        sessions.insert(target, session.clone());
        Ok(Some(session))
    }

    fn stop(
        &self,
        manager: &TerminalManager,
        target: Target,
        id: &str,
        generation: &str,
    ) -> Result<(), Error> {
        let sessions = self.0.lock().unwrap_or_else(|p| p.into_inner());
        let session = sessions.get(&target).ok_or_else(stale)?;
        if session.terminal_id != id || session.generation != generation {
            return Err(stale());
        }
        manager.stop_generation(id, generation).map_err(|_| stale())
    }
}

#[tauri::command]
pub async fn dev_workbench_terminal_get(
    target: Target,
    db: State<'_, AppDatabase>,
    manager: State<'_, TerminalManager>,
    sessions: State<'_, TaskTerminals>,
) -> Result<Option<Session>, Error> {
    let path = target.path(&db).await?;
    sessions.session(&manager, target, path, None)
}

#[tauri::command]
pub async fn dev_workbench_terminal_create(
    target: Target,
    db: State<'_, AppDatabase>,
    manager: State<'_, TerminalManager>,
    sessions: State<'_, TaskTerminals>,
    window: tauri::WebviewWindow,
    app_handle: tauri::AppHandle,
) -> Result<Session, Error> {
    let path = target.path(&db).await?;
    let opts = SpawnOptions {
        terminal_id: String::new(),
        working_dir: String::new(),
        owner_window_label: window.label().to_string(),
        shell: None,
        initial_command: None,
        extra_env: None,
        temp_files: vec![],
    };
    sessions
        .session(
            &manager,
            target,
            path,
            Some((opts, EventEmitter::from_app(&app_handle))),
        )?
        .ok_or_else(stale)
}

#[tauri::command]
pub async fn dev_workbench_terminal_stop(
    target: Target,
    terminal_id: String,
    expect_generation: String,
    db: State<'_, AppDatabase>,
    manager: State<'_, TerminalManager>,
    sessions: State<'_, TaskTerminals>,
) -> Result<(), Error> {
    target.path(&db).await?;
    sessions.stop(&manager, target, &terminal_id, &expect_generation)
}

#[cfg(target_os = "macos")]
fn ghostty_args(path: &str) -> [&str; 3] {
    ["-b", "com.mitchellh.ghostty", path]
}

#[tauri::command]
pub async fn dev_workbench_open_ghostty(
    target: Target,
    db: State<'_, AppDatabase>,
) -> Result<(), Error> {
    let path = target.path(&db).await?;
    #[cfg(target_os = "macos")]
    {
        // Launch Services resolves installations outside /Applications as well.
        let result = crate::process::tokio_command("/usr/bin/open")
            .args(ghostty_args(&path))
            .output()
            .await
            .map_err(Error::io)?;
        if result.status.success() {
            return Ok(());
        }
        let detail = String::from_utf8_lossy(&result.stderr);
        if !PathBuf::from("/Applications/Ghostty.app").is_dir()
            && !std::env::var_os("HOME").is_some_and(|home| {
                PathBuf::from(home)
                    .join("Applications/Ghostty.app")
                    .is_dir()
            })
        {
            return Err(Error::not_found("Ghostty is not installed")
                .with_i18n("DevWorkbench.pty.notInstalled", Default::default()));
        }
        Err(Error::external_command(
            "Cannot open Ghostty",
            detail.trim().to_owned(),
        ))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = path;
        Err(Error::invalid_input("Ghostty integration requires macOS"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn ghostty_takes_one_literal_directory_argument() {
        let path = "/tmp/work tree/中文 ' $x; echo NO";
        assert_eq!(ghostty_args(path), ["-b", "com.mitchellh.ghostty", path]);
    }

    #[tokio::test]
    async fn worktree_requires_matching_project_registration_branch_and_run() {
        use crate::db::service::folder_service;
        use crate::db::test_helpers::{fresh_in_memory_db, seed_folder};
        use crate::models::WorkTaskDraft;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("source");
        let wt = dir.path().join("task 中文");
        std::fs::create_dir(&root).unwrap();
        let git = |args: &[&str]| {
            let out = std::process::Command::new("git")
                .current_dir(&root)
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("GIT_CONFIG_GLOBAL", dir.path().join("empty"))
                .args(args)
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            String::from_utf8(out.stdout).unwrap().trim().to_owned()
        };
        git(&["init", "-b", "main"]);
        git(&[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "--allow-empty",
            "-m",
            "fixture",
        ]);
        let sha = git(&["rev-parse", "HEAD"]);
        git(&["worktree", "add", "-b", "task-branch", wt.to_str().unwrap()]);
        let db = fresh_in_memory_db().await;
        let folder_id = seed_folder(&db, root.to_str().unwrap()).await;
        let task=work_task_service::create(&db.conn,WorkTaskDraft{folder_id,title:"PTY fixture".into(),config:serde_json::json!({"display_text":"fixture","prompt_blocks":[{"type":"text","text":"fixture"}]})}).await.unwrap();
        let folder =
            folder_service::add_folder_with_parent(&db.conn, wt.to_str().unwrap(), Some(folder_id))
                .await
                .unwrap();
        let key = Target {
            folder_id,
            work_task_id: task.id,
            expect_run_seq: task.run_seq,
            expect_worktree_folder_id: folder.id,
        };
        assert!(key.path(&db).await.is_err());
        work_task_service::attach_worktree(
            &db.conn,
            task.id,
            folder.id,
            "main",
            &sha,
            "task-branch",
        )
        .await
        .unwrap();
        assert_eq!(
            Path::new(&key.path(&db).await.unwrap()),
            wt.canonicalize().unwrap()
        );
        assert!(Target {
            folder_id: folder.id,
            ..key
        }
        .path(&db)
        .await
        .is_err());
        assert!(Target {
            expect_run_seq: task.run_seq + 1,
            ..key
        }
        .path(&db)
        .await
        .is_err());
        use crate::commands::work_task::{work_task_changed_files_core, work_task_diff_core};
        assert!(work_task_changed_files_core(&db, task.id)
            .await
            .unwrap()
            .is_empty());
        git(&["-C", wt.to_str().unwrap(), "switch", "-c", "different"]);
        assert!(key.path(&db).await.is_err());
        std::fs::write(wt.join("unrelated.txt"), "other branch").unwrap();
        let files = work_task_changed_files_core(&db, task.id)
            .await
            .unwrap_err();
        let patch = work_task_diff_core(&db, task.id, None).await.unwrap_err();
        assert_eq!(
            files.i18n_key.as_deref(),
            Some("DevWorkbench.rightPane.taskChanged")
        );
        assert_eq!(patch.i18n_key, files.i18n_key);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn workbench_pty_reuses_one_generation_and_never_spawns_on_lookup() {
        use crate::web::event_bridge::WebEventBroadcaster;
        use std::sync::Arc;

        let registry = TaskTerminals::default();
        let manager = TerminalManager::new();
        let temp = tempfile::tempdir().unwrap();
        let path = temp
            .path()
            .canonicalize()
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned();
        let opts = || {
            (
                SpawnOptions {
                    terminal_id: String::new(),
                    working_dir: String::new(),
                    owner_window_label: "main".into(),
                    shell: Some("/bin/sh".into()),
                    initial_command: None,
                    extra_env: None,
                    temp_files: vec![],
                },
                EventEmitter::test_web_only(Arc::new(WebEventBroadcaster::new())),
            )
        };
        let key = Target {
            folder_id: 11,
            work_task_id: 25,
            expect_run_seq: 2,
            expect_worktree_folder_id: 33,
        };
        assert!(registry
            .session(&manager, key, path.clone(), None)
            .unwrap()
            .is_none());
        let first = registry
            .session(&manager, key, path.clone(), Some(opts()))
            .unwrap()
            .unwrap();
        let again = registry
            .session(&manager, key, path.clone(), Some(opts()))
            .unwrap()
            .unwrap();
        assert_eq!(first.terminal_id, again.terminal_id);
        assert_eq!(first.generation, again.generation);
        for other in [
            Target {
                expect_run_seq: 3,
                ..key
            },
            Target {
                folder_id: 12,
                ..key
            },
            Target {
                work_task_id: 26,
                ..key
            },
            Target {
                expect_worktree_folder_id: 34,
                ..key
            },
        ] {
            assert!(registry
                .session(&manager, other, path.clone(), None)
                .unwrap()
                .is_none());
        }
        let id = &first.terminal_id;
        assert!(registry.stop(&manager, key, id, "stale").is_err());
        assert!(manager
            .write_generation(id, b"wrong", Some("stale"))
            .is_err());
        manager
            .write_generation(id, b"pwd; printf 'mvp-%s\\n' ok\n", Some(&first.generation))
            .unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(6);
        loop {
            let snap = manager.snapshot(id);
            if snap.data.contains("mvp-ok") {
                assert!(snap.data.contains(&path));
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "PTY output: {}",
                snap.data
            );
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
        registry.stop(&manager, key, id, &first.generation).unwrap();
        assert!(
            !registry
                .session(&manager, key, path.clone(), None)
                .unwrap()
                .unwrap()
                .alive
        );
        assert!(TaskTerminals::default()
            .session(&manager, key, path, None)
            .unwrap()
            .is_none());
    }
}
