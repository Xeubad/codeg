//! Deterministic Project Workbench summary & zero-model event sync deduplicator.
//!
//! Hard invariants:
//! - **Zero model calls**: every summary is derived purely from SQLite tables.
//! - **Strict `folder_id` isolation**: same-name projects (`folder_id: A` vs
//!   `folder_id: B`) never share plans, dispatches, work tasks, members, or
//!   evidence.
//! - **Honest verification evidence**: `evidence_verified` is `false` whenever
//!   supporting `work_task` / `personal_agent_verification` evidence is missing,
//!   unverified, or failed — UI renders `待核实` / `Needs verification`.
//! - **Deterministic sync deduplication**: routine progress updates are silent
//!   (0 alerts, 0 model calls, 0 dispatches) and duplicate `(plan_id, step_seq,
//!   dispatch_id, round, event_id)` keys are ignored idempotently.

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{DateTime, Utc};
use sea_orm::{ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, QueryOrder};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::app_error::AppCommandError;
use crate::db::entities::folder::{self, FolderKind};
use crate::db::entities::personal_agent;
use crate::db::entities::personal_agent_dispatch::{self, DispatchState};
use crate::db::entities::personal_agent_plan::{self, PlanState};
use crate::db::entities::personal_agent_plan_step::{self, StepState, TargetKind};
use crate::db::entities::personal_agent_verification::{
    self, CheckVerdict, VerificationState,
};
use crate::db::entities::plan_step_subsession::{self, SubsessionStatus};
use crate::db::entities::project_handoff::HandoffState;
use crate::db::entities::project_team;
use crate::db::entities::work_task::{self, WorkTaskStatus};
use crate::db::error::DbError;
use crate::personal_agent::clock;
use crate::personal_agent::team::service::{
    self as team_service, ProjectHandoffView, ProjectTeamView,
};

trait DbResultExt<T> {
    fn db(self) -> Result<T, AppCommandError>;
}

impl<T> DbResultExt<T> for Result<T, sea_orm::DbErr> {
    fn db(self) -> Result<T, AppCommandError> {
        self.map_err(|e| AppCommandError::from(DbError::from(e)))
    }
}

