"use client"

import { useCallback, useEffect, useMemo, useState } from "react"
import {
  ArrowRight,
  CheckCircle2,
  FilePlus2,
  Loader2,
  Send,
} from "lucide-react"
import { useTranslations } from "next-intl"
import { toast } from "sonner"

import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Textarea } from "@/components/ui/textarea"
import {
  projectHandoffAcceptDraft,
  projectHandoffUpsert,
  projectTeamList,
} from "@/lib/api"
import { toErrorMessage } from "@/lib/app-error"
import type {
  ProjectHandoffView,
  ProjectTeamView,
  WorkbenchProjectSummary,
} from "@/lib/types"

export interface HandoffEditorProps {
  projects: WorkbenchProjectSummary[]
  fixedFolderId?: number | null
  handoffs: ProjectHandoffView[]
  draft: string
  onDraftChange: (value: string) => void
  onChanged: () => void | Promise<void>
  onOpenProject?: (folderId: number) => void
}

function splitLines(raw: string): string[] {
  return raw
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter((line) => line.length > 0)
}

export function HandoffEditor({
  projects,
  fixedFolderId = null,
  handoffs,
  draft,
  onDraftChange,
  onChanged,
  onOpenProject,
}: HandoffEditorProps) {
  const t = useTranslations("DevWorkbench")
  const [selectedFolderId, setSelectedFolderId] = useState<number | null>(
    fixedFolderId ?? projects[0]?.folder_id ?? null
  )
  const [title, setTitle] = useState("")
  const [constraintsText, setConstraintsText] = useState("")
  const [nonGoalsText, setNonGoalsText] = useState("")
  const [acceptanceText, setAcceptanceText] = useState("")
  const [submitting, setSubmitting] = useState(false)
  const [acceptingId, setAcceptingId] = useState<number | null>(null)

  const [teams, setTeams] = useState<ProjectTeamView[] | null>(null)
  const [teamError, setTeamError] = useState<string | null>(null)
  const [selection, setSelection] = useState<Record<number, number>>({})
  const needsTeam = handoffs.some(
    (h) => h.state === "draft" || h.state === "handed_off"
  )
  useEffect(() => {
    if (!needsTeam) return
    let active = true
    projectTeamList()
      .then((data) => {
        if (active) {
          setTeams(data)
          setTeamError(null)
        }
      })
      .catch((error) => {
        if (active) {
          setTeams(null)
          setTeamError(toErrorMessage(error))
        }
      })
    return () => {
      active = false
    }
  }, [needsTeam, handoffs])

  const effectiveFolderId =
    fixedFolderId ?? selectedFolderId ?? projects[0]?.folder_id ?? null

  const projectById = useMemo(
    () => new Map(projects.map((p) => [p.folder_id, p])),
    [projects]
  )

  const handleSaveHandoff = useCallback(async () => {
    if (effectiveFolderId == null) {
      toast.error(t("handoff.selectProjectFirst"))
      return
    }
    const trimmedTitle = title.trim()
    const trimmedGoal = draft.trim()
    if (!trimmedTitle || !trimmedGoal) {
      toast.error(t("handoff.titleAndGoalRequired"))
      return
    }
    setSubmitting(true)
    try {
      const uid = `ho-${effectiveFolderId}-${Date.now()}`
      await projectHandoffUpsert({
        folder_id: effectiveFolderId,
        handoff_uid: uid,
        title: trimmedTitle,
        goal: trimmedGoal,
        constraints: splitLines(constraintsText),
        non_goals: splitLines(nonGoalsText),
        acceptance: splitLines(acceptanceText),
        state: "handed_off",
      })
      toast.success(t("handoff.saved"))
      setTitle("")
      onDraftChange("")
      setConstraintsText("")
      setNonGoalsText("")
      setAcceptanceText("")
      await onChanged()
    } catch (e) {
      toast.error(toErrorMessage(e))
    } finally {
      setSubmitting(false)
    }
  }, [
    acceptanceText,
    constraintsText,
    draft,
    effectiveFolderId,
    nonGoalsText,
    onChanged,
    onDraftChange,
    t,
    title,
  ])

  const handleAcceptToDraftPlan = useCallback(
    async (handoff: ProjectHandoffView, memberId: number) => {
      setAcceptingId(handoff.id)
      try {
        const result = await projectHandoffAcceptDraft(handoff.id, [
          {
            title: handoff.title,
            prompt: handoff.goal,
            mode: "task",
            member_id: memberId,
            deliverable: "change",
            done_when: handoff.acceptance.join("; ") || null,
            depends_on: [],
          },
        ])
        toast.success(t("handoff.acceptedPlan", { planId: result.plan_id }))
        await onChanged()
        onOpenProject?.(handoff.folder_id)
      } catch (e) {
        toast.error(toErrorMessage(e))
      } finally {
        setAcceptingId(null)
      }
    },
    [onChanged, onOpenProject, t]
  )

  return (
    <div className="space-y-4">
      <div className="rounded-lg border border-border bg-card p-4 space-y-3">
        <div className="flex items-center justify-between gap-2">
          <div>
            <h3 className="text-sm font-semibold text-foreground">
              {t("handoff.editorTitle")}
            </h3>
            <p className="text-xs text-muted-foreground">
              {t("handoff.editorSubtitle")}
            </p>
          </div>
          <Badge variant="outline" className="text-[11px]">
            {t("handoff.draftOnlyBadge")}
          </Badge>
        </div>

        {fixedFolderId == null && (
          <div className="space-y-1">
            <label
              htmlFor="dw-handoff-project"
              className="text-xs font-medium text-muted-foreground"
            >
              {t("handoff.targetProject")}
            </label>
            <select
              id="dw-handoff-project"
              value={effectiveFolderId ?? ""}
              onChange={(e) =>
                setSelectedFolderId(
                  e.target.value ? Number.parseInt(e.target.value, 10) : null
                )
              }
              className="h-9 w-full rounded-md border border-input bg-background px-3 text-xs text-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring"
            >
              {projects.length === 0 ? (
                <option value="">{t("handoff.noProjects")}</option>
              ) : (
                projects.map((p) => (
                  <option key={p.folder_id} value={p.folder_id}>
                    {p.name} — {p.path}
                  </option>
                ))
              )}
            </select>
          </div>
        )}

        <div className="space-y-1">
          <label
            htmlFor="dw-handoff-title"
            className="text-xs font-medium text-muted-foreground"
          >
            {t("handoff.titleLabel")}
          </label>
          <Input
            id="dw-handoff-title"
            value={title}
            onChange={(e) => setTitle(e.target.value)}
            placeholder={t("handoff.titlePlaceholder")}
            className="h-8 text-xs"
          />
        </div>

        <div className="space-y-1">
          <label
            htmlFor="dw-handoff-goal"
            className="text-xs font-medium text-muted-foreground"
          >
            {t("handoff.goalLabel")}
          </label>
          <Textarea
            id="dw-handoff-goal"
            value={draft}
            onChange={(e) => onDraftChange(e.target.value)}
            placeholder={t("handoff.goalPlaceholder")}
            rows={3}
            className="text-xs"
          />
        </div>

        <div className="grid gap-3 md:grid-cols-3">
          <div className="space-y-1">
            <label
              htmlFor="dw-handoff-constraints"
              className="text-xs font-medium text-muted-foreground"
            >
              {t("handoff.constraintsLabel")}
            </label>
            <Textarea
              id="dw-handoff-constraints"
              value={constraintsText}
              onChange={(e) => setConstraintsText(e.target.value)}
              placeholder={t("handoff.onePerLine")}
              rows={2}
              className="text-xs"
            />
          </div>
          <div className="space-y-1">
            <label
              htmlFor="dw-handoff-nongoals"
              className="text-xs font-medium text-muted-foreground"
            >
              {t("handoff.nonGoalsLabel")}
            </label>
            <Textarea
              id="dw-handoff-nongoals"
              value={nonGoalsText}
              onChange={(e) => setNonGoalsText(e.target.value)}
              placeholder={t("handoff.onePerLine")}
              rows={2}
              className="text-xs"
            />
          </div>
          <div className="space-y-1">
            <label
              htmlFor="dw-handoff-acceptance"
              className="text-xs font-medium text-muted-foreground"
            >
              {t("handoff.acceptanceLabel")}
            </label>
            <Textarea
              id="dw-handoff-acceptance"
              value={acceptanceText}
              onChange={(e) => setAcceptanceText(e.target.value)}
              placeholder={t("handoff.onePerLine")}
              rows={2}
              className="text-xs"
            />
          </div>
        </div>

        <div className="flex justify-end">
          <Button
            type="button"
            size="sm"
            disabled={submitting || effectiveFolderId == null}
            onClick={handleSaveHandoff}
            className="h-8 gap-1.5 text-xs"
          >
            {submitting ? (
              <Loader2 className="h-3.5 w-3.5 animate-spin" />
            ) : (
              <Send className="h-3.5 w-3.5" />
            )}
            {t("handoff.submitAction")}
          </Button>
        </div>
      </div>

      <div className="space-y-2">
        <h4 className="text-xs font-semibold uppercase tracking-wide text-muted-foreground">
          {t("handoff.activeListTitle")} ({handoffs.length})
        </h4>
        {handoffs.length === 0 ? (
          <div className="rounded-lg border border-dashed border-border p-4 text-xs text-muted-foreground">
            {t("handoff.empty")}
          </div>
        ) : (
          <div className="space-y-2">
            {handoffs.map((h) => {
              const proj = projectById.get(h.folder_id)
              const canAccept = h.state === "draft" || h.state === "handed_off"
              const team = teams?.find((team) => team.folder_id === h.folder_id)
              const members =
                team?.enabled && !team.path_changed
                  ? team.members.filter((m) => m.enabled)
                  : []
              const selected = members.find(
                (m) =>
                  m.id === selection[h.id] && m.configured && m.bot_id != null
              )
              const blocked =
                teamError ??
                (teams === null
                  ? t("loading")
                  : team?.path_changed
                    ? t("project.pathChangedWarning")
                    : !team?.enabled
                      ? t("team.setupTitle")
                      : !members.some((m) => m.configured && m.bot_id != null)
                        ? t("handoff.noBoundMember")
                        : null)
              return (
                <div
                  key={h.id}
                  data-dw-handoff-id={h.id}
                  className="rounded-lg border border-border bg-card p-3 space-y-2"
                >
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center gap-2">
                        <span className="truncate text-sm font-medium text-foreground">
                          {h.title}
                        </span>
                        <Badge variant="secondary" className="text-[10px]">
                          v{h.version}
                        </Badge>
                        <Badge variant="outline" className="text-[10px]">
                          {h.state}
                        </Badge>
                      </div>
                      {proj && (
                        <p className="truncate text-[11px] text-muted-foreground">
                          {proj.name} · {proj.path}
                        </p>
                      )}
                    </div>
                    <div className="flex items-center gap-1.5">
                      {canAccept && (
                        <Button
                          type="button"
                          size="sm"
                          variant="default"
                          disabled={
                            acceptingId !== null || !selected || !!blocked
                          }
                          onClick={() =>
                            selected && handleAcceptToDraftPlan(h, selected.id)
                          }
                          className="h-7 gap-1 text-xs"
                        >
                          {acceptingId === h.id ? (
                            <Loader2 className="h-3 w-3 animate-spin" />
                          ) : (
                            <FilePlus2 className="h-3 w-3" />
                          )}
                          {t("handoff.acceptToDraft")}
                        </Button>
                      )}
                      {h.plan_id != null && (
                        <Badge
                          variant="secondary"
                          className="gap-1 text-[10px]"
                        >
                          <CheckCircle2 className="h-3 w-3" />
                          Plan #{h.plan_id}
                        </Badge>
                      )}
                      {onOpenProject && (
                        <Button
                          type="button"
                          size="sm"
                          variant="ghost"
                          onClick={() => onOpenProject(h.folder_id)}
                          className="h-7 gap-1 text-xs"
                        >
                          {t("handoff.openProject")}
                          <ArrowRight className="h-3 w-3" />
                        </Button>
                      )}
                    </div>
                  </div>
                  {canAccept && (
                    <div className="space-y-1">
                      <select
                        aria-label={t("handoff.member")}
                        className="h-8 w-full rounded-md border border-input bg-background px-2 text-xs"
                        disabled={!!blocked || acceptingId !== null}
                        value={selected?.id ?? ""}
                        onChange={(event) => {
                          const id = Number(event.target.value)
                          setSelection((prev) => ({ ...prev, [h.id]: id }))
                        }}
                      >
                        <option value="">{t("handoff.member")}</option>
                        {members.map((m) => (
                          <option
                            key={m.id}
                            value={m.id}
                            disabled={!m.configured || m.bot_id == null}
                          >
                            {m.display_name} ·{" "}
                            {m.configured && m.bot_id != null
                              ? `#${m.bot_id}`
                              : t("handoff.unbound")}
                          </option>
                        ))}
                      </select>
                      {blocked && (
                        <p
                          role="status"
                          className="text-xs text-muted-foreground"
                        >
                          {blocked}
                        </p>
                      )}
                    </div>
                  )}
                  <p className="text-xs text-muted-foreground whitespace-pre-wrap">
                    {h.goal}
                  </p>
                  {h.delta && h.delta.changed_fields.length > 0 && (
                    <div className="rounded bg-muted/50 px-2 py-1 text-[11px] text-muted-foreground">
                      {t("handoff.deltaSummary", {
                        version: h.delta.previous_version,
                        fields: h.delta.changed_fields.join(", "),
                      })}
                    </div>
                  )}
                </div>
              )
            })}
          </div>
        )}
      </div>
    </div>
  )
}
