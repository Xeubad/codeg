//! The skills index block: a generated list of the skills an agent can see,
//! appended to that agent's own global instructions file so it knows they exist
//! without the user naming one with a slash command.
//!
//! The block is a MANAGED region — fenced by two marker lines, rewritten in
//! place, and removed byte-for-byte on opt-out. Everything outside the markers
//! belongs to the user and is never touched.
//!
//! Two known byte-level edges, both intentional:
//! - a file that does **not** end with a newline gains one when the block is
//!   removed, because the separator newline the block needed cannot be told
//!   apart from one the file lacked;
//! - a `BEGIN` without a matching `END` is not a block — the text is left alone
//!   and a fresh block is appended, so a half-deleted marker never eats prose.

// The sidecar binaries (`codeg-mcp`, `codeg-cli`, the computer helper) link this
// module without the Tauri runtime; they never rebuild the index, so every
// renderer/rebuild entry point reads as dead code there. Silence that noise
// rather than cfg-ing each item out and losing the unit tests in the process.
#![cfg_attr(not(feature = "tauri-runtime"), allow(dead_code))]

use std::collections::BTreeMap;
#[cfg(feature = "tauri-runtime")]
use std::sync::atomic::Ordering;
use std::sync::atomic::AtomicU64;
use std::time::Duration;

use sea_orm::DatabaseConnection;

use crate::acp::types::{AgentSkillItem, AgentSkillScope};
use crate::app_error::AppCommandError;
use crate::commands::acp::{
    agent_system_instructions_path, list_skills_from_dir, persist_agent_system_instructions,
    read_instructions_text, skill_storage_spec,
};
use crate::db::service::app_metadata_service;
use crate::models::agent::AgentType;

/// Opening marker. `—` is deliberate: it reads as a sentence in the file, and
/// the two markers are the only lines this module ever writes or removes.
pub(crate) const BLOCK_BEGIN: &str = "<!-- codeg:skills-index:begin — generated, do not edit -->";
pub(crate) const BLOCK_END: &str = "<!-- codeg:skills-index:end -->";

/// One row's description is capped here — a pathological frontmatter must not
/// push the rest of the index out of the agent's context.
const MAX_DESCRIPTION_CHARS: usize = 200;
/// Upper bound for the whole block, markers included.
const MAX_BLOCK_BYTES: usize = 8 * 1024;

/// `app_metadata` key prefix; the suffix is [`AgentType::as_wire`], the same
/// stable string already persisted in `conversation.agent_type`.
const SETTING_PREFIX: &str = "skills_index.";

/// Debounce window for a burst of `skills://changed` events (installing a pack
/// emits one per skill).
const REBUILD_DEBOUNCE: Duration = Duration::from_millis(300);

/// Latest scheduled rebuild; a rebuild that wakes up to find a newer one queued
/// stands down, so a burst collapses into one pass.
static REBUILD_TICK: AtomicU64 = AtomicU64::new(0);

/// What one agent's rebuild did — returned to the caller so a command can
/// report "written / unchanged / skipped" instead of guessing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct IndexOutcome {
    /// The agent has no instructions file codeg may edit; nothing was read or
    /// written (and no file was created).
    pub skipped: bool,
    /// How many skills the generated block lists.
    pub entries: usize,
    /// Whether the file on disk changed.
    pub wrote: bool,
}

impl IndexOutcome {
    fn skipped() -> Self {
        Self {
            skipped: true,
            entries: 0,
            wrote: false,
        }
    }
}

/// Render the managed block for `items`. Returns an empty string when there is
/// nothing to list — callers strip instead of writing an empty block.
pub(crate) fn render_skills_index(items: &[AgentSkillItem]) -> String {
    if items.is_empty() {
        return String::new();
    }

    let mut sorted: Vec<&AgentSkillItem> = items.iter().collect();
    sorted.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));

    // Everything except the marker lines and the closing newline.
    let budget = MAX_BLOCK_BYTES.saturating_sub(BLOCK_BEGIN.len() + BLOCK_END.len() + 2);
    let mut body = String::new();
    let mut included = 0usize;

    for item in &sorted {
        let mut line = format!("- `{}`", item.name);
        if let Some(desc) = item
            .description
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
        {
            line.push_str(" — ");
            line.push_str(&truncate_chars(desc, MAX_DESCRIPTION_CHARS));
        }
        line.push_str("（");
        line.push_str(&item.path);
        line.push_str("）");

        if body.len() + line.len() + 1 > budget {
            break;
        }
        body.push_str(&line);
        body.push('\n');
        included += 1;
    }

    if included == 0 {
        return String::new();
    }
    let remaining = sorted.len() - included;
    if remaining > 0 {
        body.push_str(&format!("(truncated, {remaining} more)\n"));
    }

    format!(
        "{}\n{}\n{}",
        BLOCK_BEGIN,
        body.trim_end_matches('\n'),
        BLOCK_END
    )
}

