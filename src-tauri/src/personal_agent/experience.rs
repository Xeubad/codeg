//! 4-Layer Agent Memory (L1–L4), Member Experience Lifecycle, Deterministic
//! Recall, Strict Context Budget & 0/100/1000 Overhead Guardrails.
//!
//! Hard invariants:
//! - **0 model calls** for candidate extraction, dedup, conflict detection,
//!   recall filtering, ranking, and budgeting. Auto-reflection is OFF by default.
//! - Same-name projects are isolated strictly by numeric `folder_id`.
//! - `private_marked == true` experiences can NEVER enable `cross_project_allowed`
//!   and can NEVER be recalled outside their own project/owner.
//! - Only `confirmed`, non-superseded, non-revoked experiences are recallable.
//! - `revoked` and `deleted` entries are immediately excluded and never
//!   resurrected; `delete` clears `body` and retains only a minimal tombstone.
//! - Strict context budget:
//!   - If `target_window == 0` or `!window_reliable` => `optional_budget = 0` (0 items).
//!   - `remaining = target_window.saturating_sub(occupied + required_input + uncounted_attachments + work_reserve)`
//!   - `optional_budget = min(512, target_window * 2 / 100, remaining)`
//!   - Hard item cap: `MAX_AUTO_RECALL_ITEMS = 3`.
//!   - Required inputs are NEVER dropped to make room for optional memory.
//! - Recalled experiences are rendered strictly as non-authoritative data:
//!   `<recalled-experience-data advisory="true">...</recalled-experience-data>`.

use std::collections::{BTreeSet, HashMap, HashSet};

use chrono::{DateTime, Utc};
use sea_orm::{
    ActiveModelTrait,
    ActiveValue::{NotSet, Set},
    ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, QueryOrder,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::app_error::AppCommandError;
use crate::db::entities::agent_experience::{self, ExperienceLayer, ExperienceStatus};
use crate::db::entities::agent_experience_recall_log;
use crate::db::error::DbError;
use crate::personal_agent::clock;

/// Maximum number of experiences auto-recalled into a single task prompt.
pub const MAX_AUTO_RECALL_ITEMS: usize = 3;
/// Hard absolute token cap for auto-recalled experience data (including XML framing).
pub const MAX_AUTO_RECALL_TOKENS: usize = 512;
/// Hard percentage cap relative to `target_window`.
pub const MAX_WINDOW_PERCENT: usize = 2;
/// Background auto-reflection is strictly OFF by default (0 extra model calls).
pub const AUTO_REFLECTION_DEFAULT_ENABLED: bool = false;

fn now_utc() -> DateTime<Utc> {
    clock::now()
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

/// Provenance & verification evidence backing an experience candidate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct EvidenceRef {
    #[serde(default)]
    pub task_id: Option<i32>,
    #[serde(default)]
    pub round: Option<i32>,
    #[serde(default)]
    pub base_commit: Option<String>,
    #[serde(default)]
    pub relative_paths: Vec<String>,
    #[serde(default)]
    pub verification_summary: Option<String>,
    #[serde(default)]
    pub result_digest: Option<String>,
    #[serde(default)]
    pub checksum: Option<String>,
}

/// Deterministic conflict detected against an existing active experience in the same scope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExperienceConflict {
    pub existing_id: i32,
    pub existing_uid: String,
    pub existing_version: i32,
    pub existing_title: String,
    pub existing_status: ExperienceStatus,
    pub reason: String,
}

