//! Encrypted Personal Knowledge Backup, Machine Migration Rebind & Atomic Rollback.
//!
//! Reuses [`crate::commands::backup::crypto`] (AES-256-GCM + Argon2id `.codegbak`
//! envelope) and [`crate::personal_agent::workdir`] marker/path rules.
//!
//! Hard invariants:
//! - Strictly excludes API keys, SSH private keys, device pairings, EasyTier keys,
//!   active approvals, execution locks, and running task processes.
//! - Scans free text for common secret patterns and redacts them before export.
//! - Rejects symlinks and path traversal when reading PA workdirs.
//! - Writes export archives atomically via `.part` + rename.
//! - Validates format_version and SHA-256 checksums before touching target state.
//! - Revocation precedence: older backups NEVER resurrect experiences already
//!   `revoked` or `deleted` on the target host.
//! - Unverifiable / old-host-only experiences are imported as `needs_review`
//!   (0 auto-recall hits until the user explicitly re-confirms).
//! - Atomic rollback: any error during apply restores touched DB rows (via
//!   transaction rollback) and PA files from snapshot.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use sea_orm::{
    ActiveModelTrait,
    ActiveValue::Set,
    ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, QueryOrder, TransactionTrait,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio_util::sync::CancellationToken;

use crate::app_error::AppCommandError;
use crate::commands::backup::crypto;
use crate::db::entities::agent_experience::{self, ExperienceLayer, ExperienceStatus};
use crate::db::entities::agent_model_policy::{
    self, FallbackPolicy, PolicyChannelKind, PolicyMode, PolicyPurpose, PolicyScopeKind,
};
use crate::db::entities::folder;
use crate::db::entities::personal_agent::{self, BotKind};
use crate::db::entities::project_team;
use crate::db::entities::project_team_member;
use crate::db::error::DbError;
use crate::personal_agent::clock;
use crate::personal_agent::experience::EvidenceRef;
use crate::personal_agent::workdir;

pub const FORMAT_VERSION: u32 = 1;
pub const PACKAGE_EXT: &str = "codegkb";

fn now_utc() -> DateTime<Utc> {
    clock::now()
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

trait DbResultExt<T> {
    fn db(self) -> Result<T, AppCommandError>;
}

impl<T> DbResultExt<T> for Result<T, sea_orm::DbErr> {
    fn db(self) -> Result<T, AppCommandError> {
        self.map_err(|e| AppCommandError::from(DbError::from(e)))
    }
}

// ── Public DTOs ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct KnowledgeBackupScope {
    pub include_global_pa_persona: bool,
    pub include_global_pa_memory: bool,
    pub include_project_knowledge: bool,
    pub include_team_config: bool,
    pub include_member_experiences: bool,
    pub include_minimal_evidence: bool,
    pub folder_ids: Option<Vec<i32>>,
}

