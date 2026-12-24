"use client"

import { useCallback, useEffect, useState } from "react"
import {
  AlertOctagon,
  AlertTriangle,
  CheckCircle2,
  ExternalLink,
  GitBranch,
  GitCompareArrows,
  Layers,
  Loader2,
  ShieldAlert,
  Sparkles,
  Users,
} from "lucide-react"
import { useTranslations } from "next-intl"
import { toast } from "sonner"

import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Textarea } from "@/components/ui/textarea"
import {
  personalAgentBots,
  projectTeamConfirmPathChange,
  projectTeamEnable,
  projectTeamMemberUpsert,
  projectTeamTemplates,
} from "@/lib/api"
import { toErrorMessage } from "@/lib/app-error"
import type {
  ProjectWorkbenchView,
  ProjectTeamMemberView,
  RoleTemplate,
  RosterEntry,
  WorkbenchMemberStatus,
} from "@/lib/types"
import type {
  DevWorkbenchTaskBinding,
  RightPaneTab,
} from "@/stores/dev-workbench-store"
import { cn } from "@/lib/utils"

export interface ProjectLeadOverviewProps {
  view: ProjectWorkbenchView
  draft: string
  onDraftChange: (value: string) => void
  onOpenMemberPeek: (member: WorkbenchMemberStatus) => void
  onOpenRightPane: (tab: RightPaneTab, binding: DevWorkbenchTaskBinding) => void
  onOpenModelsTab: () => void
  onJumpToTask: (workTaskId: number, folderId: number) => void
  onJumpToConversation: (conversationId: number) => void
  onRefresh: () => void | Promise<void>
}