/// Read-only view of an experience row exposed to UI / API callers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExperienceView {
    pub id: i32,
    pub experience_uid: String,
    pub version: i32,
    pub layer: ExperienceLayer,
    pub folder_id: Option<i32>,
    pub member_id: Option<i32>,
    pub bot_id: Option<i32>,
    pub module_scope: String,
    pub task_type: String,
    pub keywords: Vec<String>,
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
    pub conflicts: Vec<ExperienceConflict>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub revoked_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ListExperienceRequest {
    #[serde(default)]
    pub layer: Option<ExperienceLayer>,
    #[serde(default)]
    pub status: Option<ExperienceStatus>,
    #[serde(default)]
    pub folder_id: Option<i32>,
    #[serde(default)]
    pub member_id: Option<i32>,
    #[serde(default)]
    pub bot_id: Option<i32>,
    #[serde(default)]
    pub include_superseded: bool,
    #[serde(default)]
    pub include_deleted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateCandidateRequest {
    pub layer: ExperienceLayer,
    #[serde(default)]
    pub folder_id: Option<i32>,
    #[serde(default)]
    pub member_id: Option<i32>,
    #[serde(default)]
    pub bot_id: Option<i32>,
    #[serde(default)]
    pub module_scope: String,
    #[serde(default)]
    pub task_type: String,
    #[serde(default)]
    pub keywords: Vec<String>,
    pub title: String,
    pub body: String,
    #[serde(default)]
    pub applicability: String,
    #[serde(default)]
    pub source_task_id: Option<i32>,
    #[serde(default)]
    pub source_round: Option<i32>,
    #[serde(default)]
    pub evidence_ref: Option<EvidenceRef>,
    #[serde(default)]
    pub cross_project_allowed: bool,
    #[serde(default)]
    pub private_marked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateCandidateResult {
    pub experience: ExperienceView,
    pub deduplicated: bool,
    pub conflicts: Vec<ExperienceConflict>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ConfirmCandidateRequest {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub applicability: Option<String>,
    #[serde(default)]
    pub layer: Option<ExperienceLayer>,
    #[serde(default)]
    pub module_scope: Option<String>,
    #[serde(default)]
    pub task_type: Option<String>,
    #[serde(default)]
    pub keywords: Option<Vec<String>>,
    #[serde(default)]
    pub cross_project_allowed: Option<bool>,
    #[serde(default)]
    pub private_marked: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EditExperienceRequest {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub applicability: Option<String>,
    #[serde(default)]
    pub layer: Option<ExperienceLayer>,
    #[serde(default)]
    pub module_scope: Option<String>,
    #[serde(default)]
    pub task_type: Option<String>,
    #[serde(default)]
    pub keywords: Option<Vec<String>>,
    #[serde(default)]
    pub cross_project_allowed: Option<bool>,
    #[serde(default)]
    pub private_marked: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RecallRequest {
    #[serde(default)]
    pub dispatch_id: Option<i32>,
    #[serde(default)]
    pub conversation_id: Option<i32>,
    #[serde(default)]
    pub folder_id: Option<i32>,
    #[serde(default)]
    pub member_id: Option<i32>,
    #[serde(default)]
    pub bot_id: Option<i32>,
    #[serde(default)]
    pub module_scope: String,
    #[serde(default)]
    pub task_type: String,
    #[serde(default)]
    pub relative_paths: Vec<String>,
    #[serde(default)]
    pub query_text: String,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default)]
    pub allow_cross_project_reuse: bool,
    #[serde(default)]
    pub target_window: usize,
    #[serde(default)]
    pub window_reliable: bool,
    #[serde(default)]
    pub occupied_tokens: usize,
    #[serde(default)]
    pub required_input_tokens: usize,
    #[serde(default)]
    pub uncounted_attachment_tokens: usize,
    #[serde(default)]
    pub work_reserve_tokens: usize,
    #[serde(default)]
    pub record_recall: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecalledExperienceItem {
    pub id: i32,
    pub experience_uid: String,
    pub version: i32,
    pub layer: ExperienceLayer,
    pub folder_id: Option<i32>,
    pub member_id: Option<i32>,
    pub title: String,
    pub body: String,
    pub applicability: String,
    pub score: u32,
    pub tokens_estimated: usize,
    pub cross_project_reused: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecallBudgetBreakdown {
    pub target_window: usize,
    pub window_reliable: bool,
    pub occupied_tokens: usize,
    pub required_input_tokens: usize,
    pub uncounted_attachment_tokens: usize,
    pub work_reserve_tokens: usize,
    pub remaining_tokens: usize,
    pub window_percent_cap: usize,
    pub hard_token_cap: usize,
    pub optional_budget: usize,
    pub used_tokens: usize,
    pub max_items: usize,
    pub skipped_for_budget: usize,
    pub skipped_for_dedup: usize,
    pub skipped_for_scope: usize,
    pub skipped_for_relevance: usize,
    pub required_input_preserved: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecallResult {
    pub items: Vec<RecalledExperienceItem>,
    pub prompt_block: String,
    pub budget: RecallBudgetBreakdown,
    /// Always 0: deterministic recall never invokes an external model.
    pub model_calls: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskRecalledExperienceView {
    pub recall_log_id: i32,
    pub dispatch_id: i32,
    pub conversation_id: Option<i32>,
    pub experience_uid: String,
    pub version: i32,
    pub tokens_estimated: i64,
    pub recalled_at: DateTime<Utc>,
    pub experience: Option<ExperienceView>,
}

// ── Deterministic Normalization, Digest & Conflict Helpers ──────────────────

fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn normalize_lower(s: &str) -> String {
    normalize_ws(s).to_lowercase()
}

fn clean_keywords(raw: &[String]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for item in raw {
        let trimmed = normalize_ws(item);
        if trimmed.is_empty() {
            continue;
        }
        let key = trimmed.to_lowercase();
        if seen.insert(key) {
            out.push(trimmed);
        }
    }
    out
}

fn parse_keywords_json(raw: &str) -> Vec<String> {
    serde_json::from_str::<Vec<String>>(raw).unwrap_or_default()
}

fn parse_evidence_ref_json(raw: Option<&str>) -> Option<EvidenceRef> {
    raw.and_then(|s| serde_json::from_str::<EvidenceRef>(s).ok())
}

fn compute_sha256_hex(input: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    let digest = hasher.finalize();
    let mut out = String::with_capacity(digest.len() * 2);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn layer_wire(layer: ExperienceLayer) -> &'static str {
    match layer {
        ExperienceLayer::L1Global => "l1_global",
        ExperienceLayer::L2Project => "l2_project",
        ExperienceLayer::L3Member => "l3_member",
        ExperienceLayer::L4Task => "l4_task",
    }
}

#[expect(clippy::too_many_arguments, reason = "Keep the persisted deduplication fields explicit")]
fn dedup_digest(
    layer: ExperienceLayer,
    folder_id: Option<i32>,
    member_id: Option<i32>,
    bot_id: Option<i32>,
    module_scope: &str,
    task_type: &str,
    title: &str,
    body: &str,
    applicability: &str,
) -> String {
    let canonical = format!(
        "{}|{}|{}|{}|{}|{}|{}|{}|{}",
        layer_wire(layer),
        folder_id.map(|v| v.to_string()).unwrap_or_default(),
        member_id.map(|v| v.to_string()).unwrap_or_default(),
        bot_id.map(|v| v.to_string()).unwrap_or_default(),
        normalize_lower(module_scope),
        normalize_lower(task_type),
        normalize_lower(title),
        normalize_lower(body),
        normalize_lower(applicability),
    );
    compute_sha256_hex(&canonical)
}

fn dedup_digest_for_row(row: &agent_experience::Model) -> String {
    dedup_digest(
        row.layer,
        row.folder_id,
        row.member_id,
        row.bot_id,
        &row.module_scope,
        &row.task_type,
        &row.title,
        &row.body,
        &row.applicability,
    )
}

fn finalize_evidence_ref(
    raw: Option<EvidenceRef>,
    source_task_id: Option<i32>,
    source_round: Option<i32>,
    title: &str,
    body: &str,
) -> Option<EvidenceRef> {
    let mut ev = match raw {
        Some(ev) => ev,
        None if source_task_id.is_some() || source_round.is_some() => EvidenceRef::default(),
        None => return None,
    };

    if ev.task_id.is_none() {
        ev.task_id = source_task_id;
    }
    if ev.round.is_none() {
        ev.round = source_round;
    }
    ev.base_commit = ev
        .base_commit
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    ev.verification_summary = ev
        .verification_summary
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    ev.result_digest = ev
        .result_digest
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    ev.relative_paths = clean_keywords(&ev.relative_paths);

    let needs_checksum = ev
        .checksum
        .as_deref()
        .map(|s| s.trim().is_empty())
        .unwrap_or(true);
    if needs_checksum {
        let payload = format!(
            "{:?}|{:?}|{:?}|{}|{:?}|{:?}|{}|{}",
            ev.task_id,
            ev.round,
            ev.base_commit,
            ev.relative_paths.join(","),
            ev.verification_summary,
            ev.result_digest,
            normalize_ws(title),
            normalize_ws(body),
        );
        ev.checksum = Some(compute_sha256_hex(&payload));
    } else {
        ev.checksum = ev.checksum.map(|s| s.trim().to_string());
    }

    Some(ev)
}

fn validate_privacy_and_cross_project(
    private_marked: bool,
    cross_project_allowed: bool,
) -> Result<(), AppCommandError> {
    if private_marked && cross_project_allowed {
        return Err(AppCommandError::invalid_input(
            "private_marked_cannot_allow_cross_project: private experiences cannot enable cross-project reuse",
        ));
    }
    Ok(())
}

fn validate_non_empty_content(title: &str, body: &str) -> Result<(String, String), AppCommandError> {
    let title = title.trim().to_string();
    let body = body.trim().to_string();
    if title.is_empty() {
        return Err(AppCommandError::invalid_input(
            "experience_title_required: title cannot be empty",
        ));
    }
    if body.is_empty() {
        return Err(AppCommandError::invalid_input(
            "experience_body_required: body cannot be empty",
        ));
    }
    Ok((title, body))
}

fn same_scope(
    layer: ExperienceLayer,
    folder_id: Option<i32>,
    member_id: Option<i32>,
    bot_id: Option<i32>,
    other: &agent_experience::Model,
) -> bool {
    other.layer == layer
        && other.folder_id == folder_id
        && other.member_id == member_id
        && other.bot_id == bot_id
}

fn is_stopword(tok: &str) -> bool {
    matches!(
        tok,
        "the"
            | "and"
            | "for"
            | "with"
            | "from"
            | "that"
            | "this"
            | "when"
            | "into"
            | "only"
            | "should"
            | "must"
            | "never"
            | "always"
            | "avoid"
            | "use"
            | "using"
            | "not"
            | "all"
            | "any"
            | "are"
            | "was"
            | "were"
            | "will"
            | "can"
            | "has"
            | "have"
            | "its"
            | "our"
            | "your"
            | "per"
            | "src"
            | "lib"
            | "app"
            | "pkg"
            | "dist"
            | "out"
            | "build"
            | "main"
            | "mod"
            | "index"
            | "test"
            | "tests"
            | "rs"
            | "ts"
            | "tsx"
            | "js"
            | "jsx"
            | "py"
            | "go"
            | "json"
            | "md"
            | "toml"
            | "yaml"
            | "yml"
    )
}

fn extract_tokens(text: &str) -> HashSet<String> {
    let mut tokens = HashSet::new();
    let mut current = String::new();

    let flush = |cur: &mut String, out: &mut HashSet<String>| {
        if cur.is_empty() {
            return;
        }
        let lower = cur.to_lowercase();
        let has_non_ascii = !lower.is_ascii();
        if (has_non_ascii && lower.chars().count() >= 2)
            || (!has_non_ascii && lower.len() >= 3 && !is_stopword(&lower))
        {
            out.insert(lower);
        }
        cur.clear();
    };

    for ch in text.chars() {
        if ch.is_alphanumeric() || ch == '_' || ch == '-' {
            current.push(ch);
        } else {
            flush(&mut current, &mut tokens);
        }
    }
    flush(&mut current, &mut tokens);

    // Also include 2-character CJK bigrams for Chinese/Japanese/Korean deterministic matching.
    let cjk_chars: Vec<char> = text
        .chars()
        .filter(|c| {
            ('\u{4E00}'..='\u{9FFF}').contains(c)
                || ('\u{3400}'..='\u{4DBF}').contains(c)
                || ('\u{3040}'..='\u{30FF}').contains(c)
                || ('\u{AC00}'..='\u{D7AF}').contains(c)
        })
        .collect();
    for pair in cjk_chars.windows(2) {
        let mut s = String::with_capacity(6);
        s.push(pair[0]);
        s.push(pair[1]);
        tokens.insert(s);
    }

    tokens
}

fn has_prohibitive_polarity(text: &str) -> bool {
    let lower = text.to_lowercase();
    const NEG_MARKERS: &[&str] = &[
        "never ",
        "do not ",
        "don't ",
        "avoid ",
        "forbid",
        "prohibit",
        "must not",
        "should not",
        "disable ",
        "禁止",
        "不要",
        "严禁",
        "避免",
        "切勿",
    ];
    NEG_MARKERS.iter().any(|m| lower.contains(m))
}

fn has_affirmative_polarity(text: &str) -> bool {
    let lower = text.to_lowercase();
    const POS_MARKERS: &[&str] = &[
        "always ",
        "must ",
        "prefer ",
        "enable ",
        "require",
        "use ",
        "始终",
        "必须",
        "优先",
        "启用",
        "使用",
    ];
    POS_MARKERS.iter().any(|m| lower.contains(m))
}

#[expect(clippy::too_many_arguments, reason = "Compare borrowed fields from both create and update requests")]
fn detect_conflicts_against(
    self_uid: Option<&str>,
    layer: ExperienceLayer,
    folder_id: Option<i32>,
    member_id: Option<i32>,
    bot_id: Option<i32>,
    module_scope: &str,
    task_type: &str,
    keywords: &[String],
    title: &str,
    body: &str,
    existing_active: &[agent_experience::Model],
) -> Vec<ExperienceConflict> {
    let norm_title = normalize_lower(title);
    let norm_body = normalize_lower(body);
    let norm_mod = normalize_lower(module_scope);
    let norm_task = normalize_lower(task_type);
    let cand_neg = has_prohibitive_polarity(&format!("{title} {body}"));
    let cand_pos = has_affirmative_polarity(&format!("{title} {body}"));

    let mut cand_terms = extract_tokens(title);
    for kw in keywords {
        cand_terms.extend(extract_tokens(kw));
    }

    let mut conflicts = Vec::new();
    for row in existing_active {
        if row.superseded_by_version.is_some() || row.revoked_at.is_some() {
            continue;
        }
        if !matches!(
            row.status,
            ExperienceStatus::Confirmed | ExperienceStatus::NeedsReview
        ) {
            continue;
        }
        if self_uid.is_some_and(|u| u == row.experience_uid) {
            continue;
        }
        if !same_scope(layer, folder_id, member_id, bot_id, row) {
            continue;
        }

        let row_title = normalize_lower(&row.title);
        let row_body = normalize_lower(&row.body);
        if row_body == norm_body && row_title == norm_title {
            continue;
        }

        if row_title == norm_title && row_body != norm_body {
            conflicts.push(ExperienceConflict {
                existing_id: row.id,
                existing_uid: row.experience_uid.clone(),
                existing_version: row.version,
                existing_title: row.title.clone(),
                existing_status: row.status,
                reason: "same_title_different_guidance".into(),
            });
            continue;
        }

        let row_mod = normalize_lower(&row.module_scope);
        let row_task = normalize_lower(&row.task_type);
        let same_mod = !norm_mod.is_empty() && norm_mod == row_mod;
        let same_task = !norm_task.is_empty() && norm_task == row_task;

        let row_kws = parse_keywords_json(&row.keywords_json);
        let mut row_terms = extract_tokens(&row.title);
        for kw in &row_kws {
            row_terms.extend(extract_tokens(kw));
        }
        let shared_terms = cand_terms.intersection(&row_terms).count();

        let row_combined = format!("{} {}", row.title, row.body);
        let row_neg = has_prohibitive_polarity(&row_combined);
        let row_pos = has_affirmative_polarity(&row_combined);
        let opposite_polarity = (cand_neg && row_pos && !row_neg)
            || (row_neg && cand_pos && !cand_neg);

        if opposite_polarity && (same_mod || same_task || shared_terms >= 2) {
            conflicts.push(ExperienceConflict {
                existing_id: row.id,
                existing_uid: row.experience_uid.clone(),
                existing_version: row.version,
                existing_title: row.title.clone(),
                existing_status: row.status,
                reason: "contradictory_guidance_in_scope".into(),
            });
        } else if same_mod && same_task && shared_terms >= 1 && row_body != norm_body {
            conflicts.push(ExperienceConflict {
                existing_id: row.id,
                existing_uid: row.experience_uid.clone(),
                existing_version: row.version,
                existing_title: row.title.clone(),
                existing_status: row.status,
                reason: "overlapping_scope_different_guidance".into(),
            });
        }
    }

    conflicts
}

fn to_experience_view(
    row: agent_experience::Model,
    conflicts: Vec<ExperienceConflict>,
) -> ExperienceView {
    let keywords = parse_keywords_json(&row.keywords_json);
    let evidence_ref = parse_evidence_ref_json(row.evidence_ref_json.as_deref());
    ExperienceView {
        id: row.id,
        experience_uid: row.experience_uid,
        version: row.version,
        layer: row.layer,
        folder_id: row.folder_id,
        member_id: row.member_id,
        bot_id: row.bot_id,
        module_scope: row.module_scope,
        task_type: row.task_type,
        keywords,
        title: row.title,
        body: row.body,
        applicability: row.applicability,
        status: row.status,
        source_task_id: row.source_task_id,
        source_round: row.source_round,
        evidence_ref,
        cross_project_allowed: row.cross_project_allowed,
        private_marked: row.private_marked,
        superseded_by_version: row.superseded_by_version,
        conflicts,
        created_at: row.created_at,
        updated_at: row.updated_at,
        revoked_at: row.revoked_at,
    }
}

// ── CRUD & Lifecycle Operations ─────────────────────────────────────────────

/// List experiences filtered by optional layer, status, folder_id, member_id, bot_id.
/// Candidate and needs_review rows include live deterministic conflict checks
/// against active confirmed experiences in the same scope.
pub async fn list_experiences(
    conn: &DatabaseConnection,
    req: ListExperienceRequest,
) -> Result<Vec<ExperienceView>, AppCommandError> {
    let mut query = agent_experience::Entity::find();
    if let Some(layer) = req.layer {
        query = query.filter(agent_experience::Column::Layer.eq(layer));
    }
    if let Some(status) = req.status {
        query = query.filter(agent_experience::Column::Status.eq(status));
    } else if !req.include_deleted {
        query = query.filter(agent_experience::Column::Status.ne(ExperienceStatus::Deleted));
    }
    if let Some(folder_id) = req.folder_id {
        query = query.filter(agent_experience::Column::FolderId.eq(folder_id));
    }
    if let Some(member_id) = req.member_id {
        query = query.filter(agent_experience::Column::MemberId.eq(member_id));
    }
    if let Some(bot_id) = req.bot_id {
        query = query.filter(agent_experience::Column::BotId.eq(bot_id));
    }
    if !req.include_superseded {
        query = query.filter(agent_experience::Column::SupersededByVersion.is_null());
    }

    let rows = query
        .order_by_desc(agent_experience::Column::UpdatedAt)
        .order_by_desc(agent_experience::Column::Id)
        .all(conn)
        .await
        .db()?;

    let has_reviewable = rows.iter().any(|r| {
        matches!(
            r.status,
            ExperienceStatus::Candidate | ExperienceStatus::NeedsReview
        )
    });

    let active_confirmed = if has_reviewable {
        agent_experience::Entity::find()
            .filter(agent_experience::Column::Status.is_in([
                ExperienceStatus::Confirmed,
                ExperienceStatus::NeedsReview,
            ]))
            .filter(agent_experience::Column::SupersededByVersion.is_null())
            .filter(agent_experience::Column::RevokedAt.is_null())
            .all(conn)
            .await
            .db()?
    } else {
        Vec::new()
    };

    let views = rows
        .into_iter()
        .map(|row| {
            let conflicts = if matches!(
                row.status,
                ExperienceStatus::Candidate | ExperienceStatus::NeedsReview
            ) {
                let kws = parse_keywords_json(&row.keywords_json);
                detect_conflicts_against(
                    Some(&row.experience_uid),
                    row.layer,
                    row.folder_id,
                    row.member_id,
                    row.bot_id,
                    &row.module_scope,
                    &row.task_type,
                    &kws,
                    &row.title,
                    &row.body,
                    &active_confirmed,
                )
            } else {
                Vec::new()
            };
            to_experience_view(row, conflicts)
        })
        .collect();

    Ok(views)
}

/// Create a `candidate` experience from accepted task evidence or manual user
/// "remember this" action. Performs deterministic dedup & conflict detection
/// with 0 model calls.
pub async fn create_candidate(
    conn: &DatabaseConnection,
    req: CreateCandidateRequest,
) -> Result<CreateCandidateResult, AppCommandError> {
    let (title, body) = validate_non_empty_content(&req.title, &req.body)?;
    validate_privacy_and_cross_project(req.private_marked, req.cross_project_allowed)?;

    let module_scope = req.module_scope.trim().to_string();
    let task_type = req.task_type.trim().to_string();
    let applicability = req.applicability.trim().to_string();
    let keywords = clean_keywords(&req.keywords);

    let incoming_digest = dedup_digest(
        req.layer,
        req.folder_id,
        req.member_id,
        req.bot_id,
        &module_scope,
        &task_type,
        &title,
        &body,
        &applicability,
    );

    // Load non-superseded, non-revoked entries in the same layer to run dedup + conflict check.
    let mut scope_query = agent_experience::Entity::find()
        .filter(agent_experience::Column::Layer.eq(req.layer))
        .filter(agent_experience::Column::SupersededByVersion.is_null())
        .filter(agent_experience::Column::RevokedAt.is_null())
        .filter(agent_experience::Column::Status.is_in([
            ExperienceStatus::Candidate,
            ExperienceStatus::Confirmed,
            ExperienceStatus::NeedsReview,
        ]));
    scope_query = match req.folder_id {
        Some(fid) => scope_query.filter(agent_experience::Column::FolderId.eq(fid)),
        None => scope_query.filter(agent_experience::Column::FolderId.is_null()),
    };
    scope_query = match req.member_id {
        Some(mid) => scope_query.filter(agent_experience::Column::MemberId.eq(mid)),
        None => scope_query.filter(agent_experience::Column::MemberId.is_null()),
    };
    scope_query = match req.bot_id {
        Some(bid) => scope_query.filter(agent_experience::Column::BotId.eq(bid)),
        None => scope_query.filter(agent_experience::Column::BotId.is_null()),
    };

    let existing_same_scope = scope_query
        .order_by_asc(agent_experience::Column::Id)
        .all(conn)
        .await
        .db()?;

    // Exact dedup check: return existing active/candidate row instead of duplicating.
    if let Some(dup) = existing_same_scope
        .iter()
        .find(|row| dedup_digest_for_row(row) == incoming_digest)
        .cloned()
    {
        let dup_kws = parse_keywords_json(&dup.keywords_json);
        let conflicts = detect_conflicts_against(
            Some(&dup.experience_uid),
            dup.layer,
            dup.folder_id,
            dup.member_id,
            dup.bot_id,
            &dup.module_scope,
            &dup.task_type,
            &dup_kws,
            &dup.title,
            &dup.body,
            &existing_same_scope,
        );
        return Ok(CreateCandidateResult {
            experience: to_experience_view(dup, conflicts.clone()),
            deduplicated: true,
            conflicts,
        });
    }

    let conflicts = detect_conflicts_against(
        None,
        req.layer,
        req.folder_id,
        req.member_id,
        req.bot_id,
        &module_scope,
        &task_type,
        &keywords,
        &title,
        &body,
        &existing_same_scope,
    );

    let evidence_ref = finalize_evidence_ref(
        req.evidence_ref,
        req.source_task_id,
        req.source_round,
        &title,
        &body,
    );
    let evidence_ref_json = evidence_ref
        .as_ref()
        .map(serde_json::to_string)
        .transpose()
        .map_err(|e| AppCommandError::invalid_input(format!("invalid evidence_ref: {e}")))?;
    let keywords_json = serde_json::to_string(&keywords)
        .map_err(|e| AppCommandError::invalid_input(format!("invalid keywords: {e}")))?;

    let now = now_utc();
    let uid = format!("exp_{}", Uuid::new_v4().simple());

    let inserted = agent_experience::ActiveModel {
        id: NotSet,
        experience_uid: Set(uid),
        version: Set(1),
        layer: Set(req.layer),
        folder_id: Set(req.folder_id),
        member_id: Set(req.member_id),
        bot_id: Set(req.bot_id),
        module_scope: Set(module_scope),
        task_type: Set(task_type),
        keywords_json: Set(keywords_json),
        title: Set(title),
        body: Set(body),
        applicability: Set(applicability),
        status: Set(ExperienceStatus::Candidate),
        source_task_id: Set(req.source_task_id),
        source_round: Set(req.source_round),
        evidence_ref_json: Set(evidence_ref_json),
        cross_project_allowed: Set(req.cross_project_allowed),
        private_marked: Set(req.private_marked),
        superseded_by_version: Set(None),
        created_at: Set(now),
        updated_at: Set(now),
        revoked_at: Set(None),
    }
    .insert(conn)
    .await
    .db()?;

    Ok(CreateCandidateResult {
        experience: to_experience_view(inserted, conflicts.clone()),
        deduplicated: false,
        conflicts,
    })
}

/// Confirm a candidate experience (optionally applying user edits).
/// Strictly refuses `cross_project_allowed = true` when `private_marked == true`.
pub async fn confirm_candidate(
    conn: &DatabaseConnection,
    id: i32,
    req: ConfirmCandidateRequest,
) -> Result<ExperienceView, AppCommandError> {
    let row = agent_experience::Entity::find_by_id(id)
        .one(conn)
        .await
        .db()?
        .ok_or_else(|| AppCommandError::not_found(format!("experience #{id} not found")))?;

    if matches!(
        row.status,
        ExperienceStatus::Revoked | ExperienceStatus::Deleted
    ) || row.revoked_at.is_some()
    {
        return Err(AppCommandError::invalid_input(
            "cannot_confirm_revoked_or_deleted: revoked or deleted experiences cannot be resurrected",
        ));
    }
    if row.superseded_by_version.is_some() {
        return Err(AppCommandError::invalid_input(
            "cannot_confirm_superseded_version: cannot confirm a superseded version",
        ));
    }

    let next_private = req.private_marked.unwrap_or(row.private_marked);
    let next_cross = req
        .cross_project_allowed
        .unwrap_or(row.cross_project_allowed);
    validate_privacy_and_cross_project(next_private, next_cross)?;

    let raw_title = req.title.unwrap_or_else(|| row.title.clone());
    let raw_body = req.body.unwrap_or_else(|| row.body.clone());
    let (title, body) = validate_non_empty_content(&raw_title, &raw_body)?;
    let applicability = req
        .applicability
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|| row.applicability.clone());
    let layer = req.layer.unwrap_or(row.layer);
    let module_scope = req
        .module_scope
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|| row.module_scope.clone());
    let task_type = req
        .task_type
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|| row.task_type.clone());
    let keywords_json = match req.keywords {
        Some(kws) => serde_json::to_string(&clean_keywords(&kws))
            .map_err(|e| AppCommandError::invalid_input(format!("invalid keywords: {e}")))?,
        None => row.keywords_json.clone(),
    };

    let now = now_utc();
    let mut am: agent_experience::ActiveModel = row.into();
    am.title = Set(title);
    am.body = Set(body);
    am.applicability = Set(applicability);
    am.layer = Set(layer);
    am.module_scope = Set(module_scope);
    am.task_type = Set(task_type);
    am.keywords_json = Set(keywords_json);
    am.cross_project_allowed = Set(next_cross);
    am.private_marked = Set(next_private);
    am.status = Set(ExperienceStatus::Confirmed);
    am.updated_at = Set(now);

    let updated = am.update(conn).await.db()?;
    Ok(to_experience_view(updated, Vec::new()))
}

/// Reject a candidate experience, turning it into a deleted tombstone with empty body.
pub async fn reject_candidate(
    conn: &DatabaseConnection,
    id: i32,
) -> Result<ExperienceView, AppCommandError> {
    let row = agent_experience::Entity::find_by_id(id)
        .one(conn)
        .await
        .db()?
        .ok_or_else(|| AppCommandError::not_found(format!("experience #{id} not found")))?;

    if !matches!(
        row.status,
        ExperienceStatus::Candidate | ExperienceStatus::NeedsReview
    ) {
        return Err(AppCommandError::invalid_input(
            "only_candidate_can_be_rejected: use revoke or delete for confirmed experiences",
        ));
    }

    let now = now_utc();
    let mut am: agent_experience::ActiveModel = row.into();
    am.status = Set(ExperienceStatus::Deleted);
    am.body = Set(String::new());
    am.applicability = Set(String::new());
    am.keywords_json = Set("[]".into());
    am.evidence_ref_json = Set(None);
    am.cross_project_allowed = Set(false);
    am.revoked_at = Set(Some(now));
    am.updated_at = Set(now);

    let updated = am.update(conn).await.db()?;
    Ok(to_experience_view(updated, Vec::new()))
}

/// Edit an active experience by creating `version + 1` (`confirmed`) and setting
/// `superseded_by_version = Some(v + 1)` on the previous version.
pub async fn edit_experience(
    conn: &DatabaseConnection,
    experience_uid: &str,
    req: EditExperienceRequest,
) -> Result<ExperienceView, AppCommandError> {
    let uid = experience_uid.trim();
    if uid.is_empty() {
        return Err(AppCommandError::invalid_input(
            "experience_uid_required: experience_uid cannot be empty",
        ));
    }

    let versions = agent_experience::Entity::find()
        .filter(agent_experience::Column::ExperienceUid.eq(uid))
        .order_by_desc(agent_experience::Column::Version)
        .all(conn)
        .await
        .db()?;

    let current = versions
        .iter()
        .find(|r| r.superseded_by_version.is_none())
        .or_else(|| versions.first())
        .cloned()
        .ok_or_else(|| AppCommandError::not_found(format!("experience '{uid}' not found")))?;

    if matches!(
        current.status,
        ExperienceStatus::Revoked | ExperienceStatus::Deleted
    ) || current.revoked_at.is_some()
    {
        return Err(AppCommandError::invalid_input(
            "cannot_edit_revoked_or_deleted: revoked or deleted experiences cannot be edited or resurrected",
        ));
    }

    let next_private = req.private_marked.unwrap_or(current.private_marked);
    let next_cross = req
        .cross_project_allowed
        .unwrap_or(current.cross_project_allowed);
    validate_privacy_and_cross_project(next_private, next_cross)?;

    let raw_title = req.title.unwrap_or_else(|| current.title.clone());
    let raw_body = req.body.unwrap_or_else(|| current.body.clone());
    let (title, body) = validate_non_empty_content(&raw_title, &raw_body)?;
    let applicability = req
        .applicability
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|| current.applicability.clone());
    let layer = req.layer.unwrap_or(current.layer);
    let module_scope = req
        .module_scope
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|| current.module_scope.clone());
    let task_type = req
        .task_type
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|| current.task_type.clone());
    let keywords_json = match req.keywords {
        Some(kws) => serde_json::to_string(&clean_keywords(&kws))
            .map_err(|e| AppCommandError::invalid_input(format!("invalid keywords: {e}")))?,
        None => current.keywords_json.clone(),
    };

    let max_version = versions.iter().map(|v| v.version).max().unwrap_or(current.version);
    let new_version = max_version + 1;
    let now = now_utc();

    // Mark previous active version as superseded by `new_version`.
    let mut old_am: agent_experience::ActiveModel = current.clone().into();
    old_am.superseded_by_version = Set(Some(new_version));
    old_am.updated_at = Set(now);
    old_am.update(conn).await.db()?;

    // Insert new confirmed version.
    let inserted = agent_experience::ActiveModel {
        id: NotSet,
        experience_uid: Set(current.experience_uid),
        version: Set(new_version),
        layer: Set(layer),
        folder_id: Set(current.folder_id),
        member_id: Set(current.member_id),
        bot_id: Set(current.bot_id),
        module_scope: Set(module_scope),
        task_type: Set(task_type),
        keywords_json: Set(keywords_json),
        title: Set(title),
        body: Set(body),
        applicability: Set(applicability),
        status: Set(ExperienceStatus::Confirmed),
        source_task_id: Set(current.source_task_id),
        source_round: Set(current.source_round),
        evidence_ref_json: Set(current.evidence_ref_json),
        cross_project_allowed: Set(next_cross),
        private_marked: Set(next_private),
        superseded_by_version: Set(None),
        created_at: Set(now),
        updated_at: Set(now),
        revoked_at: Set(None),
    }
    .insert(conn)
    .await
    .db()?;

    Ok(to_experience_view(inserted, Vec::new()))
}

/// Revoke an experience across all its versions so it is immediately excluded
/// from recall and never resurrected.
pub async fn revoke_experience(
    conn: &DatabaseConnection,
    experience_uid: &str,
) -> Result<ExperienceView, AppCommandError> {
    let uid = experience_uid.trim();
    let versions = agent_experience::Entity::find()
        .filter(agent_experience::Column::ExperienceUid.eq(uid))
        .order_by_desc(agent_experience::Column::Version)
        .all(conn)
        .await
        .db()?;

    if versions.is_empty() {
        return Err(AppCommandError::not_found(format!(
            "experience '{uid}' not found"
        )));
    }

    let now = now_utc();
    let mut latest_updated: Option<agent_experience::Model> = None;

    for row in versions {
        if row.status == ExperienceStatus::Deleted {
            if latest_updated.is_none() {
                latest_updated = Some(row);
            }
            continue;
        }
        let mut am: agent_experience::ActiveModel = row.into();
        am.status = Set(ExperienceStatus::Revoked);
        am.revoked_at = Set(Some(now));
        am.updated_at = Set(now);
        let updated = am.update(conn).await.db()?;
        if latest_updated.is_none() {
            latest_updated = Some(updated);
        }
    }

    let latest = latest_updated.expect("versions is non-empty");
    Ok(to_experience_view(latest, Vec::new()))
}

/// Delete an experience across all its versions, clearing `body` and retaining
/// only a minimal tombstone so it is immediately excluded and never resurrected.
pub async fn delete_experience(
    conn: &DatabaseConnection,
    experience_uid: &str,
) -> Result<ExperienceView, AppCommandError> {
    let uid = experience_uid.trim();
    let versions = agent_experience::Entity::find()
        .filter(agent_experience::Column::ExperienceUid.eq(uid))
        .order_by_desc(agent_experience::Column::Version)
        .all(conn)
        .await
        .db()?;

    if versions.is_empty() {
        return Err(AppCommandError::not_found(format!(
            "experience '{uid}' not found"
        )));
    }

    let now = now_utc();
    let mut latest_updated: Option<agent_experience::Model> = None;

    for row in versions {
        let mut am: agent_experience::ActiveModel = row.into();
        am.status = Set(ExperienceStatus::Deleted);
        am.body = Set(String::new());
        am.applicability = Set(String::new());
        am.keywords_json = Set("[]".into());
        am.evidence_ref_json = Set(None);
        am.cross_project_allowed = Set(false);
        am.revoked_at = Set(Some(now));
        am.updated_at = Set(now);
        let updated = am.update(conn).await.db()?;
        if latest_updated.is_none() {
            latest_updated = Some(updated);
        }
    }

    let latest = latest_updated.expect("versions is non-empty");
    Ok(to_experience_view(latest, Vec::new()))
}

// ── Deterministic Recall & Strict Context Budget ────────────────────────────

/// Conservative deterministic token estimator (never underestimates CJK or framing).
pub fn estimate_tokens(text: &str) -> usize {
    if text.is_empty() {
        return 0;
    }
    let mut ascii_chars = 0usize;
    let mut non_ascii_chars = 0usize;
    for ch in text.chars() {
        if ch.is_ascii() {
            ascii_chars += 1;
        } else {
            non_ascii_chars += 1;
        }
    }
    ascii_chars.div_ceil(4) + non_ascii_chars
}

fn escape_xml_attr(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn escape_xml_text(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Render recalled experiences strictly as non-authoritative advisory data.
pub fn render_recall_prompt_block(items: &[RecalledExperienceItem]) -> String {
    if items.is_empty() {
        return String::new();
    }
    let mut out = String::from(
        "<recalled-experience-data advisory=\"true\">\n",
    );
    for item in items {
        out.push_str(&format!(
            "  <experience uid=\"{}\" version=\"{}\" layer=\"{}\">\n",
            escape_xml_attr(&item.experience_uid),
            item.version,
            layer_wire(item.layer),
        ));
        out.push_str(&format!(
            "    <title>{}</title>\n",
            escape_xml_text(&item.title)
        ));
        if !item.applicability.trim().is_empty() {
            out.push_str(&format!(
                "    <applicability>{}</applicability>\n",
                escape_xml_text(&item.applicability)
            ));
        }
        out.push_str(&format!(
            "    <guidance>{}</guidance>\n",
            escape_xml_text(&item.body)
        ));
        out.push_str("  </experience>\n");
    }
    out.push_str("</recalled-experience-data>");
    out
}

/// Returns `(eligible, cross_project_reused, specificity_rank)`.
fn evaluate_scope(row: &agent_experience::Model, req: &RecallRequest) -> (bool, bool, u8) {
    // Hard status/lifecycle guard (redundant with SQL filter for defense-in-depth).
    if row.status != ExperienceStatus::Confirmed
        || row.superseded_by_version.is_some()
        || row.revoked_at.is_some()
    {
        return (false, false, 0);
    }

    // Hard private guard: private_marked can NEVER leave its own project or owner.
    if row.private_marked {
        if let Some(row_fid) = row.folder_id {
            if req.folder_id != Some(row_fid) {
                return (false, false, 0);
            }
        }
        if let Some(row_mid) = row.member_id {
            if req.member_id != Some(row_mid) {
                return (false, false, 0);
            }
        }
        if let Some(row_bid) = row.bot_id {
            if req.bot_id != Some(row_bid) {
                return (false, false, 0);
            }
        }
    }

    match row.layer {
        ExperienceLayer::L3Member => {
            let same_project_and_member = req.folder_id.is_some()
                && row.folder_id == req.folder_id
                && req.member_id.is_some()
                && row.member_id == req.member_id;
            if same_project_and_member {
                return (true, false, 5);
            }
            // Explicit opt-in cross-project reuse for non-private L3 member experience.
            let same_owner = (req.member_id.is_some() && row.member_id == req.member_id)
                || (req.bot_id.is_some() && row.bot_id == req.bot_id);
            if req.allow_cross_project_reuse
                && row.cross_project_allowed
                && !row.private_marked
                && same_owner
            {
                return (true, true, 2);
            }
            (false, false, 0)
        }
        ExperienceLayer::L4Task => {
            if req.folder_id.is_some()
                && row.folder_id == req.folder_id
                && (row.member_id.is_none() || row.member_id == req.member_id)
            {
                (true, false, 4)
            } else {
                (false, false, 0)
            }
        }
        ExperienceLayer::L2Project => {
            if req.folder_id.is_some() && row.folder_id == req.folder_id {
                (true, false, 3)
            } else {
                (false, false, 0)
            }
        }
        ExperienceLayer::L1Global => {
            let bot_matches = req.bot_id.is_some() && row.bot_id == req.bot_id;
            let no_cross_project_leak = row.folder_id.is_none() || row.folder_id == req.folder_id;
            if bot_matches && no_cross_project_leak {
                (true, false, 1)
            } else {
                (false, false, 0)
            }
        }
    }
}

struct RequestSignals {
    module_scope_lower: String,
    module_tokens: HashSet<String>,
    task_type_lower: String,
    relative_paths_lower: Vec<String>,
    keyword_set: HashSet<String>,
    query_tokens: HashSet<String>,
}

impl RequestSignals {
    fn from_req(req: &RecallRequest) -> Self {
        let module_scope_lower = normalize_lower(&req.module_scope);
        let module_tokens = extract_tokens(&req.module_scope);
        let task_type_lower = normalize_lower(&req.task_type);
        let relative_paths_lower: Vec<String> = req
            .relative_paths
            .iter()
            .map(|p| p.trim().to_lowercase())
            .filter(|p| !p.is_empty())
            .collect();

        let mut keyword_set = HashSet::new();
        for kw in &req.keywords {
            let lower = normalize_lower(kw);
            if !lower.is_empty() {
                keyword_set.insert(lower);
            }
            keyword_set.extend(extract_tokens(kw));
        }

        let mut query_tokens = extract_tokens(&req.query_text);
        query_tokens.extend(module_tokens.iter().cloned());
        for p in &relative_paths_lower {
            query_tokens.extend(extract_tokens(p));
        }
        query_tokens.extend(keyword_set.iter().cloned());

        Self {
            module_scope_lower,
            module_tokens,
            task_type_lower,
            relative_paths_lower,
            keyword_set,
            query_tokens,
        }
    }
}

/// Deterministic relevance scorer (0 model calls). Returns 0 for unrelated tasks.
fn compute_relevance_score(row: &agent_experience::Model, signals: &RequestSignals) -> u32 {
    let mut score: u32 = 0;

    let row_mod = normalize_lower(&row.module_scope);
    if !row_mod.is_empty() {
        let exact_mod = !signals.module_scope_lower.is_empty()
            && (signals.module_scope_lower == row_mod
                || signals.module_scope_lower.starts_with(&format!("{row_mod}/"))
                || row_mod.starts_with(&format!("{}/", signals.module_scope_lower)));
        let path_under_mod = signals
            .relative_paths_lower
            .iter()
            .any(|p| p.contains(&row_mod));
        if exact_mod || path_under_mod {
            score += 40;
        } else {
            let row_mod_tokens = extract_tokens(&row_mod);
            let overlap = row_mod_tokens.intersection(&signals.module_tokens).count();
            if overlap > 0 {
                score += (overlap as u32 * 15).min(30);
            }
        }
    }

    let row_task = normalize_lower(&row.task_type);
    if !row_task.is_empty() && !signals.task_type_lower.is_empty() && row_task == signals.task_type_lower {
        score += 30;
    }

    let row_keywords = parse_keywords_json(&row.keywords_json);
    let mut kw_hits = 0u32;
    for kw in &row_keywords {
        let kw_lower = normalize_lower(kw);
        if kw_lower.is_empty() {
            continue;
        }
        let matched = signals.keyword_set.contains(&kw_lower)
            || signals.query_tokens.contains(&kw_lower)
            || (!signals.module_scope_lower.is_empty()
                && signals.module_scope_lower.contains(&kw_lower))
            || signals
                .relative_paths_lower
                .iter()
                .any(|p| p.contains(&kw_lower));
        if matched {
            kw_hits += 1;
        }
    }
    score += (kw_hits * 20).min(60);

    if let Some(ev) = parse_evidence_ref_json(row.evidence_ref_json.as_deref()) {
        let mut path_hits = 0u32;
        for ev_path in &ev.relative_paths {
            let ev_lower = ev_path.trim().to_lowercase();
            if ev_lower.is_empty() {
                continue;
            }
            if signals
                .relative_paths_lower
                .iter()
                .any(|p| p == &ev_lower || p.contains(&ev_lower) || ev_lower.contains(p))
            {
                path_hits += 1;
            }
        }
        score += (path_hits * 25).min(50);
    }

    // Secondary title + applicability token match (only meaningful non-stopword tokens).
    if !signals.query_tokens.is_empty() {
        let mut content_tokens = extract_tokens(&row.title);
        content_tokens.extend(extract_tokens(&row.applicability));
        let shared = content_tokens.intersection(&signals.query_tokens).count();
        if shared > 0 {
            score += (shared as u32 * 8).min(24);
        }
    }

    score
}

/// Deterministic recall with strict scope isolation, relevance filtering,
/// deduplication per `dispatch_id`, and strict context budget enforcement.
///
/// Always performs **0 model calls**.
pub async fn recall_for_task(
    conn: &DatabaseConnection,
    req: RecallRequest,
) -> Result<RecallResult, AppCommandError> {
    let required_total = req
        .occupied_tokens
        .saturating_add(req.required_input_tokens)
        .saturating_add(req.uncounted_attachment_tokens)
        .saturating_add(req.work_reserve_tokens);
    let remaining_tokens = req.target_window.saturating_sub(required_total);
    let window_percent_cap = if req.window_reliable && req.target_window > 0 {
        req.target_window.saturating_mul(MAX_WINDOW_PERCENT) / 100
    } else {
        0
    };
    let optional_budget = if !req.window_reliable || req.target_window == 0 {
        0
    } else {
        MAX_AUTO_RECALL_TOKENS
            .min(window_percent_cap)
            .min(remaining_tokens)
    };

    if optional_budget == 0 {
        return Ok(RecallResult {
            items: Vec::new(),
            prompt_block: String::new(),
            budget: RecallBudgetBreakdown {
                target_window: req.target_window,
                window_reliable: req.window_reliable,
                occupied_tokens: req.occupied_tokens,
                required_input_tokens: req.required_input_tokens,
                uncounted_attachment_tokens: req.uncounted_attachment_tokens,
                work_reserve_tokens: req.work_reserve_tokens,
                remaining_tokens,
                window_percent_cap,
                hard_token_cap: MAX_AUTO_RECALL_TOKENS,
                optional_budget: 0,
                used_tokens: 0,
                max_items: MAX_AUTO_RECALL_ITEMS,
                skipped_for_budget: 0,
                skipped_for_dedup: 0,
                skipped_for_scope: 0,
                skipped_for_relevance: 0,
                required_input_preserved: true,
            },
            model_calls: 0,
        });
    }

    // Load already-recalled `(experience_uid, version)` for this dispatch to prevent duplicate injection.
    let already_recalled: HashSet<(String, i32)> = if let Some(dispatch_id) = req.dispatch_id {
        agent_experience_recall_log::Entity::find()
            .filter(agent_experience_recall_log::Column::DispatchId.eq(dispatch_id))
            .all(conn)
            .await
            .db()?
            .into_iter()
            .map(|r| (r.experience_uid, r.version))
            .collect()
    } else {
        HashSet::new()
    };

    // Fetch only active confirmed, non-superseded, non-revoked rows.
    let rows = agent_experience::Entity::find()
        .filter(agent_experience::Column::Status.eq(ExperienceStatus::Confirmed))
        .filter(agent_experience::Column::SupersededByVersion.is_null())
        .filter(agent_experience::Column::RevokedAt.is_null())
        .all(conn)
        .await
        .db()?;

    let signals = RequestSignals::from_req(&req);

    let mut skipped_for_dedup = 0usize;
    let mut skipped_for_scope = 0usize;
    let mut skipped_for_relevance = 0usize;
    let mut skipped_for_budget = 0usize;

    struct ScoredCandidate {
        row: agent_experience::Model,
        score: u32,
        specificity: u8,
        cross_project_reused: bool,
    }

    let mut scored = Vec::new();
    for row in rows {
        if already_recalled.contains(&(row.experience_uid.clone(), row.version)) {
            skipped_for_dedup += 1;
            continue;
        }
        let (eligible, cross_reused, specificity) = evaluate_scope(&row, &req);
        if !eligible {
            skipped_for_scope += 1;
            continue;
        }
        let score = compute_relevance_score(&row, &signals);
        if score == 0 {
            skipped_for_relevance += 1;
            continue;
        }
        scored.push(ScoredCandidate {
            row,
            score,
            specificity,
            cross_project_reused: cross_reused,
        });
    }

    // Deterministic ranking: higher relevance -> higher layer specificity -> newer updated_at -> lower id.
    scored.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| b.specificity.cmp(&a.specificity))
            .then_with(|| b.row.updated_at.cmp(&a.row.updated_at))
            .then_with(|| a.row.id.cmp(&b.row.id))
    });

    let mut selected: Vec<RecalledExperienceItem> = Vec::new();
    let mut best_prompt_block = String::new();
    let mut best_used_tokens = 0usize;
    let remaining_item_slots = MAX_AUTO_RECALL_ITEMS.saturating_sub(already_recalled.len());

    for cand in scored {
        if selected.len() >= remaining_item_slots {
            break;
        }
        let item_tokens = estimate_tokens(&cand.row.title)
            + estimate_tokens(&cand.row.body)
            + estimate_tokens(&cand.row.applicability)
            + 18;
        let item = RecalledExperienceItem {
            id: cand.row.id,
            experience_uid: cand.row.experience_uid,
            version: cand.row.version,
            layer: cand.row.layer,
            folder_id: cand.row.folder_id,
            member_id: cand.row.member_id,
            title: cand.row.title,
            body: cand.row.body,
            applicability: cand.row.applicability,
            score: cand.score,
            tokens_estimated: item_tokens,
            cross_project_reused: cand.cross_project_reused,
        };

        selected.push(item);
        let candidate_block = render_recall_prompt_block(&selected);
        let candidate_tokens = estimate_tokens(&candidate_block);
        if candidate_tokens <= optional_budget {
            best_prompt_block = candidate_block;
            best_used_tokens = candidate_tokens;
        } else {
            selected.pop();
            skipped_for_budget += 1;
        }
    }

    // Persist recall log entries idempotently when requested for a real dispatch.
    if req.record_recall {
        if let Some(dispatch_id) = req.dispatch_id {
            let now = now_utc();
            for item in &selected {
                let exists = agent_experience_recall_log::Entity::find()
                    .filter(agent_experience_recall_log::Column::DispatchId.eq(dispatch_id))
                    .filter(
                        agent_experience_recall_log::Column::ExperienceUid
                            .eq(item.experience_uid.clone()),
                    )
                    .filter(agent_experience_recall_log::Column::Version.eq(item.version))
                    .one(conn)
                    .await
                    .db()?;
                if exists.is_none() {
                    let _ = agent_experience_recall_log::ActiveModel {
                        id: NotSet,
                        dispatch_id: Set(dispatch_id),
                        conversation_id: Set(req.conversation_id),
                        experience_uid: Set(item.experience_uid.clone()),
                        version: Set(item.version),
                        tokens_estimated: Set(item.tokens_estimated as i64),
                        recalled_at: Set(now),
                    }
                    .insert(conn)
                    .await
                    .db()?;
                }
            }
        }
    }

    Ok(RecallResult {
        items: selected,
        prompt_block: best_prompt_block,
        budget: RecallBudgetBreakdown {
            target_window: req.target_window,
            window_reliable: req.window_reliable,
            occupied_tokens: req.occupied_tokens,
            required_input_tokens: req.required_input_tokens,
            uncounted_attachment_tokens: req.uncounted_attachment_tokens,
            work_reserve_tokens: req.work_reserve_tokens,
            remaining_tokens,
            window_percent_cap,
            hard_token_cap: MAX_AUTO_RECALL_TOKENS,
            optional_budget,
            used_tokens: best_used_tokens,
            max_items: MAX_AUTO_RECALL_ITEMS,
            skipped_for_budget,
            skipped_for_dedup,
            skipped_for_scope,
            skipped_for_relevance,
            required_input_preserved: true,
        },
        model_calls: 0,
    })
}

