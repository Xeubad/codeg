//! Project Lead (Scheme B) team lifecycle, editable handoff cards,
//! single-agent sub-session orchestration, and 3-way delegation dedup.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use sea_orm::{
    ActiveModelTrait,
    ActiveValue::{NotSet, Set},
    ColumnTrait, ConnectionTrait, DatabaseConnection, EntityTrait, QueryFilter, QueryOrder, QuerySelect,
    TransactionTrait,
};
use serde::{Deserialize, Serialize};

use super::templates::{
    preview_template_upgrade, template_by_key, TemplateUpgradePreview, TEAM_TEMPLATE_VERSION,
};
use crate::app_error::AppCommandError;
use crate::db::error::DbError;
use crate::db::entities::folder::{self, FolderKind};
use crate::db::entities::personal_agent;
use crate::db::entities::personal_agent_dispatch;
use crate::db::entities::personal_agent_plan::{self, PlanState};
use crate::db::entities::personal_agent_plan_step::{self, StepState, TargetKind};
use crate::db::entities::plan_step_subsession::{self, SubsessionPhase, SubsessionStatus};
use crate::db::entities::project_handoff::{self, HandoffState};
use crate::db::entities::project_team;
use crate::db::entities::project_team_member;
use crate::db::entities::work_task::{self, WorkTaskStatus};
use crate::personal_agent::clock;

/// Default maximum parallel write tasks / implement subsessions allowed per project.
pub const DEFAULT_MAX_PARALLEL_WRITE_TASKS: usize = 2;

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

