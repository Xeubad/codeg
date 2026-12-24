"use client"

import { useEffect, useMemo, useState } from "react"
import {
  AlertTriangle,
  CheckCircle2,
  FileCode2,
  GitCompareArrows,
  Loader2,
  ShieldAlert,
  Maximize2,
  Minimize2,
  X,
} from "lucide-react"
import { useTranslations } from "next-intl"

import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { extractAppCommandError, toErrorMessage } from "@/lib/app-error"
import { subscribe } from "@/lib/platform"
import {
  workTaskChangedFiles,
  workTaskDiff,
  workTaskEvents,
  workTaskGet,
} from "@/lib/api"
import type {
  WorkbenchTerminalTarget,
  WorkbenchDeliveryItem,
  WorkTaskChangedFile,
  WorkTaskEvent,
} from "@/lib/types"
import type {
  BottomPaneTab,
  DevWorkbenchTaskBinding,
  RightPaneTab,
} from "@/stores/dev-workbench-store"
import { WorkbenchTerminal } from "./workbench-terminal"
import { cn } from "@/lib/utils"

export interface RightAuxiliaryPaneProps {
  open: boolean
  activeTab: RightPaneTab
  onTabChange: (tab: RightPaneTab) => void
  onClose: () => void
  binding: DevWorkbenchTaskBinding | null
  deliveries: WorkbenchDeliveryItem[]
}