/// Put `block` into `existing`: replace the first managed region in place, or
/// append it at the end. Idempotent — the same inputs always produce the same
/// bytes, which is what makes a restart a no-op.
pub(crate) fn upsert_block(existing: &str, block: &str) -> String {
    if block.is_empty() {
        return strip_block(existing);
    }

    if let Some((begin, end)) = find_block(existing) {
        let mut out = String::with_capacity(existing.len() + block.len());
        out.push_str(&existing[..begin]);
        out.push_str(block);
        out.push_str(&existing[end..]);
        return out;
    }

    let mut out = String::with_capacity(existing.len() + block.len() + 2);
    out.push_str(existing);
    if !existing.is_empty() {
        if !existing.ends_with('\n') {
            out.push('\n');
        }
        // One blank line between the user's text and the block.
        out.push('\n');
    }
    out.push_str(block);
    out.push('\n');
    out
}

/// Remove the managed region (and the blank line this module put before it),
/// leaving every other byte alone.
pub(crate) fn strip_block(existing: &str) -> String {
    let Some((begin, end)) = find_block(existing) else {
        return existing.to_string();
    };

    let mut start = begin;
    let mut finish = end;
    // The trailing newline this module added after the END marker.
    if existing[finish..].starts_with('\n') {
        finish += 1;
    }
    // The blank line this module added before the BEGIN marker.
    if start > 0 && existing.as_bytes()[start - 1] == b'\n' {
        start -= 1;
    }

    let mut out = String::with_capacity(existing.len().saturating_sub(finish - start));
    out.push_str(&existing[..start]);
    out.push_str(&existing[finish..]);
    out
}

/// Byte range of the first COMPLETE marker pair.
///
/// A `BEGIN` followed by another `BEGIN` before any `END` is a stray marker —
/// half of a deleted block, or text that merely looks like one — and is skipped
/// rather than swallowing the prose between it and the next real `END`.
fn find_block(text: &str) -> Option<(usize, usize)> {
    let mut search = 0usize;
    while let Some(offset) = text[search..].find(BLOCK_BEGIN) {
        let begin = search + offset;
        let after_begin = begin + BLOCK_BEGIN.len();
        let next_begin = text[after_begin..]
            .find(BLOCK_BEGIN)
            .map(|index| after_begin + index);
        let limit = next_begin.unwrap_or(text.len());
        if let Some(end_offset) = text[after_begin..limit].find(BLOCK_END) {
            return Some((begin, after_begin + end_offset + BLOCK_END.len()));
        }
        match next_begin {
            Some(next) => search = next,
            None => return None,
        }
    }
    None
}

/// Truncate to `max` CHARS (not bytes) so a CJK description never splits a
/// code point.
fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    text.chars().take(max).collect()
}

// ─── Opt-in state ──────────────────────────────────────────────────────────

fn setting_key(agent_type: AgentType) -> String {
    format!("{SETTING_PREFIX}{}", agent_type.as_wire())
}

/// Off unless the user turned it on. The block lands in a file that belongs to
/// the user and the agent, so this may never default to on.
pub(crate) async fn is_enabled(
    conn: &DatabaseConnection,
    agent_type: AgentType,
) -> Result<bool, AppCommandError> {
    let value = app_metadata_service::get_value(conn, &setting_key(agent_type)).await?;
    Ok(matches!(value.as_deref(), Some("1")))
}

pub(crate) async fn set_enabled(
    conn: &DatabaseConnection,
    agent_type: AgentType,
    enabled: bool,
) -> Result<(), AppCommandError> {
    app_metadata_service::upsert_value(
        conn,
        &setting_key(agent_type),
        if enabled { "1" } else { "0" },
    )
    .await?;
    Ok(())
}

// ─── Rebuild ───────────────────────────────────────────────────────────────

/// Every skill the agent's global directories expose, deduped by id. A skill
/// visible through two directories is listed once; the copy that carries a
/// description wins, because the description is all the block shows.
fn collect_skills(agent_type: AgentType) -> Result<Vec<AgentSkillItem>, AppCommandError> {
    let Some(spec) = skill_storage_spec(agent_type) else {
        return Ok(Vec::new());
    };
    let mut by_id: BTreeMap<String, AgentSkillItem> = BTreeMap::new();
    for dir in &spec.global_dirs {
        let listed = list_skills_from_dir(AgentSkillScope::Global, dir, spec.kind)
            .map_err(|err| AppCommandError::io_error(err.to_string()))?;
        for item in listed {
            by_id
                .entry(item.id.clone())
                .and_modify(|existing| {
                    if existing.description.is_none() {
                        existing.description = item.description.clone();
                    }
                })
                .or_insert(item);
        }
    }
    Ok(by_id.into_values().collect())
}