export function ProjectLeadOverview({
  view,
  draft,
  onDraftChange,
  onOpenMemberPeek,
  onOpenRightPane,
  onOpenModelsTab,
  onJumpToTask,
  onJumpToConversation,
  onRefresh,
}: ProjectLeadOverviewProps) {
  const t = useTranslations("DevWorkbench")
  const [templates, setTemplates] = useState<RoleTemplate[]>([])
  const [bots, setBots] = useState<RosterEntry[]>([])
  const [selectedRoles, setSelectedRoles] = useState<string[]>([
    "aoi",
    "nagi",
    "mio",
    "rei",
    "yuki",
    "shion",
  ])
  const [selectedLeadBotId, setSelectedLeadBotId] = useState<number | null>(
    null
  )
  const [enablingTeam, setEnablingTeam] = useState(false)
  const [confirmingPath, setConfirmingPath] = useState(false)

  const [savingMember, setSavingMember] = useState<number | null>(null)
  const teamEnabled = view.team?.enabled === true

  useEffect(() => {
    let cancelled = false
    Promise.all([
      teamEnabled
        ? Promise.resolve([])
        : projectTeamTemplates().catch(() => []),
      personalAgentBots().catch((error) => {
        if (!cancelled) toast.error(toErrorMessage(error))
        return []
      }),
    ]).then(([tmplList, botList]) => {
      if (cancelled) return
      setTemplates(tmplList)
      setBots(botList)
      if (botList.length > 0) {
        const primary = botList.find((b) => b.kind === "primary") ?? botList[0]
        setSelectedLeadBotId((prev) => prev ?? primary.id)
      }
    })
    return () => {
      cancelled = true
    }
  }, [teamEnabled, view.project.folder_id])

  const bindMember = async (
    member: ProjectTeamMemberView,
    botId: number | null
  ) => {
    if (
      savingMember != null ||
      member.team_id !== view.team?.id ||
      member.bot_id === botId
    )
      return
    setSavingMember(member.id)
    try {
      await projectTeamMemberUpsert({
        folder_id: view.project.folder_id,
        member_id: member.id,
        bot_id: botId,
        role_key: member.role_key,
        display_name: member.display_name,
        nickname: member.nickname,
        avatar_json: member.avatar_json,
        duties: member.duties,
        non_goals: member.non_goals,
        work_instructions: member.work_instructions,
      })
      await onRefresh()
    } catch (error) {
      toast.error(toErrorMessage(error))
    } finally {
      setSavingMember(null)
    }
  }
  const workers = bots.filter(
    (bot) => bot.kind === "worker" && bot.id !== view.team?.lead_bot_id
  )

  const toggleRole = useCallback((roleKey: string) => {
    setSelectedRoles((prev) =>
      prev.includes(roleKey)
        ? prev.filter((k) => k !== roleKey)
        : [...prev, roleKey]
    )
  }, [])

  const handleEnableTeam = useCallback(async () => {
    if (selectedLeadBotId == null) {
      toast.error(t("team.selectLeadFirst"))
      return
    }
    setEnablingTeam(true)
    try {
      await projectTeamEnable({
        folder_id: view.project.folder_id,
        lead_bot_id: selectedLeadBotId,
        role_keys: selectedRoles,
        enabled: true,
      })
      toast.success(t("team.enabledSuccess"))
      await onRefresh()
    } catch (e) {
      toast.error(toErrorMessage(e))
    } finally {
      setEnablingTeam(false)
    }
  }, [onRefresh, selectedLeadBotId, selectedRoles, t, view.project.folder_id])

  const handleConfirmPathChange = useCallback(async () => {
    setConfirmingPath(true)
    try {
      await projectTeamConfirmPathChange(view.project.folder_id)
      toast.success(t("project.pathChangeConfirmed"))
      await onRefresh()
    } catch (e) {
      toast.error(toErrorMessage(e))
    } finally {
      setConfirmingPath(false)
    }
  }, [onRefresh, t, view.project.folder_id])

  return (
    <div
      data-dw-project-lead={view.project.folder_id}
      className="space-y-5 p-4"
    >
      {/* Project Header */}
      <div className="flex flex-wrap items-start justify-between gap-3 rounded-lg border border-border bg-card p-4">
        <div className="min-w-0 space-y-1">
          <div className="flex flex-wrap items-center gap-2">
            <h2 className="text-base font-semibold text-foreground">
              {view.project.name}
            </h2>
            <Badge variant="outline" className="font-mono text-[10px]">
              #{view.project.folder_id}
            </Badge>
            {view.project.git_branch && (
              <Badge
                variant="secondary"
                className="gap-1 font-mono text-[10px]"
              >
                <GitBranch className="h-3 w-3" />
                {view.project.git_branch}
              </Badge>
            )}
            <Badge
              variant={teamEnabled ? "default" : "outline"}
              className="text-[10px]"
            >
              {teamEnabled ? t("team.enabledBadge") : t("team.optInBadge")}
            </Badge>
          </div>
          <p className="truncate font-mono text-xs text-muted-foreground">
            {view.project.path}
          </p>
        </div>

        <div className="flex items-center gap-1.5">
          <Button
            type="button"
            size="sm"
            variant="outline"
            onClick={onOpenModelsTab}
            className="h-7 gap-1.5 text-xs"
          >
            <Sparkles className="h-3.5 w-3.5" />
            {t("tabs.models")}
          </Button>
        </div>
      </div>

      {/* Path changed banner */}
      {view.project.path_changed && (
        <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-destructive/40 bg-destructive/10 p-3 text-xs text-destructive">
          <span className="flex items-center gap-2">
            <AlertTriangle className="h-4 w-4 shrink-0" />
            {t("project.pathChangedWarning")}
          </span>
          <Button
            type="button"
            size="sm"
            variant="destructive"
            disabled={confirmingPath}
            onClick={handleConfirmPathChange}
            className="h-7 text-xs"
          >
            {confirmingPath && (
              <Loader2 className="mr-1 h-3 w-3 animate-spin" />
            )}
            {t("project.confirmPathChange")}
          </Button>
        </div>
      )}

      {/* Opt-in 6-Member Team Setup (never auto-enabled) */}
      {!teamEnabled && (
        <div className="rounded-lg border border-border bg-card p-4 space-y-3">
          <div className="flex items-start justify-between gap-2">
            <div>
              <h3 className="flex items-center gap-1.5 text-sm font-semibold text-foreground">
                <Users className="h-4 w-4 text-primary" />
                {t("team.setupTitle")}
              </h3>
              <p className="text-xs text-muted-foreground">
                {t("team.setupSubtitle")}
              </p>
            </div>
          </div>

          <div className="space-y-1">
            <label
              htmlFor={`dw-lead-bot-${view.project.folder_id}`}
              className="text-xs font-medium text-muted-foreground"
            >
              {t("team.leadBotLabel")}
            </label>
            <select
              id={`dw-lead-bot-${view.project.folder_id}`}
              value={selectedLeadBotId ?? ""}
              onChange={(e) =>
                setSelectedLeadBotId(
                  e.target.value ? Number.parseInt(e.target.value, 10) : null
                )
              }
              className="h-8 w-full max-w-sm rounded-md border border-input bg-background px-2.5 text-xs text-foreground"
            >
              {bots.length === 0 ? (
                <option value="">{t("team.noBots")}</option>
              ) : (
                bots.map((b) => (
                  <option key={b.id} value={b.id}>
                    {b.name || `#${b.id}`} ({b.kind})
                  </option>
                ))
              )}
            </select>
          </div>

          {templates.length > 0 && (
            <div className="grid gap-2 sm:grid-cols-2 lg:grid-cols-3">
              {templates.map((tmpl) => {
                const checked = selectedRoles.includes(tmpl.role_key)
                return (
                  <button
                    key={tmpl.role_key}
                    type="button"
                    onClick={() => toggleRole(tmpl.role_key)}
                    className={cn(
                      "rounded-md border p-2.5 text-left transition-colors",
                      checked
                        ? "border-primary bg-primary/5"
                        : "border-border bg-background hover:bg-accent/50"
                    )}
                  >
                    <div className="flex items-center justify-between gap-1">
                      <span className="text-xs font-semibold text-foreground">
                        {tmpl.display_name} · {tmpl.role_title}
                      </span>
                      <Badge variant="outline" className="text-[10px]">
                        {tmpl.role_key}
                      </Badge>
                    </div>
                    <p className="mt-1 line-clamp-2 text-[11px] text-muted-foreground">
                      {tmpl.duties}
                    </p>
                  </button>
                )
              })}
            </div>
          )}

          <div className="flex justify-end">
            <Button
              type="button"
              size="sm"
              disabled={enablingTeam || selectedLeadBotId == null}
              onClick={handleEnableTeam}
              className="h-8 gap-1.5 text-xs"
            >
              {enablingTeam && <Loader2 className="h-3.5 w-3.5 animate-spin" />}
              {t("team.enableAction")}
            </Button>
          </div>
        </div>
      )}

      {/* Blockers */}
      <section className="space-y-2">
        <h3 className="flex items-center gap-1.5 text-xs font-semibold uppercase tracking-wide text-muted-foreground">
          <AlertOctagon className="h-3.5 w-3.5 text-destructive" />
          {t("sections.blockers")} ({view.blockers.length})
        </h3>
        {view.blockers.length === 0 ? (
          <p className="rounded-lg border border-dashed border-border p-3 text-xs text-muted-foreground">
            {t("sections.noBlockers")}
          </p>
        ) : (
          <div className="space-y-2">
            {view.blockers.map((b) => (
              <div
                key={b.id}
                data-dw-blocker={b.id}
                className="rounded-lg border border-destructive/40 bg-destructive/5 p-3 space-y-1.5"
              >
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="flex items-center gap-2">
                    <Badge variant="destructive" className="text-[10px]">
                      {b.kind}
                    </Badge>
                    <span className="text-xs font-semibold text-foreground">
                      {b.title}
                    </span>
                  </div>
                  {b.work_task_id != null && (
                    <Button
                      type="button"
                      size="sm"
                      variant="outline"
                      className="h-6 gap-1 text-[11px]"
                      onClick={() =>
                        onOpenRightPane("diff", {
                          workTaskId: b.work_task_id,
                          worktreeFolderId: b.worktree_folder_id,
                          dispatchId: b.dispatch_id,
                          conversationId: b.conversation_id,
                          title: b.title,
                        })
                      }
                    >
                      <GitCompareArrows className="h-3 w-3" />
                      {t("actions.inspect")}
                    </Button>
                  )}
                </div>
                <p className="text-xs text-muted-foreground">{b.detail}</p>
              </div>
            ))}
          </div>
        )}
      </section>

      {/* Pending Decisions */}
      <section className="space-y-2">
        <h3 className="text-xs font-semibold uppercase tracking-wide text-muted-foreground">
          {t("sections.pendingDecisions")} ({view.pending_decisions.length})
        </h3>
        {view.pending_decisions.length === 0 ? (
          <p className="rounded-lg border border-dashed border-border p-3 text-xs text-muted-foreground">
            {t("sections.noPendingDecisions")}
          </p>
        ) : (
          <div className="space-y-2">
            {view.pending_decisions.map((d) => (
              <div
                key={d.id}
                data-dw-decision={d.id}
                className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-border bg-card p-3"
              >
                <div className="min-w-0 space-y-0.5">
                  <div className="flex items-center gap-2">
                    <Badge variant="secondary" className="text-[10px]">
                      {d.kind}
                    </Badge>
                    <span className="truncate text-xs font-medium text-foreground">
                      {d.title}
                    </span>
                  </div>
                  {d.summary && (
                    <p className="truncate text-[11px] text-muted-foreground">
                      {d.summary}
                    </p>
                  )}
                </div>
                <div className="flex items-center gap-1.5">
                  {d.work_task_id != null && (
                    <Button
                      type="button"
                      size="sm"
                      variant="outline"
                      className="h-7 gap-1 text-xs"
                      onClick={() =>
                        onJumpToTask(d.work_task_id!, view.project.folder_id)
                      }
                    >
                      <ExternalLink className="h-3 w-3" />
                      {t("member.openTaskBoard")}
                    </Button>
                  )}
                </div>
              </div>
            ))}
          </div>
        )}
      </section>

      {/* Active Plans & Step Dependencies */}
      <section className="space-y-2">
        <h3 className="flex items-center gap-1.5 text-xs font-semibold uppercase tracking-wide text-muted-foreground">
          <Layers className="h-3.5 w-3.5" />
          {t("sections.plans")} ({view.plans.length})
        </h3>
        {view.plans.length === 0 ? (
          <p className="rounded-lg border border-dashed border-border p-3 text-xs text-muted-foreground">
            {t("sections.noPlans")}
          </p>
        ) : (
          <div className="space-y-3">
            {view.plans.map((plan) => (
              <div
                key={plan.id}
                data-dw-plan={plan.id}
                className="rounded-lg border border-border bg-card p-3 space-y-2.5"
              >
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="flex items-center gap-2">
                    <span className="text-sm font-semibold text-foreground">
                      {plan.title}
                    </span>
                    <Badge variant="outline" className="text-[10px]">
                      {plan.state}
                    </Badge>
                  </div>
                  <span className="font-mono text-[11px] text-muted-foreground">
                    {plan.done_steps}/{plan.total_steps}
                  </span>
                </div>
                {plan.goal && (
                  <p className="text-xs text-muted-foreground">{plan.goal}</p>
                )}
                <div className="space-y-1.5">
                  {plan.steps.map((step) => (
                    <div
                      key={step.id}
                      className="flex flex-wrap items-center justify-between gap-2 rounded border border-border/70 bg-background px-2.5 py-2 text-xs"
                    >
                      <div className="min-w-0 space-y-0.5">
                        <div className="flex flex-wrap items-center gap-1.5">
                          <span className="font-mono text-[11px] text-muted-foreground">
                            #{step.seq}
                          </span>
                          <span className="font-medium text-foreground">
                            {step.title}
                          </span>
                          <Badge variant="secondary" className="text-[10px]">
                            {step.state}
                          </Badge>
                          {step.depends_on.length > 0 && (
                            <span className="font-mono text-[10px] text-muted-foreground">
                              ← [{step.depends_on.join(", ")}]
                            </span>
                          )}
                        </div>
                        <div className="flex flex-wrap items-center gap-2 font-mono text-[10px] text-muted-foreground">
                          <span>{step.target_name}</span>
                          {step.dispatch_id != null && (
                            <span>d{step.dispatch_id}</span>
                          )}
                          {step.work_task_id != null && (
                            <span>task #{step.work_task_id}</span>
                          )}
                          {step.worktree_folder_id != null && (
                            <span>wt #{step.worktree_folder_id}</span>
                          )}
                          {step.subsession_count > 0 && (
                            <span>
                              {step.subsession_count} subs ·{" "}
                              {step.subsession_total_tokens.toLocaleString()}{" "}
                              tok
                            </span>
                          )}
                        </div>
                      </div>
                      <div className="flex items-center gap-1">
                        {step.work_task_id != null && (
                          <Button
                            type="button"
                            size="sm"
                            variant="ghost"
                            className="h-6 px-2 text-[11px]"
                            onClick={() =>
                              onOpenRightPane("diff", {
                                workTaskId: step.work_task_id,
                                worktreeFolderId: step.worktree_folder_id,
                                dispatchId: step.dispatch_id,
                                conversationId: step.conversation_id,
                                title: step.title,
                              })
                            }
                          >
                            {t("rightPane.diff")}
                          </Button>
                        )}
                      </div>
                    </div>
                  ))}
                </div>
              </div>
            ))}
          </div>
        )}
      </section>

      {/* Delivered Outcomes & Acceptance Evidence */}
      <section className="space-y-2">
        <h3 className="text-xs font-semibold uppercase tracking-wide text-muted-foreground">
          {t("sections.deliveries")} ({view.deliveries.length})
        </h3>
        {view.deliveries.length === 0 ? (
          <p className="rounded-lg border border-dashed border-border p-3 text-xs text-muted-foreground">
            {t("sections.noDeliveries")}
          </p>
        ) : (
          <div className="space-y-2">
            {view.deliveries.map((del, idx) => (
              <div
                key={`${del.work_task_id ?? "t"}-${del.dispatch_id ?? "d"}-${idx}`}
                data-dw-delivery={del.work_task_id ?? del.dispatch_id ?? idx}
                className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-border bg-card p-3"
              >
                <div className="min-w-0 space-y-1">
                  <div className="flex flex-wrap items-center gap-2">
                    <span className="truncate text-xs font-semibold text-foreground">
                      {del.title}
                    </span>
                    <Badge variant="outline" className="text-[10px]">
                      {del.status}
                    </Badge>
                    {del.evidence_verified ? (
                      <Badge variant="default" className="gap-1 text-[10px]">
                        <CheckCircle2 className="h-3 w-3" />
                        {t("evidence.verified")}
                      </Badge>
                    ) : (
                      <Badge
                        variant="destructive"
                        data-dw-evidence-unverified="true"
                        className="gap-1 text-[10px]"
                      >
                        <ShieldAlert className="h-3 w-3" />
                        {t("evidence.needsVerification")}
                      </Badge>
                    )}
                  </div>
                  <div className="flex flex-wrap items-center gap-2 font-mono text-[11px] text-muted-foreground">
                    <span>
                      {t("delivery.diffStats", {
                        files: del.files_changed ?? 0,
                        additions: del.additions ?? 0,
                        deletions: del.deletions ?? 0,
                      })}
                    </span>
                    {del.worktree_folder_id != null && (
                      <span>wt #{del.worktree_folder_id}</span>
                    )}
                    {del.acceptance_state && (
                      <span>acceptance: {del.acceptance_state}</span>
                    )}
                  </div>
                </div>

                <div className="flex flex-wrap items-center gap-1.5">
                  <Button
                    type="button"
                    size="sm"
                    variant="outline"
                    className="h-7 gap-1 text-xs"
                    onClick={() =>
                      onOpenRightPane("evidence", {
                        workTaskId: del.work_task_id,
                        worktreeFolderId: del.worktree_folder_id,
                        dispatchId: del.dispatch_id,
                        conversationId: del.conversation_id,
                        title: del.title,
                      })
                    }
                  >
                    {t("rightPane.evidence")}
                  </Button>
                  {del.work_task_id != null && (
                    <Button
                      type="button"
                      size="sm"
                      variant="outline"
                      className="h-7 gap-1 text-xs"
                      onClick={() =>
                        onOpenRightPane("diff", {
                          workTaskId: del.work_task_id,
                          worktreeFolderId: del.worktree_folder_id,
                          dispatchId: del.dispatch_id,
                          conversationId: del.conversation_id,
                          title: del.title,
                        })
                      }
                    >
                      {t("rightPane.diff")}
                    </Button>
                  )}
                  {del.conversation_id != null && (
                    <Button
                      type="button"
                      size="sm"
                      variant="ghost"
                      className="h-7 gap-1 text-xs"
                      onClick={() => onJumpToConversation(del.conversation_id!)}
                    >
                      <ExternalLink className="h-3 w-3" />
                      {t("member.openOriginalSession")}
                    </Button>
                  )}
                  {del.work_task_id != null && (
                    <Button
                      type="button"
                      size="sm"
                      variant="ghost"
                      className="h-7 gap-1 text-xs"
                      onClick={() =>
                        onJumpToTask(del.work_task_id!, view.project.folder_id)
                      }
                    >
                      <ExternalLink className="h-3 w-3" />
                      {t("member.openTaskBoard")}
                    </Button>
                  )}
                </div>
              </div>
            ))}
          </div>
        )}
      </section>

      {/* Quick team roster summary */}
      {view.members.length > 0 && (
        <section className="space-y-2">
          <h3 className="text-xs font-semibold uppercase tracking-wide text-muted-foreground">
            {t("sections.members")} ({view.members.length})
          </h3>
          <div className="divide-y divide-border/60 border-y border-border/60">
            {view.members.map((m) => {
              const row = view.team?.members.find(
                (member) => member.id === m.member_id
              )
              return (
                <div
                  key={m.member_id}
                  className="flex items-center gap-2 py-1.5"
                >
                  <button
                    type="button"
                    onClick={() => onOpenMemberPeek(m)}
                    className="flex flex-1 min-w-0 items-center gap-2 text-left text-xs hover:text-primary"
                    title={m.duties}
                  >
                    <span className="truncate font-medium">
                      {m.display_name}
                    </span>
                    <span className="text-muted-foreground">
                      {t(`memberStatus.${m.status}`)}
                    </span>
                  </button>
                  {row && (
                    <select
                      className="h-7 max-w-[55%] rounded border border-input bg-background px-2 text-xs"
                      aria-label={`${m.display_name} · ${t("handoff.member")}`}
                      disabled={
                        !teamEnabled ||
                        view.team?.path_changed ||
                        savingMember !== null
                      }
                      value={row.bot_id ?? ""}
                      onChange={(e) =>
                        void bindMember(
                          row,
                          e.target.value ? Number(e.target.value) : null
                        )
                      }
                    >
                      <option value="">{t("handoff.unbound")}</option>
                      {row.bot_id != null &&
                        !workers.some((b) => b.id === row.bot_id) && (
                          <option disabled value={row.bot_id}>
                            #{row.bot_id}
                          </option>
                        )}
                      {workers.map((b) => (
                        <option value={b.id} key={b.id}>
                          {b.name} · #{b.id}
                        </option>
                      ))}
                    </select>
                  )}
                </div>
              )
            })}
          </div>
        </section>
      )}

      {/* Per-project Lead Draft Composer (strictly keyed by folder_id in store) */}
      <section className="rounded-lg border border-border bg-card p-3 space-y-2">
        <label
          htmlFor={`dw-project-draft-${view.project.folder_id}`}
          className="text-xs font-semibold text-foreground"
        >
          {t("leadDraft.label")}
        </label>
        <Textarea
          id={`dw-project-draft-${view.project.folder_id}`}
          data-dw-draft-input={view.project.folder_id}
          value={draft}
          onChange={(e) => onDraftChange(e.target.value)}
          placeholder={t("leadDraft.placeholder")}
          rows={2}
          className="text-xs"
        />
      </section>
    </div>
  )
}
