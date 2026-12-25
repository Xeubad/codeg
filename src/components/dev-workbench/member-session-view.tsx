"use client"

import { useCallback, useEffect, useState } from "react"
import {
  AlertTriangle,
  CheckCircle2,
  ExternalLink,
  GitCompareArrows,
  Layers,
  Loader2,
  OctagonX,
  ShieldCheck,
  TerminalSquare,
} from "lucide-react"
import { useTranslations } from "next-intl"
import { toast } from "sonner"

import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { personalAgentDispatchStop, planStepSubsessionList } from "@/lib/api"
import { toErrorMessage } from "@/lib/app-error"
import type {
  StepSubsessionSummary,
  WorkbenchMemberStatus,
  WorkbenchPlanItem,
} from "@/lib/types"
import type {
  BottomPaneTab,
  DevWorkbenchTaskBinding,
  RightPaneTab,
} from "@/stores/dev-workbench-store"

export interface MemberSessionViewProps {
  worktreeAction?: React.ReactNode
  folderId: number
  member: WorkbenchMemberStatus
  plans: WorkbenchPlanItem[]
  isPeek: boolean
  onKeepAsTab?: () => void
  onCloseLayout: () => void
  onOpenRightPane: (tab: RightPaneTab, binding: DevWorkbenchTaskBinding) => void
  onOpenBottomPane: (
    tab: BottomPaneTab,
    binding: DevWorkbenchTaskBinding
  ) => void
  onJumpToTask: (workTaskId: number, folderId: number) => void
  onJumpToConversation: (conversationId: number) => void
  onRefresh: () => void | Promise<void>
}