fn sha256_fingerprint<T: Serialize>(value: &T) -> String {
    let bytes = serde_json::to_vec(value).unwrap_or_default();
    let digest = Sha256::digest(&bytes);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

// ── Workbench Views ──────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkbenchProjectSummary {
    pub folder_id: i32,
    pub name: String,
    pub path: String,
    pub git_branch: Option<String>,
    pub team_enabled: bool,
    pub lead_bot_id: Option<i32>,
    pub running_count: usize,
    pub pending_decision_count: usize,
    pub blocker_count: usize,
    pub delivered_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkbenchDecisionItem {
    pub id: String,
    pub folder_id: i32,
    /// `handoff_draft` | `plan_draft` | `step_confirm` | `review_task` | `acceptance_asked`
    pub kind: String,
    pub title: String,
    pub summary: Option<String>,
    pub plan_id: Option<i32>,
    pub step_seq: Option<i32>,
    pub handoff_id: Option<i32>,
    pub dispatch_id: Option<i32>,
    pub work_task_id: Option<i32>,
    pub conversation_id: Option<i32>,
    pub worktree_folder_id: Option<i32>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkbenchHomeView {
    pub projects: Vec<WorkbenchProjectSummary>,
    pub active_handoffs: Vec<ProjectHandoffView>,
    pub pending_decisions: Vec<WorkbenchDecisionItem>,
    pub last_synced_at: DateTime<Utc>,
    pub sync_fingerprint: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkbenchProjectHeader {
    pub folder_id: i32,
    pub name: String,
    pub path: String,
    pub git_branch: Option<String>,
    pub path_changed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkbenchMemberRunStatus {
    Pending,
    Running,
    Delivered,
    Idle,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkbenchStopTarget {
    pub owner_bot_id: i32,
    pub dispatch_id: i32,
    pub updated_at: DateTime<Utc>,
    pub run_seq: Option<i32>,
    pub task_updated_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkbenchMemberStatus {
    pub member_id: i32,
    pub role_key: String,
    pub display_name: String,
    pub nickname: Option<String>,
    pub bot_id: Option<i32>,
    pub enabled: bool,
    pub configured: bool,
    pub status: WorkbenchMemberRunStatus,
    pub active_dispatch_id: Option<i32>,
    pub stop_target: Option<WorkbenchStopTarget>,
    pub active_work_task_id: Option<i32>,
    pub active_conversation_id: Option<i32>,
    pub active_worktree_folder_id: Option<i32>,
    pub has_unread: bool,
    pub run_finished: bool,
    pub acceptance_passed: bool,
    pub duties: String,
    pub non_goals: String,
    pub work_instructions: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkbenchPlanStepItem {
    pub id: i32,
    pub seq: i32,
    pub title: String,
    pub target_kind: TargetKind,
    pub target_id: i32,
    pub target_name: String,
    pub mode: Option<String>,
    pub project_id: Option<i32>,
    pub depends_on: Vec<i32>,
    pub state: StepState,
    pub confirmed: bool,
    pub dispatch_id: Option<i32>,
    pub work_task_id: Option<i32>,
    pub conversation_id: Option<i32>,
    pub worktree_folder_id: Option<i32>,
    pub subsession_count: usize,
    pub subsession_total_tokens: i64,
    pub error: Option<String>,
    pub result: Option<String>,
    pub base_branch: Option<String>,
    pub base_sha: Option<String>,
    pub base_dirty: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkbenchPlanItem {
    pub id: i32,
    pub bot_id: i32,
    pub title: String,
    pub goal: Option<String>,
    pub state: PlanState,
    pub stuck_reason: Option<String>,
    pub steps: Vec<WorkbenchPlanStepItem>,
    pub done_steps: usize,
    pub total_steps: usize,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkbenchBlockerItem {
    pub id: String,
    pub folder_id: i32,
    /// `step_failed` | `plan_stuck` | `task_failed` | `dispatch_failed`
    /// | `path_changed` | `branch_drift` | `config_drift` | `loop_detected`
    /// | `unreadable_config`
    pub kind: String,
    pub title: String,
    pub detail: String,
    pub plan_id: Option<i32>,
    pub step_seq: Option<i32>,
    pub dispatch_id: Option<i32>,
    pub work_task_id: Option<i32>,
    pub conversation_id: Option<i32>,
    pub worktree_folder_id: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkbenchDeliveryItem {
    pub work_task_id: Option<i32>,
    pub dispatch_id: Option<i32>,
    pub conversation_id: Option<i32>,
    pub worktree_folder_id: Option<i32>,
    pub title: String,
    pub status: String,
    pub files_changed: Option<i32>,
    pub additions: Option<i32>,
    pub deletions: Option<i32>,
    pub acceptance_state: Option<String>,
    /// `false` when supporting `work_task` or verification evidence is missing
    /// or unverified; the UI badges these deliveries as `待核实`.
    pub evidence_verified: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectWorkbenchView {
    pub project: WorkbenchProjectHeader,
    pub team: Option<ProjectTeamView>,
    pub members: Vec<WorkbenchMemberStatus>,
    pub handoffs: Vec<ProjectHandoffView>,
    pub plans: Vec<WorkbenchPlanItem>,
    pub pending_decisions: Vec<WorkbenchDecisionItem>,
    pub blockers: Vec<WorkbenchBlockerItem>,
    pub deliveries: Vec<WorkbenchDeliveryItem>,
    pub last_synced_at: DateTime<Utc>,
    pub sync_fingerprint: String,
}

// ── Deterministic Aggregation Helpers ───────────────────────────────────────

fn verification_state_str(s: VerificationState) -> &'static str {
    match s {
        VerificationState::Checking => "checking",
        VerificationState::Deciding => "deciding",
        VerificationState::Asked => "asked",
        VerificationState::Accepted => "accepted",
        VerificationState::Revised => "revised",
        VerificationState::Stale => "stale",
        VerificationState::Void => "void",
        VerificationState::Changed => "changed",
    }
}

fn work_task_status_str(s: WorkTaskStatus) -> &'static str {
    match s {
        WorkTaskStatus::Todo => "todo",
        WorkTaskStatus::Queued => "queued",
        WorkTaskStatus::Preparing => "preparing",
        WorkTaskStatus::Running => "running",
        WorkTaskStatus::AwaitingInput => "awaiting_input",
        WorkTaskStatus::Review => "review",
        WorkTaskStatus::Merging => "merging",
        WorkTaskStatus::Done => "done",
        WorkTaskStatus::Failed => "failed",
        WorkTaskStatus::Canceled => "canceled",
    }
}

fn dispatch_state_str(s: DispatchState) -> &'static str {
    match s {
        DispatchState::Queued => "queued",
        DispatchState::Running => "running",
        DispatchState::WaitingInput => "waiting_input",
        DispatchState::Review => "review",
        DispatchState::Completed => "completed",
        DispatchState::Failed => "failed",
        DispatchState::Canceled => "canceled",
        DispatchState::Interrupted => "interrupted",
        DispatchState::HandedOver => "handed_over",
    }
}

fn preflight_passed(raw: Option<&str>) -> bool {
    let Some(raw) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return false;
    };
    let Ok(val) = serde_json::from_str::<serde_json::Value>(raw) else {
        return false;
    };
    val.get("passed").and_then(|v| v.as_bool()) == Some(true)
        || val.get("ok").and_then(|v| v.as_bool()) == Some(true)
        || val.get("status").and_then(|v| v.as_str()) == Some("passed")
        || val.get("exit_code").and_then(|v| v.as_i64()) == Some(0)
}

fn verification_passes_strictly(v: &personal_agent_verification::Model) -> bool {
    v.state == VerificationState::Accepted
        && !v.accepted_unverified
        && !v.unchecked
        && v.check_verdict == Some(CheckVerdict::Pass)
        && v.check_evidence
            .as_deref()
            .map(str::trim)
            .is_some_and(|e| !e.is_empty())
}

fn task_has_verified_evidence(
    task: Option<&work_task::Model>,
    latest_verification: Option<&personal_agent_verification::Model>,
) -> bool {
    if let Some(v) = latest_verification {
        return verification_passes_strictly(v);
    }
    let Some(t) = task else {
        return false;
    };
    let has_summary = t
        .result_summary
        .as_deref()
        .map(str::trim)
        .is_some_and(|s| !s.is_empty());
    let has_git_or_preflight_artifact = t.files_changed.is_some()
        || t.merge_commit
            .as_deref()
            .map(str::trim)
            .is_some_and(|s| !s.is_empty())
        || preflight_passed(t.preflight.as_deref());
    let accepted_status = t.status == WorkTaskStatus::Done
        || (t.status == WorkTaskStatus::Review && t.verdict.as_deref() == Some("success"));
    accepted_status && has_summary && has_git_or_preflight_artifact
}

async fn load_regular_root_folder(
    conn: &DatabaseConnection,
    folder_id: i32,
) -> Result<folder::Model, AppCommandError> {
    let f = folder::Entity::find_by_id(folder_id)
        .one(conn)
        .await
        .db()?
        .ok_or_else(|| {
            AppCommandError::not_found(format!("project folder #{folder_id} not found"))
        })?;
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

/// Build the deterministic project-scoped workbench snapshot for `folder_id`.
/// Performs zero model calls and enforces strict `folder_id` isolation.
pub async fn build_project_workbench(
    conn: &DatabaseConnection,
    folder_id: i32,
) -> Result<ProjectWorkbenchView, AppCommandError> {
    let f = load_regular_root_folder(conn, folder_id).await?;
    let team = team_service::get_project_team(conn, folder_id).await?;
    let path_changed = team.as_ref().is_some_and(|t| t.path_changed);

    let project = WorkbenchProjectHeader {
        folder_id: f.id,
        name: f.name.clone(),
        path: f.path.clone(),
        git_branch: f.git_branch.clone(),
        path_changed,
    };

    // 1. Project-scoped handoffs (strictly filtered by folder_id)
    let handoffs = team_service::list_handoffs(conn, Some(folder_id)).await?;
    let handoff_plan_ids: HashSet<i32> = handoffs.iter().filter_map(|h| h.plan_id).collect();

    // 2. Project-scoped dispatches (strictly filtered by folder_id)
    let dispatches = personal_agent_dispatch::Entity::find()
        .filter(personal_agent_dispatch::Column::FolderId.eq(folder_id))
        .order_by_desc(personal_agent_dispatch::Column::UpdatedAt)
        .order_by_desc(personal_agent_dispatch::Column::Id)
        .all(conn)
        .await
        .db()?;
    let dispatch_by_id: HashMap<i32, &personal_agent_dispatch::Model> =
        dispatches.iter().map(|d| (d.id, d)).collect();

    // 3. Project-scoped work tasks (strictly filtered by folder_id & not deleted)
    let tasks = work_task::Entity::find()
        .filter(work_task::Column::FolderId.eq(folder_id))
        .filter(work_task::Column::DeletedAt.is_null())
        .order_by_desc(work_task::Column::UpdatedAt)
        .order_by_desc(work_task::Column::Id)
        .all(conn)
        .await
        .db()?;
    let task_by_id: HashMap<i32, &work_task::Model> = tasks.iter().map(|t| (t.id, t)).collect();
    let task_by_dispatch_id: HashMap<i32, &work_task::Model> = tasks
        .iter()
        .filter_map(|t| t.personal_agent_dispatch_id.map(|did| (did, t)))
        .collect();

    // 4. Verifications scoped ONLY to dispatches belonging to this folder_id
    let dispatch_ids: Vec<i32> = dispatches.iter().map(|d| d.id).collect();
    let verifications = if dispatch_ids.is_empty() {
        Vec::new()
    } else {
        personal_agent_verification::Entity::find()
            .filter(personal_agent_verification::Column::DispatchId.is_in(dispatch_ids))
            .order_by_desc(personal_agent_verification::Column::Round)
            .order_by_desc(personal_agent_verification::Column::Id)
            .all(conn)
            .await
            .db()?
    };
    let mut latest_verification_by_dispatch: HashMap<i32, &personal_agent_verification::Model> =
        HashMap::new();
    for v in &verifications {
        latest_verification_by_dispatch.entry(v.dispatch_id).or_insert(v);
    }

    // 5. Plans strictly belonging to this folder_id via:
    //    (a) project_handoff.plan_id where handoff.folder_id == folder_id
    //    (b) personal_agent_plan_step.project_id == folder_id
    let direct_steps = personal_agent_plan_step::Entity::find()
        .filter(personal_agent_plan_step::Column::ProjectId.eq(folder_id))
        .all(conn)
        .await
        .db()?;
    let mut project_plan_ids: HashSet<i32> = handoff_plan_ids.clone();
    for s in &direct_steps {
        project_plan_ids.insert(s.plan_id);
    }

    let plan_id_list: Vec<i32> = project_plan_ids.iter().copied().collect();
    let plan_models = if plan_id_list.is_empty() {
        Vec::new()
    } else {
        personal_agent_plan::Entity::find()
            .filter(personal_agent_plan::Column::Id.is_in(plan_id_list.clone()))
            .order_by_desc(personal_agent_plan::Column::UpdatedAt)
            .order_by_desc(personal_agent_plan::Column::Id)
            .all(conn)
            .await
            .db()?
    };

    let all_plan_steps = if plan_id_list.is_empty() {
        Vec::new()
    } else {
        personal_agent_plan_step::Entity::find()
            .filter(personal_agent_plan_step::Column::PlanId.is_in(plan_id_list.clone()))
            .order_by_asc(personal_agent_plan_step::Column::PlanId)
            .order_by_asc(personal_agent_plan_step::Column::Seq)
            .all(conn)
            .await
            .db()?
    };

    // Subsessions scoped strictly to this project's plans
    let all_subsessions = if plan_id_list.is_empty() {
        Vec::new()
    } else {
        plan_step_subsession::Entity::find()
            .filter(plan_step_subsession::Column::PlanId.is_in(plan_id_list.clone()))
            .order_by_desc(plan_step_subsession::Column::UpdatedAt)
            .order_by_desc(plan_step_subsession::Column::Id)
            .all(conn)
            .await
            .db()?
    };
    let mut subsessions_by_step: HashMap<i32, Vec<&plan_step_subsession::Model>> = HashMap::new();
    for ss in &all_subsessions {
        subsessions_by_step.entry(ss.step_id).or_default().push(ss);
    }

    // Group steps by plan_id, filtering out any step explicitly targeting another folder_id
    let mut steps_by_plan: HashMap<i32, Vec<&personal_agent_plan_step::Model>> = HashMap::new();
    for s in &all_plan_steps {
        let belongs_here = s.project_id == Some(folder_id)
            || (s.project_id.is_none() && handoff_plan_ids.contains(&s.plan_id));
        if belongs_here {
            steps_by_plan.entry(s.plan_id).or_default().push(s);
        }
    }

    let mut plans = Vec::with_capacity(plan_models.len());
    let mut pending_decisions: Vec<WorkbenchDecisionItem> = Vec::new();
    let mut blockers: Vec<WorkbenchBlockerItem> = Vec::new();
    let mut covered_dispatch_ids: HashSet<i32> = HashSet::new();
    let mut covered_task_ids: HashSet<i32> = HashSet::new();

    for plan in &plan_models {
        let step_rows = steps_by_plan.get(&plan.id).map(Vec::as_slice).unwrap_or(&[]);
        let mut step_items = Vec::with_capacity(step_rows.len());
        let mut done_steps = 0usize;

        for s in step_rows {
            if s.state == StepState::Done {
                done_steps += 1;
            }
            let dispatch = s.dispatch_id.and_then(|did| dispatch_by_id.get(&did).copied());
            let task = dispatch
                .and_then(|d| d.work_task_id.and_then(|tid| task_by_id.get(&tid).copied()))
                .or_else(|| {
                    s.dispatch_id
                        .and_then(|did| task_by_dispatch_id.get(&did).copied())
                });
            let step_subs = subsessions_by_step
                .get(&s.id)
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            let subsession_count = step_subs.len();
            let subsession_total_tokens: i64 = step_subs
                .iter()
                .map(|ss| ss.input_tokens.saturating_add(ss.output_tokens))
                .sum();
            let conversation_id = task
                .and_then(|t| t.conversation_id)
                .or_else(|| dispatch.and_then(|d| d.conversation_id))
                .or_else(|| step_subs.iter().find_map(|ss| ss.conversation_id));
            let worktree_folder_id = task.and_then(|t| t.worktree_folder_id);
            let work_task_id = task.map(|t| t.id).or_else(|| dispatch.and_then(|d| d.work_task_id));

            // Pending decision: unconfirmed pending step
            if s.state == StepState::Pending && !s.confirmed {
                pending_decisions.push(WorkbenchDecisionItem {
                    id: format!("step_confirm:{}:{}", plan.id, s.seq),
                    folder_id,
                    kind: "step_confirm".into(),
                    title: format!("{} · #{} {}", plan.title, s.seq, s.title),
                    summary: s.done_when.clone(),
                    plan_id: Some(plan.id),
                    step_seq: Some(s.seq),
                    handoff_id: None,
                    dispatch_id: s.dispatch_id,
                    work_task_id,
                    conversation_id,
                    worktree_folder_id,
                    created_at: s.created_at,
                });
            }

            // Blockers on steps
            if s.state == StepState::Failed {
                if let Some(did) = s.dispatch_id {
                    covered_dispatch_ids.insert(did);
                }
                if let Some(tid) = work_task_id {
                    covered_task_ids.insert(tid);
                }
                let err_text = s.error.clone().unwrap_or_else(|| "step failed".into());
                let err_lower = err_text.to_ascii_lowercase();
                let kind = if err_lower.contains("config has changed")
                    || err_lower.contains("work config snapshot")
                {
                    "config_drift"
                } else if s.failures >= 3 || err_lower.contains("loop") {
                    "loop_detected"
                } else {
                    "step_failed"
                };
                blockers.push(WorkbenchBlockerItem {
                    id: format!("{kind}:{}:{}", plan.id, s.seq),
                    folder_id,
                    kind: kind.into(),
                    title: format!("{} · #{} {}", plan.title, s.seq, s.title),
                    detail: err_text,
                    plan_id: Some(plan.id),
                    step_seq: Some(s.seq),
                    dispatch_id: s.dispatch_id,
                    work_task_id,
                    conversation_id,
                    worktree_folder_id,
                });
            } else if matches!(s.state, StepState::Pending | StepState::Running) {
                if let (Some(pinned), Some(live)) =
                    (s.base_branch.as_deref(), f.git_branch.as_deref())
                {
                    if pinned != live {
                        blockers.push(WorkbenchBlockerItem {
                            id: format!("branch_drift:{}:{}", plan.id, s.seq),
                            folder_id,
                            kind: "branch_drift".into(),
                            title: format!("{} · #{} {}", plan.title, s.seq, s.title),
                            detail: format!(
                                "pinned branch '{pinned}' drifted from current branch '{live}'"
                            ),
                            plan_id: Some(plan.id),
                            step_seq: Some(s.seq),
                            dispatch_id: s.dispatch_id,
                            work_task_id,
                            conversation_id,
                            worktree_folder_id,
                        });
                    }
                }
            }

            step_items.push(WorkbenchPlanStepItem {
                id: s.id,
                seq: s.seq,
                title: s.title.clone(),
                target_kind: s.target_kind,
                target_id: s.target_id,
                target_name: s.target_name.clone(),
                mode: s.mode.clone(),
                project_id: s.project_id,
                depends_on: s.deps(),
                state: s.state,
                confirmed: s.confirmed,
                dispatch_id: s.dispatch_id,
                work_task_id,
                conversation_id,
                worktree_folder_id,
                subsession_count,
                subsession_total_tokens,
                error: s.error.clone(),
                result: s.result.clone(),
                base_branch: s.base_branch.clone(),
                base_sha: s.base_sha.clone(),
                base_dirty: s.base_dirty,
            });
        }

        if plan.state == PlanState::Draft {
            pending_decisions.push(WorkbenchDecisionItem {
                id: format!("plan_draft:{}", plan.id),
                folder_id,
                kind: "plan_draft".into(),
                title: plan.title.clone(),
                summary: plan.goal.clone(),
                plan_id: Some(plan.id),
                step_seq: None,
                handoff_id: None,
                dispatch_id: None,
                work_task_id: None,
                conversation_id: None,
                worktree_folder_id: None,
                created_at: plan.created_at,
            });
        } else if plan.state == PlanState::Stuck {
            blockers.push(WorkbenchBlockerItem {
                id: format!("plan_stuck:{}", plan.id),
                folder_id,
                kind: "plan_stuck".into(),
                title: plan.title.clone(),
                detail: plan
                    .stuck_reason
                    .clone()
                    .unwrap_or_else(|| "plan is stuck awaiting intervention".into()),
                plan_id: Some(plan.id),
                step_seq: None,
                dispatch_id: None,
                work_task_id: None,
                conversation_id: None,
                worktree_folder_id: None,
            });
        }

        let total_steps = step_items.len();
        plans.push(WorkbenchPlanItem {
            id: plan.id,
            bot_id: plan.bot_id,
            title: plan.title.clone(),
            goal: plan.goal.clone(),
            state: plan.state,
            stuck_reason: plan.stuck_reason.clone(),
            steps: step_items,
            done_steps,
            total_steps,
            created_at: plan.created_at,
            updated_at: plan.updated_at,
        });
    }

    // 6. Handoff pending decisions
    for h in &handoffs {
        if matches!(h.state, HandoffState::Draft | HandoffState::HandedOff) {
            pending_decisions.push(WorkbenchDecisionItem {
                id: format!("handoff:{}", h.id),
                folder_id,
                kind: "handoff_draft".into(),
                title: h.title.clone(),
                summary: Some(h.goal.clone()),
                plan_id: h.plan_id,
                step_seq: None,
                handoff_id: Some(h.id),
                dispatch_id: None,
                work_task_id: None,
                conversation_id: None,
                worktree_folder_id: None,
                created_at: h.created_at,
            });
        }
    }

    // 7. Path-changed blocker
    if path_changed {
        let snapshot = team
            .as_ref()
            .map(|t| t.folder_path_snapshot.as_str())
            .unwrap_or("");
        blockers.push(WorkbenchBlockerItem {
            id: format!("path_changed:{folder_id}"),
            folder_id,
            kind: "path_changed".into(),
            title: f.name.clone(),
            detail: format!(
                "project path changed from '{snapshot}' to '{}'; confirm path change to resume dispatches",
                f.path
            ),
            plan_id: None,
            step_seq: None,
            dispatch_id: None,
            work_task_id: None,
            conversation_id: None,
            worktree_folder_id: None,
        });
    }

    // 8. Work tasks: pending reviews, blockers (failed / unreadable config), deliveries
    let mut deliveries: Vec<WorkbenchDeliveryItem> = Vec::new();
    let mut delivered_dispatch_ids: HashSet<i32> = HashSet::new();

    for t in &tasks {
        if serde_json::from_str::<serde_json::Value>(&t.config).is_err() {
            blockers.push(WorkbenchBlockerItem {
                id: format!("unreadable_config:task:{}", t.id),
                folder_id,
                kind: "unreadable_config".into(),
                title: t.title.clone(),
                detail: format!("work task #{} has unreadable JSON config", t.id),
                plan_id: None,
                step_seq: None,
                dispatch_id: t.personal_agent_dispatch_id,
                work_task_id: Some(t.id),
                conversation_id: t.conversation_id,
                worktree_folder_id: t.worktree_folder_id,
            });
        }

        if t.archived_at.is_none() && t.deferred_at.is_none() {
            if matches!(t.status, WorkTaskStatus::Review | WorkTaskStatus::AwaitingInput) {
                pending_decisions.push(WorkbenchDecisionItem {
                    id: format!("review_task:{}", t.id),
                    folder_id,
                    kind: "review_task".into(),
                    title: t.title.clone(),
                    summary: t.result_summary.clone(),
                    plan_id: None,
                    step_seq: None,
                    handoff_id: None,
                    dispatch_id: t.personal_agent_dispatch_id,
                    work_task_id: Some(t.id),
                    conversation_id: t.conversation_id,
                    worktree_folder_id: t.worktree_folder_id,
                    created_at: t.created_at,
                });
            } else if t.status == WorkTaskStatus::Failed && !covered_task_ids.contains(&t.id) {
                blockers.push(WorkbenchBlockerItem {
                    id: format!("task_failed:{}", t.id),
                    folder_id,
                    kind: "task_failed".into(),
                    title: t.title.clone(),
                    detail: t
                        .last_error
                        .clone()
                        .or_else(|| t.failure_reason.clone())
                        .unwrap_or_else(|| "work task failed".into()),
                    plan_id: None,
                    step_seq: None,
                    dispatch_id: t.personal_agent_dispatch_id,
                    work_task_id: Some(t.id),
                    conversation_id: t.conversation_id,
                    worktree_folder_id: t.worktree_folder_id,
                });
            }
        }

        if matches!(
            t.status,
            WorkTaskStatus::Review | WorkTaskStatus::Merging | WorkTaskStatus::Done
        ) {
            if let Some(did) = t.personal_agent_dispatch_id {
                delivered_dispatch_ids.insert(did);
            }
            let verif = t
                .personal_agent_dispatch_id
                .and_then(|did| latest_verification_by_dispatch.get(&did).copied());
            let acceptance_state = verif.map(|v| verification_state_str(v.state).to_string());
            let evidence_verified = task_has_verified_evidence(Some(t), verif);
            deliveries.push(WorkbenchDeliveryItem {
                work_task_id: Some(t.id),
                dispatch_id: t.personal_agent_dispatch_id,
                conversation_id: t.conversation_id,
                worktree_folder_id: t.worktree_folder_id,
                title: t.title.clone(),
                status: work_task_status_str(t.status).into(),
                files_changed: t.files_changed,
                additions: t.additions,
                deletions: t.deletions,
                acceptance_state,
                evidence_verified,
            });
        }
    }

    // 9. Dispatches: acceptance asked, failed dispatches, and deliveries without work_task
    for d in &dispatches {
        let verif = latest_verification_by_dispatch.get(&d.id).copied();
        let linked_task = d
            .work_task_id
            .and_then(|tid| task_by_id.get(&tid).copied())
            .or_else(|| task_by_dispatch_id.get(&d.id).copied());

        if let Some(v) = verif {
            if v.state == VerificationState::Asked {
                pending_decisions.push(WorkbenchDecisionItem {
                    id: format!("acceptance_asked:{}", v.id),
                    folder_id,
                    kind: "acceptance_asked".into(),
                    title: d.title.clone(),
                    summary: v.question.clone().or_else(|| v.reason.clone()),
                    plan_id: None,
                    step_seq: None,
                    handoff_id: None,
                    dispatch_id: Some(d.id),
                    work_task_id: linked_task.map(|t| t.id).or(d.work_task_id),
                    conversation_id: linked_task
                        .and_then(|t| t.conversation_id)
                        .or(d.conversation_id),
                    worktree_folder_id: linked_task.and_then(|t| t.worktree_folder_id),
                    created_at: v.created_at,
                });
            }
        }

        if matches!(d.state, DispatchState::Failed | DispatchState::Interrupted)
            && !covered_dispatch_ids.contains(&d.id)
            && linked_task.is_none_or(|t| t.status != WorkTaskStatus::Failed)
        {
            blockers.push(WorkbenchBlockerItem {
                id: format!("dispatch_failed:{}", d.id),
                folder_id,
                kind: "dispatch_failed".into(),
                title: d.title.clone(),
                detail: d
                    .error
                    .clone()
                    .unwrap_or_else(|| format!("dispatch d{} {}", d.id, dispatch_state_str(d.state))),
                plan_id: None,
                step_seq: None,
                dispatch_id: Some(d.id),
                work_task_id: linked_task.map(|t| t.id).or(d.work_task_id),
                conversation_id: linked_task
                    .and_then(|t| t.conversation_id)
                    .or(d.conversation_id),
                worktree_folder_id: linked_task.and_then(|t| t.worktree_folder_id),
            });
        }

        if matches!(d.state, DispatchState::Completed | DispatchState::Review)
            && !delivered_dispatch_ids.contains(&d.id)
            && !d.is_check
        {
            let acceptance_state = verif.map(|v| verification_state_str(v.state).to_string());
            // Without a linked work_task, evidence_verified is true ONLY if a strict verification passed.
            let evidence_verified = task_has_verified_evidence(linked_task, verif);
            deliveries.push(WorkbenchDeliveryItem {
                work_task_id: linked_task.map(|t| t.id).or(d.work_task_id),
                dispatch_id: Some(d.id),
                conversation_id: linked_task
                    .and_then(|t| t.conversation_id)
                    .or(d.conversation_id),
                worktree_folder_id: linked_task.and_then(|t| t.worktree_folder_id),
                title: d.title.clone(),
                status: dispatch_state_str(d.state).into(),
                files_changed: linked_task.and_then(|t| t.files_changed),
                additions: linked_task.and_then(|t| t.additions),
                deletions: linked_task.and_then(|t| t.deletions),
                acceptance_state,
                evidence_verified,
            });
        }
    }

    // 10. Team members status aggregation (strictly using this project's data!)
    let mut members = Vec::new();
    if let Some(ref t_view) = team {
        let bot_ids: Vec<i32> = t_view.members.iter().filter_map(|m| m.bot_id).collect();
        let bots = if bot_ids.is_empty() {
            Vec::new()
        } else {
            personal_agent::Entity::find()
                .filter(personal_agent::Column::Id.is_in(bot_ids))
                .all(conn)
                .await
                .db()?
        };
        let bot_by_id: HashMap<i32, &personal_agent::Model> =
            bots.iter().map(|b| (b.id, b)).collect();

        let project_steps: Vec<&WorkbenchPlanStepItem> =
            plans.iter().flat_map(|p| p.steps.iter()).collect();

        for m in &t_view.members {
            let member_subs: Vec<&plan_step_subsession::Model> = all_subsessions
                .iter()
                .filter(|ss| ss.member_id == Some(m.id))
                .collect();
            let member_steps: Vec<&WorkbenchPlanStepItem> = project_steps
                .iter()
                .copied()
                .filter(|s| {
                    m.bot_id.is_some_and(|bid| {
                        s.target_kind == TargetKind::Bot && s.target_id == bid
                    }) || member_subs.iter().any(|ss| ss.step_id == s.id)
                })
                .collect();
            let member_dispatches: Vec<&personal_agent_dispatch::Model> = dispatches
                .iter()
                .filter(|d| {
                    !d.is_check
                        && (m.bot_id.is_some_and(|bid| d.bot_id == Some(bid))
                            || member_steps.iter().any(|s| s.dispatch_id == Some(d.id))
                            || member_subs.iter().any(|ss| ss.dispatch_id == Some(d.id)))
                })
                .collect();

            let has_running = member_steps.iter().any(|s| s.state == StepState::Running)
                || member_dispatches
                    .iter()
                    .any(|d| matches!(d.state, DispatchState::Running | DispatchState::Queued))
                || member_subs
                    .iter()
                    .any(|ss| ss.status == SubsessionStatus::Running);

            let has_pending = member_steps
                .iter()
                .any(|s| matches!(s.state, StepState::Pending | StepState::Failed))
                || member_dispatches
                    .iter()
                    .any(|d| matches!(d.state, DispatchState::WaitingInput | DispatchState::Review));

            let has_delivered = member_steps.iter().any(|s| s.state == StepState::Done)
                || member_dispatches
                    .iter()
                    .any(|d| d.state == DispatchState::Completed)
                || member_subs
                    .iter()
                    .any(|ss| ss.status == SubsessionStatus::Done);

            let status = if has_running {
                WorkbenchMemberRunStatus::Running
            } else if has_pending {
                WorkbenchMemberRunStatus::Pending
            } else if has_delivered {
                WorkbenchMemberRunStatus::Delivered
            } else {
                WorkbenchMemberRunStatus::Idle
            };

            let primary_dispatch = member_dispatches
                .iter()
                .find(|d| matches!(d.state, DispatchState::Running | DispatchState::WaitingInput))
                .or_else(|| member_dispatches.first())
                .copied();
            let primary_step = member_steps
                .iter()
                .find(|s| s.state == StepState::Running)
                .or_else(|| member_steps.first())
                .copied();
            let primary_sub = member_subs.first().copied();

            let active_dispatch_id = primary_dispatch
                .map(|d| d.id)
                .or_else(|| primary_step.and_then(|s| s.dispatch_id))
                .or_else(|| primary_sub.and_then(|ss| ss.dispatch_id));

            let linked_task = active_dispatch_id
                .and_then(|did| {
                    dispatch_by_id
                        .get(&did)
                        .and_then(|d| d.work_task_id.and_then(|tid| task_by_id.get(&tid).copied()))
                        .or_else(|| task_by_dispatch_id.get(&did).copied())
                });

            // A cross-assistant step belongs to the dispatcher, not the executing member.
            let stop_target = primary_dispatch
                .filter(|d| super::dispatch::LIVE_STATES.contains(&d.state))
                .filter(|d| d.work_task_id.is_none() || d.work_task_id == linked_task.map(|t| t.id))
                .and_then(|d| Some(WorkbenchStopTarget {
                    owner_bot_id: d.bot_id?,
                    dispatch_id: d.id,
                    updated_at: d.updated_at,
                    run_seq: linked_task.map(|t| t.run_seq),
                    task_updated_at: linked_task.map(|t| t.updated_at),
                }));
            let active_work_task_id = linked_task
                .map(|t| t.id)
                .or_else(|| primary_step.and_then(|s| s.work_task_id));
            let active_conversation_id = linked_task
                .and_then(|t| t.conversation_id)
                .or_else(|| primary_dispatch.and_then(|d| d.conversation_id))
                .or_else(|| primary_step.and_then(|s| s.conversation_id))
                .or_else(|| primary_sub.and_then(|ss| ss.conversation_id));
            let active_worktree_folder_id = linked_task
                .and_then(|t| t.worktree_folder_id)
                .or_else(|| primary_step.and_then(|s| s.worktree_folder_id));

            let latest_verif = active_dispatch_id
                .and_then(|did| latest_verification_by_dispatch.get(&did).copied());
            let bot_unread = m
                .bot_id
                .and_then(|bid| bot_by_id.get(&bid).copied())
                .is_some_and(|b| b.unread_mark);
            let has_unread = bot_unread
                || member_dispatches
                    .iter()
                    .any(|d| matches!(d.state, DispatchState::WaitingInput | DispatchState::Review))
                || latest_verif.is_some_and(|v| v.state == VerificationState::Asked);
            let run_finished = !has_running && has_delivered;
            let acceptance_passed = latest_verif.is_some_and(verification_passes_strictly)
                || (linked_task.is_some()
                    && task_has_verified_evidence(linked_task, latest_verif));

            members.push(WorkbenchMemberStatus {
                member_id: m.id,
                role_key: m.role_key.clone(),
                display_name: m.display_name.clone(),
                nickname: m.nickname.clone(),
                bot_id: m.bot_id,
                enabled: m.enabled,
                configured: m.bot_id.is_some(),
                status,
                active_dispatch_id,
                stop_target,
                active_work_task_id,
                active_conversation_id,
                active_worktree_folder_id,
                has_unread,
                run_finished,
                acceptance_passed,
                duties: m.duties.clone(),
                non_goals: m.non_goals.clone(),
                work_instructions: m.work_instructions.clone(),
            });
        }
    }

    // Deterministic ordering for stable fingerprints
    pending_decisions.sort_by(|a, b| a.id.cmp(&b.id));
    blockers.sort_by(|a, b| a.id.cmp(&b.id));

    let fingerprint_payload = (
        &project,
        &team,
        &members,
        &handoffs,
        &plans,
        &pending_decisions,
        &blockers,
        &deliveries,
    );
    let sync_fingerprint = sha256_fingerprint(&fingerprint_payload);

    Ok(ProjectWorkbenchView {
        project,
        team,
        members,
        handoffs,
        plans,
        pending_decisions,
        blockers,
        deliveries,
        last_synced_at: clock::now(),
        sync_fingerprint,
    })
}

/// Build the deterministic global Home workbench summary across all open
/// top-level regular projects. Performs zero model calls.
pub async fn build_workbench_home(
    conn: &DatabaseConnection,
) -> Result<WorkbenchHomeView, AppCommandError> {
    let folders = folder::Entity::find()
        .filter(folder::Column::Kind.eq(FolderKind::Regular))
        .filter(folder::Column::ParentId.is_null())
        .filter(folder::Column::DeletedAt.is_null())
        .filter(folder::Column::IsOpen.eq(true))
        .order_by_asc(folder::Column::SortOrder)
        .order_by_asc(folder::Column::Id)
        .all(conn)
        .await
        .db()?;

    let teams = project_team::Entity::find().all(conn).await.db()?;
    let team_by_folder: HashMap<i32, &project_team::Model> =
        teams.iter().map(|t| (t.folder_id, t)).collect();

    let mut projects = Vec::with_capacity(folders.len());
    let mut active_handoffs = Vec::new();
    let mut pending_decisions = Vec::new();

    for f in &folders {
        let view = build_project_workbench(conn, f.id).await?;
        let team_row = team_by_folder.get(&f.id).copied();

        let running_steps: usize = view
            .plans
            .iter()
            .flat_map(|p| p.steps.iter())
            .filter(|s| s.state == StepState::Running)
            .count();
        let running_members: usize = view
            .members
            .iter()
            .filter(|m| m.status == WorkbenchMemberRunStatus::Running)
            .count();
        let running_count = running_steps.max(running_members);

        projects.push(WorkbenchProjectSummary {
            folder_id: f.id,
            name: f.name.clone(),
            path: f.path.clone(),
            git_branch: f.git_branch.clone(),
            team_enabled: team_row.is_some_and(|t| t.enabled),
            lead_bot_id: team_row.map(|t| t.lead_bot_id),
            running_count,
            pending_decision_count: view.pending_decisions.len(),
            blocker_count: view.blockers.len(),
            delivered_count: view.deliveries.len(),
        });

        for h in view.handoffs {
            if matches!(h.state, HandoffState::Draft | HandoffState::HandedOff) {
                active_handoffs.push(h);
            }
        }
        pending_decisions.extend(view.pending_decisions);
    }

    pending_decisions.sort_by(|a, b| a.folder_id.cmp(&b.folder_id).then_with(|| a.id.cmp(&b.id)));
    active_handoffs.sort_by(|a, b| a.folder_id.cmp(&b.folder_id).then_with(|| a.id.cmp(&b.id)));

    let sync_fingerprint = sha256_fingerprint(&(&projects, &active_handoffs, &pending_decisions));

    Ok(WorkbenchHomeView {
        projects,
        active_handoffs,
        pending_decisions,
        last_synced_at: clock::now(),
        sync_fingerprint,
    })
}

// ── Deterministic Event Sync Deduplicator ────────────────────────────────────

/// Strict 5-tuple deduplication key for workbench sync events.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SyncEventKey {
    pub plan_id: i32,
    pub step_seq: i32,
    pub dispatch_id: Option<i32>,
    pub round: i32,
    pub event_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncEventKind {
    /// Routine progress/heartbeat update: applied silently with 0 alerts, 0 model calls.
    RoutineProgress,
    /// Real blocker (failed step, drift, loop, unreadable config): emits at most 1 alert per key.
    Blocker,
    /// Requires owner decision / approval: emits at most 1 alert per key.
    ApprovalNeeded,
    /// Deliverable reached review / completion: emits at most 1 alert per key.
    DeliveryReady,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncEvent {
    pub plan_id: i32,
    pub step_seq: i32,
    pub dispatch_id: Option<i32>,
    pub round: i32,
    pub event_id: String,
    pub member_id: Option<i32>,
    pub kind: SyncEventKind,
    pub summary: String,
}

impl SyncEvent {
    pub fn key(&self) -> SyncEventKey {
        SyncEventKey {
            plan_id: self.plan_id,
            step_seq: self.step_seq,
            dispatch_id: self.dispatch_id,
            round: self.round,
            event_id: self.event_id.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncAlert {
    pub key: SyncEventKey,
    pub kind: SyncEventKind,
    pub member_id: Option<i32>,
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncBatchOutcome {
    pub processed_events: usize,
    pub deduplicated_events: usize,
    pub silent_progress_updates: usize,
    pub alerts: Vec<SyncAlert>,
    /// Always 0 — event sync is purely deterministic.
    pub model_calls: usize,
    /// Always 0 — event sync never auto-dispatches work.
    pub dispatches_triggered: usize,
}

/// Stateful deterministic deduplicator for member progress and blocker sync events.
#[derive(Debug, Default, Clone)]
pub struct SyncEventLog {
    seen: HashSet<SyncEventKey>,
    alerts: Vec<SyncAlert>,
    latest_progress_by_member: BTreeMap<Option<i32>, String>,
}

impl SyncEventLog {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn seen_count(&self) -> usize {
        self.seen.len()
    }

    pub fn all_alerts(&self) -> &[SyncAlert] {
        &self.alerts
    }

    pub fn latest_progress(&self, member_id: Option<i32>) -> Option<&str> {
        self.latest_progress_by_member
            .get(&member_id)
            .map(String::as_str)
    }

    pub fn apply_events(&mut self, events: &[SyncEvent]) -> SyncBatchOutcome {
        let mut processed_events = 0usize;
        let mut deduplicated_events = 0usize;
        let mut silent_progress_updates = 0usize;
        let mut batch_alerts = Vec::new();

        for ev in events {
            let key = ev.key();
            if !self.seen.insert(key.clone()) {
                deduplicated_events += 1;
                continue;
            }
            processed_events += 1;

            match ev.kind {
                SyncEventKind::RoutineProgress => {
                    silent_progress_updates += 1;
                    self.latest_progress_by_member
                        .insert(ev.member_id, ev.summary.clone());
                }
                SyncEventKind::Blocker
                | SyncEventKind::ApprovalNeeded
                | SyncEventKind::DeliveryReady => {
                    let alert = SyncAlert {
                        key,
                        kind: ev.kind,
                        member_id: ev.member_id,
                        summary: ev.summary.clone(),
                    };
                    self.alerts.push(alert.clone());
                    batch_alerts.push(alert);
                }
            }
        }

        SyncBatchOutcome {
            processed_events,
            deduplicated_events,
            silent_progress_updates,
            alerts: batch_alerts,
            model_calls: 0,
            dispatches_triggered: 0,
        }
    }
}

/// Apply a batch of sync events deterministically into `log`.
/// Guarantees 0 model calls, 0 auto-dispatches, and strict deduplication by
/// `(plan_id, step_seq, dispatch_id, round, event_id)`.
pub fn apply_sync_events(log: &mut SyncEventLog, events: &[SyncEvent]) -> SyncBatchOutcome {
    log.apply_events(events)
}

#[cfg(test)]
mod tests {
    use chrono::Utc;
    use sea_orm::{
        ActiveModelTrait, ActiveValue::NotSet, ConnectionTrait, Database, DatabaseConnection,
        DbBackend, Set, Statement,
    };
    use sea_orm_migration::MigratorTrait;

    use super::*;
    use crate::db::entities::personal_agent::BotKind;
    use crate::db::entities::personal_agent_dispatch::DispatchMode;
    use crate::db::entities::personal_agent_verification::{AcceptDecision, DecidedBy};
    use crate::db::entities::plan_step_subsession::SubsessionPhase;
    use crate::db::entities::project_team_member;
    use crate::db::migration::Migrator;
    use crate::personal_agent::team::service::{
        accept_handoff_to_draft_plan, enable_project_team, upsert_handoff,
        EnableProjectTeamRequest, HandoffPlanStepInput, UpsertHandoffRequest,
    };

    async fn setup_db() -> DatabaseConnection {
        let conn = Database::connect("sqlite::memory:").await.expect("sqlite");
        conn.execute(Statement::from_string(
            DbBackend::Sqlite,
            "PRAGMA foreign_keys=ON;".to_owned(),
        ))
        .await
        .expect("pragma");
        Migrator::up(&conn, None).await.expect("migrate");
        conn
    }

    async fn insert_bot(
        conn: &DatabaseConnection,
        name: &str,
        kind: BotKind,
    ) -> personal_agent::Model {
        let now = Utc::now();
        personal_agent::ActiveModel {
            id: NotSet,
            name: Set(name.into()),
            avatar: Set("{}".into()),
            agent_type: Set(Some("claude_code".into())),
            agent_options: Set(Some("{}".into())),
            label_snapshot: Set(Some(
                r#"{"agent":"Claude Code","mode":null,"options":[]}"#.into(),
            )),
            settings: Set("{}".into()),
            workdir: Set(None),
            folder_id: Set(None),
            revision: Set(0),
            created_at: Set(now),
            updated_at: Set(now),
            kind: Set(kind),
            uid: Set(Some(format!("bot-{}", uuid::Uuid::new_v4()))),
            sort_order: Set(0),
            pinned_at: Set(None),
            section: Set(None),
            hidden: Set(false),
            muted: Set(false),
            unread_mark: Set(false),
            notify: Set(true),
            deleted_at: Set(None),
            work_agent_type: Set("claude_code".into()),
            work_agent_options: Set("{}".into()),
            work_label_snapshot: Set(
                r#"{"agent":"Claude Code","mode":null,"options":[]}"#.into(),
            ),
            work_instructions: Set(None),
            seed_persona: Set(None),
            seed_version: Set(0),
            workdir_ready: Set(false),
            legacy_assistant_id: Set(None),
            legacy_assistant_uid: Set(None),
        }
        .insert(conn)
        .await
        .expect("insert bot")
    }

    async fn insert_folder(
        conn: &DatabaseConnection,
        name: &str,
        path: &str,
        git_branch: Option<&str>,
    ) -> folder::Model {
        let now = Utc::now();
        folder::ActiveModel {
            id: NotSet,
            name: Set(name.into()),
            path: Set(path.into()),
            git_branch: Set(git_branch.map(str::to_string)),
            default_agent_type: Set(None),
            last_opened_at: Set(now),
            created_at: Set(now),
            updated_at: Set(now),
            deleted_at: Set(None),
            is_open: Set(true),
            sort_order: Set(0),
            color: Set("inherit".into()),
            parent_id: Set(None),
            kind: Set(FolderKind::Regular),
            alias: Set(None),
            group_id: Set(None),
        }
        .insert(conn)
        .await
        .expect("insert folder")
    }

    async fn insert_dispatch(
        conn: &DatabaseConnection,
        folder_id: i32,
        bot_id: i32,
        title: &str,
        state: DispatchState,
        work_task_id: Option<i32>,
    ) -> personal_agent_dispatch::Model {
        let now = Utc::now();
        personal_agent_dispatch::ActiveModel {
            id: NotSet,
            mode: Set(DispatchMode::Task),
            work_snapshot: Set("{}".into()),
            folder_id: Set(Some(folder_id)),
            deliverable: Set(Some("code".into())),
            title: Set(title.into()),
            prompt: Set("do work".into()),
            work_task_id: Set(work_task_id),
            conversation_id: Set(Some(900 + folder_id)),
            connection_id: Set(None),
            state: Set(state),
            result_excerpt: Set(Some("completed output".into())),
            error: Set(None),
            origin_batch_id: Set(None),
            source_batch_id: Set(None),
            on_done: Set(None),
            turns: Set(1),
            followup: Set(None),
            created_at: Set(now),
            updated_at: Set(now),
            finished_at: Set(None),
            round_op_id: Set(None),
            bot_id: Set(Some(bot_id)),
            origin_bot_id: Set(Some(bot_id)),
            origin_row_id: Set(None),
            thread_id: Set(None),
            for_input: Set(None),
            done_when: Set(None),
            pr_fix: Set(None),
            is_check: Set(false),
            replaces_id: Set(None),
            replaces_run_seq: Set(None),
            replaced_by: Set(None),
            bundle_version: Set(Some(1)),
            delivered_version: Set(Some(1)),
            sending_version: Set(None),
            sending_op: Set(None),
            sending_run_seq: Set(None),
            send_failed_version: Set(None),
            notes: Set(None),
        }
        .insert(conn)
        .await
        .expect("insert dispatch")
    }

    async fn insert_work_task(
        conn: &DatabaseConnection,
        folder_id: i32,
        title: &str,
        status: WorkTaskStatus,
        result_summary: Option<&str>,
        files_changed: Option<i32>,
        dispatch_id: Option<i32>,
    ) -> work_task::Model {
        let now = Utc::now();
        work_task::ActiveModel {
            id: NotSet,
            folder_id: Set(folder_id),
            title: Set(title.into()),
            config: Set("{}".into()),
            status: Set(status),
            failure_reason: Set(None),
            last_error: Set(None),
            run_seq: Set(1),
            sort_order: Set(0),
            worktree_folder_id: Set(Some(5000 + folder_id)),
            conversation_id: Set(Some(7000 + folder_id)),
            connection_id: Set(None),
            base_branch: Set(Some("main".into())),
            base_sha: Set(Some("abc1234".into())),
            work_branch: Set(Some(format!("wt/{folder_id}"))),
            merge_state: Set(None),
            pending_merge: Set(None),
            cleanup_state: Set(None),
            verdict: Set(Some("success".into())),
            result_summary: Set(result_summary.map(str::to_string)),
            files_changed: Set(files_changed),
            additions: Set(files_changed.map(|n| n * 10)),
            deletions: Set(files_changed.map(|n| n * 2)),
            merge_commit: Set(None),
            completion_kind: Set(None),
            preflight: Set(None),
            archived_at: Set(None),
            scheduled_at: Set(None),
            deferred_at: Set(None),
            source_kind: Set(None),
            source_key: Set(None),
            source_meta: Set(None),
            delivery: Set(None),
            personal_agent_dispatch_id: Set(dispatch_id),
            writeback_drafts: Set(None),
            created_at: Set(now),
            updated_at: Set(now),
            started_at: Set(Some(now)),
            settled_at: Set(Some(now)),
            finished_at: Set(None),
            deleted_at: Set(None),
        }
        .insert(conn)
        .await
        .expect("insert work_task")
    }

    #[test]
    fn sync_event_deduplicator_silences_routine_updates_and_emits_single_blocker_alert() {
        let mut log = SyncEventLog::new();

        // 3 members x 4 routine updates = 12 unique routine updates
        let mut routine_batch = Vec::new();
        for member_id in [1, 2, 3] {
            for seq in 1..=4 {
                routine_batch.push(SyncEvent {
                    plan_id: 100,
                    step_seq: seq,
                    dispatch_id: Some(1000 + member_id),
                    round: 1,
                    event_id: format!("ev-m{member_id}-s{seq}"),
                    member_id: Some(member_id),
                    kind: SyncEventKind::RoutineProgress,
                    summary: format!("member {member_id} progress step {seq}"),
                });
            }
        }
        // Append duplicate replays of the first 6 routine updates in the same batch
        let duplicates: Vec<SyncEvent> = routine_batch.iter().take(6).cloned().collect();
        routine_batch.extend(duplicates);

        let first = apply_sync_events(&mut log, &routine_batch);
        assert_eq!(first.processed_events, 12);
        assert_eq!(first.deduplicated_events, 6);
        assert_eq!(first.silent_progress_updates, 12);
        assert_eq!(first.model_calls, 0);
        assert_eq!(first.dispatches_triggered, 0);
        assert!(first.alerts.is_empty());

        // Replay the entire routine batch again -> 100% deduplicated, still 0 alerts/calls
        let replay = apply_sync_events(&mut log, &routine_batch);
        assert_eq!(replay.processed_events, 0);
        assert_eq!(replay.deduplicated_events, routine_batch.len());
        assert_eq!(replay.model_calls, 0);
        assert_eq!(replay.dispatches_triggered, 0);
        assert!(replay.alerts.is_empty());

        // Insert 1 real blocker event and replay it twice
        let blocker = SyncEvent {
            plan_id: 100,
            step_seq: 2,
            dispatch_id: Some(1002),
            round: 1,
            event_id: "ev-blocker-branch-drift".into(),
            member_id: Some(2),
            kind: SyncEventKind::Blocker,
            summary: "branch drifted from main".into(),
        };
        let b1 = apply_sync_events(&mut log, &[blocker.clone(), blocker.clone()]);
        assert_eq!(b1.processed_events, 1);
        assert_eq!(b1.deduplicated_events, 1);
        assert_eq!(b1.alerts.len(), 1);
        assert_eq!(b1.alerts[0].kind, SyncEventKind::Blocker);
        assert_eq!(b1.model_calls, 0);
        assert_eq!(b1.dispatches_triggered, 0);

        // Replay blocker in a subsequent batch -> 0 additional alerts
        let b2 = apply_sync_events(&mut log, &[blocker]);
        assert_eq!(b2.processed_events, 0);
        assert_eq!(b2.deduplicated_events, 1);
        assert!(b2.alerts.is_empty());
        assert_eq!(log.all_alerts().len(), 1);
    }

    #[tokio::test]
    async fn project_workbench_strictly_isolates_same_name_projects_and_flags_missing_evidence() {
        let conn = setup_db().await;
        let lead_bot = insert_bot(&conn, "Lead", BotKind::Primary).await;
        let dev_bot = insert_bot(&conn, "Mio", BotKind::Worker).await;

        // Two same-name projects with distinct folder_ids and paths
        let folder_a = insert_folder(&conn, "acme", "/work/team-a/acme", Some("main")).await;
        let folder_b = insert_folder(&conn, "acme", "/work/team-b/acme", Some("release")).await;

        // Enable teams on both projects sharing the SAME lead_bot_id!
        let team_a = enable_project_team(
            &conn,
            EnableProjectTeamRequest {
                folder_id: folder_a.id,
                lead_bot_id: lead_bot.id,
                role_keys: vec!["mio".into()],
                enabled: Some(true),
            },
        )
        .await
        .expect("enable team A");

        let team_b = enable_project_team(
            &conn,
            EnableProjectTeamRequest {
                folder_id: folder_b.id,
                lead_bot_id: lead_bot.id,
                role_keys: vec!["rei".into()],
                enabled: Some(true),
            },
        )
        .await
        .expect("enable team B");

        // Project A: handoff + draft plan + subsession + verified delivery + unverified delivery
        let handoff_a = upsert_handoff(
            &conn,
            UpsertHandoffRequest {
                folder_id: folder_a.id,
                handoff_uid: "ho-a".into(),
                version: Some(1),
                source_bot_id: Some(lead_bot.id),
                source_row_id: None,
                target_lead_bot_id: Some(lead_bot.id),
                title: "Acme A Feature".into(),
                goal: "Ship feature in repo A".into(),
                constraints: vec!["no breaking API".into()],
                non_goals: vec![],
                acceptance: vec!["unit tests green".into()],
                allowed_materials: vec![],
                approval_scope: vec![],
                state: Some(HandoffState::HandedOff),
            },
        )
        .await
        .expect("handoff A");

        let mut member: project_team_member::ActiveModel =
            project_team_member::Entity::find_by_id(team_a.members[0].id)
                .one(&conn)
                .await
                .unwrap()
                .unwrap()
                .into();
        member.bot_id = Set(Some(dev_bot.id));
        member.update(&conn).await.unwrap();
        let accepted_a = accept_handoff_to_draft_plan(
            &conn,
            handoff_a.id,
            vec![HandoffPlanStepInput {
                title: "Step A1".into(),
                prompt: "Implement A1".into(),
                member_id: Some(team_a.members[0].id),
                mode: Some("task".into()),
                deliverable: Some("code".into()),
                done_when: Some("tests pass".into()),
                depends_on: vec![],
            }],
        )
        .await
        .expect("accept A");

        let step_a = personal_agent_plan_step::Entity::find()
            .filter(personal_agent_plan_step::Column::PlanId.eq(accepted_a.plan_id))
            .one(&conn)
            .await
            .expect("query step A")
            .expect("step A exists");

        let running = insert_work_task(
            &conn, folder_a.id, "Member task", WorkTaskStatus::Running, None, None, None,
        ).await;
        let owned = insert_dispatch(
            &conn, folder_a.id, lead_bot.id, "Lead dispatch", DispatchState::Running, Some(running.id),
        ).await;
        let mut step: personal_agent_plan_step::ActiveModel = step_a.clone().into();
        step.dispatch_id = Set(Some(owned.id));
        step.update(&conn).await.unwrap();

        // Record a subsession on Step A1
        let now = Utc::now();
        plan_step_subsession::ActiveModel {
            id: NotSet,
            plan_id: Set(accepted_a.plan_id),
            step_id: Set(step_a.id),
            dispatch_id: Set(None),
            member_id: Set(Some(team_a.members[0].id)),
            phase: Set(SubsessionPhase::Implement),
            conversation_id: Set(Some(888)),
            status: Set(SubsessionStatus::Done),
            summary: Set(Some("implemented A1".into())),
            diff_ref: Set(None),
            command_results_json: Set(None),
            unverified_json: Set(None),
            input_tokens: Set(1200),
            output_tokens: Set(400),
            created_at: Set(now),
            updated_at: Set(now),
        }
        .insert(&conn)
        .await
        .expect("insert subsession");

        // Delivery 1 in Project A: completed dispatch with MISSING work_task evidence -> evidence_verified == false
        let _disp_unverified = insert_dispatch(
            &conn,
            folder_a.id,
            dev_bot.id,
            "Unverified Delivery A",
            DispatchState::Completed,
            None,
        )
        .await;

        // Delivery 2 in Project A: completed work_task with passing verification -> evidence_verified == true
        let task_verified = insert_work_task(
            &conn,
            folder_a.id,
            "Verified Delivery A",
            WorkTaskStatus::Done,
            Some("All checks passed"),
            Some(3),
            None,
        )
        .await;
        let disp_verified = insert_dispatch(
            &conn,
            folder_a.id,
            dev_bot.id,
            "Verified Delivery A",
            DispatchState::Completed,
            Some(task_verified.id),
        )
        .await;
        personal_agent_verification::ActiveModel {
            id: NotSet,
            bot_id: Set(Some(lead_bot.id)),
            dispatch_id: Set(disp_verified.id),
            check_dispatch_id: Set(None),
            round: Set(1),
            run_seq: Set(1),
            fingerprint: Set("fp-verified".into()),
            state: Set(VerificationState::Accepted),
            check_verdict: Set(Some(CheckVerdict::Pass)),
            check_evidence: Set(Some("cargo test ok".into())),
            decision: Set(Some(AcceptDecision::Accept)),
            reason: Set(Some("verified".into())),
            message: Set(None),
            question: Set(None),
            decided_by: Set(Some(DecidedBy::Assistant)),
            notice_id: Set(None),
            unchecked: Set(false),
            delivered_head: Set(Some("deadbeef".into())),
            merge_commit: Set(None),
            version_guaranteed: Set(Some(true)),
            created_at: Set(now),
            updated_at: Set(now),
            decided_at: Set(Some(now)),
            bundle_version: Set(Some(1)),
            accepted_unverified: Set(false),
        }
        .insert(&conn)
        .await
        .expect("insert verification");

        // Project B: only its own handoff & work task with NO result_summary -> evidence_verified == false
        let _handoff_b = upsert_handoff(
            &conn,
            UpsertHandoffRequest {
                folder_id: folder_b.id,
                handoff_uid: "ho-b".into(),
                version: Some(1),
                source_bot_id: Some(lead_bot.id),
                source_row_id: None,
                target_lead_bot_id: Some(lead_bot.id),
                title: "Acme B Task".into(),
                goal: "Fix repo B only".into(),
                constraints: vec![],
                non_goals: vec![],
                acceptance: vec![],
                allowed_materials: vec![],
                approval_scope: vec![],
                state: Some(HandoffState::Draft),
            },
        )
        .await
        .expect("handoff B");
        let _task_b_unverified = insert_work_task(
            &conn,
            folder_b.id,
            "Repo B Review Missing Evidence",
            WorkTaskStatus::Review,
            None,
            None,
            None,
        )
        .await;

        // Build deterministic workbench views (0 model calls)
        let view_a = build_project_workbench(&conn, folder_a.id)
            .await
            .expect("view A");
        let view_b = build_project_workbench(&conn, folder_b.id)
            .await
            .expect("view B");

        // Strict isolation checks
        assert_eq!(view_a.project.folder_id, folder_a.id);
        assert_eq!(view_a.project.path, "/work/team-a/acme");
        assert_eq!(view_b.project.folder_id, folder_b.id);
        assert_eq!(view_b.project.path, "/work/team-b/acme");

        assert_eq!(view_a.plans.len(), 1);
        assert_eq!(view_a.plans[0].id, accepted_a.plan_id);
        assert_eq!(view_a.plans[0].steps[0].subsession_count, 1);
        assert_eq!(view_a.plans[0].steps[0].subsession_total_tokens, 1600);
        assert!(view_b.plans.is_empty(), "Project B must not see Project A's plan even with shared lead_bot_id");

        assert_eq!(view_a.members.len(), 1);
        assert_eq!(view_a.members[0].role_key, "mio");
        assert!(view_a.members[0].configured);
        assert_eq!(view_a.members[0].bot_id, Some(dev_bot.id));
        let stop = view_a.members[0].stop_target.as_ref().unwrap();
        assert_eq!(stop.owner_bot_id, lead_bot.id);
        assert_eq!(stop.dispatch_id, owned.id);
        assert_eq!(stop.run_seq, Some(running.run_seq));
        assert_eq!(stop.task_updated_at, Some(running.updated_at));
        assert!(view_b.members[0].stop_target.is_none());
        assert_eq!(view_a.plans[0].steps[0].target_id, dev_bot.id);
        assert!(!view_b.members[0].configured);
        assert_eq!(view_b.members.len(), 1);
        assert_eq!(view_b.members[0].role_key, "rei");
        assert_eq!(view_b.members[0].member_id, team_b.members[0].id);

        // Evidence verification checks
        let unverified_a = view_a
            .deliveries
            .iter()
            .find(|d| d.title == "Unverified Delivery A")
            .expect("unverified delivery A");
        assert!(!unverified_a.evidence_verified);

        let verified_a = view_a
            .deliveries
            .iter()
            .find(|d| d.title == "Verified Delivery A")
            .expect("verified delivery A");
        assert!(verified_a.evidence_verified);

        assert_eq!(view_b.deliveries.len(), 1);
        assert_eq!(view_b.deliveries[0].title, "Repo B Review Missing Evidence");
        assert!(
            !view_b.deliveries[0].evidence_verified,
            "missing work_task evidence must be marked evidence_verified == false"
        );

        // Deterministic fingerprint check: calling again with same DB state yields identical fingerprint
        let view_a_again = build_project_workbench(&conn, folder_a.id)
            .await
            .expect("view A again");
        assert_eq!(view_a.sync_fingerprint, view_a_again.sync_fingerprint);

        // Home summary lists both projects independently
        let home = build_workbench_home(&conn).await.expect("home view");
        assert_eq!(home.projects.len(), 2);
        let home_a = home
            .projects
            .iter()
            .find(|p| p.folder_id == folder_a.id)
            .expect("home A");
        let home_b = home
            .projects
            .iter()
            .find(|p| p.folder_id == folder_b.id)
            .expect("home B");
        assert_eq!(home_a.path, "/work/team-a/acme");
        assert_eq!(home_b.path, "/work/team-b/acme");
        assert_eq!(home_b.delivered_count, 1);
        assert_eq!(home.active_handoffs.len(), 1);
        assert_eq!(home.active_handoffs[0].folder_id, folder_b.id);
    }
}