/// Recompute one agent's block and write it back when it differs.
///
/// `skipped` covers every agent whose instructions file codeg does not own
/// (Hermes / Cursor / MiniMax Code / OpenClaw / custom agents): none of them
/// gets a file created for it.
pub(crate) async fn rebuild_for_agent(
    conn: &DatabaseConnection,
    agent_type: AgentType,
) -> Result<IndexOutcome, AppCommandError> {
    let Some(path) = agent_system_instructions_path(agent_type) else {
        return Ok(IndexOutcome::skipped());
    };

    let enabled = is_enabled(conn, agent_type).await?;
    let existing = read_instructions_text(agent_type)
        .map_err(|err| AppCommandError::io_error(err.to_string()))?;

    let block = if enabled {
        render_skills_index(&collect_skills(agent_type)?)
    } else {
        String::new()
    };
    let next = if block.is_empty() {
        strip_block(&existing)
    } else {
        upsert_block(&existing, &block)
    };

    let wrote = next != existing;
    if wrote {
        let shown = path.to_string_lossy().to_string();
        persist_agent_system_instructions(agent_type, &next, Some(&shown))
            .map_err(|err| AppCommandError::io_error(err.to_string()))?;
    }

    Ok(IndexOutcome {
        skipped: false,
        entries: if block.is_empty() {
            0
        } else {
            block.lines().filter(|line| line.starts_with("- `")).count()
        },
        wrote,
    })
}

/// Rebuild every built-in agent this build may write for. One agent failing
/// (an unreadable file, a directory that vanished) never stops the others.
pub(crate) async fn rebuild_all(conn: &DatabaseConnection) {
    for agent_type in crate::models::agent::BUILTIN_AGENT_TYPES {
        match rebuild_for_agent(conn, *agent_type).await {
            Ok(outcome) if outcome.wrote && outcome.entries > 0 => {
                tracing::info!(
                    "[SkillsIndex] {} updated ({} skills)",
                    agent_type.as_wire(),
                    outcome.entries
                );
            }
            Ok(outcome) if outcome.wrote => {
                tracing::info!("[SkillsIndex] {} cleared", agent_type.as_wire());
            }
            Ok(_) => {}
            Err(err) => {
                tracing::warn!("[SkillsIndex] {} rebuild failed: {err}", agent_type.as_wire());
            }
        }
    }
}

/// Debounced rebuild, for the `skills://changed` listener: a pack install emits
/// one event per skill, and only the last of a burst should do the work.
///
/// `tauri-runtime` only: the sidecar binaries (`codeg-mcp`, `codeg-cli`, the
/// computer helper) link this module without the Tauri crate at all.
#[cfg(feature = "tauri-runtime")]
pub(crate) async fn schedule_rebuild(conn: DatabaseConnection) {
    let tick = REBUILD_TICK.fetch_add(1, Ordering::SeqCst) + 1;
    // `tokio`'s `time` feature is not enabled for this crate, so the wait runs
    // on the blocking pool instead of buying a feature just for a debounce.
    let _ = tauri::async_runtime::spawn_blocking(|| std::thread::sleep(REBUILD_DEBOUNCE)).await;
    if REBUILD_TICK.load(Ordering::SeqCst) != tick {
        return;
    }
    rebuild_all(&conn).await;
}

