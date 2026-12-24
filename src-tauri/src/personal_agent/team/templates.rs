//! Versioned default 6-member project team templates and safe upgrade previews.
//!
//! Hard invariants:
//! - Zero hardcoded model or vendor names.
//! - Zero dependency on host-local `~/.claude/agents` or private memory.
//! - Template upgrades NEVER overwrite members marked `custom_edited == true`.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::db::entities::{project_team, project_team_member};

/// Current built-in project team template schema version.
pub const TEAM_TEMPLATE_VERSION: i32 = 1;

/// Static definition of a default project team role.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoleTemplate {
    pub role_key: String,
    pub display_name: String,
    pub role_title: String,
    pub duties: String,
    pub non_goals: String,
    pub work_instructions: String,
    pub template_version: i32,
    pub sort_order: i32,
}

/// Built-in 6-member project team templates.
pub fn default_team_templates() -> Vec<RoleTemplate> {
    vec![
        RoleTemplate {
            role_key: "aoi".into(),
            display_name: "葵".into(),
            role_title: "需求分析".into(),
            duties: "明确需求范围、前置依赖、边界条件与可验证的验收标准。".into(),
            non_goals: "不替用户拍板核心业务取舍，不重复承担全局个人助理的日程与跨项目调度职责。"
                .into(),
            work_instructions: "基于目标、约束与仓库现状输出清晰的范围边界、依赖清单与可验证验收条件，未决事项显式列出供用户确认。"
                .into(),
            template_version: TEAM_TEMPLATE_VERSION,
            sort_order: 10,
        },
        RoleTemplate {
            role_key: "nagi".into(),
            display_name: "凪".into(),
            role_title: "架构设计".into(),
            duties: "评估方案权衡、模块边界、数据模型与接口契约设计。".into(),
            non_goals: "不代替具体实现角色直接提交业务代码或绕过评审结论。".into(),
            work_instructions: "说明备选方案的取舍依据、模块职责边界、数据结构与接口契约，以及迁移与回滚风险。"
                .into(),
            template_version: TEAM_TEMPLATE_VERSION,
            sort_order: 20,
        },
        RoleTemplate {
            role_key: "mio".into(),
            display_name: "澪".into(),
            role_title: "前端开发".into(),
            duties: "负责界面组件实现、状态交互、国际化文案同步与前端自动化测试。".into(),
            non_goals: "不改动任务范围外的无关页面、全局导航或公共样式基线。".into(),
            work_instructions: "遵循现有前端类型与组件分层，只修改任务相关视图并补齐关键交互与边界单测。"
                .into(),
            template_version: TEAM_TEMPLATE_VERSION,
            sort_order: 30,
        },
        RoleTemplate {
            role_key: "rei".into(),
            display_name: "玲".into(),
            role_title: "后端开发".into(),
            duties: "负责后端接口、数据模型与迁移、领域服务及回归测试。".into(),
            non_goals: "不直接修改生产环境数据，不绕过既定权限、幂等与项目边界校验。".into(),
            work_instructions: "保持共享核心逻辑清晰模块化，显式校验边界条件与幂等性，并附带可复现的单元测试。"
                .into(),
            template_version: TEAM_TEMPLATE_VERSION,
            sort_order: 40,
        },
        RoleTemplate {
            role_key: "yuki".into(),
            display_name: "雪".into(),
            role_title: "测试与构建排障".into(),
            duties: "负责问题复现、根因定位、构建与测试排障以及修复证据整理。".into(),
            non_goals: "不自动执行发布、自动部署或未经确认的外部环境变更。".into(),
            work_instructions: "优先建立最小复现并定位根因，保留真实命令输出与未验证项，出现重复失败时先做根因分析再重试。"
                .into(),
            template_version: TEAM_TEMPLATE_VERSION,
            sort_order: 50,
        },
        RoleTemplate {
            role_key: "shion".into(),
            display_name: "紫苑".into(),
            role_title: "文档维护".into(),
            duties: "维护基于源码核实、可实际运行的操作指南、接口说明与变更文档。".into(),
            non_goals: "不承诺未经代码或测试验证的功能、指标与兼容性保证。".into(),
            work_instructions: "文档中的路径、命令、参数与行为必须逐项核对仓库源码，仅记录已落地的真实能力。"
                .into(),
            template_version: TEAM_TEMPLATE_VERSION,
            sort_order: 60,
        },
    ]
}