impl Default for KnowledgeBackupScope {
    fn default() -> Self {
        Self {
            include_global_pa_persona: true,
            include_global_pa_memory: true,
            include_project_knowledge: true,
            include_team_config: true,
            include_member_experiences: true,
            include_minimal_evidence: true,
            folder_ids: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KnowledgeExportRequest {
    pub dest_path: String,
    #[serde(default)]
    pub scope: KnowledgeBackupScope,
    #[serde(default)]
    pub passphrase: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecretWarning {
    pub location: String,
    pub kind: String,
    pub redacted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnowledgePackageManifestEntry {
    pub section: String,
    pub key: String,
    pub sha256: String,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnowledgePackageManifest {
    pub format_version: u32,
    pub app_version: String,
    pub exported_at: DateTime<Utc>,
    pub source_host_hint: String,
    pub included_scopes: KnowledgeBackupScope,
    pub entries: Vec<KnowledgePackageManifestEntry>,
    pub secret_warnings: Vec<SecretWarning>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportedPaFile {
    pub bot_id: i32,
    pub bot_uid: Option<String>,
    pub bot_kind: String,
    pub rel_path: String,
    pub content: String,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportedProjectTeam {
    pub old_team_id: i32,
    pub old_folder_id: i32,
    pub folder_path_hint: String,
    pub enabled: bool,
    pub old_lead_bot_id: i32,
    pub template_version: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportedTeamMember {
    pub old_team_id: i32,
    pub role_key: String,
    pub display_name: String,
    pub nickname: Option<String>,
    pub avatar_json: Option<String>,
    pub duties: String,
    pub non_goals: String,
    pub work_instructions: String,
    pub old_bot_id: Option<i32>,
    pub enabled: bool,
    pub template_version: i32,
    pub custom_edited: bool,
    pub sort_order: i32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExportedModelPolicy {
    pub scope_kind: PolicyScopeKind,
    pub old_scope_id: i32,
    pub role_key: String,
    pub purpose: PolicyPurpose,
    pub mode: PolicyMode,
    pub executor_agent_type: Option<String>,
    pub channel_kind: PolicyChannelKind,
    pub fixed_model: Option<String>,
    pub magpie_group: Option<String>,
    pub reasoning_effort: Option<String>,
    pub capabilities_json: Option<String>,
    pub fallback_policy: FallbackPolicy,
    pub budget_limit_usd: Option<f64>,
    pub max_tokens_per_task: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportedExperience {
    pub experience_uid: String,
    pub version: i32,
    pub layer: ExperienceLayer,
    pub old_folder_id: Option<i32>,
    pub member_id: Option<i32>,
    pub old_bot_id: Option<i32>,
    pub module_scope: String,
    pub task_type: String,
    pub keywords_json: String,
    pub title: String,
    pub body: String,
    pub applicability: String,
    pub status: ExperienceStatus,
    pub source_task_id: Option<i32>,
    pub source_round: Option<i32>,
    pub evidence_ref: Option<EvidenceRef>,
    pub cross_project_allowed: bool,
    pub private_marked: bool,
    pub superseded_by_version: Option<i32>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub revoked_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KnowledgePackagePayload {
    pub manifest: KnowledgePackageManifest,
    pub pa_files: Vec<ExportedPaFile>,
    pub project_teams: Vec<ExportedProjectTeam>,
    pub team_members: Vec<ExportedTeamMember>,
    pub model_policies: Vec<ExportedModelPolicy>,
    pub experiences: Vec<ExportedExperience>,
    pub payload_sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnowledgeExportResult {
    pub path: String,
    pub encrypted: bool,
    pub format_version: u32,
    pub pa_files_count: usize,
    pub teams_count: usize,
    pub members_count: usize,
    pub policies_count: usize,
    pub experiences_count: usize,
    pub secret_warnings: Vec<SecretWarning>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KnowledgePreviewRequest {
    pub package_path: String,
    #[serde(default)]
    pub passphrase: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnowledgeSectionCounts {
    pub pa_files: usize,
    pub project_teams: usize,
    pub team_members: usize,
    pub model_policies: usize,
    pub experiences: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderRebindHint {
    pub old_folder_id: i32,
    pub folder_path_hint: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BotRebindHint {
    pub old_bot_id: i32,
    pub bot_uid: Option<String>,
    pub bot_kind: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnowledgeImportPreview {
    pub format_version: u32,
    pub app_version: String,
    pub exported_at: DateTime<Utc>,
    pub source_host_hint: String,
    pub encrypted: bool,
    pub included_scopes: KnowledgeBackupScope,
    pub counts: KnowledgeSectionCounts,
    pub duplicate_experiences: Vec<String>,
    pub conflicts: Vec<String>,
    pub tombstones: Vec<String>,
    pub missing_evidence: Vec<String>,
    pub secret_warnings: Vec<SecretWarning>,
    pub folder_rebind_hints: Vec<FolderRebindHint>,
    pub bot_rebind_hints: Vec<BotRebindHint>,
    pub no_credentials_inherited: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KnowledgeImportRequest {
    pub package_path: String,
    #[serde(default)]
    pub passphrase: Option<String>,
    #[serde(default)]
    pub rebind_folders: HashMap<i32, i32>,
    #[serde(default)]
    pub rebind_bots: HashMap<i32, i32>,
    #[serde(default)]
    pub confirm_verified_evidence: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnowledgeImportResult {
    pub applied_pa_files: usize,
    pub applied_teams: usize,
    pub applied_members: usize,
    pub applied_policies: usize,
    pub applied_experiences: usize,
    pub skipped_duplicates: usize,
    pub skipped_revoked_precedence: usize,
    pub marked_needs_review: usize,
    pub marked_confirmed: usize,
    pub rolled_back: bool,
    pub secret_warnings: Vec<SecretWarning>,
}

// ── Secret scanner ──────────────────────────────────────────────────────────

pub fn scan_and_redact_secrets(text: &str, location: &str) -> (String, Vec<SecretWarning>) {
    let mut out = text.to_string();
    let mut warnings = Vec::new();

    // 1. PEM private key blocks.
    while let Some(start) = out.find("-----BEGIN ") {
        let Some(header_end) = out[start..].find("PRIVATE KEY-----") else {
            break;
        };
        let abs_header_end = start + header_end + "PRIVATE KEY-----".len();
        let end = if let Some(footer_rel) = out[abs_header_end..].find("-----END ") {
            let after_end = abs_header_end + footer_rel;
            if let Some(close_rel) = out[after_end..].find("PRIVATE KEY-----") {
                after_end + close_rel + "PRIVATE KEY-----".len()
            } else {
                abs_header_end
            }
        } else {
            abs_header_end
        };
        out.replace_range(start..end, "[REDACTED:private_key]");
        warnings.push(SecretWarning {
            location: location.to_string(),
            kind: "private_key".to_string(),
            redacted: true,
        });
    }

    // 2. Token prefixes: sk-..., ghp_/gho_/ghu_/ghs_/ghr_..., AKIA...
    out = redact_prefixed_token(&out, "sk-", 16, "openai_key", location, &mut warnings);
    for prefix in ["ghp_", "gho_", "ghu_", "ghs_", "ghr_"] {
        out = redact_prefixed_token(&out, prefix, 16, "github_token", location, &mut warnings);
    }
    out = redact_prefixed_token(&out, "AKIA", 16, "aws_access_key", location, &mut warnings);

    // 3. Key-value assignments like api_key=..., API_KEY=...
    for key in ["api_key=", "API_KEY=", "OPENAI_API_KEY=", "SECRET_KEY="] {
        out = redact_kv_assignment(&out, key, 8, "api_key_assignment", location, &mut warnings);
    }

    (out, warnings)
}

fn redact_prefixed_token(
    input: &str,
    prefix: &str,
    min_tail: usize,
    kind: &str,
    location: &str,
    warnings: &mut Vec<SecretWarning>,
) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(pos) = rest.find(prefix) {
        out.push_str(&rest[..pos]);
        let after_prefix = &rest[pos + prefix.len()..];
        let tail_len = after_prefix
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b == b'-')
            .count();
        if tail_len >= min_tail {
            out.push_str("[REDACTED:");
            out.push_str(kind);
            out.push(']');
            warnings.push(SecretWarning {
                location: location.to_string(),
                kind: kind.to_string(),
                redacted: true,
            });
            rest = &after_prefix[tail_len..];
        } else {
            out.push_str(prefix);
            rest = after_prefix;
        }
    }
    out.push_str(rest);
    out
}

fn redact_kv_assignment(
    input: &str,
    key: &str,
    min_val: usize,
    kind: &str,
    location: &str,
    warnings: &mut Vec<SecretWarning>,
) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(pos) = rest.find(key) {
        out.push_str(&rest[..pos]);
        let after_key = &rest[pos + key.len()..];
        let val_len = after_key
            .bytes()
            .take_while(|b| !b.is_ascii_whitespace() && *b != b'"' && *b != b'\'' && *b != b';' && *b != b',')
            .count();
        if val_len >= min_val && !after_key.starts_with("[REDACTED:") {
            out.push_str(key);
            out.push_str("[REDACTED:");
            out.push_str(kind);
            out.push(']');
            warnings.push(SecretWarning {
                location: location.to_string(),
                kind: kind.to_string(),
                redacted: true,
            });
            rest = &after_key[val_len..];
        } else {
            out.push_str(key);
            rest = after_key;
        }
    }
    out.push_str(rest);
    out
}

// ── Path safety & PA workdir file enumeration ───────────────────────────────

fn is_safe_rel_path(rel: &str) -> bool {
    if rel.is_empty() || rel.starts_with('/') || rel.starts_with('\\') || rel.contains('\\') {
        return false;
    }
    let path = Path::new(rel);
    if path.is_absolute() {
        return false;
    }
    path.components().all(|c| {
        matches!(c, std::path::Component::Normal(_))
    })
}

fn is_symlink_path(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
}

fn read_whitelisted_pa_files(
    dir: &Path,
    bot: &personal_agent::Model,
    scope: &KnowledgeBackupScope,
    secret_warnings: &mut Vec<SecretWarning>,
) -> Result<Vec<ExportedPaFile>, AppCommandError> {
    if !workdir::is_workdir(dir) {
        return Ok(Vec::new());
    }
    let mut files = Vec::new();
    let bot_kind = match bot.kind {
        BotKind::Primary => "primary",
        BotKind::Worker => "worker",
    }
    .to_string();

    if scope.include_global_pa_persona {
        for name in [workdir::SOUL_FILE, workdir::RULES_FILE, workdir::USER_FILE] {
            let p = dir.join(name);
            if !p.exists() || is_symlink_path(&p) {
                continue;
            }
            if let Ok(meta) = fs::symlink_metadata(&p) {
                if !meta.file_type().is_file() {
                    continue;
                }
                if let Ok(raw) = fs::read_to_string(&p) {
                    let loc = format!("pa:{}:{}", bot.id, name);
                    let (content, mut warns) = scan_and_redact_secrets(&raw, &loc);
                    secret_warnings.append(&mut warns);
                    let sha256 = sha256_hex(content.as_bytes());
                    files.push(ExportedPaFile {
                        bot_id: bot.id,
                        bot_uid: bot.uid.clone(),
                        bot_kind: bot_kind.clone(),
                        rel_path: name.to_string(),
                        content,
                        sha256,
                    });
                }
            }
        }
    }

    if scope.include_global_pa_memory {
        let index_path = dir.join(workdir::MEMORY_FILE);
        if index_path.exists() && !is_symlink_path(&index_path) {
            if let Ok(meta) = fs::symlink_metadata(&index_path) {
                if meta.file_type().is_file() {
                    if let Ok(raw) = fs::read_to_string(&index_path) {
                        let loc = format!("pa:{}:{}", bot.id, workdir::MEMORY_FILE);
                        let (content, mut warns) = scan_and_redact_secrets(&raw, &loc);
                        secret_warnings.append(&mut warns);
                        let sha256 = sha256_hex(content.as_bytes());
                        files.push(ExportedPaFile {
                            bot_id: bot.id,
                            bot_uid: bot.uid.clone(),
                            bot_kind: bot_kind.clone(),
                            rel_path: workdir::MEMORY_FILE.to_string(),
                            content,
                            sha256,
                        });
                    }
                }
            }
        }

        let mem_dir = dir.join(workdir::MEMORY_DIR);
        if mem_dir.exists() && !is_symlink_path(&mem_dir) {
            if let Ok(entries) = fs::read_dir(&mem_dir) {
                let mut names: Vec<String> = entries
                    .flatten()
                    .filter_map(|e| {
                        let ft = e.file_type().ok()?;
                        if ft.is_symlink() || !ft.is_file() {
                            return None;
                        }
                        let name = e.file_name().into_string().ok()?;
                        let rel = format!("{}/{}", workdir::MEMORY_DIR, name);
                        if workdir::entry_file(&rel).is_some() {
                            Some(rel)
                        } else {
                            None
                        }
                    })
                    .collect();
                names.sort();
                for rel in names {
                    let p = dir.join(&rel);
                    if is_symlink_path(&p) {
                        continue;
                    }
                    if let Ok(raw) = fs::read_to_string(&p) {
                        let loc = format!("pa:{}:{}", bot.id, rel);
                        let (content, mut warns) = scan_and_redact_secrets(&raw, &loc);
                        secret_warnings.append(&mut warns);
                        let sha256 = sha256_hex(content.as_bytes());
                        files.push(ExportedPaFile {
                            bot_id: bot.id,
                            bot_uid: bot.uid.clone(),
                            bot_kind: bot_kind.clone(),
                            rel_path: rel,
                            content,
                            sha256,
                        });
                    }
                }
            }
        }
    }

    Ok(files)
}

fn compute_payload_digest(payload: &KnowledgePackagePayload) -> Result<String, AppCommandError> {
    let mut copy = payload.clone();
    copy.payload_sha256.clear();
    let json = serde_json::to_vec(&copy)
        .map_err(|e| AppCommandError::task_execution_failed("Serialize knowledge payload").with_detail(e.to_string()))?;
    Ok(sha256_hex(&json))
}

fn validate_payload_integrity(payload: &KnowledgePackagePayload) -> Result<(), AppCommandError> {
    if payload.manifest.format_version != FORMAT_VERSION {
        return Err(AppCommandError::invalid_input(format!(
            "Unsupported knowledge package format_version: {}",
            payload.manifest.format_version
        )));
    }
    let expected = compute_payload_digest(payload)?;
    if payload.payload_sha256 != expected {
        return Err(AppCommandError::invalid_input(
            "Knowledge package integrity check failed (checksum mismatch)",
        ));
    }
    for f in &payload.pa_files {
        if !is_safe_rel_path(&f.rel_path) {
            return Err(AppCommandError::invalid_input(format!(
                "Unsafe path in knowledge package: {}",
                f.rel_path
            )));
        }
        if sha256_hex(f.content.as_bytes()) != f.sha256 {
            return Err(AppCommandError::invalid_input(format!(
                "File checksum mismatch for {}",
                f.rel_path
            )));
        }
    }
    Ok(())
}

// ── Export ──────────────────────────────────────────────────────────────────

pub async fn export_knowledge_package(
    conn: &DatabaseConnection,
    data_dir: &Path,
    req: KnowledgeExportRequest,
) -> Result<KnowledgeExportResult, AppCommandError> {
    let scope = &req.scope;
    let folder_filter: Option<HashSet<i32>> = scope
        .folder_ids
        .as_ref()
        .map(|ids| ids.iter().copied().collect());

    let mut secret_warnings = Vec::new();
    let mut manifest_entries = Vec::new();

    // 1. Personal Agent workdir files (persona + memory).
    let mut pa_files = Vec::new();
    if scope.include_global_pa_persona || scope.include_global_pa_memory {
        let bots = personal_agent::Entity::find()
            .order_by_asc(personal_agent::Column::Id)
            .all(conn)
            .await
            .db()?;
        for bot in bots {
            let dir = workdir::workdir_of_bot(data_dir, &bot);
            let mut bot_files = read_whitelisted_pa_files(&dir, &bot, scope, &mut secret_warnings)?;
            for f in &bot_files {
                manifest_entries.push(KnowledgePackageManifestEntry {
                    section: "pa_files".to_string(),
                    key: format!("{}:{}", f.bot_id, f.rel_path),
                    sha256: f.sha256.clone(),
                    size: f.content.len() as u64,
                });
            }
            pa_files.append(&mut bot_files);
        }
    }

    // 2. Project teams & members.
    let mut project_teams = Vec::new();
    let mut team_members = Vec::new();
    let mut exported_team_ids = HashSet::new();
    if scope.include_team_config || scope.include_project_knowledge {
        let teams = project_team::Entity::find()
            .order_by_asc(project_team::Column::Id)
            .all(conn)
            .await
            .db()?;
        for t in teams {
            if let Some(ref filter) = folder_filter {
                if !filter.contains(&t.folder_id) {
                    continue;
                }
            }
            exported_team_ids.insert(t.id);
            let entry = ExportedProjectTeam {
                old_team_id: t.id,
                old_folder_id: t.folder_id,
                folder_path_hint: t.folder_path_snapshot,
                enabled: t.enabled,
                old_lead_bot_id: t.lead_bot_id,
                template_version: t.template_version,
            };
            let bytes = serde_json::to_vec(&entry).unwrap_or_default();
            manifest_entries.push(KnowledgePackageManifestEntry {
                section: "project_teams".to_string(),
                key: format!("team:{}", entry.old_team_id),
                sha256: sha256_hex(&bytes),
                size: bytes.len() as u64,
            });
            project_teams.push(entry);
        }

        if scope.include_team_config && !exported_team_ids.is_empty() {
            let members = project_team_member::Entity::find()
                .order_by_asc(project_team_member::Column::TeamId)
                .order_by_asc(project_team_member::Column::SortOrder)
                .all(conn)
                .await
                .db()?;
            for m in members {
                if !exported_team_ids.contains(&m.team_id) {
                    continue;
                }
                let loc = format!("team_member:{}:{}", m.team_id, m.role_key);
                let (duties, mut w1) = scan_and_redact_secrets(&m.duties, &loc);
                let (non_goals, mut w2) = scan_and_redact_secrets(&m.non_goals, &loc);
                let (work_instructions, mut w3) =
                    scan_and_redact_secrets(&m.work_instructions, &loc);
                secret_warnings.append(&mut w1);
                secret_warnings.append(&mut w2);
                secret_warnings.append(&mut w3);

                let entry = ExportedTeamMember {
                    old_team_id: m.team_id,
                    role_key: m.role_key,
                    display_name: m.display_name,
                    nickname: m.nickname,
                    avatar_json: m.avatar_json,
                    duties,
                    non_goals,
                    work_instructions,
                    old_bot_id: m.bot_id,
                    enabled: m.enabled,
                    template_version: m.template_version,
                    custom_edited: m.custom_edited,
                    sort_order: m.sort_order,
                };
                let bytes = serde_json::to_vec(&entry).unwrap_or_default();
                manifest_entries.push(KnowledgePackageManifestEntry {
                    section: "team_members".to_string(),
                    key: format!("{}:{}", entry.old_team_id, entry.role_key),
                    sha256: sha256_hex(&bytes),
                    size: bytes.len() as u64,
                });
                team_members.push(entry);
            }
        }
    }

    // 3. Model policies (non-sensitive policy refs only — NO provider_id).
    let mut model_policies = Vec::new();
    if scope.include_team_config {
        let rows = agent_model_policy::Entity::find()
            .order_by_asc(agent_model_policy::Column::Id)
            .all(conn)
            .await
            .db()?;
        for p in rows {
            if let Some(ref filter) = folder_filter {
                if matches!(p.scope_kind, PolicyScopeKind::ProjectDefault | PolicyScopeKind::ProjectMember)
                    && !filter.contains(&p.scope_id)
                {
                    continue;
                }
            }
            let entry = ExportedModelPolicy {
                scope_kind: p.scope_kind,
                old_scope_id: p.scope_id,
                role_key: p.role_key,
                purpose: p.purpose,
                mode: p.mode,
                executor_agent_type: p.executor_agent_type,
                channel_kind: p.channel_kind,
                fixed_model: p.fixed_model,
                magpie_group: p.magpie_group,
                reasoning_effort: p.reasoning_effort,
                capabilities_json: p.capabilities_json,
                fallback_policy: p.fallback_policy,
                budget_limit_usd: p.budget_limit_usd,
                max_tokens_per_task: p.max_tokens_per_task,
            };
            let bytes = serde_json::to_vec(&entry).unwrap_or_default();
            manifest_entries.push(KnowledgePackageManifestEntry {
                section: "model_policies".to_string(),
                key: format!("{:?}:{}:{}", entry.scope_kind, entry.old_scope_id, entry.role_key),
                sha256: sha256_hex(&bytes),
                size: bytes.len() as u64,
            });
            model_policies.push(entry);
        }
    }

    // 4. Member experiences (including versions + revoked/deleted tombstones).
    let mut experiences = Vec::new();
    if scope.include_member_experiences {
        let rows = agent_experience::Entity::find()
            .order_by_asc(agent_experience::Column::ExperienceUid)
            .order_by_asc(agent_experience::Column::Version)
            .all(conn)
            .await
            .db()?;
        for e in rows {
            if let Some(ref filter) = folder_filter {
                if let Some(fid) = e.folder_id {
                    if !filter.contains(&fid) {
                        continue;
                    }
                }
            }
            let loc = format!("experience:{}@v{}", e.experience_uid, e.version);
            let (title, mut w1) = scan_and_redact_secrets(&e.title, &loc);
            let (body, mut w2) = scan_and_redact_secrets(&e.body, &loc);
            let (applicability, mut w3) = scan_and_redact_secrets(&e.applicability, &loc);
            secret_warnings.append(&mut w1);
            secret_warnings.append(&mut w2);
            secret_warnings.append(&mut w3);

            let evidence_ref = if scope.include_minimal_evidence {
                e.evidence_ref_json
                    .as_deref()
                    .and_then(|s| serde_json::from_str::<EvidenceRef>(s).ok())
                    .map(|mut ev| {
                        if let Some(ref sum) = ev.verification_summary {
                            let (redacted, mut w) = scan_and_redact_secrets(sum, &loc);
                            secret_warnings.append(&mut w);
                            ev.verification_summary = Some(redacted);
                        }
                        ev
                    })
            } else {
                None
            };

            let entry = ExportedExperience {
                experience_uid: e.experience_uid,
                version: e.version,
                layer: e.layer,
                old_folder_id: e.folder_id,
                member_id: e.member_id,
                old_bot_id: e.bot_id,
                module_scope: e.module_scope,
                task_type: e.task_type,
                keywords_json: e.keywords_json,
                title,
                body,
                applicability,
                status: e.status,
                source_task_id: e.source_task_id,
                source_round: e.source_round,
                evidence_ref,
                cross_project_allowed: e.cross_project_allowed,
                private_marked: e.private_marked,
                superseded_by_version: e.superseded_by_version,
                created_at: e.created_at,
                updated_at: e.updated_at,
                revoked_at: e.revoked_at,
            };
            let bytes = serde_json::to_vec(&entry).unwrap_or_default();
            manifest_entries.push(KnowledgePackageManifestEntry {
                section: "experiences".to_string(),
                key: format!("{}@v{}", entry.experience_uid, entry.version),
                sha256: sha256_hex(&bytes),
                size: bytes.len() as u64,
            });
            experiences.push(entry);
        }
    }

    let manifest = KnowledgePackageManifest {
        format_version: FORMAT_VERSION,
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        exported_at: now_utc(),
        source_host_hint: std::env::consts::OS.to_string(),
        included_scopes: scope.clone(),
        entries: manifest_entries,
        secret_warnings: secret_warnings.clone(),
    };

    let mut payload = KnowledgePackagePayload {
        manifest,
        pa_files,
        project_teams,
        team_members,
        model_policies,
        experiences,
        payload_sha256: String::new(),
    };
    payload.payload_sha256 = compute_payload_digest(&payload)?;

    let json_bytes = serde_json::to_vec_pretty(&payload)
        .map_err(|e| AppCommandError::task_execution_failed("Serialize knowledge package").with_detail(e.to_string()))?;

    let dest = PathBuf::from(&req.dest_path);
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(AppCommandError::io)?;
    }
    let part_path = dest.with_extension(format!(
        "{}.part",
        dest.extension().and_then(|e| e.to_str()).unwrap_or(PACKAGE_EXT)
    ));

    let encrypted = req
        .passphrase
        .as_deref()
        .is_some_and(|p| !p.is_empty());

    if let Some(passphrase) = req.passphrase.as_deref().filter(|p| !p.is_empty()) {
        let tmp_dir = tempfile::tempdir().map_err(AppCommandError::io)?;
        let plain_tmp = tmp_dir.path().join("payload.json");
        fs::write(&plain_tmp, &json_bytes).map_err(AppCommandError::io)?;
        let cancel = CancellationToken::new();
        crypto::encrypt_file(&plain_tmp, &part_path, passphrase, &cancel)?;
    } else {
        let mut f = File::create(&part_path).map_err(AppCommandError::io)?;
        f.write_all(&json_bytes).map_err(AppCommandError::io)?;
        f.sync_all().map_err(AppCommandError::io)?;
    }

    fs::rename(&part_path, &dest).map_err(AppCommandError::io)?;

    Ok(KnowledgeExportResult {
        path: dest.to_string_lossy().into_owned(),
        encrypted,
        format_version: FORMAT_VERSION,
        pa_files_count: payload.pa_files.len(),
        teams_count: payload.project_teams.len(),
        members_count: payload.team_members.len(),
        policies_count: payload.model_policies.len(),
        experiences_count: payload.experiences.len(),
        secret_warnings,
    })
}

// ── Read & Decrypt into isolated staging ────────────────────────────────────

fn load_and_verify_package(
    package_path: &Path,
    passphrase: Option<&str>,
) -> Result<(KnowledgePackagePayload, bool), AppCommandError> {
    if !package_path.is_file() {
        return Err(AppCommandError::invalid_input(format!(
            "Knowledge package not found: {}",
            package_path.display()
        )));
    }
    let encrypted = crypto::is_encrypted(package_path)?;
    let raw_bytes = if encrypted {
        let pass = passphrase.filter(|p| !p.is_empty()).ok_or_else(|| {
            AppCommandError::authentication_failed("Passphrase required for encrypted knowledge package")
        })?;
        let tmp_dir = tempfile::tempdir().map_err(AppCommandError::io)?;
        let dec_path = tmp_dir.path().join("payload.json");
        let cancel = CancellationToken::new();
        crypto::decrypt_file(package_path, &dec_path, pass, &cancel)?;
        fs::read(&dec_path).map_err(AppCommandError::io)?
    } else {
        fs::read(package_path).map_err(AppCommandError::io)?
    };

    let payload: KnowledgePackagePayload = serde_json::from_slice(&raw_bytes).map_err(|e| {
        AppCommandError::invalid_input("Malformed knowledge package payload").with_detail(e.to_string())
    })?;
    validate_payload_integrity(&payload)?;
    Ok((payload, encrypted))
}

// ── Preview ─────────────────────────────────────────────────────────────────

pub async fn preview_knowledge_package(
    conn: &DatabaseConnection,
    req: KnowledgePreviewRequest,
) -> Result<KnowledgeImportPreview, AppCommandError> {
    let (payload, encrypted) =
        load_and_verify_package(Path::new(&req.package_path), req.passphrase.as_deref())?;

    let existing_exps = agent_experience::Entity::find().all(conn).await.db()?;
    let mut existing_keys: HashSet<(String, i32)> = HashSet::new();
    let mut existing_revoked_uids: HashSet<String> = HashSet::new();
    for e in &existing_exps {
        existing_keys.insert((e.experience_uid.clone(), e.version));
        if matches!(e.status, ExperienceStatus::Revoked | ExperienceStatus::Deleted) {
            existing_revoked_uids.insert(e.experience_uid.clone());
        }
    }

    let mut duplicate_experiences = Vec::new();
    let mut conflicts = Vec::new();
    let mut tombstones = Vec::new();
    let mut missing_evidence = Vec::new();

    for exp in &payload.experiences {
        let key = format!("{}@v{}", exp.experience_uid, exp.version);
        if matches!(exp.status, ExperienceStatus::Revoked | ExperienceStatus::Deleted) {
            tombstones.push(key.clone());
        }
        if existing_keys.contains(&(exp.experience_uid.clone(), exp.version)) {
            duplicate_experiences.push(key.clone());
        } else if existing_revoked_uids.contains(&exp.experience_uid)
            && !matches!(exp.status, ExperienceStatus::Revoked | ExperienceStatus::Deleted)
        {
            conflicts.push(format!("{key}: target host has newer revocation/deletion tombstone"));
        }
        if matches!(exp.status, ExperienceStatus::Confirmed) {
            let has_paths = exp
                .evidence_ref
                .as_ref()
                .is_some_and(|ev| !ev.relative_paths.is_empty());
            if !has_paths {
                missing_evidence.push(key);
            }
        }
    }

    let mut folder_hints_map: BTreeMap<i32, String> = BTreeMap::new();
    for t in &payload.project_teams {
        folder_hints_map.insert(t.old_folder_id, t.folder_path_hint.clone());
    }
    for e in &payload.experiences {
        if let Some(fid) = e.old_folder_id {
            folder_hints_map.entry(fid).or_default();
        }
    }
    let folder_rebind_hints = folder_hints_map
        .into_iter()
        .map(|(old_folder_id, folder_path_hint)| FolderRebindHint {
            old_folder_id,
            folder_path_hint,
        })
        .collect();

    let mut bot_hints_map: BTreeMap<i32, (Option<String>, String)> = BTreeMap::new();
    for f in &payload.pa_files {
        bot_hints_map.insert(f.bot_id, (f.bot_uid.clone(), f.bot_kind.clone()));
    }
    for t in &payload.project_teams {
        bot_hints_map
            .entry(t.old_lead_bot_id)
            .or_insert_with(|| (None, "worker".to_string()));
    }
    let bot_rebind_hints = bot_hints_map
        .into_iter()
        .map(|(old_bot_id, (bot_uid, bot_kind))| BotRebindHint {
            old_bot_id,
            bot_uid,
            bot_kind,
        })
        .collect();

    Ok(KnowledgeImportPreview {
        format_version: payload.manifest.format_version,
        app_version: payload.manifest.app_version,
        exported_at: payload.manifest.exported_at,
        source_host_hint: payload.manifest.source_host_hint,
        encrypted,
        included_scopes: payload.manifest.included_scopes,
        counts: KnowledgeSectionCounts {
            pa_files: payload.pa_files.len(),
            project_teams: payload.project_teams.len(),
            team_members: payload.team_members.len(),
            model_policies: payload.model_policies.len(),
            experiences: payload.experiences.len(),
        },
        duplicate_experiences,
        conflicts,
        tombstones,
        missing_evidence,
        secret_warnings: payload.manifest.secret_warnings,
        folder_rebind_hints,
        bot_rebind_hints,
        no_credentials_inherited: true,
    })
}

// ── Import with atomic rollback ─────────────────────────────────────────────

struct FileBackup {
    path: PathBuf,
    original: Option<Vec<u8>>,
}

fn restore_files(backups: &[FileBackup]) {
    for b in backups.iter().rev() {
        match &b.original {
            Some(bytes) => {
                if let Some(parent) = b.path.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                let _ = fs::write(&b.path, bytes);
            }
            None => {
                let _ = fs::remove_file(&b.path);
            }
        }
    }
}

pub async fn import_knowledge_package(
    conn: &DatabaseConnection,
    data_dir: &Path,
    req: KnowledgeImportRequest,
) -> Result<KnowledgeImportResult, AppCommandError> {
    import_knowledge_package_inner(conn, data_dir, req, false).await
}

async fn import_knowledge_package_inner(
    conn: &DatabaseConnection,
    data_dir: &Path,
    req: KnowledgeImportRequest,
    inject_error_before_commit: bool,
) -> Result<KnowledgeImportResult, AppCommandError> {
    let (payload, _encrypted) =
        load_and_verify_package(Path::new(&req.package_path), req.passphrase.as_deref())?;

    let mut result = KnowledgeImportResult {
        applied_pa_files: 0,
        applied_teams: 0,
        applied_members: 0,
        applied_policies: 0,
        applied_experiences: 0,
        skipped_duplicates: 0,
        skipped_revoked_precedence: 0,
        marked_needs_review: 0,
        marked_confirmed: 0,
        rolled_back: false,
        secret_warnings: payload.manifest.secret_warnings.clone(),
    };

    // Preload target folder paths for evidence verification.
    let target_folders: HashMap<i32, String> = folder::Entity::find()
        .all(conn)
        .await
        .db()?
        .into_iter()
        .map(|f| (f.id, f.path))
        .collect();

    // Snapshot target PA bots by id.
    let target_bots: HashMap<i32, personal_agent::Model> = personal_agent::Entity::find()
        .all(conn)
        .await
        .db()?
        .into_iter()
        .map(|b| (b.id, b))
        .collect();

    // Snapshot existing experiences for dedup and revocation precedence.
    let existing_exps = agent_experience::Entity::find().all(conn).await.db()?;
    let mut existing_keys: HashSet<(String, i32)> = HashSet::new();
    let mut existing_revoked_uids: HashSet<String> = HashSet::new();
    for e in &existing_exps {
        existing_keys.insert((e.experience_uid.clone(), e.version));
        if matches!(e.status, ExperienceStatus::Revoked | ExperienceStatus::Deleted) {
            existing_revoked_uids.insert(e.experience_uid.clone());
        }
    }

    // Begin DB transaction for atomic rollback.
    let txn = conn.begin().await.db()?;
    let mut file_backups: Vec<FileBackup> = Vec::new();

    let apply_res: Result<(), AppCommandError> = async {
        // 1. Apply PA files to rebound (or primary default) workdirs.
        for f in &payload.pa_files {
            if !is_safe_rel_path(&f.rel_path) {
                return Err(AppCommandError::invalid_input(format!(
                    "Unsafe path in knowledge package: {}",
                    f.rel_path
                )));
            }
            let target_bot_id = req.rebind_bots.get(&f.bot_id).copied().unwrap_or(f.bot_id);
            let target_dir = target_bots
                .get(&target_bot_id)
                .map(|b| workdir::workdir_of_bot(data_dir, b))
                .unwrap_or_else(|| workdir::default_workdir(data_dir));
            fs::create_dir_all(&target_dir).map_err(AppCommandError::io)?;
            let marker = target_dir.join(workdir::MARKER_FILE);
            if !marker.exists() {
                file_backups.push(FileBackup {
                    path: marker.clone(),
                    original: None,
                });
                fs::write(&marker, b"1").map_err(AppCommandError::io)?;
            }
            let dest_file = target_dir.join(&f.rel_path);
            if let Some(parent) = dest_file.parent() {
                fs::create_dir_all(parent).map_err(AppCommandError::io)?;
            }
            let original = if dest_file.exists() {
                Some(fs::read(&dest_file).map_err(AppCommandError::io)?)
            } else {
                None
            };
            file_backups.push(FileBackup {
                path: dest_file.clone(),
                original,
            });
            fs::write(&dest_file, f.content.as_bytes()).map_err(AppCommandError::io)?;
            result.applied_pa_files += 1;
        }

        // 2. Apply project teams with folder/bot rebinding.
        let mut old_to_new_team: HashMap<i32, i32> = HashMap::new();
        for t in &payload.project_teams {
            let new_folder_id = req
                .rebind_folders
                .get(&t.old_folder_id)
                .copied()
                .unwrap_or(t.old_folder_id);
            let new_lead_bot_id = req
                .rebind_bots
                .get(&t.old_lead_bot_id)
                .copied()
                .unwrap_or(t.old_lead_bot_id);
            let path_snapshot = target_folders
                .get(&new_folder_id)
                .cloned()
                .unwrap_or_else(|| t.folder_path_hint.clone());
            let now = now_utc();

            let existing = project_team::Entity::find()
                .filter(project_team::Column::FolderId.eq(new_folder_id))
                .one(&txn)
                .await
                .db()?;
            let new_team_id = if let Some(row) = existing {
                let mut am: project_team::ActiveModel = row.into();
                am.folder_path_snapshot = Set(path_snapshot);
                am.enabled = Set(t.enabled);
                am.lead_bot_id = Set(new_lead_bot_id);
                am.template_version = Set(t.template_version);
                am.updated_at = Set(now);
                am.update(&txn).await.db()?.id
            } else {
                let am = project_team::ActiveModel {
                    folder_id: Set(new_folder_id),
                    folder_path_snapshot: Set(path_snapshot),
                    enabled: Set(t.enabled),
                    lead_bot_id: Set(new_lead_bot_id),
                    template_version: Set(t.template_version),
                    created_at: Set(now),
                    updated_at: Set(now),
                    ..Default::default()
                };
                am.insert(&txn).await.db()?.id
            };
            old_to_new_team.insert(t.old_team_id, new_team_id);
            result.applied_teams += 1;
        }

        // 3. Apply team members.
        for m in &payload.team_members {
            let Some(&new_team_id) = old_to_new_team.get(&m.old_team_id) else {
                continue;
            };
            let new_bot_id = m
                .old_bot_id
                .map(|bid| req.rebind_bots.get(&bid).copied().unwrap_or(bid));
            let now = now_utc();
            let existing = project_team_member::Entity::find()
                .filter(project_team_member::Column::TeamId.eq(new_team_id))
                .filter(project_team_member::Column::RoleKey.eq(&m.role_key))
                .one(&txn)
                .await
                .db()?;
            if let Some(row) = existing {
                let mut am: project_team_member::ActiveModel = row.into();
                am.display_name = Set(m.display_name.clone());
                am.nickname = Set(m.nickname.clone());
                am.avatar_json = Set(m.avatar_json.clone());
                am.duties = Set(m.duties.clone());
                am.non_goals = Set(m.non_goals.clone());
                am.work_instructions = Set(m.work_instructions.clone());
                am.bot_id = Set(new_bot_id);
                am.enabled = Set(m.enabled);
                am.template_version = Set(m.template_version);
                am.custom_edited = Set(m.custom_edited);
                am.sort_order = Set(m.sort_order);
                am.updated_at = Set(now);
                am.update(&txn).await.db()?;
            } else {
                let am = project_team_member::ActiveModel {
                    team_id: Set(new_team_id),
                    role_key: Set(m.role_key.clone()),
                    display_name: Set(m.display_name.clone()),
                    nickname: Set(m.nickname.clone()),
                    avatar_json: Set(m.avatar_json.clone()),
                    duties: Set(m.duties.clone()),
                    non_goals: Set(m.non_goals.clone()),
                    work_instructions: Set(m.work_instructions.clone()),
                    bot_id: Set(new_bot_id),
                    enabled: Set(m.enabled),
                    template_version: Set(m.template_version),
                    custom_edited: Set(m.custom_edited),
                    sort_order: Set(m.sort_order),
                    created_at: Set(now),
                    updated_at: Set(now),
                    ..Default::default()
                };
                am.insert(&txn).await.db()?;
            }
            result.applied_members += 1;
        }

        // 4. Apply model policies (provider_id stays None — no credentials inherited).
        for p in &payload.model_policies {
            let new_scope_id = match p.scope_kind {
                PolicyScopeKind::ProjectDefault | PolicyScopeKind::ProjectMember => req
                    .rebind_folders
                    .get(&p.old_scope_id)
                    .copied()
                    .unwrap_or(p.old_scope_id),
                PolicyScopeKind::BotBrain | PolicyScopeKind::BotWork => req
                    .rebind_bots
                    .get(&p.old_scope_id)
                    .copied()
                    .unwrap_or(p.old_scope_id),
                PolicyScopeKind::GlobalTemplate => p.old_scope_id,
            };
            let now = now_utc();
            let am = agent_model_policy::ActiveModel {
                scope_kind: Set(p.scope_kind),
                scope_id: Set(new_scope_id),
                role_key: Set(p.role_key.clone()),
                purpose: Set(p.purpose),
                mode: Set(p.mode),
                executor_agent_type: Set(p.executor_agent_type.clone()),
                channel_kind: Set(p.channel_kind),
                provider_id: Set(None),
                fixed_model: Set(p.fixed_model.clone()),
                magpie_group: Set(p.magpie_group.clone()),
                reasoning_effort: Set(p.reasoning_effort.clone()),
                capabilities_json: Set(p.capabilities_json.clone()),
                fallback_policy: Set(p.fallback_policy),
                budget_limit_usd: Set(p.budget_limit_usd),
                max_tokens_per_task: Set(p.max_tokens_per_task),
                created_at: Set(now),
                updated_at: Set(now),
                ..Default::default()
            };
            am.insert(&txn).await.db()?;
            result.applied_policies += 1;
        }

        // 5. Apply experiences with revocation precedence & evidence verification.
        for e in &payload.experiences {
            if existing_keys.contains(&(e.experience_uid.clone(), e.version)) {
                result.skipped_duplicates += 1;
                continue;
            }
            if existing_revoked_uids.contains(&e.experience_uid)
                && !matches!(e.status, ExperienceStatus::Revoked | ExperienceStatus::Deleted)
            {
                result.skipped_revoked_precedence += 1;
                continue;
            }

            let new_folder_id = e
                .old_folder_id
                .map(|fid| req.rebind_folders.get(&fid).copied().unwrap_or(fid));
            let new_bot_id = e
                .old_bot_id
                .map(|bid| req.rebind_bots.get(&bid).copied().unwrap_or(bid));

            let effective_status = match e.status {
                ExperienceStatus::Revoked | ExperienceStatus::Deleted => e.status,
                ExperienceStatus::Confirmed => {
                    let evidence_ok = req.confirm_verified_evidence
                        && new_folder_id
                            .and_then(|fid| target_folders.get(&fid))
                            .is_some_and(|folder_path| {
                                e.evidence_ref.as_ref().is_some_and(|ev| {
                                    !ev.relative_paths.is_empty()
                                        && ev.relative_paths.iter().all(|rel| {
                                            is_safe_rel_path(rel)
                                                && Path::new(folder_path).join(rel).exists()
                                        })
                                })
                            });
                    if evidence_ok {
                        result.marked_confirmed += 1;
                        ExperienceStatus::Confirmed
                    } else {
                        result.marked_needs_review += 1;
                        ExperienceStatus::NeedsReview
                    }
                }
                other => other,
            };

            let evidence_ref_json = e
                .evidence_ref
                .as_ref()
                .and_then(|ev| serde_json::to_string(ev).ok());

            let am = agent_experience::ActiveModel {
                experience_uid: Set(e.experience_uid.clone()),
                version: Set(e.version),
                layer: Set(e.layer),
                folder_id: Set(new_folder_id),
                member_id: Set(e.member_id),
                bot_id: Set(new_bot_id),
                module_scope: Set(e.module_scope.clone()),
                task_type: Set(e.task_type.clone()),
                keywords_json: Set(e.keywords_json.clone()),
                title: Set(e.title.clone()),
                body: Set(e.body.clone()),
                applicability: Set(e.applicability.clone()),
                status: Set(effective_status),
                source_task_id: Set(e.source_task_id),
                source_round: Set(e.source_round),
                evidence_ref_json: Set(evidence_ref_json),
                cross_project_allowed: Set(e.cross_project_allowed),
                private_marked: Set(e.private_marked),
                superseded_by_version: Set(e.superseded_by_version),
                created_at: Set(e.created_at),
                updated_at: Set(now_utc()),
                revoked_at: Set(e.revoked_at),
                ..Default::default()
            };
            am.insert(&txn).await.db()?;
            result.applied_experiences += 1;
        }

        if inject_error_before_commit {
            return Err(AppCommandError::task_execution_failed(
                "Simulated interruption before commit",
            ));
        }

        Ok(())
    }
    .await;

    if let Err(err) = apply_res {
        let _ = txn.rollback().await;
        restore_files(&file_backups);
        return Err(err);
    }

    txn.commit().await.db()?;
    Ok(result)
}

// ── Tests ───────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::migration::Migrator;
    use sea_orm::Database;
    use sea_orm_migration::MigratorTrait;

    async fn setup_db() -> DatabaseConnection {
        let conn = Database::connect("sqlite::memory:").await.unwrap();
        Migrator::up(&conn, None).await.unwrap();
        conn
    }

    async fn seed_folder(conn: &DatabaseConnection, path: &str) -> i32 {
        let now = now_utc();
        let am = folder::ActiveModel {
            name: Set("demo-repo".to_string()),
            path: Set(path.to_string()),
            last_opened_at: Set(now),
            created_at: Set(now),
            updated_at: Set(now),
            ..Default::default()
        };
        am.insert(conn).await.unwrap().id
    }

    #[tokio::test]
    async fn cross_directory_encrypted_roundtrip_with_rebind() {
        let src_dir = tempfile::tempdir().unwrap();
        let dst_dir = tempfile::tempdir().unwrap();
        let repo_dir = tempfile::tempdir().unwrap();
        let pkg_dir = tempfile::tempdir().unwrap();
        let pkg_path = pkg_dir.path().join("backup.codegkb");

        // Create a real file in the synthetic repo for evidence verification.
        let evidence_file = repo_dir.path().join("src").join("main.rs");
        fs::create_dir_all(evidence_file.parent().unwrap()).unwrap();
        fs::write(&evidence_file, "fn main() {}\n").unwrap();

        // Source DB & PA workdir.
        let src_db = setup_db().await;
        let src_folder_id = seed_folder(&src_db, "/old-host/repo").await;
        let pa_dir = workdir::default_workdir(src_db_path(src_dir.path()));
        fs::create_dir_all(pa_dir.join(workdir::MEMORY_DIR)).unwrap();
        fs::write(pa_dir.join(workdir::MARKER_FILE), "1").unwrap();
        fs::write(pa_dir.join(workdir::SOUL_FILE), "I am the assistant.\n").unwrap();
        fs::write(
            pa_dir.join(workdir::MEMORY_DIR).join("note.md"),
            "Remember Rust conventions.\n",
        )
        .unwrap();

        let now = now_utc();
        let bot = personal_agent::ActiveModel {
            kind: Set(BotKind::Primary),
            name: Set("Primary".to_string()),
            avatar: Set("{}".to_string()),
            settings: Set("{}".to_string()),
            uid: Set(Some("primary-1".to_string())),
            workdir: Set(Some(pa_dir.to_string_lossy().into_owned())),
            workdir_ready: Set(true),
            work_agent_type: Set("claude".to_string()),
            work_agent_options: Set("{}".to_string()),
            work_label_snapshot: Set("{}".to_string()),
            revision: Set(0),
            sort_order: Set(0),
            hidden: Set(false),
            muted: Set(false),
            unread_mark: Set(false),
            notify: Set(true),
            seed_version: Set(0),
            created_at: Set(now),
            updated_at: Set(now),
            ..Default::default()
        }
        .insert(&src_db)
        .await
        .unwrap();

        let team = project_team::ActiveModel {
            folder_id: Set(src_folder_id),
            folder_path_snapshot: Set("/old-host/repo".to_string()),
            enabled: Set(true),
            lead_bot_id: Set(bot.id),
            template_version: Set(1),
            created_at: Set(now),
            updated_at: Set(now),
            ..Default::default()
        }
        .insert(&src_db)
        .await
        .unwrap();

        project_team_member::ActiveModel {
            team_id: Set(team.id),
            role_key: Set("backend".to_string()),
            display_name: Set("Backend".to_string()),
            duties: Set("Build APIs".to_string()),
            non_goals: Set("No UI".to_string()),
            work_instructions: Set("Write tests".to_string()),
            bot_id: Set(Some(bot.id)),
            enabled: Set(true),
            template_version: Set(1),
            custom_edited: Set(false),
            sort_order: Set(0),
            created_at: Set(now),
            updated_at: Set(now),
            ..Default::default()
        }
        .insert(&src_db)
        .await
        .unwrap();

        // Experience 1: verifiable bundled evidence.
        let ev_ok = serde_json::to_string(&EvidenceRef {
            relative_paths: vec!["src/main.rs".to_string()],
            base_commit: Some("abc123".to_string()),
            ..Default::default()
        })
        .unwrap();
        agent_experience::ActiveModel {
            experience_uid: Set("exp-verified".to_string()),
            version: Set(1),
            layer: Set(ExperienceLayer::L2Project),
            folder_id: Set(Some(src_folder_id)),
            module_scope: Set("backend".to_string()),
            task_type: Set("bugfix".to_string()),
            keywords_json: Set("[]".to_string()),
            title: Set("Verified exp".to_string()),
            body: Set("Use Result everywhere".to_string()),
            applicability: Set("Rust".to_string()),
            status: Set(ExperienceStatus::Confirmed),
            evidence_ref_json: Set(Some(ev_ok)),
            cross_project_allowed: Set(false),
            private_marked: Set(false),
            created_at: Set(now),
            updated_at: Set(now),
            ..Default::default()
        }
        .insert(&src_db)
        .await
        .unwrap();

        // Experience 2: old-host-only link / missing evidence.
        let ev_missing = serde_json::to_string(&EvidenceRef {
            relative_paths: vec!["old-host-only.txt".to_string()],
            ..Default::default()
        })
        .unwrap();
        agent_experience::ActiveModel {
            experience_uid: Set("exp-missing".to_string()),
            version: Set(1),
            layer: Set(ExperienceLayer::L2Project),
            folder_id: Set(Some(src_folder_id)),
            module_scope: Set("backend".to_string()),
            task_type: Set("bugfix".to_string()),
            keywords_json: Set("[]".to_string()),
            title: Set("Old host exp".to_string()),
            body: Set("Only existed on old host".to_string()),
            applicability: Set("Rust".to_string()),
            status: Set(ExperienceStatus::Confirmed),
            evidence_ref_json: Set(Some(ev_missing)),
            cross_project_allowed: Set(false),
            private_marked: Set(false),
            created_at: Set(now),
            updated_at: Set(now),
            ..Default::default()
        }
        .insert(&src_db)
        .await
        .unwrap();

        // Export encrypted package.
        let exported = export_knowledge_package(
            &src_db,
            src_dir.path(),
            KnowledgeExportRequest {
                dest_path: pkg_path.to_string_lossy().into_owned(),
                scope: KnowledgeBackupScope::default(),
                passphrase: Some("strong-pass-123".to_string()),
            },
        )
        .await
        .unwrap();
        assert!(exported.encrypted);
        assert_eq!(exported.pa_files_count, 2);
        assert_eq!(exported.teams_count, 1);
        assert_eq!(exported.members_count, 1);
        assert_eq!(exported.experiences_count, 2);

        // Preview on blank target DB.
        let dst_db = setup_db().await;
        let dst_folder_id = seed_folder(&dst_db, &repo_dir.path().to_string_lossy()).await;
        let preview = preview_knowledge_package(
            &dst_db,
            KnowledgePreviewRequest {
                package_path: pkg_path.to_string_lossy().into_owned(),
                passphrase: Some("strong-pass-123".to_string()),
            },
        )
        .await
        .unwrap();
        assert!(preview.encrypted);
        assert!(preview.no_credentials_inherited);
        assert_eq!(preview.counts.experiences, 2);
        assert_eq!(preview.folder_rebind_hints.len(), 1);

        // Import with folder rebind.
        let mut rebind_folders = HashMap::new();
        rebind_folders.insert(src_folder_id, dst_folder_id);
        let imported = import_knowledge_package(
            &dst_db,
            dst_dir.path(),
            KnowledgeImportRequest {
                package_path: pkg_path.to_string_lossy().into_owned(),
                passphrase: Some("strong-pass-123".to_string()),
                rebind_folders,
                rebind_bots: HashMap::new(),
                confirm_verified_evidence: true,
            },
        )
        .await
        .unwrap();
        assert_eq!(imported.applied_teams, 1);
        assert_eq!(imported.applied_members, 1);
        assert_eq!(imported.marked_confirmed, 1);
        assert_eq!(imported.marked_needs_review, 1);

        // Verify persona restored to target default PA workdir.
        let dst_soul = fs::read_to_string(workdir::default_workdir(dst_dir.path()).join(workdir::SOUL_FILE)).unwrap();
        assert_eq!(dst_soul, "I am the assistant.\n");

        // Verify experiences statuses.
        let dst_exps = agent_experience::Entity::find().all(&dst_db).await.unwrap();
        let verified = dst_exps.iter().find(|e| e.experience_uid == "exp-verified").unwrap();
        let missing = dst_exps.iter().find(|e| e.experience_uid == "exp-missing").unwrap();
        assert_eq!(verified.status, ExperienceStatus::Confirmed);
        assert_eq!(missing.status, ExperienceStatus::NeedsReview);

        // Duplicate import is idempotent.
        let second = import_knowledge_package(
            &dst_db,
            dst_dir.path(),
            KnowledgeImportRequest {
                package_path: pkg_path.to_string_lossy().into_owned(),
                passphrase: Some("strong-pass-123".to_string()),
                rebind_folders: HashMap::new(),
                rebind_bots: HashMap::new(),
                confirm_verified_evidence: true,
            },
        )
        .await
        .unwrap();
        assert_eq!(second.applied_experiences, 0);
        assert_eq!(second.skipped_duplicates, 2);
    }

    fn src_db_path(p: &Path) -> &Path {
        p
    }

    #[tokio::test]
    async fn revocation_precedence_never_resurrects_revoked_experience() {
        let src_dir = tempfile::tempdir().unwrap();
        let dst_dir = tempfile::tempdir().unwrap();
        let pkg_path = src_dir.path().join("old.codegkb");
        let now = now_utc();

        let src_db = setup_db().await;
        agent_experience::ActiveModel {
            experience_uid: Set("exp-revoked".to_string()),
            version: Set(1),
            layer: Set(ExperienceLayer::L1Global),
            module_scope: Set("global".to_string()),
            task_type: Set("general".to_string()),
            keywords_json: Set("[]".to_string()),
            title: Set("Old confirmed".to_string()),
            body: Set("Should not resurrect".to_string()),
            applicability: Set("all".to_string()),
            status: Set(ExperienceStatus::Confirmed),
            cross_project_allowed: Set(false),
            private_marked: Set(false),
            created_at: Set(now),
            updated_at: Set(now),
            ..Default::default()
        }
        .insert(&src_db)
        .await
        .unwrap();

        export_knowledge_package(
            &src_db,
            src_dir.path(),
            KnowledgeExportRequest {
                dest_path: pkg_path.to_string_lossy().into_owned(),
                scope: KnowledgeBackupScope::default(),
                passphrase: None,
            },
        )
        .await
        .unwrap();

        let dst_db = setup_db().await;
        agent_experience::ActiveModel {
            experience_uid: Set("exp-revoked".to_string()),
            version: Set(2),
            layer: Set(ExperienceLayer::L1Global),
            module_scope: Set("global".to_string()),
            task_type: Set("general".to_string()),
            keywords_json: Set("[]".to_string()),
            title: Set("Revoked".to_string()),
            body: Set("".to_string()),
            applicability: Set("all".to_string()),
            status: Set(ExperienceStatus::Revoked),
            cross_project_allowed: Set(false),
            private_marked: Set(false),
            created_at: Set(now),
            updated_at: Set(now),
            revoked_at: Set(Some(now)),
            ..Default::default()
        }
        .insert(&dst_db)
        .await
        .unwrap();

        let imported = import_knowledge_package(
            &dst_db,
            dst_dir.path(),
            KnowledgeImportRequest {
                package_path: pkg_path.to_string_lossy().into_owned(),
                passphrase: None,
                rebind_folders: HashMap::new(),
                rebind_bots: HashMap::new(),
                confirm_verified_evidence: true,
            },
        )
        .await
        .unwrap();
        assert_eq!(imported.applied_experiences, 0);
        assert_eq!(imported.skipped_revoked_precedence, 1);
    }

    #[tokio::test]
    async fn negative_cases_wrong_passphrase_checksum_version_and_rollback() {
        let dir = tempfile::tempdir().unwrap();
        let db = setup_db().await;
        let enc_path = dir.path().join("enc.codegkb");
        let plain_path = dir.path().join("plain.codegkb");

        export_knowledge_package(
            &db,
            dir.path(),
            KnowledgeExportRequest {
                dest_path: enc_path.to_string_lossy().into_owned(),
                scope: KnowledgeBackupScope::default(),
                passphrase: Some("correct-pass".to_string()),
            },
        )
        .await
        .unwrap();

        // Wrong passphrase fails cleanly.
        assert!(preview_knowledge_package(
            &db,
            KnowledgePreviewRequest {
                package_path: enc_path.to_string_lossy().into_owned(),
                passphrase: Some("wrong-pass".to_string()),
            },
        )
        .await
        .is_err());

        // Plaintext export -> test checksum mismatch and unsupported format_version.
        export_knowledge_package(
            &db,
            dir.path(),
            KnowledgeExportRequest {
                dest_path: plain_path.to_string_lossy().into_owned(),
                scope: KnowledgeBackupScope::default(),
                passphrase: None,
            },
        )
        .await
        .unwrap();

        let mut payload: KnowledgePackagePayload =
            serde_json::from_slice(&fs::read(&plain_path).unwrap()).unwrap();
        payload.payload_sha256 = "deadbeef".to_string();
        let bad_hash = dir.path().join("bad_hash.codegkb");
        fs::write(&bad_hash, serde_json::to_vec(&payload).unwrap()).unwrap();
        assert!(preview_knowledge_package(
            &db,
            KnowledgePreviewRequest {
                package_path: bad_hash.to_string_lossy().into_owned(),
                passphrase: None,
            },
        )
        .await
        .is_err());

        payload.manifest.format_version = 999;
        let bad_ver = dir.path().join("bad_ver.codegkb");
        fs::write(&bad_ver, serde_json::to_vec(&payload).unwrap()).unwrap();
        assert!(preview_knowledge_package(
            &db,
            KnowledgePreviewRequest {
                package_path: bad_ver.to_string_lossy().into_owned(),
                passphrase: None,
            },
        )
        .await
        .is_err());

        // Rollback on injected error leaves target DB unchanged.
        let dst_dir = tempfile::tempdir().unwrap();
        let dst_db = setup_db().await;
        assert!(import_knowledge_package_inner(
            &dst_db,
            dst_dir.path(),
            KnowledgeImportRequest {
                package_path: plain_path.to_string_lossy().into_owned(),
                passphrase: None,
                rebind_folders: HashMap::new(),
                rebind_bots: HashMap::new(),
                confirm_verified_evidence: false,
            },
            true,
        )
        .await
        .is_err());
        assert_eq!(agent_experience::Entity::find().all(&dst_db).await.unwrap().len(), 0);
    }

    #[test]
    fn secret_scanner_redacts_common_patterns() {
        let input = "key=sk-1234567890abcdef1234 gh=ghp_1234567890abcdef1234 aws=AKIA1234567890ABCDEF api_key=supersecretvalue123";
        let (redacted, warnings) = scan_and_redact_secrets(input, "test");
        assert!(!redacted.contains("sk-1234567890abcdef1234"));
        assert!(!redacted.contains("ghp_1234567890abcdef1234"));
        assert!(!redacted.contains("AKIA1234567890ABCDEF"));
        assert!(!redacted.contains("supersecretvalue123"));
        assert!(warnings.len() >= 4);
    }

    #[test]
    fn path_traversal_rejected() {
        assert!(!is_safe_rel_path("../etc/passwd"));
        assert!(!is_safe_rel_path("/etc/passwd"));
        assert!(!is_safe_rel_path("memory/../../secret.md"));
        assert!(is_safe_rel_path("SOUL.md"));
        assert!(is_safe_rel_path("memory/note.md"));
    }
}