/// Return experiences recalled/used for a given `dispatch_id` ("本次任务使用的经验").
pub async fn list_task_recalled_experiences(
    conn: &DatabaseConnection,
    dispatch_id: i32,
) -> Result<Vec<TaskRecalledExperienceView>, AppCommandError> {
    let logs = agent_experience_recall_log::Entity::find()
        .filter(agent_experience_recall_log::Column::DispatchId.eq(dispatch_id))
        .order_by_asc(agent_experience_recall_log::Column::RecalledAt)
        .order_by_asc(agent_experience_recall_log::Column::Id)
        .all(conn)
        .await
        .db()?;

    if logs.is_empty() {
        return Ok(Vec::new());
    }

    let uids: Vec<String> = logs
        .iter()
        .map(|l| l.experience_uid.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();

    let exp_rows = agent_experience::Entity::find()
        .filter(agent_experience::Column::ExperienceUid.is_in(uids))
        .all(conn)
        .await
        .db()?;

    let mut by_uid_ver: HashMap<(String, i32), agent_experience::Model> =
        HashMap::with_capacity(exp_rows.len());
    for row in exp_rows {
        by_uid_ver.insert((row.experience_uid.clone(), row.version), row);
    }

    let out = logs
        .into_iter()
        .map(|log| {
            let exp = by_uid_ver
                .get(&(log.experience_uid.clone(), log.version))
                .cloned()
                .map(|r| to_experience_view(r, Vec::new()));
            TaskRecalledExperienceView {
                recall_log_id: log.id,
                dispatch_id: log.dispatch_id,
                conversation_id: log.conversation_id,
                experience_uid: log.experience_uid,
                version: log.version,
                tokens_estimated: log.tokens_estimated,
                recalled_at: log.recalled_at,
                experience: exp,
            }
        })
        .collect();

    Ok(out)
}

// ── Unit Tests & 0 / 100 / 1000 Synthetic Experience Benchmark ───────────────

#[cfg(test)]
mod tests {
    use sea_orm::Database;
    use sea_orm_migration::MigratorTrait;

    use super::*;
    use crate::db::migration::Migrator;

    async fn setup_memory_db() -> DatabaseConnection {
        let conn = Database::connect("sqlite::memory:")
            .await
            .expect("connect sqlite::memory:");
        Migrator::up(&conn, None).await.expect("run migrations");
        conn
    }

    fn base_recall_req() -> RecallRequest {
        RecallRequest {
            dispatch_id: Some(7001),
            conversation_id: Some(9001),
            folder_id: Some(10),
            member_id: Some(101),
            bot_id: Some(1),
            module_scope: "src/auth".into(),
            task_type: "bugfix".into(),
            relative_paths: vec!["src/auth/token_refresh.rs".into()],
            query_text: "Fix oauth token refresh race condition on concurrent requests".into(),
            keywords: vec!["oauth".into(), "token".into(), "refresh".into()],
            allow_cross_project_reuse: false,
            target_window: 128_000,
            window_reliable: true,
            occupied_tokens: 4_000,
            required_input_tokens: 12_000,
            uncounted_attachment_tokens: 500,
            work_reserve_tokens: 16_000,
            record_recall: false,
        }
    }

    #[tokio::test]
    async fn full_experience_lifecycle_dedup_conflict_versioning_revoke_and_delete() {
        const { assert!(!AUTO_REFLECTION_DEFAULT_ENABLED) };
        let conn = setup_memory_db().await;

        // 1. Create candidate with evidence ref.
        let created = create_candidate(
            &conn,
            CreateCandidateRequest {
                layer: ExperienceLayer::L3Member,
                folder_id: Some(10),
                member_id: Some(101),
                bot_id: Some(1),
                module_scope: "src/auth".into(),
                task_type: "bugfix".into(),
                keywords: vec!["oauth".into(), "refresh".into()],
                title: "Serialize OAuth token refresh per account".into(),
                body: "Always acquire the per-account mutex before refreshing OAuth tokens to prevent duplicate invalidation.".into(),
                applicability: "Applies to src/auth token refresh flows".into(),
                source_task_id: Some(42),
                source_round: Some(2),
                evidence_ref: Some(EvidenceRef {
                    task_id: Some(42),
                    round: Some(2),
                    base_commit: Some("abc1234".into()),
                    relative_paths: vec!["src/auth/token_refresh.rs".into()],
                    verification_summary: Some("cargo test auth::refresh passed".into()),
                    result_digest: Some("sha256:deadbeef".into()),
                    checksum: None,
                }),
                cross_project_allowed: false,
                private_marked: false,
            },
        )
        .await
        .expect("create candidate");

        assert!(!created.deduplicated);
        assert_eq!(created.experience.status, ExperienceStatus::Candidate);
        assert_eq!(created.experience.version, 1);
        assert!(created.conflicts.is_empty());
        assert!(created
            .experience
            .evidence_ref
            .as_ref()
            .and_then(|e| e.checksum.as_ref())
            .is_some());

        // 2. Exact duplicate returns existing entry instead of creating a second row.
        let dup = create_candidate(
            &conn,
            CreateCandidateRequest {
                layer: ExperienceLayer::L3Member,
                folder_id: Some(10),
                member_id: Some(101),
                bot_id: Some(1),
                module_scope: "  SRC/AUTH ".into(),
                task_type: "BUGFIX".into(),
                keywords: vec!["oauth".into()],
                title: "  Serialize OAuth token refresh per account ".into(),
                body: "Always acquire the per-account mutex before refreshing OAuth tokens to prevent duplicate invalidation.".into(),
                applicability: "Applies to src/auth token refresh flows".into(),
                source_task_id: Some(43),
                source_round: Some(1),
                evidence_ref: None,
                cross_project_allowed: false,
                private_marked: false,
            },
        )
        .await
        .expect("dedup candidate");

        assert!(dup.deduplicated);
        assert_eq!(dup.experience.id, created.experience.id);
        assert_eq!(
            dup.experience.experience_uid,
            created.experience.experience_uid
        );

        // 3. Unconfirmed candidate MUST NOT be recalled.
        let before_confirm = recall_for_task(&conn, base_recall_req())
            .await
            .expect("recall before confirm");
        assert_eq!(before_confirm.items.len(), 0);
        assert_eq!(before_confirm.model_calls, 0);

        // 4. Confirm candidate -> now recalled as non-authoritative data.
        let confirmed = confirm_candidate(
            &conn,
            created.experience.id,
            ConfirmCandidateRequest::default(),
        )
        .await
        .expect("confirm candidate");
        assert_eq!(confirmed.status, ExperienceStatus::Confirmed);

        let mut recall_req = base_recall_req();
        recall_req.record_recall = true;
        let recalled = recall_for_task(&conn, recall_req.clone())
            .await
            .expect("recall confirmed");
        assert_eq!(recalled.items.len(), 1);
        assert_eq!(recalled.items[0].version, 1);
        assert!(recalled
            .prompt_block
            .starts_with("<recalled-experience-data advisory=\"true\">"));
        assert!(recalled
            .prompt_block
            .contains("Serialize OAuth token refresh per account"));
        assert_eq!(recalled.model_calls, 0);

        // Verify "used in this task" returns the logged entry.
        let used = list_task_recalled_experiences(&conn, 7001)
            .await
            .expect("task used");
        assert_eq!(used.len(), 1);
        assert_eq!(used[0].experience_uid, confirmed.experience_uid);
        assert_eq!(used[0].version, 1);

        // 5. Contradictory candidate in the same scope triggers deterministic conflict warning.
        let conflicting = create_candidate(
            &conn,
            CreateCandidateRequest {
                layer: ExperienceLayer::L3Member,
                folder_id: Some(10),
                member_id: Some(101),
                bot_id: Some(1),
                module_scope: "src/auth".into(),
                task_type: "bugfix".into(),
                keywords: vec!["oauth".into(), "refresh".into()],
                title: "Avoid locking during OAuth refresh".into(),
                body: "Never acquire a mutex before refreshing OAuth tokens; fire refreshes in parallel.".into(),
                applicability: "src/auth".into(),
                source_task_id: Some(44),
                source_round: Some(1),
                evidence_ref: None,
                cross_project_allowed: false,
                private_marked: false,
            },
        )
        .await
        .expect("conflicting candidate");
        assert!(!conflicting.deduplicated);
        assert!(
            !conflicting.conflicts.is_empty(),
            "expected deterministic conflict warning"
        );
        assert_eq!(
            conflicting.conflicts[0].existing_uid,
            confirmed.experience_uid
        );

        // Rejecting the conflicting candidate clears its body and marks deleted.
        let rejected = reject_candidate(&conn, conflicting.experience.id)
            .await
            .expect("reject candidate");
        assert_eq!(rejected.status, ExperienceStatus::Deleted);
        assert!(rejected.body.is_empty());
        assert!(rejected.revoked_at.is_some());

        // 6. Edit creates version 2 and supersedes version 1.
        let edited = edit_experience(
            &conn,
            &confirmed.experience_uid,
            EditExperienceRequest {
                body: Some(
                    "Always use per-account async Mutex with single-flight coalescing on OAuth refresh."
                        .into(),
                ),
                ..Default::default()
            },
        )
        .await
        .expect("edit experience");
        assert_eq!(edited.version, 2);
        assert_eq!(edited.status, ExperienceStatus::Confirmed);
        assert!(edited.superseded_by_version.is_none());

        let old_row = agent_experience::Entity::find_by_id(confirmed.id)
            .one(&conn)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(old_row.superseded_by_version, Some(2));

        // Recall on a new dispatch sees ONLY v2 (never superseded v1).
        let mut req2 = base_recall_req();
        req2.dispatch_id = Some(7002);
        let recalled_v2 = recall_for_task(&conn, req2).await.expect("recall v2");
        assert_eq!(recalled_v2.items.len(), 1);
        assert_eq!(recalled_v2.items[0].version, 2);
        assert!(recalled_v2.items[0].body.contains("single-flight"));

        // 7. Revoke immediately drops recall to 0 and refuses resurrection.
        let revoked = revoke_experience(&conn, &confirmed.experience_uid)
            .await
            .expect("revoke");
        assert_eq!(revoked.status, ExperienceStatus::Revoked);
        assert!(revoked.revoked_at.is_some());

        let mut req3 = base_recall_req();
        req3.dispatch_id = Some(7003);
        let after_revoke = recall_for_task(&conn, req3).await.expect("recall revoked");
        assert_eq!(after_revoke.items.len(), 0);

        let err_edit = edit_experience(
            &conn,
            &confirmed.experience_uid,
            EditExperienceRequest {
                title: Some("Try resurrect".into()),
                ..Default::default()
            },
        )
        .await
        .expect_err("revoked experience must not be resurrected");
        assert!(err_edit.to_string().contains("cannot_edit_revoked_or_deleted"));

        // 8. Delete clears body on all versions and keeps minimal tombstone.
        let deleted = delete_experience(&conn, &confirmed.experience_uid)
            .await
            .expect("delete");
        assert_eq!(deleted.status, ExperienceStatus::Deleted);
        assert!(deleted.body.is_empty());
        assert!(deleted.revoked_at.is_some());

        let all_versions = agent_experience::Entity::find()
            .filter(agent_experience::Column::ExperienceUid.eq(confirmed.experience_uid))
            .all(&conn)
            .await
            .unwrap();
        assert_eq!(all_versions.len(), 2);
        for v in all_versions {
            assert_eq!(v.status, ExperienceStatus::Deleted);
            assert!(v.body.is_empty());
            assert!(v.revoked_at.is_some());
        }
    }

    #[tokio::test]
    async fn strict_isolation_same_name_projects_privacy_candidates_unrelated_and_no_dup_injection()
    {
        let conn = setup_memory_db().await;

        // Private experience refuses cross_project_allowed = true on create and on confirm.
        let err_private_create = create_candidate(
            &conn,
            CreateCandidateRequest {
                layer: ExperienceLayer::L3Member,
                folder_id: Some(10),
                member_id: Some(101),
                bot_id: Some(1),
                module_scope: "src/auth".into(),
                task_type: "bugfix".into(),
                keywords: vec!["oauth".into()],
                title: "Private secret rule".into(),
                body: "Project 10 private internal rule".into(),
                applicability: "src/auth".into(),
                source_task_id: None,
                source_round: None,
                evidence_ref: None,
                cross_project_allowed: true,
                private_marked: true,
            },
        )
        .await
        .expect_err("must refuse private + cross_project_allowed");
        assert!(err_private_create
            .to_string()
            .contains("private_marked_cannot_allow_cross_project"));

        let private_cand = create_candidate(
            &conn,
            CreateCandidateRequest {
                layer: ExperienceLayer::L3Member,
                folder_id: Some(10),
                member_id: Some(101),
                bot_id: Some(1),
                module_scope: "src/auth".into(),
                task_type: "bugfix".into(),
                keywords: vec!["oauth".into()],
                title: "Project 10 private auth invariant".into(),
                body: "Never expose internal tenant tokens in logs.".into(),
                applicability: "Project 10 only".into(),
                source_task_id: None,
                source_round: None,
                evidence_ref: None,
                cross_project_allowed: false,
                private_marked: true,
            },
        )
        .await
        .unwrap();

        // Confirming with cross_project_allowed = true while private_marked = true MUST fail.
        let err_private_confirm = confirm_candidate(
            &conn,
            private_cand.experience.id,
            ConfirmCandidateRequest {
                cross_project_allowed: Some(true),
                ..Default::default()
            },
        )
        .await
        .expect_err("confirm must refuse cross_project_allowed when private_marked");
        assert!(err_private_confirm
            .to_string()
            .contains("private_marked_cannot_allow_cross_project"));

        confirm_candidate(
            &conn,
            private_cand.experience.id,
            ConfirmCandidateRequest::default(),
        )
        .await
        .unwrap();

        // Project 20 (same name "acme", distinct folder_id 20) L2 project experience.
        let proj20_cand = create_candidate(
            &conn,
            CreateCandidateRequest {
                layer: ExperienceLayer::L2Project,
                folder_id: Some(20),
                member_id: None,
                bot_id: Some(1),
                module_scope: "src/auth".into(),
                task_type: "bugfix".into(),
                keywords: vec!["oauth".into(), "refresh".into()],
                title: "Project 20 acme auth rule".into(),
                body: "Project 20 specific OAuth redirect handling.".into(),
                applicability: "acme project 20".into(),
                source_task_id: None,
                source_round: None,
                evidence_ref: None,
                cross_project_allowed: false,
                private_marked: false,
            },
        )
        .await
        .unwrap();
        confirm_candidate(
            &conn,
            proj20_cand.experience.id,
            ConfirmCandidateRequest::default(),
        )
        .await
        .unwrap();

        // Unconfirmed candidate in project 10.
        let _unconfirmed = create_candidate(
            &conn,
            CreateCandidateRequest {
                layer: ExperienceLayer::L2Project,
                folder_id: Some(10),
                member_id: None,
                bot_id: Some(1),
                module_scope: "src/auth".into(),
                task_type: "bugfix".into(),
                keywords: vec!["oauth".into()],
                title: "Unconfirmed oauth draft".into(),
                body: "Draft only".into(),
                applicability: "src/auth".into(),
                source_task_id: None,
                source_round: None,
                evidence_ref: None,
                cross_project_allowed: false,
                private_marked: false,
            },
        )
        .await
        .unwrap();

        // Revoked experience in project 10.
        let rev_cand = create_candidate(
            &conn,
            CreateCandidateRequest {
                layer: ExperienceLayer::L2Project,
                folder_id: Some(10),
                member_id: None,
                bot_id: Some(1),
                module_scope: "src/auth".into(),
                task_type: "bugfix".into(),
                keywords: vec!["oauth".into()],
                title: "Old revoked oauth rule".into(),
                body: "Deprecated oauth flow".into(),
                applicability: "src/auth".into(),
                source_task_id: None,
                source_round: None,
                evidence_ref: None,
                cross_project_allowed: false,
                private_marked: false,
            },
        )
        .await
        .unwrap();
        confirm_candidate(
            &conn,
            rev_cand.experience.id,
            ConfirmCandidateRequest::default(),
        )
        .await
        .unwrap();
        revoke_experience(&conn, &rev_cand.experience.experience_uid)
            .await
            .unwrap();

        // Query from Project 20 (folder_id: 20, member_id: 101, even with allow_cross_project_reuse=true):
        // MUST see Project 20's L2 item ONLY — 0 hits from Project 10's private item!
        let mut req_proj20 = base_recall_req();
        req_proj20.dispatch_id = Some(8001);
        req_proj20.folder_id = Some(20);
        req_proj20.allow_cross_project_reuse = true;
        let res_proj20 = recall_for_task(&conn, req_proj20).await.unwrap();
        assert_eq!(res_proj20.items.len(), 1);
        assert_eq!(res_proj20.items[0].folder_id, Some(20));

        // Query from Project 10 (folder_id: 10, member_id: 101):
        // Sees ONLY its own private confirmed item (0 from project 20, 0 unconfirmed, 0 revoked).
        let mut req_proj10 = base_recall_req();
        req_proj10.dispatch_id = Some(8002);
        req_proj10.record_recall = true;
        let res_proj10 = recall_for_task(&conn, req_proj10.clone()).await.unwrap();
        assert_eq!(res_proj10.items.len(), 1);
        assert_eq!(res_proj10.items[0].id, private_cand.experience.id);

        // Continuation on the SAME dispatch_id (8002) MUST yield 0 duplicate injections!
        let res_continuation = recall_for_task(&conn, req_proj10).await.unwrap();
        assert_eq!(res_continuation.items.len(), 0);
        assert_eq!(res_continuation.budget.skipped_for_dedup, 1);

        // Unrelated task in Project 10 yields 0 hits!
        let unrelated = RecallRequest {
            dispatch_id: Some(8003),
            conversation_id: Some(9003),
            folder_id: Some(10),
            member_id: Some(101),
            bot_id: Some(1),
            module_scope: "src/billing/invoice".into(),
            task_type: "feature".into(),
            relative_paths: vec!["src/billing/pdf_export.rs".into()],
            query_text: "Add PDF currency formatting for quarterly invoices".into(),
            keywords: vec!["invoice".into(), "pdf".into()],
            allow_cross_project_reuse: false,
            target_window: 128_000,
            window_reliable: true,
            occupied_tokens: 2_000,
            required_input_tokens: 8_000,
            uncounted_attachment_tokens: 0,
            work_reserve_tokens: 16_000,
            record_recall: false,
        };
        let res_unrelated = recall_for_task(&conn, unrelated).await.unwrap();
        assert_eq!(res_unrelated.items.len(), 0);
    }

    #[tokio::test]
    async fn budget_guardrails_unreliable_window_tight_remaining_and_hard_caps() {
        let conn = setup_memory_db().await;

        // Seed 6 matching confirmed experiences.
        for i in 1..=6 {
            let c = create_candidate(
                &conn,
                CreateCandidateRequest {
                    layer: ExperienceLayer::L3Member,
                    folder_id: Some(10),
                    member_id: Some(101),
                    bot_id: Some(1),
                    module_scope: "src/auth".into(),
                    task_type: "bugfix".into(),
                    keywords: vec!["oauth".into(), "refresh".into()],
                    title: format!("Auth rule #{i}"),
                    body: format!("Always verify OAuth refresh state invariant #{i} before retrying."),
                    applicability: "src/auth".into(),
                    source_task_id: Some(i),
                    source_round: Some(1),
                    evidence_ref: None,
                    cross_project_allowed: false,
                    private_marked: false,
                },
            )
            .await
            .unwrap();
            confirm_candidate(&conn, c.experience.id, ConfirmCandidateRequest::default())
                .await
                .unwrap();
        }

        // 1. Unreliable window -> 0 items, optional_budget = 0.
        let mut unreliable = base_recall_req();
        unreliable.window_reliable = false;
        let res_unreliable = recall_for_task(&conn, unreliable).await.unwrap();
        assert_eq!(res_unreliable.items.len(), 0);
        assert_eq!(res_unreliable.budget.optional_budget, 0);
        assert!(res_unreliable.budget.required_input_preserved);

        // 2. Zero window -> 0 items, optional_budget = 0.
        let mut zero_win = base_recall_req();
        zero_win.target_window = 0;
        let res_zero = recall_for_task(&conn, zero_win).await.unwrap();
        assert_eq!(res_zero.items.len(), 0);
        assert_eq!(res_zero.budget.optional_budget, 0);

        // 3. Tight remaining budget (only 20 tokens left after required inputs + reserve) -> skips optional memory without dropping required inputs.
        let mut tight = base_recall_req();
        tight.target_window = 32_000;
        tight.occupied_tokens = 10_000;
        tight.required_input_tokens = 12_000;
        tight.uncounted_attachment_tokens = 1_980;
        tight.work_reserve_tokens = 8_000;
        let res_tight = recall_for_task(&conn, tight).await.unwrap();
        assert_eq!(res_tight.budget.remaining_tokens, 20);
        assert_eq!(res_tight.budget.optional_budget, 20);
        assert_eq!(res_tight.items.len(), 0);
        assert!(res_tight.budget.skipped_for_budget > 0);
        assert!(res_tight.budget.required_input_preserved);

        // 4. Small window (10,000 -> 2% = 200 < 512) -> caps strictly at 200 tokens and <= 3 items.
        let mut small_win = base_recall_req();
        small_win.target_window = 10_000;
        small_win.occupied_tokens = 1_000;
        small_win.required_input_tokens = 2_000;
        small_win.uncounted_attachment_tokens = 0;
        small_win.work_reserve_tokens = 2_000;
        let res_small = recall_for_task(&conn, small_win).await.unwrap();
        assert_eq!(res_small.budget.window_percent_cap, 200);
        assert_eq!(res_small.budget.optional_budget, 200);
        assert!(res_small.items.len() <= MAX_AUTO_RECALL_ITEMS);
        assert!(res_small.budget.used_tokens <= 200);

        // 5. Large window (128,000 -> 2% = 2,560 > 512) -> caps strictly at 512 tokens and max 3 items.
        let res_large = recall_for_task(&conn, base_recall_req()).await.unwrap();
        assert_eq!(res_large.budget.optional_budget, MAX_AUTO_RECALL_TOKENS);
        assert_eq!(res_large.items.len(), MAX_AUTO_RECALL_ITEMS);
        assert!(res_large.budget.used_tokens <= MAX_AUTO_RECALL_TOKENS);
    }

    async fn seed_synthetic_experiences(conn: &DatabaseConnection, total: usize) {
        if total == 0 {
            return;
        }
        let now = now_utc();
        let mut batch = Vec::with_capacity(total);

        for i in 0..total {
            // Mix:
            // - First 5 (or up to 5%): matching confirmed L3/L2/L1 experiences for folder 10, member 101
            // - Next buckets: unrelated confirmed in folder 10, same-name project folder 20,
            //   private-marked in folder 20, revoked in folder 10, deleted in folder 10, unconfirmed candidates
            let (layer, folder_id, member_id, bot_id, module_scope, task_type, keywords, title, body, status, private_marked, revoked_at) =
                if i < 5 {
                    let layer = match i % 3 {
                        0 => ExperienceLayer::L3Member,
                        1 => ExperienceLayer::L2Project,
                        _ => ExperienceLayer::L1Global,
                    };
                    (
                        layer,
                        if layer == ExperienceLayer::L1Global { None } else { Some(10) },
                        if layer == ExperienceLayer::L3Member { Some(101) } else { None },
                        Some(1),
                        "src/auth",
                        "bugfix",
                        "[\"oauth\",\"token\",\"refresh\"]",
                        format!("Matched OAuth refresh guideline #{i}"),
                        format!("Use per-account mutex for OAuth refresh sequence #{i}."),
                        ExperienceStatus::Confirmed,
                        false,
                        None,
                    )
                } else {
                    match i % 6 {
                        0 => (
                            // Unrelated confirmed in same project
                            ExperienceLayer::L2Project,
                            Some(10),
                            None,
                            Some(1),
                            "src/billing",
                            "feature",
                            "[\"invoice\",\"pdf\",\"currency\"]",
                            format!("Billing PDF rule #{i}"),
                            format!("Format quarterly invoice totals using locale decimal separator #{i}."),
                            ExperienceStatus::Confirmed,
                            false,
                            None,
                        ),
                        1 => (
                            // Same-name other project (folder_id = 20) with matching keywords (MUST NOT LEAK)
                            ExperienceLayer::L2Project,
                            Some(20),
                            None,
                            Some(1),
                            "src/auth",
                            "bugfix",
                            "[\"oauth\",\"token\",\"refresh\"]",
                            format!("Other project folder 20 auth rule #{i}"),
                            format!("Folder 20 private OAuth redirect convention #{i}."),
                            ExperienceStatus::Confirmed,
                            false,
                            None,
                        ),
                        2 => (
                            // Private-marked in folder 20 (MUST NOT LEAK even with cross-project flag)
                            ExperienceLayer::L3Member,
                            Some(20),
                            Some(101),
                            Some(1),
                            "src/auth",
                            "bugfix",
                            "[\"oauth\",\"token\",\"refresh\"]",
                            format!("Private folder 20 secret #{i}"),
                            format!("Confidential folder 20 auth secret #{i}."),
                            ExperienceStatus::Confirmed,
                            true,
                            None,
                        ),
                        3 => (
                            // Revoked in folder 10 (MUST NOT RECALL)
                            ExperienceLayer::L3Member,
                            Some(10),
                            Some(101),
                            Some(1),
                            "src/auth",
                            "bugfix",
                            "[\"oauth\",\"token\",\"refresh\"]",
                            format!("Revoked oauth rule #{i}"),
                            format!("Deprecated oauth workaround #{i}."),
                            ExperienceStatus::Revoked,
                            false,
                            Some(now),
                        ),
                        4 => (
                            // Unconfirmed candidate in folder 10 (MUST NOT RECALL)
                            ExperienceLayer::L3Member,
                            Some(10),
                            Some(101),
                            Some(1),
                            "src/auth",
                            "bugfix",
                            "[\"oauth\",\"token\",\"refresh\"]",
                            format!("Unconfirmed candidate #{i}"),
                            format!("Unreviewed oauth suggestion #{i}."),
                            ExperienceStatus::Candidate,
                            false,
                            None,
                        ),
                        _ => (
                            // Deleted tombstone in folder 10 (MUST NOT RECALL)
                            ExperienceLayer::L2Project,
                            Some(10),
                            None,
                            Some(1),
                            "src/auth",
                            "bugfix",
                            "[]",
                            format!("Deleted tombstone #{i}"),
                            String::new(),
                            ExperienceStatus::Deleted,
                            false,
                            Some(now),
                        ),
                    }
                };

            batch.push(agent_experience::ActiveModel {
                id: NotSet,
                experience_uid: Set(format!("bench_exp_{total}_{i}")),
                version: Set(1),
                layer: Set(layer),
                folder_id: Set(folder_id),
                member_id: Set(member_id),
                bot_id: Set(bot_id),
                module_scope: Set(module_scope.into()),
                task_type: Set(task_type.into()),
                keywords_json: Set(keywords.into()),
                title: Set(title),
                body: Set(body),
                applicability: Set("synthetic benchmark".into()),
                status: Set(status),
                source_task_id: Set(Some(i as i32)),
                source_round: Set(Some(1)),
                evidence_ref_json: Set(None),
                cross_project_allowed: Set(false),
                private_marked: Set(private_marked),
                superseded_by_version: Set(None),
                created_at: Set(now),
                updated_at: Set(now),
                revoked_at: Set(revoked_at),
            });

            if batch.len() >= 100 {
                agent_experience::Entity::insert_many(std::mem::take(&mut batch))
                    .exec(conn)
                    .await
                    .expect("insert benchmark batch");
            }
        }
        if !batch.is_empty() {
            agent_experience::Entity::insert_many(batch)
                .exec(conn)
                .await
                .expect("insert remaining benchmark batch");
        }
    }

    #[tokio::test]
    async fn benchmark_experience_recall_0_100_1000_overhead() {
        let parent_required_input: usize = 12_000;
        let child_subsession_tokens: usize = 8_000;
        let combined_parent_child_baseline: usize = parent_required_input + child_subsession_tokens;

        println!("=== 0 / 100 / 1000 Synthetic Experience Recall Benchmark ===");
        for &count in &[0usize, 100usize, 1000usize] {
            let conn = setup_memory_db().await;
            seed_synthetic_experiences(&conn, count).await;

            // Memory OFF baseline: 0 recalled items, 0 optional tokens, 0 model calls.
            let baseline_input_tokens = parent_required_input;

            // Memory ON: normal task with cross-project flag ON to stress-test privacy/project isolation too.
            let mut req = base_recall_req();
            req.dispatch_id = Some(90_000 + count as i32);
            req.required_input_tokens = parent_required_input;
            req.allow_cross_project_reuse = true;
            req.record_recall = true;

            let started = std::time::Instant::now();
            let res = recall_for_task(&conn, req.clone())
                .await
                .expect("recall benchmark");
            let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;

            // Verify 0 leaks (never folder 20, never private, never revoked/deleted/candidate/unrelated).
            let mut leaks = 0usize;
            for item in &res.items {
                if item.folder_id == Some(20)
                    || item.title.contains("Billing")
                    || item.title.contains("Private")
                    || item.title.contains("Revoked")
                    || item.title.contains("Unconfirmed")
                    || item.title.contains("Deleted")
                {
                    leaks += 1;
                }
            }
            assert_eq!(leaks, 0, "detected cross-project/privacy/status leak at N={count}");

            // Continuation on same dispatch_id MUST yield 0 duplicates.
            let cont = recall_for_task(&conn, req)
                .await
                .expect("continuation recall");
            let duplicates = cont.items.len();
            assert_eq!(duplicates, 0, "detected duplicate injection at N={count}");

            assert_eq!(res.model_calls, 0);
            assert!(res.items.len() <= MAX_AUTO_RECALL_ITEMS);
            let hard_cap = MAX_AUTO_RECALL_TOKENS
                .min(res.budget.window_percent_cap)
                .min(res.budget.remaining_tokens);
            assert!(res.budget.optional_budget <= hard_cap);
            assert!(res.budget.used_tokens <= res.budget.optional_budget);
            assert!(res.budget.required_input_preserved);

            if count == 0 {
                assert_eq!(res.items.len(), 0);
                assert_eq!(res.budget.used_tokens, 0);
            } else {
                assert_eq!(res.items.len(), MAX_AUTO_RECALL_ITEMS);
            }

            let single_task_overhead_pct =
                (res.budget.used_tokens as f64 / baseline_input_tokens as f64) * 100.0;
            let parent_child_overhead_pct =
                (res.budget.used_tokens as f64 / combined_parent_child_baseline as f64) * 100.0;

            assert!(
                single_task_overhead_pct <= 5.0,
                "single-task overhead {single_task_overhead_pct:.2}% exceeded 5% at N={count}"
            );
            assert!(
                parent_child_overhead_pct <= 5.0,
                "parent+child overhead {parent_child_overhead_pct:.2}% exceeded 5% at N={count}"
            );

            println!(
                "BENCH_ROW count={count} items={} optional_tokens={} budget_cap={} baseline_input={} parent_child_total={} single_overhead_pct={:.3} parent_child_overhead_pct={:.3} leaks={leaks} duplicates={duplicates} model_calls={} elapsed_ms={:.2}",
                res.items.len(),
                res.budget.used_tokens,
                res.budget.optional_budget,
                baseline_input_tokens,
                combined_parent_child_baseline,
                single_task_overhead_pct,
                parent_child_overhead_pct,
                res.model_calls,
                elapsed_ms,
            );
        }
    }

    #[tokio::test]
    async fn file_backed_sqlite_migration_m20261219_000004_is_idempotent_and_persists_data() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join("agent_experience_memory_test.db");
        let url = format!("sqlite://{}?mode=rwc", db_path.display());

        let conn = Database::connect(&url).await.expect("connect file sqlite");
        Migrator::up(&conn, None).await.expect("first migrate up");
        Migrator::up(&conn, None).await.expect("second migrate up");

        let created = create_candidate(
            &conn,
            CreateCandidateRequest {
                layer: ExperienceLayer::L2Project,
                folder_id: Some(77),
                member_id: None,
                bot_id: Some(1),
                module_scope: "src/db".into(),
                task_type: "migration".into(),
                keywords: vec!["sqlite".into(), "migration".into()],
                title: "Use if_not_exists on every SQLite migration".into(),
                body: "Always add .if_not_exists() to tables and indexes for idempotent upgrades.".into(),
                applicability: "src-tauri/src/db/migration".into(),
                source_task_id: Some(100),
                source_round: Some(1),
                evidence_ref: None,
                cross_project_allowed: false,
                private_marked: false,
            },
        )
        .await
        .expect("create candidate on file sqlite");

        let confirmed = confirm_candidate(
            &conn,
            created.experience.id,
            ConfirmCandidateRequest::default(),
        )
        .await
        .expect("confirm on file sqlite");

        let recall = recall_for_task(
            &conn,
            RecallRequest {
                dispatch_id: Some(555),
                conversation_id: Some(666),
                folder_id: Some(77),
                member_id: None,
                bot_id: Some(1),
                module_scope: "src/db".into(),
                task_type: "migration".into(),
                relative_paths: vec!["src/db/migration/mod.rs".into()],
                query_text: "Add idempotent sqlite migration".into(),
                keywords: vec!["sqlite".into()],
                allow_cross_project_reuse: false,
                target_window: 64_000,
                window_reliable: true,
                occupied_tokens: 1_000,
                required_input_tokens: 4_000,
                uncounted_attachment_tokens: 0,
                work_reserve_tokens: 8_000,
                record_recall: true,
            },
        )
        .await
        .expect("recall on file sqlite");
        assert_eq!(recall.items.len(), 1);
        assert_eq!(recall.items[0].experience_uid, confirmed.experience_uid);

        let used = list_task_recalled_experiences(&conn, 555)
            .await
            .expect("list task recalled");
        assert_eq!(used.len(), 1);
        assert_eq!(used[0].experience_uid, confirmed.experience_uid);
    }
}