/// Look up a built-in role template by its stable `role_key`.
pub fn template_by_key(role_key: &str) -> Option<RoleTemplate> {
    default_team_templates()
        .into_iter()
        .find(|t| t.role_key == role_key)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TemplateUpgradeAction {
    Update,
    SkipCustomEdited,
    AddMissing,
    UpToDate,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateFieldDiff {
    pub field: String,
    pub current: String,
    pub incoming: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateUpgradeEntry {
    pub role_key: String,
    pub display_name: String,
    pub member_id: Option<i32>,
    pub action: TemplateUpgradeAction,
    pub current_version: Option<i32>,
    pub target_version: i32,
    pub diffs: Vec<TemplateFieldDiff>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateUpgradePreview {
    pub team_id: i32,
    pub folder_id: i32,
    pub current_template_version: i32,
    pub target_template_version: i32,
    pub has_updates: bool,
    pub entries: Vec<TemplateUpgradeEntry>,
}

/// Compute a non-destructive upgrade preview against the built-in templates.
/// Members with `custom_edited == true` are ALWAYS marked `SkipCustomEdited`
/// with zero diffs so user customizations are never overwritten.
pub fn preview_template_upgrade(
    team: &project_team::Model,
    members: &[project_team_member::Model],
) -> TemplateUpgradePreview {
    let templates = default_team_templates();
    preview_template_upgrade_against(team, members, &templates, TEAM_TEMPLATE_VERSION)
}

/// Parameterized helper allowing upgrade-preview verification against an
/// explicit incoming template set and target version.
pub fn preview_template_upgrade_against(
    team: &project_team::Model,
    members: &[project_team_member::Model],
    templates: &[RoleTemplate],
    target_version: i32,
) -> TemplateUpgradePreview {
    let by_key: HashMap<&str, &project_team_member::Model> = members
        .iter()
        .map(|m| (m.role_key.as_str(), m))
        .collect();

    let mut entries = Vec::with_capacity(templates.len());
    for tmpl in templates {
        if let Some(member) = by_key.get(tmpl.role_key.as_str()) {
            if member.custom_edited {
                entries.push(TemplateUpgradeEntry {
                    role_key: tmpl.role_key.clone(),
                    display_name: member.display_name.clone(),
                    member_id: Some(member.id),
                    action: TemplateUpgradeAction::SkipCustomEdited,
                    current_version: Some(member.template_version),
                    target_version,
                    diffs: Vec::new(),
                });
                continue;
            }

            let mut diffs = Vec::new();
            if member.display_name != tmpl.display_name {
                diffs.push(TemplateFieldDiff {
                    field: "display_name".into(),
                    current: member.display_name.clone(),
                    incoming: tmpl.display_name.clone(),
                });
            }
            if member.duties != tmpl.duties {
                diffs.push(TemplateFieldDiff {
                    field: "duties".into(),
                    current: member.duties.clone(),
                    incoming: tmpl.duties.clone(),
                });
            }
            if member.non_goals != tmpl.non_goals {
                diffs.push(TemplateFieldDiff {
                    field: "non_goals".into(),
                    current: member.non_goals.clone(),
                    incoming: tmpl.non_goals.clone(),
                });
            }
            if member.work_instructions != tmpl.work_instructions {
                diffs.push(TemplateFieldDiff {
                    field: "work_instructions".into(),
                    current: member.work_instructions.clone(),
                    incoming: tmpl.work_instructions.clone(),
                });
            }

            let action = if !diffs.is_empty() || member.template_version < target_version {
                TemplateUpgradeAction::Update
            } else {
                TemplateUpgradeAction::UpToDate
            };

            entries.push(TemplateUpgradeEntry {
                role_key: tmpl.role_key.clone(),
                display_name: tmpl.display_name.clone(),
                member_id: Some(member.id),
                action,
                current_version: Some(member.template_version),
                target_version,
                diffs,
            });
        } else {
            entries.push(TemplateUpgradeEntry {
                role_key: tmpl.role_key.clone(),
                display_name: tmpl.display_name.clone(),
                member_id: None,
                action: TemplateUpgradeAction::AddMissing,
                current_version: None,
                target_version,
                diffs: Vec::new(),
            });
        }
    }

    let has_updates = entries
        .iter()
        .any(|e| e.action == TemplateUpgradeAction::Update);

    TemplateUpgradePreview {
        team_id: team.id,
        folder_id: team.folder_id,
        current_template_version: team.template_version,
        target_template_version: target_version,
        has_updates,
        entries,
    }
}