/// Whether `agent_type` has an instructions file codeg may manage. Exposed for
/// the settings toggle so the UI can hide an unusable switch.
pub(crate) fn is_supported(agent_type: AgentType) -> bool {
    agent_system_instructions_path(agent_type).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(name: &str, description: Option<&str>, path: &str) -> AgentSkillItem {
        AgentSkillItem {
            id: name.to_string(),
            name: name.to_string(),
            scope: AgentSkillScope::Global,
            layout: crate::acp::types::AgentSkillLayout::SkillDirectory,
            path: path.to_string(),
            description: description.map(str::to_string),
            read_only: false,
            link_target: None,
            owner: crate::acp::types::AgentSkillOwner::Agent,
            pack: None,
            codeg_copy: false,
            plugin: None,
        }
    }

    #[test]
    fn renders_one_line_per_skill_sorted_by_name() {
        let items = vec![
            item("zeta", Some("last"), "/s/zeta"),
            item("alpha", Some("first"), "/s/alpha"),
            item("nobody", None, "/s/nobody"),
        ];
        let block = render_skills_index(&items);
        assert!(block.starts_with(BLOCK_BEGIN));
        assert!(block.ends_with(BLOCK_END));
        let rows: Vec<&str> = block
            .lines()
            .filter(|line| line.starts_with("- `"))
            .collect();
        assert_eq!(rows.len(), 3);
        assert!(rows[0].starts_with("- `alpha` — first"));
        assert!(rows[0].ends_with("（/s/alpha）"));
        assert_eq!(rows[1], "- `nobody`（/s/nobody）");
        assert!(rows[2].starts_with("- `zeta` — last"));
    }

    #[test]
    fn empty_input_renders_nothing() {
        assert!(render_skills_index(&[]).is_empty());
    }

    #[test]
    fn truncates_a_long_description_by_chars() {
        let long = "技".repeat(300);
        let block = render_skills_index(&[item("s", Some(&long), "/s/s")]);
        let row = block
            .lines()
            .find(|line| line.starts_with("- `"))
            .expect("row");
        assert!(row.contains(&"技".repeat(MAX_DESCRIPTION_CHARS)));
        assert!(!row.contains(&"技".repeat(MAX_DESCRIPTION_CHARS + 1)));
    }

    #[test]
    fn caps_the_whole_block_and_says_how_many_were_dropped() {
        let items: Vec<AgentSkillItem> = (0..400)
            .map(|index| {
                item(
                    &format!("skill-{index:03}"),
                    Some(&"x".repeat(MAX_DESCRIPTION_CHARS)),
                    "/s/skill",
                )
            })
            .collect();
        let block = render_skills_index(&items);
        assert!(block.len() <= MAX_BLOCK_BYTES, "{}", block.len());
        assert!(block.contains("(truncated,"));
    }

    #[test]
    fn appends_to_a_file_without_a_block() {
        let block = render_skills_index(&[item("a", Some("d"), "/s/a")]);
        let existing = "# Notes\n\nhand written\n";
        let next = upsert_block(existing, &block);
        assert!(next.starts_with(existing), "user text must stay untouched");
        assert!(next.contains("codeg:skills-index:begin"));
    }

    #[test]
    fn upsert_is_idempotent() {
        let block = render_skills_index(&[item("a", Some("d"), "/s/a")]);
        let once = upsert_block("# Notes\n", &block);
        let twice = upsert_block(&once, &block);
        assert_eq!(once, twice);
    }

    #[test]
    fn replaces_only_the_first_block() {
        let block = render_skills_index(&[item("a", Some("d"), "/s/a")]);
        // A second, hand-copied block must survive untouched.
        let existing = format!("# Notes\n\n{block}\nand a second copy:\n\n{block}\n");
        let next = upsert_block(&existing, &block);
        assert_eq!(next.matches(BLOCK_BEGIN).count(), 2);
        assert_eq!(next.matches(BLOCK_END).count(), 2);
        // The first copy was replaced with itself — bytes unchanged overall.
        assert_eq!(next, existing);
    }

    #[test]
    fn upsert_then_strip_restores_the_original_bytes() {
        let block = render_skills_index(&[item("a", Some("d"), "/s/a")]);
        for original in [
            String::new(),
            "# Notes\n".to_string(),
            "# Notes\n\nhand written\n\nmore\n".to_string(),
            "trailing spaces   \n".to_string(),
        ] {
            let with_block = upsert_block(&original, &block);
            assert_ne!(with_block, original);
            assert_eq!(strip_block(&with_block), original, "{original:?}");
        }
    }

    #[test]
    fn a_begin_marker_without_an_end_is_plain_text() {
        let block = render_skills_index(&[item("a", Some("d"), "/s/a")]);
        let existing = format!("{BLOCK_BEGIN}\nuser wrote this\n");
        let next = upsert_block(&existing, &block);
        // The stray marker stays, and a real block is appended after it.
        assert!(next.starts_with(&existing));
        assert_eq!(next.matches(BLOCK_END).count(), 1);
        // Strip removes only the real block, leaving the stray marker.
        assert_eq!(strip_block(&next), existing);
    }

    #[test]
    fn a_marker_lookalike_with_inner_text_is_not_a_block() {
        let block = render_skills_index(&[item("a", Some("d"), "/s/a")]);
        let existing = "before\n<!-- codeg:skills-index:begin-ish -->\nafter\n";
        let next = upsert_block(existing, &block);
        assert!(strip_block(&next) == existing);
    }

    #[test]
    fn empty_block_strips() {
        let block = render_skills_index(&[item("a", Some("d"), "/s/a")]);
        let with_block = upsert_block("# Notes\n", &block);
        assert_eq!(upsert_block(&with_block, ""), "# Notes\n");
    }

    #[test]
    fn agents_without_an_instructions_file_are_unsupported() {
        // `Cursor` and `Hermes` are the documented `None` cases.
        assert!(!is_supported(AgentType::Cursor));
        assert!(!is_supported(AgentType::Hermes));
        assert!(is_supported(AgentType::ClaudeCode));
    }
}