export function RightAuxiliaryPane({
  open,
  activeTab,
  onTabChange,
  onClose,
  binding,
  deliveries,
}: RightAuxiliaryPaneProps) {
  const t = useTranslations("DevWorkbench")
  const workTaskId = binding?.workTaskId ?? null
  const worktreeFolderId = binding?.worktreeFolderId ?? null
  const dispatchId = binding?.dispatchId ?? null
  const requestKey = `${workTaskId}:${worktreeFolderId}:${dispatchId}:${binding?.conversationId}`
  const [loaded, setLoaded] = useState<{
    key: string
    result:
      | { files: WorkTaskChangedFile[]; diffText: string }
      | { error: string }
  } | null>(null)

  useEffect(() => {
    if (!open || workTaskId == null) return
    let generation = 0
    let disposed = false
    const read = async () => {
      const request = ++generation
      setLoaded(null)
      try {
        const before = await workTaskGet(workTaskId)
        if (disposed || request !== generation) return
        if (
          worktreeFolderId != null &&
          before.worktree_folder_id !== worktreeFolderId
        ) {
          throw new Error(t("rightPane.taskChanged"))
        }
        const [files, diffText] = await Promise.all([
          workTaskChangedFiles(workTaskId),
          workTaskDiff(workTaskId),
        ])
        if (disposed || request !== generation) return
        // A retry can reuse both the task id and the worktree while Git is reading.
        const after = await workTaskGet(workTaskId)
        if (disposed || request !== generation) return
        if (
          before.run_seq !== after.run_seq ||
          before.worktree_folder_id !== after.worktree_folder_id
        ) {
          throw new Error(t("rightPane.taskChanged"))
        }
        setLoaded({ key: requestKey, result: { files, diffText } })
      } catch (err) {
        if (disposed || request !== generation) return
        const key = extractAppCommandError(err)?.i18n_key
        const error =
          key === "DevWorkbench.rightPane.missingBaseline"
            ? t("rightPane.missingBaseline")
            : key === "DevWorkbench.rightPane.missingWorktree"
              ? t("rightPane.missingWorktree")
              : t("rightPane.readFailed", { reason: toErrorMessage(err) })
        setLoaded({ key: requestKey, result: { error } })
      }
    }
    const listener = subscribe<{ kind: string; id?: number }>(
      "task://changed",
      (event) => {
        if (!disposed && (event.kind === "refresh" || event.id === workTaskId))
          void read()
      }
    )
    void listener.then(
      () => {
        if (!disposed) void read()
      },
      (err) => {
        if (!disposed)
          setLoaded({
            key: requestKey,
            result: {
              error: t("rightPane.readFailed", { reason: toErrorMessage(err) }),
            },
          })
      }
    )
    return () => {
      disposed = true
      void listener.then(
        (unsubscribe) => unsubscribe(),
        () => undefined
      )
    }
  }, [open, workTaskId, worktreeFolderId, requestKey, t])

  const result = loaded?.key === requestKey ? loaded.result : null
  const loading = open && workTaskId != null && !result
  const loadError = result && "error" in result ? result.error : null
  const files = result && "files" in result ? result.files : []
  const diffText = result && "diffText" in result ? result.diffText : ""

  const matchedDelivery = useMemo(() => {
    if (workTaskId != null) {
      const byTask = deliveries.find((d) => d.work_task_id === workTaskId)
      if (byTask) return byTask
    }
    if (dispatchId != null) {
      const byDisp = deliveries.find((d) => d.dispatch_id === dispatchId)
      if (byDisp) return byDisp
    }
    return null
  }, [deliveries, dispatchId, workTaskId])

  if (!open) return null

  return (
    <aside
      data-dw-right-pane="open"
      className="flex h-full w-80 shrink-0 flex-col border-l border-border bg-card/60"
    >
      <div className="flex items-center justify-between border-b border-border px-2.5 py-2">
        <div className="flex items-center gap-1">
          {(["files", "diff", "evidence"] as const).map((tab) => (
            <button
              key={tab}
              type="button"
              onClick={() => onTabChange(tab)}
              className={cn(
                "rounded-md px-2 py-1 text-xs font-medium transition-colors",
                activeTab === tab
                  ? "bg-primary/10 text-primary"
                  : "text-muted-foreground hover:bg-accent hover:text-foreground"
              )}
            >
              {t(`rightPane.${tab}`)}
            </button>
          ))}
        </div>
        <Button
          type="button"
          variant="ghost"
          size="icon"
          className="h-6 w-6 text-muted-foreground"
          onClick={onClose}
          aria-label={t("rightPane.close")}
        >
          <X className="h-3.5 w-3.5" />
        </Button>
      </div>

      {/* Explicit binding metadata: strictly by workTaskId / worktreeFolderId, never by folder name */}
      <div className="border-b border-border/60 bg-muted/30 px-3 py-1.5 text-[11px] text-muted-foreground">
        {workTaskId != null || worktreeFolderId != null ? (
          <div className="flex flex-wrap items-center gap-1.5">
            {workTaskId != null && (
              <Badge variant="outline" className="font-mono text-[10px]">
                task #{workTaskId}
              </Badge>
            )}
            {worktreeFolderId != null && (
              <Badge
                variant="outline"
                data-dw-bound-worktree={worktreeFolderId}
                className="font-mono text-[10px]"
              >
                worktree #{worktreeFolderId}
              </Badge>
            )}
          </div>
        ) : (
          <span>{t("rightPane.noTaskBound")}</span>
        )}
      </div>

      <div className="flex-1 overflow-y-auto p-3 text-xs">
        {loading && (
          <div className="flex items-center gap-2 text-muted-foreground">
            <Loader2 className="h-3.5 w-3.5 animate-spin" />
            <span>{t("loading")}</span>
          </div>
        )}
        {loadError && activeTab !== "evidence" && (
          <div
            role="alert"
            className="rounded-md border border-destructive/30 bg-destructive/10 p-2 text-destructive"
          >
            {loadError}
          </div>
        )}

        {!loading && !loadError && activeTab === "files" && (
          <div className="space-y-1.5">
            {workTaskId == null ? (
              <p className="text-muted-foreground">
                {t("rightPane.selectTaskForFiles")}
              </p>
            ) : files.length === 0 ? (
              <p className="text-muted-foreground">
                {t("rightPane.noChangedFiles")}
              </p>
            ) : (
              files.map((f) => (
                <div
                  key={f.file}
                  className="flex items-center justify-between gap-2 rounded border border-border/60 bg-background px-2 py-1.5"
                >
                  <span className="flex min-w-0 items-center gap-1.5 truncate font-mono text-[11px]">
                    <FileCode2 className="h-3.5 w-3.5 shrink-0 text-muted-foreground" />
                    <span className="truncate">{f.file}</span>
                  </span>
                  <span className="shrink-0 font-mono text-[10px] text-muted-foreground">
                    +{f.additions} / -{f.deletions}
                  </span>
                </div>
              ))
            )}
          </div>
        )}

        {!loading && !loadError && activeTab === "diff" && (
          <div className="space-y-2">
            {workTaskId == null ? (
              <p className="text-muted-foreground">
                {t("rightPane.selectTaskForDiff")}
              </p>
            ) : diffText.trim().length === 0 ? (
              <div className="space-y-1 text-muted-foreground">
                <div className="flex items-center gap-1.5">
                  <GitCompareArrows className="h-3.5 w-3.5" />
                  <span>
                    {t(
                      files.length
                        ? "rightPane.noDiffAvailable"
                        : "rightPane.noChangedFiles"
                    )}
                  </span>
                </div>
              </div>
            ) : (
              <pre className="overflow-x-auto rounded-md border border-border bg-background p-2 font-mono text-[11px] leading-relaxed text-foreground">
                {diffText}
              </pre>
            )}
          </div>
        )}

        {!loading && activeTab === "evidence" && (
          <div className="space-y-2.5">
            {matchedDelivery ? (
              <div className="rounded-lg border border-border bg-background p-3 space-y-2">
                <div className="flex items-center justify-between gap-2">
                  <span className="font-medium text-foreground truncate">
                    {matchedDelivery.title}
                  </span>
                  {matchedDelivery.evidence_verified ? (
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
                <div className="space-y-1 text-[11px] text-muted-foreground">
                  <div>
                    {t("evidence.statusLabel")}:{" "}
                    <span className="font-mono text-foreground">
                      {matchedDelivery.status}
                    </span>
                  </div>
                  <div>
                    {t("evidence.acceptanceLabel")}:{" "}
                    <span className="font-mono text-foreground">
                      {matchedDelivery.acceptance_state ?? t("evidence.none")}
                    </span>
                  </div>
                  <div>
                    {t("delivery.diffStats", {
                      files: matchedDelivery.files_changed ?? 0,
                      additions: matchedDelivery.additions ?? 0,
                      deletions: matchedDelivery.deletions ?? 0,
                    })}
                  </div>
                </div>
                {!matchedDelivery.evidence_verified && (
                  <div className="flex items-start gap-1.5 rounded bg-destructive/10 p-2 text-[11px] text-destructive">
                    <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0" />
                    <span>{t("evidence.unverifiedHint")}</span>
                  </div>
                )}
              </div>
            ) : (
              <div
                data-dw-evidence-unverified="true"
                className="rounded-lg border border-dashed border-border p-3 text-muted-foreground space-y-1"
              >
                <div className="flex items-center gap-1.5 font-medium text-foreground">
                  <ShieldAlert className="h-3.5 w-3.5 text-destructive" />
                  <span>{t("evidence.needsVerification")}</span>
                </div>
                <p className="text-[11px]">{t("rightPane.noEvidenceBound")}</p>
              </div>
            )}
          </div>
        )}
      </div>
    </aside>
  )
}

export interface BottomSplitPaneProps {
  target: WorkbenchTerminalTarget | null
  targetError?: string
  expanded: boolean
  onExpand: () => void
  open: boolean
  activeTab: BottomPaneTab
  splitRatio: number
  onTabChange: (tab: BottomPaneTab) => void
  onSplitRatioChange: (ratio: number) => void
  onClose: () => void
  binding: DevWorkbenchTaskBinding | null
}

export function BottomSplitPane({
  target,
  targetError,
  expanded,
  onExpand,
  open,
  activeTab,
  splitRatio,
  onTabChange,
  onSplitRatioChange,
  onClose,
  binding,
}: BottomSplitPaneProps) {
  const t = useTranslations("DevWorkbench")
  const [loadedEvents, setLoadedEvents] = useState<{
    taskId: number
    rows: WorkTaskEvent[]
  } | null>(null)

  const workTaskId = binding?.workTaskId ?? null
  const worktreeFolderId = binding?.worktreeFolderId ?? null

  useEffect(() => {
    if (!open || activeTab === "terminal" || workTaskId == null) return
    let cancelled = false
    workTaskEvents(workTaskId, 100)
      .then((rows) => {
        if (!cancelled) setLoadedEvents({ taskId: workTaskId, rows })
      })
      .catch(() => {
        if (!cancelled) setLoadedEvents({ taskId: workTaskId, rows: [] })
      })
    return () => {
      cancelled = true
    }
  }, [open, activeTab, workTaskId])

  const loading =
    open && workTaskId != null && loadedEvents?.taskId !== workTaskId
  const events = loadedEvents?.taskId === workTaskId ? loadedEvents.rows : []

  if (!open) return null

  const heightPercent = Math.round(splitRatio * 100)

  return (
    <section
      data-dw-bottom-pane="open"
      style={{ height: expanded ? "100%" : `${heightPercent}%` }}
      className={cn(
        "flex min-h-0 shrink-0 flex-col border-t border-border bg-card/80",
        !expanded && "min-h-36 max-h-[65%]"
      )}
    >
      <div className="flex items-center justify-between border-b border-border px-3 py-1.5">
        <div className="flex items-center gap-1">
          {(["terminal", "output", "logs"] as const).map((tab) => (
            <button
              key={tab}
              type="button"
              onClick={() => onTabChange(tab)}
              className={cn(
                "rounded-md px-2 py-0.5 text-xs font-medium transition-colors",
                activeTab === tab
                  ? "bg-primary/10 text-primary"
                  : "text-muted-foreground hover:bg-accent hover:text-foreground"
              )}
            >
              {t(`bottomPane.${tab}`)}
            </button>
          ))}
          {worktreeFolderId != null && (
            <Badge variant="outline" className="ml-2 font-mono text-[10px]">
              worktree #{worktreeFolderId}
            </Badge>
          )}
          {workTaskId != null && (
            <Badge variant="outline" className="font-mono text-[10px]">
              task #{workTaskId}
            </Badge>
          )}
        </div>

        <div className="flex items-center gap-1">
          {activeTab === "terminal" && (
            <Button
              type="button"
              size="icon"
              variant="ghost"
              className="size-6"
              onClick={onExpand}
              aria-label={expanded ? t("pty.restore") : t("pty.focus")}
            >
              {expanded ? (
                <Minimize2 className="size-3.5" />
              ) : (
                <Maximize2 className="size-3.5" />
              )}
            </Button>
          )}
          {!expanded && (
            <Button
              type="button"
              variant="ghost"
              size="sm"
              className="h-6 px-1.5 font-mono text-[10px] text-muted-foreground"
              onClick={() => onSplitRatioChange(splitRatio < 0.45 ? 0.5 : 0.3)}
            >
              {heightPercent}%
            </Button>
          )}
          <Button
            type="button"
            variant="ghost"
            size="icon"
            className="h-6 w-6 text-muted-foreground"
            onClick={onClose}
            aria-label={t("bottomPane.close")}
          >
            <X className="h-3.5 w-3.5" />
          </Button>
        </div>
      </div>

      <div
        className={cn(
          "min-h-0 flex-1 font-mono text-[11px]",
          activeTab === "terminal" ? "overflow-hidden" : "overflow-y-auto p-3"
        )}
      >
        {activeTab === "terminal" &&
          (target && binding ? (
            <WorkbenchTerminal
              key={`${target.folderId}:${target.workTaskId}:${target.expectRunSeq}:${target.expectWorktreeFolderId}`}
              target={target}
              binding={binding}
            />
          ) : (
            <p
              className="p-3 text-xs text-muted-foreground"
              role={targetError ? "alert" : "status"}
            >
              {targetError || t("pty.unbound")}
            </p>
          ))}

        {(activeTab === "output" || activeTab === "logs") && (
          <div className="space-y-1">
            {loading ? (
              <div className="flex items-center gap-1.5 text-muted-foreground">
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
                <span>{t("loading")}</span>
              </div>
            ) : workTaskId == null ? (
              <p className="text-muted-foreground">
                {t("bottomPane.noTaskBound")}
              </p>
            ) : events.length === 0 ? (
              <p className="text-muted-foreground">{t("bottomPane.noLogs")}</p>
            ) : (
              events.map((ev) => (
                <div
                  key={ev.id}
                  className="flex items-baseline gap-2 border-b border-border/40 py-1 text-foreground"
                >
                  <span className="shrink-0 text-[10px] text-muted-foreground">
                    [{ev.kind}]
                  </span>
                  <span className="break-all">
                    {ev.actor}
                    {ev.payload ? ` · ${JSON.stringify(ev.payload)}` : ""}
                  </span>
                </div>
              ))
            )}
          </div>
        )}
      </div>
    </section>
  )
}