// ── Project Team Views & Requests ───────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectTeamMemberView {
    pub id: i32,
    pub team_id: i32,
    pub role_key: String,
    pub display_name: String,
    pub nickname: Option<String>,
    pub avatar_json: Option<String>,
    pub duties: String,
    pub non_goals: String,
    pub work_instructions: String,
    pub bot_id: Option<i32>,
    /// `true` once mapped to a global assistant; `false` means `待配置`.
    pub configured: bool,
    pub enabled: bool,
    pub template_version: i32,
    pub custom_edited: bool,
    pub sort_order: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectTeamView {
    pub id: i32,
    pub folder_id: i32,
    pub folder_name: Option<String>,
    pub folder_path: Option<String>,
    pub folder_path_snapshot: String,
    pub path_changed: bool,
    pub enabled: bool,
    pub lead_bot_id: i32,
    pub template_version: i32,
    pub members: Vec<ProjectTeamMemberView>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct EnableProjectTeamRequest {
    pub folder_id: i32,
    pub lead_bot_id: i32,
    /// Only these template role keys are seeded; never forces all 6 members.
    #[serde(default)]
    pub role_keys: Vec<String>,
    #[serde(default)]
    pub enabled: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpsertTeamMemberRequest {
    pub folder_id: i32,
    #[serde(default)]
    pub member_id: Option<i32>,
    pub role_key: String,
    pub display_name: String,
    #[serde(default)]
    pub nickname: Option<String>,
    #[serde(default)]
    pub avatar_json: Option<String>,
    pub duties: String,
    pub non_goals: String,
    pub work_instructions: String,
    #[serde(default)]
    pub bot_id: Option<i32>,
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub sort_order: Option<i32>,
    #[serde(default)]
    pub custom_edited: Option<bool>,
}

/// Verified project-scoped dispatch target returned by [`validate_team_member_dispatch`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValidatedTeamMemberDispatch {
    pub team_id: i32,
    pub folder_id: i32,
    pub member_id: i32,
    pub role_key: String,
    pub template_version: i32,
    pub bot_id: i32,
    pub display_name: String,
    pub work_instructions: String,
}

fn to_member_view(m: project_team_member::Model) -> ProjectTeamMemberView {
    let configured = m.bot_id.is_some();
    ProjectTeamMemberView {
        id: m.id,
        team_id: m.team_id,
        role_key: m.role_key,
        display_name: m.display_name,
        nickname: m.nickname,
        avatar_json: m.avatar_json,
        duties: m.duties,
        non_goals: m.non_goals,
        work_instructions: m.work_instructions,
        bot_id: m.bot_id,
        configured,
        enabled: m.enabled,
        template_version: m.template_version,
        custom_edited: m.custom_edited,
        sort_order: m.sort_order,
        created_at: m.created_at,
        updated_at: m.updated_at,
    }
}

async fn validate_regular_root_folder(
    conn: &impl ConnectionTrait,
    folder_id: i32,
) -> Result<folder::Model, AppCommandError> {
    let f = folder::Entity::find_by_id(folder_id)
        .one(conn)
        .await.db()?
        .ok_or_else(|| AppCommandError::not_found(format!("project folder #{folder_id} not found")))?;
    if f.deleted_at.is_some() {
        return Err(AppCommandError::invalid_input(format!(
            "project folder #{folder_id} has been deleted"
        )));
    }
    if f.kind != FolderKind::Regular || f.parent_id.is_some() {
        return Err(AppCommandError::invalid_input(format!(
            "folder #{folder_id} is not a top-level regular project folder"
        )));
    }
    Ok(f)
}

async fn validate_live_bot(
    conn: &impl ConnectionTrait,
    bot_id: i32,
) -> Result<personal_agent::Model, AppCommandError> {
    let bot = personal_agent::Entity::find_by_id(bot_id)
        .one(conn)
        .await.db()?
        .ok_or_else(|| AppCommandError::not_found(format!("assistant #{bot_id} not found")))?;
    if bot.deleted_at.is_some() {
        return Err(AppCommandError::invalid_input(format!(
            "assistant #{bot_id} has been deleted"
        )));
    }
    Ok(bot)
}

async fn build_team_view(
    conn: &DatabaseConnection,
    team: project_team::Model,
) -> Result<ProjectTeamView, AppCommandError> {
    let folder = folder::Entity::find_by_id(team.folder_id).one(conn).await.db()?;
    let (folder_name, folder_path, path_changed) = match folder {
        Some(f) if f.deleted_at.is_none() => {
            let changed = f.path != team.folder_path_snapshot;
            (Some(f.name), Some(f.path), changed)
        }
        Some(f) => (Some(f.name), Some(f.path), true),
        None => (None, None, true),
    };

    let members = project_team_member::Entity::find()
        .filter(project_team_member::Column::TeamId.eq(team.id))
        .order_by_asc(project_team_member::Column::SortOrder)
        .order_by_asc(project_team_member::Column::Id)
        .all(conn)
        .await.db()?
        .into_iter()
        .map(to_member_view)
        .collect();

    Ok(ProjectTeamView {
        id: team.id,
        folder_id: team.folder_id,
        folder_name,
        folder_path,
        folder_path_snapshot: team.folder_path_snapshot,
        path_changed,
        enabled: team.enabled,
        lead_bot_id: team.lead_bot_id,
        template_version: team.template_version,
        members,
        created_at: team.created_at,
        updated_at: team.updated_at,
    })
}

/// Read the project team for `folder_id` with zero model calls.
pub async fn get_project_team(
    conn: &DatabaseConnection,
    folder_id: i32,
) -> Result<Option<ProjectTeamView>, AppCommandError> {
    let Some(team) = project_team::Entity::find()
        .filter(project_team::Column::FolderId.eq(folder_id))
        .one(conn)
        .await.db()?
    else {
        return Ok(None);
    };
    Ok(Some(build_team_view(conn, team).await?))
}

/// List all enabled/configured project teams.
pub async fn list_project_teams(
    conn: &DatabaseConnection,
) -> Result<Vec<ProjectTeamView>, AppCommandError> {
    let teams = project_team::Entity::find()
        .order_by_asc(project_team::Column::Id)
        .all(conn)
        .await.db()?;
    let mut views = Vec::with_capacity(teams.len());
    for team in teams {
        views.push(build_team_view(conn, team).await?);
    }
    Ok(views)
}

/// Enable (or update) a project team strictly bound to `folder_id`.
/// Seeds ONLY the requested `role_keys` (never forces all 6 default roles).
/// Never auto-enables any other project.
pub async fn enable_project_team(
    conn: &DatabaseConnection,
    req: EnableProjectTeamRequest,
) -> Result<ProjectTeamView, AppCommandError> {
    let folder = validate_regular_root_folder(conn, req.folder_id).await?;
    validate_live_bot(conn, req.lead_bot_id).await?;

    let mut unique_keys = Vec::new();
    let mut seen = HashSet::new();
    for raw in req.role_keys {
        let key = raw.trim().to_string();
        if key.is_empty() {
            return Err(AppCommandError::invalid_input("role_key cannot be empty"));
        }
        if template_by_key(&key).is_none() {
            return Err(AppCommandError::invalid_input(format!(
                "unknown team role template: {key}"
            )));
        }
        if seen.insert(key.clone()) {
            unique_keys.push(key);
        }
    }

    let now = now_utc();
    let enabled = req.enabled.unwrap_or(true);
    let txn = conn.begin().await.db()?;

    let team = if let Some(existing) = project_team::Entity::find()
        .filter(project_team::Column::FolderId.eq(req.folder_id))
        .one(&txn)
        .await.db()?
    {
        let mut active: project_team::ActiveModel = existing.into();
        active.folder_path_snapshot = Set(folder.path.clone());
        active.enabled = Set(enabled);
        active.lead_bot_id = Set(req.lead_bot_id);
        active.updated_at = Set(now);
        active.update(&txn).await.db()?
    } else {
        project_team::ActiveModel {
            id: NotSet,
            folder_id: Set(req.folder_id),
            folder_path_snapshot: Set(folder.path.clone()),
            enabled: Set(enabled),
            lead_bot_id: Set(req.lead_bot_id),
            template_version: Set(TEAM_TEMPLATE_VERSION),
            created_at: Set(now),
            updated_at: Set(now),
        }
        .insert(&txn)
        .await.db()?
    };

    for key in unique_keys {
        let exists = project_team_member::Entity::find()
            .filter(project_team_member::Column::TeamId.eq(team.id))
            .filter(project_team_member::Column::RoleKey.eq(&key))
            .one(&txn)
            .await.db()?;
        if exists.is_none() {
            if let Some(tmpl) = template_by_key(&key) {
                project_team_member::ActiveModel {
                    id: NotSet,
                    team_id: Set(team.id),
                    role_key: Set(tmpl.role_key),
                    display_name: Set(tmpl.display_name),
                    nickname: Set(None),
                    avatar_json: Set(None),
                    duties: Set(tmpl.duties),
                    non_goals: Set(tmpl.non_goals),
                    work_instructions: Set(tmpl.work_instructions),
                    bot_id: Set(None),
                    enabled: Set(true),
                    template_version: Set(tmpl.template_version),
                    custom_edited: Set(false),
                    sort_order: Set(tmpl.sort_order),
                    created_at: Set(now),
                    updated_at: Set(now),
                }
                .insert(&txn)
                .await.db()?;
            }
        }
    }

    txn.commit().await.db()?;

    get_project_team(conn, req.folder_id)
        .await?
        .ok_or_else(|| AppCommandError::database_error("enabled project team could not be reloaded"))
}

/// Swap the Project Lead for `folder_id`.
/// Updates ONLY `project_team.lead_bot_id`; existing `personal_agent_plan` rows
/// keep their original `bot_id` and are NEVER migrated.
pub async fn swap_project_lead(
    conn: &DatabaseConnection,
    folder_id: i32,
    new_lead_bot_id: i32,
) -> Result<ProjectTeamView, AppCommandError> {
    let team = project_team::Entity::find()
        .filter(project_team::Column::FolderId.eq(folder_id))
        .one(conn)
        .await.db()?
        .ok_or_else(|| {
            AppCommandError::not_found(format!("project team for folder #{folder_id} not found"))
        })?;
    validate_live_bot(conn, new_lead_bot_id).await?;

    let mut active: project_team::ActiveModel = team.into();
    active.lead_bot_id = Set(new_lead_bot_id);
    active.updated_at = Set(now_utc());
    let updated = active.update(conn).await.db()?;

    build_team_view(conn, updated).await
}

/// Create or edit a project team member within `req.folder_id`'s team.
pub async fn upsert_team_member(
    conn: &DatabaseConnection,
    req: UpsertTeamMemberRequest,
) -> Result<ProjectTeamMemberView, AppCommandError> {
    let team = project_team::Entity::find()
        .filter(project_team::Column::FolderId.eq(req.folder_id))
        .one(conn)
        .await.db()?
        .ok_or_else(|| {
            AppCommandError::not_found(format!(
                "project team for folder #{} not found",
                req.folder_id
            ))
        })?;

    let role_key = req.role_key.trim().to_string();
    let display_name = req.display_name.trim().to_string();
    if role_key.is_empty() {
        return Err(AppCommandError::invalid_input("role_key cannot be empty"));
    }
    if display_name.is_empty() {
        return Err(AppCommandError::invalid_input(
            "display_name cannot be empty",
        ));
    }
    if let Some(bot_id) = req.bot_id {
        validate_live_bot(conn, bot_id).await?;
    }

    let now = now_utc();

    let existing = if let Some(member_id) = req.member_id {
        let row = project_team_member::Entity::find_by_id(member_id)
            .one(conn)
            .await.db()?
            .ok_or_else(|| {
                AppCommandError::not_found(format!("team member #{member_id} not found"))
            })?;
        if row.team_id != team.id {
            return Err(AppCommandError::invalid_input(format!(
                "team member #{member_id} does not belong to folder #{}",
                req.folder_id
            )));
        }
        Some(row)
    } else {
        project_team_member::Entity::find()
            .filter(project_team_member::Column::TeamId.eq(team.id))
            .filter(project_team_member::Column::RoleKey.eq(&role_key))
            .one(conn)
            .await.db()?
    };

    let saved = if let Some(row) = existing {
        let content_changed = row.display_name != display_name
            || row.duties != req.duties
            || row.non_goals != req.non_goals
            || row.work_instructions != req.work_instructions;
        let next_custom_edited = req
            .custom_edited
            .unwrap_or(row.custom_edited || content_changed);
        let next_enabled = req.enabled.unwrap_or(row.enabled);
        let next_sort = req.sort_order.unwrap_or(row.sort_order);

        let mut active: project_team_member::ActiveModel = row.into();
        active.role_key = Set(role_key);
        active.display_name = Set(display_name);
        active.nickname = Set(req.nickname);
        active.avatar_json = Set(req.avatar_json);
        active.duties = Set(req.duties);
        active.non_goals = Set(req.non_goals);
        active.work_instructions = Set(req.work_instructions);
        active.bot_id = Set(req.bot_id);
        active.enabled = Set(next_enabled);
        active.custom_edited = Set(next_custom_edited);
        active.sort_order = Set(next_sort);
        active.updated_at = Set(now);
        active.update(conn).await.db()?
    } else {
        let custom_edited = req.custom_edited.unwrap_or(true);
        project_team_member::ActiveModel {
            id: NotSet,
            team_id: Set(team.id),
            role_key: Set(role_key),
            display_name: Set(display_name),
            nickname: Set(req.nickname),
            avatar_json: Set(req.avatar_json),
            duties: Set(req.duties),
            non_goals: Set(req.non_goals),
            work_instructions: Set(req.work_instructions),
            bot_id: Set(req.bot_id),
            enabled: Set(req.enabled.unwrap_or(true)),
            template_version: Set(TEAM_TEMPLATE_VERSION),
            custom_edited: Set(custom_edited),
            sort_order: Set(req.sort_order.unwrap_or(100)),
            created_at: Set(now),
            updated_at: Set(now),
        }
        .insert(conn)
        .await.db()?
    };

    Ok(to_member_view(saved))
}

/// Enable or disable a project team member. NEVER deletes or mutates global `personal_agent`.
pub async fn set_member_enabled(
    conn: &DatabaseConnection,
    folder_id: i32,
    member_id: i32,
    enabled: bool,
) -> Result<ProjectTeamMemberView, AppCommandError> {
    let team = project_team::Entity::find()
        .filter(project_team::Column::FolderId.eq(folder_id))
        .one(conn)
        .await.db()?
        .ok_or_else(|| {
            AppCommandError::not_found(format!("project team for folder #{folder_id} not found"))
        })?;
    let row = project_team_member::Entity::find_by_id(member_id)
        .one(conn)
        .await.db()?
        .ok_or_else(|| AppCommandError::not_found(format!("team member #{member_id} not found")))?;
    if row.team_id != team.id {
        return Err(AppCommandError::invalid_input(format!(
            "team member #{member_id} does not belong to folder #{folder_id}"
        )));
    }
    let mut active: project_team_member::ActiveModel = row.into();
    active.enabled = Set(enabled);
    active.updated_at = Set(now_utc());
    let updated = active.update(conn).await.db()?;
    Ok(to_member_view(updated))
}

/// Delete a project team member row ONLY. NEVER deletes the global `personal_agent` row.
pub async fn delete_team_member(
    conn: &DatabaseConnection,
    folder_id: i32,
    member_id: i32,
) -> Result<bool, AppCommandError> {
    let team = project_team::Entity::find()
        .filter(project_team::Column::FolderId.eq(folder_id))
        .one(conn)
        .await.db()?
        .ok_or_else(|| {
            AppCommandError::not_found(format!("project team for folder #{folder_id} not found"))
        })?;
    let Some(row) = project_team_member::Entity::find_by_id(member_id)
        .one(conn)
        .await.db()?
    else {
        return Ok(false);
    };
    if row.team_id != team.id {
        return Err(AppCommandError::invalid_input(format!(
            "team member #{member_id} does not belong to folder #{folder_id}"
        )));
    }
    let res = project_team_member::Entity::delete_by_id(member_id)
        .exec(conn)
        .await.db()?;
    Ok(res.rows_affected > 0)
}

/// Acknowledge a moved project path by updating `folder_path_snapshot` to the current path.
pub async fn confirm_team_path_change(
    conn: &DatabaseConnection,
    folder_id: i32,
) -> Result<ProjectTeamView, AppCommandError> {
    let folder = validate_regular_root_folder(conn, folder_id).await?;
    let team = project_team::Entity::find()
        .filter(project_team::Column::FolderId.eq(folder_id))
        .one(conn)
        .await.db()?
        .ok_or_else(|| {
            AppCommandError::not_found(format!("project team for folder #{folder_id} not found"))
        })?;
    let mut active: project_team::ActiveModel = team.into();
    active.folder_path_snapshot = Set(folder.path);
    active.updated_at = Set(now_utc());
    let updated = active.update(conn).await.db()?;
    build_team_view(conn, updated).await
}

/// Preview built-in template updates for a project team without overwriting custom edits.
pub async fn preview_team_template_upgrade(
    conn: &DatabaseConnection,
    folder_id: i32,
) -> Result<TemplateUpgradePreview, AppCommandError> {
    let team = project_team::Entity::find()
        .filter(project_team::Column::FolderId.eq(folder_id))
        .one(conn)
        .await.db()?
        .ok_or_else(|| {
            AppCommandError::not_found(format!("project team for folder #{folder_id} not found"))
        })?;
    let members = project_team_member::Entity::find()
        .filter(project_team_member::Column::TeamId.eq(team.id))
        .order_by_asc(project_team_member::Column::SortOrder)
        .order_by_asc(project_team_member::Column::Id)
        .all(conn)
        .await.db()?;
    Ok(preview_template_upgrade(&team, &members))
}

/// Server-side enforcement of project boundary, enabled flags, path snapshot
/// integrity, and member assistant configuration (`bot_id.is_some()`).
pub async fn validate_team_member_dispatch(
    conn: &impl ConnectionTrait,
    folder_id: i32,
    member_id: i32,
) -> Result<ValidatedTeamMemberDispatch, AppCommandError> {
    let folder = validate_regular_root_folder(conn, folder_id).await?;
    let team = project_team::Entity::find()
        .filter(project_team::Column::FolderId.eq(folder_id))
        .one(conn)
        .await.db()?
        .ok_or_else(|| {
            AppCommandError::invalid_input(format!(
                "project team is not enabled for folder #{folder_id}"
            ))
        })?;

    if !team.enabled {
        return Err(AppCommandError::invalid_input(format!(
            "project team for folder #{folder_id} is disabled"
        )));
    }
    if folder.path != team.folder_path_snapshot {
        return Err(AppCommandError::invalid_input(format!(
            "project path changed for folder #{folder_id}; confirm path change before dispatching"
        )));
    }

    let member = project_team_member::Entity::find_by_id(member_id)
        .one(conn)
        .await.db()?
        .ok_or_else(|| AppCommandError::not_found(format!("team member #{member_id} not found")))?;

    if member.team_id != team.id {
        return Err(AppCommandError::invalid_input(format!(
            "cross-project boundary violation: team member #{member_id} does not belong to folder #{folder_id}"
        )));
    }
    if !member.enabled {
        return Err(AppCommandError::invalid_input(format!(
            "team member '{}' (#{member_id}) is disabled",
            member.display_name
        )));
    }
    let bot_id = member.bot_id.ok_or_else(|| {
        AppCommandError::invalid_input(format!(
            "team member '{}' (#{member_id}) is unconfigured (待配置)",
            member.display_name
        ))
    })?;
    validate_live_bot(conn, bot_id).await?;

    Ok(ValidatedTeamMemberDispatch {
        team_id: team.id,
        folder_id,
        member_id: member.id,
        role_key: member.role_key,
        template_version: member.template_version,
        bot_id,
        display_name: member.display_name,
        work_instructions: member.work_instructions,
    })
}

// ── Editable Handoff Card & Scheme B Idempotent Draft Creation ──────────────

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandoffDelta {
    pub previous_version: i32,
    pub changed_fields: Vec<String>,
    pub added_constraints: Vec<String>,
    pub removed_constraints: Vec<String>,
    pub added_non_goals: Vec<String>,
    pub removed_non_goals: Vec<String>,
    pub added_acceptance: Vec<String>,
    pub removed_acceptance: Vec<String>,
    pub added_allowed_materials: Vec<String>,
    pub removed_allowed_materials: Vec<String>,
    pub added_approval_scope: Vec<String>,
    pub removed_approval_scope: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectHandoffView {
    pub id: i32,
    pub handoff_uid: String,
    pub version: i32,
    pub folder_id: i32,
    pub source_bot_id: Option<i32>,
    pub source_row_id: Option<i32>,
    pub target_lead_bot_id: i32,
    pub title: String,
    pub goal: String,
    pub constraints: Vec<String>,
    pub non_goals: Vec<String>,
    pub acceptance: Vec<String>,
    pub allowed_materials: Vec<String>,
    pub approval_scope: Vec<String>,
    pub plan_id: Option<i32>,
    pub state: HandoffState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delta: Option<HandoffDelta>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpsertHandoffRequest {
    pub folder_id: i32,
    pub handoff_uid: String,
    #[serde(default)]
    pub version: Option<i32>,
    #[serde(default)]
    pub source_bot_id: Option<i32>,
    #[serde(default)]
    pub source_row_id: Option<i32>,
    #[serde(default)]
    pub target_lead_bot_id: Option<i32>,
    pub title: String,
    pub goal: String,
    #[serde(default)]
    pub constraints: Vec<String>,
    #[serde(default)]
    pub non_goals: Vec<String>,
    #[serde(default)]
    pub acceptance: Vec<String>,
    #[serde(default)]
    pub allowed_materials: Vec<String>,
    #[serde(default)]
    pub approval_scope: Vec<String>,
    #[serde(default)]
    pub state: Option<HandoffState>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct HandoffPlanStepInput {
    pub title: String,
    pub prompt: String,
    #[serde(default)]
    pub member_id: Option<i32>,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub deliverable: Option<String>,
    #[serde(default)]
    pub done_when: Option<String>,
    #[serde(default)]
    pub depends_on: Vec<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcceptHandoffDraftResult {
    pub handoff: ProjectHandoffView,
    pub plan_id: i32,
    pub plan_bot_id: i32,
    pub plan_state: PlanState,
    pub created: bool,
}

fn parse_string_list(raw: &str) -> Vec<String> {
    serde_json::from_str(raw).unwrap_or_default()
}

fn diff_lists(prev: &[String], next: &[String]) -> (Vec<String>, Vec<String>) {
    let prev_set: HashSet<&str> = prev.iter().map(String::as_str).collect();
    let next_set: HashSet<&str> = next.iter().map(String::as_str).collect();
    let added = next
        .iter()
        .filter(|item| !prev_set.contains(item.as_str()))
        .cloned()
        .collect();
    let removed = prev
        .iter()
        .filter(|item| !next_set.contains(item.as_str()))
        .cloned()
        .collect();
    (added, removed)
}

fn compute_handoff_delta(
    prev: &project_handoff::Model,
    curr: &project_handoff::Model,
) -> HandoffDelta {
    let prev_constraints = parse_string_list(&prev.constraints_json);
    let curr_constraints = parse_string_list(&curr.constraints_json);
    let prev_non_goals = parse_string_list(&prev.non_goals_json);
    let curr_non_goals = parse_string_list(&curr.non_goals_json);
    let prev_acceptance = parse_string_list(&prev.acceptance_json);
    let curr_acceptance = parse_string_list(&curr.acceptance_json);
    let prev_materials = parse_string_list(&prev.allowed_materials_json);
    let curr_materials = parse_string_list(&curr.allowed_materials_json);
    let prev_approval = parse_string_list(&prev.approval_scope_json);
    let curr_approval = parse_string_list(&curr.approval_scope_json);

    let (added_constraints, removed_constraints) = diff_lists(&prev_constraints, &curr_constraints);
    let (added_non_goals, removed_non_goals) = diff_lists(&prev_non_goals, &curr_non_goals);
    let (added_acceptance, removed_acceptance) = diff_lists(&prev_acceptance, &curr_acceptance);
    let (added_allowed_materials, removed_allowed_materials) =
        diff_lists(&prev_materials, &curr_materials);
    let (added_approval_scope, removed_approval_scope) =
        diff_lists(&prev_approval, &curr_approval);

    let mut changed_fields = Vec::new();
    if prev.title != curr.title {
        changed_fields.push("title".into());
    }
    if prev.goal != curr.goal {
        changed_fields.push("goal".into());
    }
    if !added_constraints.is_empty() || !removed_constraints.is_empty() {
        changed_fields.push("constraints".into());
    }
    if !added_non_goals.is_empty() || !removed_non_goals.is_empty() {
        changed_fields.push("non_goals".into());
    }
    if !added_acceptance.is_empty() || !removed_acceptance.is_empty() {
        changed_fields.push("acceptance".into());
    }
    if !added_allowed_materials.is_empty() || !removed_allowed_materials.is_empty() {
        changed_fields.push("allowed_materials".into());
    }
    if !added_approval_scope.is_empty() || !removed_approval_scope.is_empty() {
        changed_fields.push("approval_scope".into());
    }

    HandoffDelta {
        previous_version: prev.version,
        changed_fields,
        added_constraints,
        removed_constraints,
        added_non_goals,
        removed_non_goals,
        added_acceptance,
        removed_acceptance,
        added_allowed_materials,
        removed_allowed_materials,
        added_approval_scope,
        removed_approval_scope,
    }
}

async fn to_handoff_view(
    conn: &DatabaseConnection,
    row: project_handoff::Model,
) -> Result<ProjectHandoffView, AppCommandError> {
    let delta = if row.version > 1 {
        let prev = project_handoff::Entity::find()
            .filter(project_handoff::Column::FolderId.eq(row.folder_id))
            .filter(project_handoff::Column::HandoffUid.eq(&row.handoff_uid))
            .filter(project_handoff::Column::Version.lt(row.version))
            .order_by_desc(project_handoff::Column::Version)
            .one(conn)
            .await.db()?;
        prev.map(|p| compute_handoff_delta(&p, &row))
    } else {
        None
    };

    Ok(ProjectHandoffView {
        id: row.id,
        handoff_uid: row.handoff_uid,
        version: row.version,
        folder_id: row.folder_id,
        source_bot_id: row.source_bot_id,
        source_row_id: row.source_row_id,
        target_lead_bot_id: row.target_lead_bot_id,
        title: row.title,
        goal: row.goal,
        constraints: parse_string_list(&row.constraints_json),
        non_goals: parse_string_list(&row.non_goals_json),
        acceptance: parse_string_list(&row.acceptance_json),
        allowed_materials: parse_string_list(&row.allowed_materials_json),
        approval_scope: parse_string_list(&row.approval_scope_json),
        plan_id: row.plan_id,
        state: row.state,
        delta,
        created_at: row.created_at,
        updated_at: row.updated_at,
    })
}

/// Create or update an editable handoff card.
/// Duplicate `(folder_id, handoff_uid, version)` is idempotent (reuses existing row).
/// When `version > 1`, computes `HandoffDelta` against the previous version.
pub async fn upsert_handoff(
    conn: &DatabaseConnection,
    req: UpsertHandoffRequest,
) -> Result<ProjectHandoffView, AppCommandError> {
    validate_regular_root_folder(conn, req.folder_id).await?;

    let handoff_uid = req.handoff_uid.trim().to_string();
    let title = req.title.trim().to_string();
    let goal = req.goal.trim().to_string();
    if handoff_uid.is_empty() {
        return Err(AppCommandError::invalid_input(
            "handoff_uid cannot be empty",
        ));
    }
    if title.is_empty() {
        return Err(AppCommandError::invalid_input("title cannot be empty"));
    }
    if goal.is_empty() {
        return Err(AppCommandError::invalid_input("goal cannot be empty"));
    }

    let version = req.version.unwrap_or(1);
    if version < 1 {
        return Err(AppCommandError::invalid_input("version must be >= 1"));
    }

    if let Some(src_bot_id) = req.source_bot_id {
        validate_live_bot(conn, src_bot_id).await?;
    }

    let target_lead_bot_id = match req.target_lead_bot_id {
        Some(id) => {
            validate_live_bot(conn, id).await?;
            id
        }
        None => {
            let team = project_team::Entity::find()
                .filter(project_team::Column::FolderId.eq(req.folder_id))
                .one(conn)
                .await.db()?
                .ok_or_else(|| {
                    AppCommandError::invalid_input(format!(
                        "project team for folder #{} not found; specify target_lead_bot_id or enable team first",
                        req.folder_id
                    ))
                })?;
            validate_live_bot(conn, team.lead_bot_id).await?;
            team.lead_bot_id
        }
    };

    let constraints_json = serde_json::to_string(&req.constraints).unwrap_or_else(|_| "[]".into());
    let non_goals_json = serde_json::to_string(&req.non_goals).unwrap_or_else(|_| "[]".into());
    let acceptance_json = serde_json::to_string(&req.acceptance).unwrap_or_else(|_| "[]".into());
    let allowed_materials_json =
        serde_json::to_string(&req.allowed_materials).unwrap_or_else(|_| "[]".into());
    let approval_scope_json =
        serde_json::to_string(&req.approval_scope).unwrap_or_else(|_| "[]".into());

    let now = now_utc();
    let txn = conn.begin().await.db()?;

    let saved = if let Some(existing) = project_handoff::Entity::find()
        .filter(project_handoff::Column::FolderId.eq(req.folder_id))
        .filter(project_handoff::Column::HandoffUid.eq(&handoff_uid))
        .filter(project_handoff::Column::Version.eq(version))
        .one(&txn)
        .await.db()?
    {
        if existing.state == HandoffState::Accepted && existing.plan_id.is_some() {
            // Idempotent reuse: an accepted handoff stays immutable with its linked plan.
            existing
        } else {
            let next_state = req.state.unwrap_or(existing.state);
            let mut active: project_handoff::ActiveModel = existing.into();
            active.target_lead_bot_id = Set(target_lead_bot_id);
            active.title = Set(title);
            active.goal = Set(goal);
            active.constraints_json = Set(constraints_json);
            active.non_goals_json = Set(non_goals_json);
            active.acceptance_json = Set(acceptance_json);
            active.allowed_materials_json = Set(allowed_materials_json);
            active.approval_scope_json = Set(approval_scope_json);
            active.state = Set(next_state);
            active.updated_at = Set(now);
            active.update(&txn).await.db()?
        }
    } else {
        if version > 1 {
            // Mark earlier unaccepted versions of this handoff as superseded.
            let priors = project_handoff::Entity::find()
                .filter(project_handoff::Column::FolderId.eq(req.folder_id))
                .filter(project_handoff::Column::HandoffUid.eq(&handoff_uid))
                .filter(project_handoff::Column::Version.lt(version))
                .filter(
                    project_handoff::Column::State
                        .is_in([HandoffState::Draft, HandoffState::HandedOff]),
                )
                .all(&txn)
                .await.db()?;
            for prior in priors {
                let mut active: project_handoff::ActiveModel = prior.into();
                active.state = Set(HandoffState::Superseded);
                active.updated_at = Set(now);
                active.update(&txn).await.db()?;
            }
        }

        project_handoff::ActiveModel {
            id: NotSet,
            handoff_uid: Set(handoff_uid),
            version: Set(version),
            folder_id: Set(req.folder_id),
            source_bot_id: Set(req.source_bot_id),
            source_row_id: Set(req.source_row_id),
            target_lead_bot_id: Set(target_lead_bot_id),
            title: Set(title),
            goal: Set(goal),
            constraints_json: Set(constraints_json),
            non_goals_json: Set(non_goals_json),
            acceptance_json: Set(acceptance_json),
            allowed_materials_json: Set(allowed_materials_json),
            approval_scope_json: Set(approval_scope_json),
            plan_id: Set(None),
            state: Set(req.state.unwrap_or(HandoffState::HandedOff)),
            created_at: Set(now),
            updated_at: Set(now),
        }
        .insert(&txn)
        .await.db()?
    };

    txn.commit().await.db()?;
    to_handoff_view(conn, saved).await
}

/// Accept a Scheme B handoff card and create a **`PlanState::Draft`** plan
/// owned by the Project Lead (`team.lead_bot_id`).
///
/// Idempotent: calling again on a handoff that already linked a `plan_id`
/// returns the existing plan without creating duplicates or triggering execution.
pub async fn accept_handoff_to_draft_plan(
    conn: &DatabaseConnection,
    handoff_id: i32,
    steps: Vec<HandoffPlanStepInput>,
) -> Result<AcceptHandoffDraftResult, AppCommandError> {
    let handoff = project_handoff::Entity::find_by_id(handoff_id)
        .one(conn)
        .await.db()?
        .ok_or_else(|| AppCommandError::not_found(format!("handoff #{handoff_id} not found")))?;

    if let Some(existing_plan_id) = handoff.plan_id {
        let plan = personal_agent_plan::Entity::find_by_id(existing_plan_id)
            .one(conn)
            .await.db()?
            .ok_or_else(|| {
                AppCommandError::not_found(format!(
                    "linked plan #{existing_plan_id} for handoff #{handoff_id} not found"
                ))
            })?;
        let view = to_handoff_view(conn, handoff).await?;
        return Ok(AcceptHandoffDraftResult {
            handoff: view,
            plan_id: plan.id,
            plan_bot_id: plan.bot_id,
            plan_state: plan.state,
            created: false,
        });
    }

    if matches!(
        handoff.state,
        HandoffState::Canceled | HandoffState::Superseded
    ) {
        return Err(AppCommandError::invalid_input(format!(
            "handoff #{handoff_id} cannot be accepted in state {:?}",
            handoff.state
        )));
    }

    if steps.is_empty() {
        return Err(AppCommandError::invalid_input(
            "handoff requires a member step",
        ));
    }
    let txn = conn.begin().await.db()?;
    let current = project_handoff::Entity::find_by_id(handoff_id)
        .one(&txn)
        .await.db()?
        .ok_or_else(|| AppCommandError::not_found(format!("handoff #{handoff_id} not found")))?;
    if let Some(existing_plan_id) = current.plan_id {
        txn.rollback().await.db()?;
        let plan = personal_agent_plan::Entity::find_by_id(existing_plan_id)
            .one(conn)
            .await.db()?
            .ok_or_else(|| {
                AppCommandError::not_found(format!("linked plan #{existing_plan_id} not found"))
            })?;
        let view = to_handoff_view(conn, current).await?;
        return Ok(AcceptHandoffDraftResult {
            handoff: view,
            plan_id: plan.id,
            plan_bot_id: plan.bot_id,
            plan_state: plan.state,
            created: false,
        });
    }
    if current != handoff {
        return Err(AppCommandError::invalid_input(
            "handoff changed, refresh before accepting",
        ));
    }
    let team = project_team::Entity::find()
        .filter(project_team::Column::FolderId.eq(current.folder_id))
        .one(&txn)
        .await
        .db()?
        .ok_or_else(|| {
            AppCommandError::invalid_input("enable the project team before accepting")
        })?;
    validate_live_bot(&txn, team.lead_bot_id).await?;
    // Resolve all roles against the same snapshot as the draft insert. Missing
    // bindings must never turn an assignment into work for the plan owner.
    let mut instructions = String::new();
    for (label, raw) in [
        ("Constraints", &current.constraints_json),
        ("Non-goals", &current.non_goals_json),
        ("Allowed materials", &current.allowed_materials_json),
        ("Approval scope", &current.approval_scope_json),
    ] {
        let items: Vec<String> = serde_json::from_str(raw).map_err(|_| {
            AppCommandError::invalid_input(format!("Invalid handoff field: {label}"))
        })?;
        if !items.is_empty() {
            instructions.push_str(&format!("\n\n{label}:\n- {}", items.join("\n- ")));
        }
    }
    let has_task = steps.iter().any(|s| s.mode.as_deref().unwrap_or("task") == "task");
    let mut resolved_steps = Vec::with_capacity(steps.len());
    for (idx, step) in steps.into_iter().enumerate() {
        let title = step.title.trim().to_string();
        let prompt = step.prompt.trim().to_string();
        if title.is_empty() || prompt.is_empty() {
            return Err(AppCommandError::invalid_input(
                "each plan step must have non-empty title and prompt",
            ));
        }
        let member_id = step.member_id.ok_or_else(|| {
            AppCommandError::invalid_input(format!("step {} requires a project member", idx + 1))
        })?;
        let member = validate_team_member_dispatch(&txn, current.folder_id, member_id).await?;
        let target_kind = if member.bot_id == team.lead_bot_id {
            TargetKind::Own
        } else {
            TargetKind::Bot
        };
        resolved_steps.push((
            (idx + 1) as i32,
            title,
            target_kind,
            member.bot_id,
            member.display_name,
            step.mode.or_else(|| Some("task".into())),
            step.deliverable,
            format!("{prompt}{instructions}"),
            step.done_when,
            step.depends_on,
        ));
    }

    // Capture one checkout for all task steps, after validating the project path.
    let baseline = if has_task {
        crate::personal_agent::plans::git_baseline_of_folder(&team.folder_path_snapshot).await
    } else {
        None
    };
    let now = now_utc();
    let plan = personal_agent_plan::ActiveModel {
        id: NotSet,
        bot_id: Set(team.lead_bot_id),
        title: Set(current.title.clone()),
        goal: Set(Some(current.goal.clone())),
        state: Set(PlanState::Draft),
        notice_id: Set(None),
        origin_batch_id: Set(None),
        for_input: Set(Some(format!(
            "handoff:{}:v{}",
            current.handoff_uid, current.version
        ))),
        origin_bot_id: Set(current.source_bot_id),
        origin_row_id: Set(current.source_row_id),
        thread_id: Set(None),
        stuck_reason: Set(None),
        changes: Set("[]".into()),
        told: Set(None),
        started_at: Set(None),
        ended_at: Set(None),
        created_at: Set(now),
        updated_at: Set(now),
    }
    .insert(&txn)
    .await.db()?;

    for (seq, title, target_kind, target_id, target_name, mode, deliverable, prompt, done_when, deps) in
        resolved_steps
    {
        let base = baseline.as_ref().filter(|_| mode.as_deref() == Some("task"));
        personal_agent_plan_step::ActiveModel {
            id: NotSet,
            plan_id: Set(plan.id),
            seq: Set(seq),
            title: Set(title),
            target_kind: Set(target_kind),
            target_id: Set(target_id),
            target_name: Set(target_name),
            mode: Set(mode),
            project_id: Set(Some(current.folder_id)),
            deliverable: Set(deliverable),
            prompt: Set(prompt),
            done_when: Set(done_when),
            depends_on: Set(serde_json::to_string(&deps).unwrap_or_else(|_| "[]".into())),
            state: Set(StepState::Pending),
            confirmed: Set(false),
            work_snapshot: Set(None),
            base_branch: Set(base.map(|(branch, _, _)| branch.clone())),
            base_sha: Set(base.map(|(_, sha, _)| sha.clone())),
            base_dirty: Set(base.is_some_and(|(_, _, dirty)| *dirty)),
            dispatch_id: Set(None),
            message_id: Set(None),
            attempt: Set(0),
            failures: Set(0),
            result: Set(None),
            error: Set(None),
            started_at: Set(None),
            ended_at: Set(None),
            created_at: Set(now),
            updated_at: Set(now),
        }
        .insert(&txn)
        .await.db()?;
    }

    let mut active: project_handoff::ActiveModel = current.into();
    active.target_lead_bot_id = Set(team.lead_bot_id);
    active.plan_id = Set(Some(plan.id));
    active.state = Set(HandoffState::Accepted);
    active.updated_at = Set(now);
    let updated_handoff = active.update(&txn).await.db()?;

    txn.commit().await.db()?;

    let view = to_handoff_view(conn, updated_handoff).await?;
    Ok(AcceptHandoffDraftResult {
        handoff: view,
        plan_id: plan.id,
        plan_bot_id: plan.bot_id,
        plan_state: plan.state,
        created: true,
    })
}

/// List handoff cards, optionally filtered by `folder_id`.
pub async fn list_handoffs(
    conn: &DatabaseConnection,
    folder_id_opt: Option<i32>,
) -> Result<Vec<ProjectHandoffView>, AppCommandError> {
    let mut query = project_handoff::Entity::find();
    if let Some(fid) = folder_id_opt {
        query = query.filter(project_handoff::Column::FolderId.eq(fid));
    }
    let rows = query
        .order_by_desc(project_handoff::Column::Id)
        .all(conn)
        .await.db()?;
    let mut views = Vec::with_capacity(rows.len());
    for row in rows {
        views.push(to_handoff_view(conn, row).await?);
    }
    Ok(views)
}

/// Get a single handoff card by primary key.
pub async fn get_handoff(
    conn: &DatabaseConnection,
    id: i32,
) -> Result<Option<ProjectHandoffView>, AppCommandError> {
    let Some(row) = project_handoff::Entity::find_by_id(id).one(conn).await.db()? else {
        return Ok(None);
    };
    Ok(Some(to_handoff_view(conn, row).await?))
}

// ── Single-Agent Sub-Session Orchestration ──────────────────────────────────

#[derive(Debug, Clone, Deserialize)]
pub struct StartSubsessionRequest {
    pub plan_id: i32,
    pub step_id: i32,
    #[serde(default)]
    pub dispatch_id: Option<i32>,
    #[serde(default)]
    pub member_id: Option<i32>,
    pub phase: SubsessionPhase,
    #[serde(default)]
    pub conversation_id: Option<i32>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FinishSubsessionRequest {
    pub id: i32,
    pub status: SubsessionStatus,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub diff_ref: Option<String>,
    #[serde(default)]
    pub command_results: Option<Vec<serde_json::Value>>,
    #[serde(default)]
    pub unverified: Option<Vec<String>>,
    #[serde(default)]
    pub input_tokens: i64,
    #[serde(default)]
    pub output_tokens: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubsessionView {
    pub id: i32,
    pub plan_id: i32,
    pub step_id: i32,
    pub dispatch_id: Option<i32>,
    pub member_id: Option<i32>,
    pub phase: SubsessionPhase,
    pub conversation_id: Option<i32>,
    pub status: SubsessionStatus,
    pub summary: Option<String>,
    pub diff_ref: Option<String>,
    pub command_results: Vec<serde_json::Value>,
    pub unverified: Vec<String>,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepSubsessionSummary {
    pub plan_id: i32,
    pub step_id: i32,
    pub subsessions: Vec<SubsessionView>,
    pub total_input_tokens: i64,
    pub total_output_tokens: i64,
    pub total_tokens: i64,
}

fn to_subsession_view(m: plan_step_subsession::Model) -> SubsessionView {
    let command_results = m
        .command_results_json
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok())
        .unwrap_or_default();
    let unverified = m
        .unverified_json
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok())
        .unwrap_or_default();
    SubsessionView {
        id: m.id,
        plan_id: m.plan_id,
        step_id: m.step_id,
        dispatch_id: m.dispatch_id,
        member_id: m.member_id,
        phase: m.phase,
        conversation_id: m.conversation_id,
        status: m.status,
        summary: m.summary,
        diff_ref: m.diff_ref,
        command_results,
        unverified,
        input_tokens: m.input_tokens,
        output_tokens: m.output_tokens,
        created_at: m.created_at,
        updated_at: m.updated_at,
    }
}

/// Count currently active write tasks / running `implement` subsessions on a
/// project (`folder_id`), without double-counting an active `work_task` and a
/// running `implement` subsession sharing the same `dispatch_id`.
pub async fn count_active_write_tasks(
    conn: &DatabaseConnection,
    folder_id: i32,
) -> Result<usize, AppCommandError> {
    let active_tasks = work_task::Entity::find()
        .filter(work_task::Column::FolderId.eq(folder_id))
        .filter(work_task::Column::DeletedAt.is_null())
        .filter(work_task::Column::Status.is_in([
            WorkTaskStatus::Queued,
            WorkTaskStatus::Preparing,
            WorkTaskStatus::Running,
            WorkTaskStatus::AwaitingInput,
            WorkTaskStatus::Merging,
        ]))
        .all(conn)
        .await.db()?;

    let mut counted_dispatches: HashSet<i32> = HashSet::new();
    let mut total = active_tasks.len();
    for task in &active_tasks {
        if let Some(did) = task.personal_agent_dispatch_id {
            counted_dispatches.insert(did);
        }
    }

    let running_implements = plan_step_subsession::Entity::find()
        .filter(plan_step_subsession::Column::Phase.eq(SubsessionPhase::Implement))
        .filter(plan_step_subsession::Column::Status.eq(SubsessionStatus::Running))
        .all(conn)
        .await.db()?;

    if !running_implements.is_empty() {
        let step_ids: Vec<i32> = running_implements.iter().map(|s| s.step_id).collect();
        let steps = personal_agent_plan_step::Entity::find()
            .filter(personal_agent_plan_step::Column::Id.is_in(step_ids))
            .all(conn)
            .await.db()?;
        let step_folders: HashMap<i32, Option<i32>> =
            steps.into_iter().map(|s| (s.id, s.project_id)).collect();

        for sub in running_implements {
            let sub_folder = match step_folders.get(&sub.step_id).copied().flatten() {
                Some(fid) => Some(fid),
                None => match sub.dispatch_id {
                    Some(did) => personal_agent_dispatch::Entity::find_by_id(did)
                        .one(conn)
                        .await.db()?
                        .and_then(|d| d.folder_id),
                    None => None,
                },
            };
            if sub_folder == Some(folder_id) {
                if let Some(did) = sub.dispatch_id {
                    if !counted_dispatches.insert(did) {
                        continue;
                    }
                }
                total += 1;
            }
        }
    }

    Ok(total)
}

/// Start a short verifiable phase (`investigate | implement | verify | review`)
/// on an existing `(plan_id, step_id, dispatch_id)` WITHOUT creating a new `WorkTask`.
///
/// Enforces:
/// 1. Loop detection: 2 consecutive identical failure summaries on `(step_id, phase)` blocks blind retry.
/// 2. 1 writer per worktree: rejects a second `Running` `implement` sub-session on the same dispatch/step.
/// 3. Default max 2 parallel write tasks per project (`DEFAULT_MAX_PARALLEL_WRITE_TASKS`).
pub async fn start_subsession(
    conn: &DatabaseConnection,
    req: StartSubsessionRequest,
) -> Result<SubsessionView, AppCommandError> {
    let step = personal_agent_plan_step::Entity::find_by_id(req.step_id)
        .one(conn)
        .await.db()?
        .ok_or_else(|| {
            AppCommandError::not_found(format!("plan step #{} not found", req.step_id))
        })?;
    if step.plan_id != req.plan_id {
        return Err(AppCommandError::invalid_input(format!(
            "plan step #{} does not belong to plan #{}",
            req.step_id, req.plan_id
        )));
    }

    let folder_id = match step.project_id {
        Some(fid) => Some(fid),
        None => match req.dispatch_id {
            Some(did) => personal_agent_dispatch::Entity::find_by_id(did)
                .one(conn)
                .await.db()?
                .and_then(|d| d.folder_id),
            None => None,
        },
    };

    if let Some(member_id) = req.member_id {
        let fid = folder_id.ok_or_else(|| {
            AppCommandError::invalid_input(
                "member_id requires a step or dispatch bound to a project folder_id",
            )
        })?;
        validate_team_member_dispatch(conn, fid, member_id).await?;
    }

    // 1. Loop detection: 2 consecutive identical failures on the same (step_id, phase).
    let last_two = plan_step_subsession::Entity::find()
        .filter(plan_step_subsession::Column::StepId.eq(req.step_id))
        .filter(plan_step_subsession::Column::Phase.eq(req.phase))
        .order_by_desc(plan_step_subsession::Column::Id)
        .limit(2)
        .all(conn)
        .await.db()?;
    if last_two.len() == 2
        && last_two[0].status == SubsessionStatus::Failed
        && last_two[1].status == SubsessionStatus::Failed
    {
        let s0 = last_two[0].summary.as_deref().map(str::trim).unwrap_or("");
        let s1 = last_two[1].summary.as_deref().map(str::trim).unwrap_or("");
        if !s0.is_empty() && s0 == s1 {
            return Err(AppCommandError::invalid_input(format!(
                "loop_detected: 2 identical failures ({s0}); root-cause analysis required before retrying"
            )));
        }
    }

    // 2 & 3. Write-phase guards: 1 writer per worktree + max 2 parallel write tasks per project.
    if req.phase == SubsessionPhase::Implement {
        let existing_writer = if let Some(did) = req.dispatch_id {
            plan_step_subsession::Entity::find()
                .filter(plan_step_subsession::Column::DispatchId.eq(did))
                .filter(plan_step_subsession::Column::Phase.eq(SubsessionPhase::Implement))
                .filter(plan_step_subsession::Column::Status.eq(SubsessionStatus::Running))
                .one(conn)
                .await.db()?
        } else {
            plan_step_subsession::Entity::find()
                .filter(plan_step_subsession::Column::PlanId.eq(req.plan_id))
                .filter(plan_step_subsession::Column::StepId.eq(req.step_id))
                .filter(plan_step_subsession::Column::Phase.eq(SubsessionPhase::Implement))
                .filter(plan_step_subsession::Column::Status.eq(SubsessionStatus::Running))
                .one(conn)
                .await.db()?
        };
        if existing_writer.is_some() {
            return Err(AppCommandError::invalid_input(
                "worktree_writer_conflict: only 1 running implement sub-session is allowed per dispatch/worktree",
            ));
        }

        if let Some(fid) = folder_id {
            // Check whether this dispatch already owns an active work_task slot on `fid`.
            let dispatch_already_counted = match req.dispatch_id {
                Some(did) => work_task::Entity::find()
                    .filter(work_task::Column::FolderId.eq(fid))
                    .filter(work_task::Column::DeletedAt.is_null())
                    .filter(work_task::Column::PersonalAgentDispatchId.eq(did))
                    .filter(work_task::Column::Status.is_in([
                        WorkTaskStatus::Queued,
                        WorkTaskStatus::Preparing,
                        WorkTaskStatus::Running,
                        WorkTaskStatus::AwaitingInput,
                        WorkTaskStatus::Merging,
                    ]))
                    .one(conn)
                    .await.db()?
                    .is_some(),
                None => false,
            };

            if !dispatch_already_counted {
                let active_writes = count_active_write_tasks(conn, fid).await?;
                if active_writes >= DEFAULT_MAX_PARALLEL_WRITE_TASKS {
                    return Err(AppCommandError::invalid_input(format!(
                        "parallel_write_limit_exceeded: project folder #{fid} already has {active_writes} active write tasks (limit {DEFAULT_MAX_PARALLEL_WRITE_TASKS})"
                    )));
                }
            }
        }
    }

    let now = now_utc();
    let inserted = plan_step_subsession::ActiveModel {
        id: NotSet,
        plan_id: Set(req.plan_id),
        step_id: Set(req.step_id),
        dispatch_id: Set(req.dispatch_id),
        member_id: Set(req.member_id),
        phase: Set(req.phase),
        conversation_id: Set(req.conversation_id),
        status: Set(SubsessionStatus::Running),
        summary: Set(None),
        diff_ref: Set(None),
        command_results_json: Set(None),
        unverified_json: Set(None),
        input_tokens: Set(0),
        output_tokens: Set(0),
        created_at: Set(now),
        updated_at: Set(now),
    }
    .insert(conn)
    .await.db()?;

    Ok(to_subsession_view(inserted))
}

/// Settle a sub-session with its verifiable output and exact token usage.
pub async fn finish_subsession(
    conn: &DatabaseConnection,
    req: FinishSubsessionRequest,
) -> Result<SubsessionView, AppCommandError> {
    if req.status == SubsessionStatus::Running {
        return Err(AppCommandError::invalid_input(
            "finish_subsession requires a terminal status (done, failed, or canceled)",
        ));
    }
    let existing = plan_step_subsession::Entity::find_by_id(req.id)
        .one(conn)
        .await.db()?
        .ok_or_else(|| AppCommandError::not_found(format!("subsession #{} not found", req.id)))?;

    let command_results_json = req
        .command_results
        .map(|v| serde_json::to_string(&v).unwrap_or_else(|_| "[]".into()));
    let unverified_json = req
        .unverified
        .map(|v| serde_json::to_string(&v).unwrap_or_else(|_| "[]".into()));

    let mut active: plan_step_subsession::ActiveModel = existing.into();
    active.status = Set(req.status);
    active.summary = Set(req.summary);
    active.diff_ref = Set(req.diff_ref);
    active.command_results_json = Set(command_results_json);
    active.unverified_json = Set(unverified_json);
    active.input_tokens = Set(req.input_tokens.max(0));
    active.output_tokens = Set(req.output_tokens.max(0));
    active.updated_at = Set(now_utc());
    let updated = active.update(conn).await.db()?;

    Ok(to_subsession_view(updated))
}

/// Return all sub-sessions for `(plan_id, step_id)` plus the total summed
/// `input_tokens` and `output_tokens` across ALL sub-sessions (never just the
/// longest session).
pub async fn subsession_summary(
    conn: &DatabaseConnection,
    plan_id: i32,
    step_id: i32,
) -> Result<StepSubsessionSummary, AppCommandError> {
    let rows = plan_step_subsession::Entity::find()
        .filter(plan_step_subsession::Column::PlanId.eq(plan_id))
        .filter(plan_step_subsession::Column::StepId.eq(step_id))
        .order_by_asc(plan_step_subsession::Column::Id)
        .all(conn)
        .await.db()?;

    let mut total_input: i64 = 0;
    let mut total_output: i64 = 0;
    let mut subsessions = Vec::with_capacity(rows.len());

    for row in rows {
        total_input = total_input.saturating_add(row.input_tokens.max(0));
        total_output = total_output.saturating_add(row.output_tokens.max(0));
        subsessions.push(to_subsession_view(row));
    }

    Ok(StepSubsessionSummary {
        plan_id,
        step_id,
        subsessions,
        total_input_tokens: total_input,
        total_output_tokens: total_output,
        total_tokens: total_input.saturating_add(total_output),
    })
}

// ── 3 Delegation Types & Strict (kind, stable_id) Deduplication ─────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DelegationKind {
    NativeSubagent,
    SessionDelegation,
    ProjectTeamDispatch,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DelegationItem {
    pub kind: DelegationKind,
    pub stable_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// Deduplicate delegation items strictly by `(kind, stable_id)` — NEVER by `name`.
pub fn dedup_delegations(items: Vec<DelegationItem>) -> Vec<DelegationItem> {
    let mut seen: HashSet<(DelegationKind, String)> = HashSet::with_capacity(items.len());
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        if seen.insert((item.kind, item.stable_id.clone())) {
            out.push(item);
        }
    }
    out
}