export function MemberSessionView({
  worktreeAction,
  folderId,
  member,
  plans,
  isPeek,
  onKeepAsTab,
  onCloseLayout,
  onOpenRightPane,
  onOpenBottomPane,
  onJumpToTask,
  onJumpToConversation,
  onRefresh,
}: MemberSessionViewProps) {
  const t = useTranslations("DevWorkbench")
  const [loadedSubs, setLoadedSubs] = useState<{
    key: string
    data: StepSubsessionSummary | null
  } | null>(null)
  const taskCard = useTranslations("PersonalAgent.taskCard")
  const target = member.stop_target
  const stopKey = target
    ? JSON.stringify([folderId, member.member_id, target])
    : null
  const [confirmedKey, setConfirmedKey] = useState<string | null>(null)
  const confirmStop = stopKey != null && confirmedKey === stopKey
  const [stopping, setStopping] = useState(false)

  // Find the plan step associated with this member (if any) in this folder's plans
  const matchedStep = (() => {
    for (const plan of plans) {
      for (const step of plan.steps) {
        if (
          (member.active_dispatch_id != null &&
            step.dispatch_id === member.active_dispatch_id) ||
          (member.active_dispatch_id == null &&
            member.bot_id != null &&
            step.target_kind === "bot" &&
            step.target_id === member.bot_id)
        ) {
          return { planId: plan.id, step }
        }
      }
    }
    return null
  })()

  const stepKey = matchedStep
    ? `${matchedStep.planId}:${matchedStep.step.id}`
    : null

  useEffect(() => {
    if (!matchedStep || !stepKey) return
    let cancelled = false
    planStepSubsessionList(matchedStep.planId, matchedStep.step.id)
      .then((res) => {
        if (!cancelled) setLoadedSubs({ key: stepKey, data: res })
      })
      .catch(() => {
        if (!cancelled) setLoadedSubs({ key: stepKey, data: null })
      })
    return () => {
      cancelled = true
    }
  }, [stepKey]) // eslint-disable-line react-hooks/exhaustive-deps

  const loadingSubs = stepKey != null && loadedSubs?.key !== stepKey
  const subsessions = loadedSubs?.key === stepKey ? loadedSubs.data : null

  const binding: DevWorkbenchTaskBinding = {
    workTaskId: member.active_work_task_id,
    worktreeFolderId: member.active_worktree_folder_id,
    dispatchId: member.active_dispatch_id,
    conversationId: member.active_conversation_id,
    title: member.display_name,
  }

  const handleExplicitStop = useCallback(async () => {
    if (!target || !confirmStop || stopping) return
    setStopping(true)
    try {
      const reply = await personalAgentDispatchStop(
        target.owner_bot_id,
        target.dispatch_id,
        {
          updatedAt: target.updated_at,
          runSeq: target.run_seq,
          taskUpdatedAt: target.task_updated_at,
        }
      )
      if (reply.outcome === "stopped") toast.success(t("member.stopRequested"))
      else if (reply.outcome === "board_refused")
        toast.message(taskCard("boardRefused"))
      else if (
        reply.outcome === "changed" ||
        reply.outcome === "already_stopped"
      )
        toast.message(taskCard("changed"))
      else toast.message(taskCard("pastStopping"))
      setConfirmedKey(null)
      await onRefresh()
    } catch (e) {
      toast.error(toErrorMessage(e))
    } finally {
      setStopping(false)
    }
  }, [target, confirmStop, stopping, onRefresh, t, taskCard])

  return (
    <div data-dw-member-view={member.member_id} className="space-y-4 p-4">
      {/* Header */}
      <div className="flex flex-wrap items-start justify-between gap-3 rounded-lg border border-border bg-card p-4">
        <div className="space-y-1">
          <div className="flex flex-wrap items-center gap-2">
            <h2 className="text-base font-semibold text-foreground">
              {member.display_name}
            </h2>
            <Badge variant="outline" className="font-mono text-[10px]">
              {member.role_key}
            </Badge>
            <Badge
              variant={member.status === "running" ? "default" : "secondary"}
              className="text-[10px]"
            >
              {t(`memberStatus.${member.status}`)}
            </Badge>
            {!member.configured && (
              <Badge variant="destructive" className="text-[10px]">
                {t("member.unconfigured")}
              </Badge>
            )}
            {member.acceptance_passed && (
              <Badge variant="default" className="gap-1 text-[10px]">
                <CheckCircle2 className="h-3 w-3" />
                {t("member.accepted")}
              </Badge>
            )}
          </div>
          <p className="text-xs text-muted-foreground">{member.duties}</p>
          {member.non_goals && (
            <p className="text-[11px] text-muted-foreground/80">
              {t("member.nonGoals")}: {member.non_goals}
            </p>
          )}
        </div>

        <div className="flex flex-wrap items-center gap-1.5">
          {isPeek && onKeepAsTab && (
            <Button
              type="button"
              size="sm"
              variant="secondary"
              onClick={onKeepAsTab}
              className="h-7 text-xs"
            >
              {t("tabs.keep")}
            </Button>
          )}
          <Button
            type="button"
            size="sm"
            variant="outline"
            onClick={onCloseLayout}
            className="h-7 text-xs"
          >
            {isPeek ? t("tabs.closePeekLayout") : t("tabs.closeTabLayout")}
          </Button>
        </div>
      </div>

      {/* Explicit runtime bindings */}
      <div className="rounded-lg border border-border bg-card p-4 space-y-3">
        <h3 className="text-xs font-semibold uppercase tracking-wide text-muted-foreground">
          {t("member.bindingsTitle")}
        </h3>
        <div className="grid gap-2 sm:grid-cols-2 lg:grid-cols-4 text-xs">
          <div className="rounded border border-border/70 bg-background px-2.5 py-2">
            <div className="text-[10px] text-muted-foreground">Dispatch</div>
            <div className="font-mono font-medium text-foreground">
              {member.active_dispatch_id != null
                ? `d${member.active_dispatch_id}`
                : "—"}
            </div>
          </div>
          <div className="rounded border border-border/70 bg-background px-2.5 py-2">
            <div className="text-[10px] text-muted-foreground">Work Task</div>
            <div className="font-mono font-medium text-foreground">
              {member.active_work_task_id != null
                ? `#${member.active_work_task_id}`
                : "—"}
            </div>
          </div>
          <div className="rounded border border-border/70 bg-background px-2.5 py-2">
            <div className="text-[10px] text-muted-foreground">
              Conversation
            </div>
            <div className="font-mono font-medium text-foreground">
              {member.active_conversation_id != null
                ? `#${member.active_conversation_id}`
                : "—"}
            </div>
          </div>
          <div className="rounded border border-border/70 bg-background px-2.5 py-2">
            <div className="flex flex-wrap items-center justify-between gap-1 text-[10px] text-muted-foreground">
              Worktree {worktreeAction}
            </div>
            <div
              data-dw-member-worktree={member.active_worktree_folder_id ?? ""}
              className="font-mono font-medium text-foreground"
            >
              {member.active_worktree_folder_id != null
                ? `folder #${member.active_worktree_folder_id}`
                : "—"}
            </div>
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-2 pt-1">
          <Button
            type="button"
            size="sm"
            variant="outline"
            className="h-7 gap-1.5 text-xs"
            onClick={() => onOpenRightPane("diff", binding)}
          >
            <GitCompareArrows className="h-3.5 w-3.5" />
            {t("member.inspectDiff")}
          </Button>
          <Button
            type="button"
            size="sm"
            variant="outline"
            className="h-7 gap-1.5 text-xs"
            onClick={() => onOpenRightPane("evidence", binding)}
          >
            <ShieldCheck className="h-3.5 w-3.5" />
            {t("member.inspectEvidence")}
          </Button>
          <Button
            type="button"
            size="sm"
            variant="outline"
            className="h-7 gap-1.5 text-xs"
            onClick={() => onOpenBottomPane("logs", binding)}
          >
            <TerminalSquare className="h-3.5 w-3.5" />
            {t("member.inspectLogs")}
          </Button>
          <Button
            type="button"
            size="sm"
            variant="outline"
            className="h-7 gap-1.5 text-xs"
            onClick={() => onOpenBottomPane("terminal", binding)}
          >
            <TerminalSquare className="size-3.5" />
            {t("bottomPane.terminal")}
          </Button>
          {member.active_conversation_id != null && (
            <Button
              type="button"
              size="sm"
              variant="secondary"
              className="h-7 gap-1.5 text-xs"
              onClick={() =>
                onJumpToConversation(member.active_conversation_id!)
              }
            >
              <ExternalLink className="h-3.5 w-3.5" />
              {t("member.openOriginalSession")}
            </Button>
          )}
          {member.active_work_task_id != null && (
            <Button
              type="button"
              size="sm"
              variant="secondary"
              className="h-7 gap-1.5 text-xs"
              onClick={() =>
                onJumpToTask(member.active_work_task_id!, folderId)
              }
            >
              <ExternalLink className="h-3.5 w-3.5" />
              {t("member.openTaskBoard")}
            </Button>
          )}
        </div>
      </div>

      {/* Sub-session phases */}
      <div className="rounded-lg border border-border bg-card p-4 space-y-2.5">
        <div className="flex items-center justify-between">
          <h3 className="flex items-center gap-1.5 text-xs font-semibold uppercase tracking-wide text-muted-foreground">
            <Layers className="h-3.5 w-3.5" />
            {t("member.subsessionsTitle")}
          </h3>
          {subsessions && (
            <span className="font-mono text-[11px] text-muted-foreground">
              {subsessions.subsessions.length} ·{" "}
              {(
                subsessions.total_input_tokens + subsessions.total_output_tokens
              ).toLocaleString()}{" "}
              tok
            </span>
          )}
        </div>
        {loadingSubs ? (
          <div className="flex items-center gap-1.5 text-xs text-muted-foreground">
            <Loader2 className="h-3.5 w-3.5 animate-spin" />
            <span>{t("loading")}</span>
          </div>
        ) : !subsessions || subsessions.subsessions.length === 0 ? (
          <p className="text-xs text-muted-foreground">
            {t("member.noSubsessions")}
          </p>
        ) : (
          <div className="space-y-1.5">
            {subsessions.subsessions.map((ss) => (
              <div
                key={ss.id}
                className="flex items-start justify-between gap-2 rounded border border-border/70 bg-background p-2.5 text-xs"
              >
                <div className="space-y-0.5">
                  <div className="flex items-center gap-1.5">
                    <Badge variant="outline" className="text-[10px]">
                      {ss.phase}
                    </Badge>
                    <Badge variant="secondary" className="text-[10px]">
                      {ss.status}
                    </Badge>
                  </div>
                  {ss.summary && (
                    <p className="text-muted-foreground">{ss.summary}</p>
                  )}
                </div>
                <span className="shrink-0 font-mono text-[10px] text-muted-foreground">
                  {(ss.input_tokens + ss.output_tokens).toLocaleString()} tok
                </span>
              </div>
            ))}
          </div>
        )}
      </div>

      {/* Explicit execution control — strictly separated from layout Close */}
      <div className="rounded-lg border border-border bg-card p-4 space-y-2">
        <div className="flex items-center justify-between gap-2">
          <div>
            <h3 className="text-xs font-semibold text-foreground">
              {t("member.executionControlTitle")}
            </h3>
            <p className="text-[11px] text-muted-foreground">
              {t("member.layoutVsControlNotice")}
            </p>
          </div>
          {target != null && !confirmStop && (
            <Button
              type="button"
              size="sm"
              variant="destructive"
              className="h-7 gap-1 text-xs"
              onClick={() => setConfirmedKey(stopKey)}
            >
              <OctagonX className="h-3.5 w-3.5" />
              {t("member.stopDispatch")}
            </Button>
          )}
        </div>

        {confirmStop && target != null && (
          <div className="flex flex-wrap items-center justify-between gap-2 rounded-md border border-destructive/40 bg-destructive/10 p-2.5 text-xs">
            <span className="flex items-center gap-1.5 text-destructive">
              <AlertTriangle className="h-3.5 w-3.5 shrink-0" />
              {t("member.stopConfirmPrompt", {
                dispatchId: target.dispatch_id,
              })}
            </span>
            <div className="flex items-center gap-1.5">
              <Button
                type="button"
                size="sm"
                variant="ghost"
                className="h-7 text-xs"
                onClick={() => setConfirmedKey(null)}
              >
                {t("cancel")}
              </Button>
              <Button
                type="button"
                size="sm"
                variant="destructive"
                disabled={stopping}
                className="h-7 gap-1 text-xs"
                onClick={handleExplicitStop}
              >
                {stopping && <Loader2 className="h-3 w-3 animate-spin" />}
                {t("member.confirmStopAction")}
              </Button>
            </div>
          </div>
        )}
      </div>
    </div>
  )
}
