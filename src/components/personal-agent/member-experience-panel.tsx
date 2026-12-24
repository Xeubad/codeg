"use client"

import { useCallback, useEffect, useMemo, useState } from "react"
import {
  AlertTriangle,
  Ban,
  BookOpen,
  Check,
  Eye,
  FileCode2,
  Filter,
  History,
  Loader2,
  Lock,
  Pencil,
  Plus,
  RefreshCw,
  ShieldCheck,
  Trash2,
  X,
} from "lucide-react"
import { useTranslations } from "next-intl"
import { toast } from "sonner"

import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import {
  experienceConfirm,
  experienceCreateCandidate,
  experienceDelete,
  experienceEdit,
  experienceList,
  experienceRecallPreview,
  experienceReject,
  experienceRevoke,
  experienceTaskUsed,
} from "@/lib/api"
import { toErrorMessage } from "@/lib/app-error"
import type {
  ExperienceLayer,
  ExperienceRecallResult,
  ExperienceStatus,
  ExperienceView,
  TaskRecalledExperienceView,
} from "@/lib/types"
import { cn } from "@/lib/utils"

type LayerFilter = "all" | ExperienceLayer
type StatusFilter =
  | "all"
  | "candidate"
  | "confirmed"
  | "needs_review"
  | "revoked"

export interface ExperienceMemberOption {
  member_id: number
  display_name: string
  role_key: string
}

export interface MemberExperiencePanelProps {
  folderId?: number | null
  memberId?: number | null
  botId?: number | null
  dispatchId?: number | null
  members?: ExperienceMemberOption[]
  embedded?: boolean
}

interface EditDraft {
  mode: "confirm" | "edit"
  id: number
  experienceUid: string
  title: string
  body: string
  applicability: string
  layer: ExperienceLayer
  moduleScope: string
  taskType: string
  keywordsText: string
  crossProjectAllowed: boolean
  privateMarked: boolean
}

const LAYERS: readonly ExperienceLayer[] = [
  "l1_global",
  "l2_project",
  "l3_member",
  "l4_task",
]

const STATUS_FILTERS: readonly StatusFilter[] = [
  "all",
  "candidate",
  "confirmed",
  "needs_review",
  "revoked",
]

function parseCsv(raw: string): string[] {
  return raw
    .split(",")
    .map((s) => s.trim())
    .filter((s) => s.length > 0)
}

function statusBadgeVariant(
  status: ExperienceStatus
): "default" | "secondary" | "destructive" | "outline" {
  switch (status) {
    case "confirmed":
      return "default"
    case "candidate":
      return "secondary"
    case "needs_review":
      return "outline"
    case "revoked":
    case "deleted":
      return "destructive"
  }
}

export function MemberExperiencePanel({
  folderId = null,
  memberId = null,
  botId = null,
  dispatchId = null,
  members = [],
  embedded = false,
}: MemberExperiencePanelProps) {
  const t = useTranslations("MemberExperience")

  const [layerFilter, setLayerFilter] = useState<LayerFilter>("all")
  const [statusFilter, setStatusFilter] = useState<StatusFilter>("all")
  const [memberOverride, setMemberOverride] = useState<{
    propKey: number | null
    value: number | null
  } | null>(null)
  const memberFilter =
    memberOverride && memberOverride.propKey === memberId
      ? memberOverride.value
      : memberId
  const [items, setItems] = useState<ExperienceView[]>([])
  const [loading, setLoading] = useState(true)
  const [busyKey, setBusyKey] = useState<string | null>(null)

  // Quick-add candidate form ("Remember this")
  const [showCreate, setShowCreate] = useState(false)
  const [createLayer, setCreateLayer] = useState<ExperienceLayer>(
    folderId != null ? "l3_member" : "l1_global"
  )
  const [createTitle, setCreateTitle] = useState("")
  const [createBody, setCreateBody] = useState("")
  const [createApplicability, setCreateApplicability] = useState("")
  const [createModuleScope, setCreateModuleScope] = useState("")
  const [createTaskType, setCreateTaskType] = useState("")
  const [createKeywords, setCreateKeywords] = useState("")
  const [createPrivate, setCreatePrivate] = useState(false)
  const [createCrossProject, setCreateCrossProject] = useState(false)

  // Inline confirm-edit or versioned edit modal/card
  const [editDraft, setEditDraft] = useState<EditDraft | null>(null)

  // "Used in this task" panel state
  const [dispatchInputOverride, setDispatchInputOverride] = useState<{
    propKey: number | null
    value: string
  } | null>(null)
  const dispatchInput =
    dispatchInputOverride && dispatchInputOverride.propKey === dispatchId
      ? dispatchInputOverride.value
      : dispatchId != null
        ? String(dispatchId)
        : ""
  const [taskUsed, setTaskUsed] = useState<TaskRecalledExperienceView[]>([])
  const [loadingTaskUsed, setLoadingTaskUsed] = useState(false)
  const [loadedDispatchId, setLoadedDispatchId] = useState<number | null>(
    dispatchId
  )

  // "Preview Recall & Budget" tester state
  const [previewModuleScope, setPreviewModuleScope] = useState("")
  const [previewTaskType, setPreviewTaskType] = useState("")
  const [previewQuery, setPreviewQuery] = useState("")
  const [previewKeywords, setPreviewKeywords] = useState("")
  const [previewTargetWindow, setPreviewTargetWindow] = useState("128000")
  const [previewWindowReliable, setPreviewWindowReliable] = useState(true)
  const [previewOccupied, setPreviewOccupied] = useState("4000")
  const [previewRequiredInput, setPreviewRequiredInput] = useState("12000")
  const [previewAttachmentTokens, setPreviewAttachmentTokens] = useState("500")
  const [previewWorkReserve, setPreviewWorkReserve] = useState("16000")
  const [previewAllowCrossProject, setPreviewAllowCrossProject] =
    useState(false)
  const [previewLoading, setPreviewLoading] = useState(false)
  const [previewResult, setPreviewResult] =
    useState<ExperienceRecallResult | null>(null)

  const loadExperiences = useCallback(async () => {
    setLoading(true)
    try {
      const list = await experienceList({
        layer: layerFilter === "all" ? null : layerFilter,
        status: statusFilter === "all" ? null : statusFilter,
        folder_id: folderId,
        member_id: memberFilter,
        bot_id: folderId == null ? botId : null,
      })
      setItems(list)
    } catch (e) {
      toast.error(toErrorMessage(e))
    } finally {
      setLoading(false)
    }
  }, [botId, folderId, layerFilter, memberFilter, statusFilter])

  useEffect(() => {
    let active = true
    experienceList({
      layer: layerFilter === "all" ? null : layerFilter,
      status: statusFilter === "all" ? null : statusFilter,
      folder_id: folderId,
      member_id: memberFilter,
      bot_id: folderId == null ? botId : null,
    })
      .then((list) => {
        if (active) setItems(list)
      })
      .catch((e) => {
        if (active) toast.error(toErrorMessage(e))
      })
      .finally(() => {
        if (active) setLoading(false)
      })
    return () => {
      active = false
    }
  }, [botId, folderId, layerFilter, memberFilter, statusFilter])

  const loadTaskUsed = useCallback(async (targetDispatchId: number) => {
    setLoadingTaskUsed(true)
    try {
      const rows = await experienceTaskUsed(targetDispatchId)
      setTaskUsed(rows)
      setLoadedDispatchId(targetDispatchId)
    } catch (e) {
      toast.error(toErrorMessage(e))
    } finally {
      setLoadingTaskUsed(false)
    }
  }, [])

  useEffect(() => {
    if (dispatchId == null) return
    let active = true
    experienceTaskUsed(dispatchId)
      .then((rows) => {
        if (active) {
          setTaskUsed(rows)
          setLoadedDispatchId(dispatchId)
        }
      })
      .catch((e) => {
        if (active) toast.error(toErrorMessage(e))
      })
      .finally(() => {
        if (active) setLoadingTaskUsed(false)
      })
    return () => {
      active = false
    }
  }, [dispatchId])

  const candidates = useMemo(
    () =>
      items.filter(
        (item) => item.status === "candidate" || item.status === "needs_review"
      ),
    [items]
  )

  const managedItems = useMemo(
    () =>
      items.filter(
        (item) => item.status !== "candidate" && item.status !== "needs_review"
      ),
    [items]
  )

  const handleCreateCandidate = async () => {
    if (!createTitle.trim() || !createBody.trim()) {
      toast.error(t("validation.titleAndBodyRequired"))
      return
    }
    setBusyKey("create")
    try {
      const res = await experienceCreateCandidate({
        layer: createLayer,
        folder_id: createLayer === "l1_global" ? null : folderId,
        member_id: createLayer === "l3_member" ? memberFilter : null,
        bot_id: botId,
        module_scope: createModuleScope.trim(),
        task_type: createTaskType.trim(),
        keywords: parseCsv(createKeywords),
        title: createTitle.trim(),
        body: createBody.trim(),
        applicability: createApplicability.trim(),
        private_marked: createPrivate,
        cross_project_allowed: createPrivate ? false : createCrossProject,
      })
      if (res.deduplicated) {
        toast.info(t("toasts.deduplicated"))
      } else {
        toast.success(t("toasts.candidateCreated"))
      }
      setCreateTitle("")
      setCreateBody("")
      setCreateApplicability("")
      setCreateModuleScope("")
      setCreateTaskType("")
      setCreateKeywords("")
      setCreatePrivate(false)
      setCreateCrossProject(false)
      setShowCreate(false)
      await loadExperiences()
    } catch (e) {
      toast.error(toErrorMessage(e))
    } finally {
      setBusyKey(null)
    }
  }

  const handleConfirmQuick = async (item: ExperienceView) => {
    setBusyKey(`confirm:${item.id}`)
    try {
      await experienceConfirm(item.id, {})
      toast.success(t("toasts.confirmed"))
      await loadExperiences()
    } catch (e) {
      toast.error(toErrorMessage(e))
    } finally {
      setBusyKey(null)
    }
  }

  const handleReject = async (item: ExperienceView) => {
    setBusyKey(`reject:${item.id}`)
    try {
      await experienceReject(item.id)
      toast.success(t("toasts.rejected"))
      await loadExperiences()
    } catch (e) {
      toast.error(toErrorMessage(e))
    } finally {
      setBusyKey(null)
    }
  }

  const openEditor = (item: ExperienceView, mode: "confirm" | "edit") => {
    setEditDraft({
      mode,
      id: item.id,
      experienceUid: item.experience_uid,
      title: item.title,
      body: item.body,
      applicability: item.applicability,
      layer: item.layer,
      moduleScope: item.module_scope,
      taskType: item.task_type,
      keywordsText: item.keywords.join(", "),
      crossProjectAllowed: item.cross_project_allowed,
      privateMarked: item.private_marked,
    })
  }

  const handleSaveDraft = async () => {
    if (!editDraft) return
    if (!editDraft.title.trim() || !editDraft.body.trim()) {
      toast.error(t("validation.titleAndBodyRequired"))
      return
    }
    setBusyKey(`save:${editDraft.experienceUid}`)
    try {
      const payload = {
        title: editDraft.title.trim(),
        body: editDraft.body.trim(),
        applicability: editDraft.applicability.trim(),
        layer: editDraft.layer,
        module_scope: editDraft.moduleScope.trim(),
        task_type: editDraft.taskType.trim(),
        keywords: parseCsv(editDraft.keywordsText),
        private_marked: editDraft.privateMarked,
        cross_project_allowed: editDraft.privateMarked
          ? false
          : editDraft.crossProjectAllowed,
      }
      if (editDraft.mode === "confirm") {
        await experienceConfirm(editDraft.id, payload)
        toast.success(t("toasts.confirmed"))
      } else {
        await experienceEdit(editDraft.experienceUid, payload)
        toast.success(t("toasts.versionUpdated"))
      }
      setEditDraft(null)
      await loadExperiences()
    } catch (e) {
      toast.error(toErrorMessage(e))
    } finally {
      setBusyKey(null)
    }
  }

  const handleToggleCrossProject = async (item: ExperienceView) => {
    if (item.private_marked) return
    setBusyKey(`cross:${item.experience_uid}`)
    try {
      await experienceEdit(item.experience_uid, {
        cross_project_allowed: !item.cross_project_allowed,
      })
      toast.success(t("toasts.versionUpdated"))
      await loadExperiences()
    } catch (e) {
      toast.error(toErrorMessage(e))
    } finally {
      setBusyKey(null)
    }
  }

  const handleRevoke = async (item: ExperienceView) => {
    setBusyKey(`revoke:${item.experience_uid}`)
    try {
      await experienceRevoke(item.experience_uid)
      toast.success(t("toasts.revoked"))
      await loadExperiences()
    } catch (e) {
      toast.error(toErrorMessage(e))
    } finally {
      setBusyKey(null)
    }
  }

  const handleDelete = async (item: ExperienceView) => {
    setBusyKey(`delete:${item.experience_uid}`)
    try {
      await experienceDelete(item.experience_uid)
      toast.success(t("toasts.deleted"))
      await loadExperiences()
    } catch (e) {
      toast.error(toErrorMessage(e))
    } finally {
      setBusyKey(null)
    }
  }

  const handleRunRecallPreview = async () => {
    setPreviewLoading(true)
    try {
      const parseNum = (v: string, fallback = 0) => {
        const n = Number.parseInt(v, 10)
        return Number.isFinite(n) && n >= 0 ? n : fallback
      }
      const res = await experienceRecallPreview({
        dispatch_id: loadedDispatchId,
        folder_id: folderId,
        member_id: memberFilter,
        bot_id: botId,
        module_scope: previewModuleScope.trim(),
        task_type: previewTaskType.trim(),
        query_text: previewQuery.trim(),
        keywords: parseCsv(previewKeywords),
        allow_cross_project_reuse: previewAllowCrossProject,
        target_window: parseNum(previewTargetWindow, 0),
        window_reliable: previewWindowReliable,
        occupied_tokens: parseNum(previewOccupied, 0),
        required_input_tokens: parseNum(previewRequiredInput, 0),
        uncounted_attachment_tokens: parseNum(previewAttachmentTokens, 0),
        work_reserve_tokens: parseNum(previewWorkReserve, 0),
        record_recall: false,
      })
      setPreviewResult(res)
    } catch (e) {
      toast.error(toErrorMessage(e))
    } finally {
      setPreviewLoading(false)
    }
  }

  const handleFetchTaskUsed = () => {
    const parsed = Number.parseInt(dispatchInput.trim(), 10)
    if (!Number.isFinite(parsed) || parsed <= 0) {
      toast.error(t("validation.invalidDispatchId"))
      return
    }
    void loadTaskUsed(parsed)
  }

  return (
    <div
      data-exp-panel="true"
      className={cn("space-y-5", !embedded && "mx-auto max-w-5xl p-4")}
    >
      {/* Header */}
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="space-y-1">
          <div className="flex items-center gap-2">
            <BookOpen className="h-4 w-4 text-primary" />
            <h2 className="text-base font-semibold text-foreground">
              {t("title")}
            </h2>
            <Badge variant="outline" className="text-[10px]">
              {t("badges.zeroModelCalls")}
            </Badge>
            <Badge variant="secondary" className="text-[10px]">
              {t("badges.autoReflectOff")}
            </Badge>
          </div>
          <p className="text-xs text-muted-foreground">{t("subtitle")}</p>
        </div>

        <div className="flex items-center gap-2">
          <Button
            type="button"
            size="sm"
            variant="outline"
            data-exp-open-create="true"
            onClick={() => setShowCreate((prev) => !prev)}
            className="h-8 gap-1.5 text-xs"
          >
            <Plus className="h-3.5 w-3.5" />
            {t("actions.rememberThis")}
          </Button>
          <Button
            type="button"
            size="sm"
            variant="ghost"
            onClick={() => void loadExperiences()}
            disabled={loading}
            className="h-8 gap-1.5 text-xs"
          >
            <RefreshCw
              className={cn("h-3.5 w-3.5", loading && "animate-spin")}
            />
            {t("actions.refresh")}
          </Button>
        </div>
      </div>

      {/* Filters */}
      <div className="flex flex-wrap items-center gap-3 rounded-lg border border-border bg-card/60 p-3">
        <div className="flex items-center gap-1.5 text-xs text-muted-foreground">
          <Filter className="h-3.5 w-3.5" />
          <span>{t("filters.layer")}</span>
        </div>
        <div className="flex flex-wrap items-center gap-1">
          {(["all", ...LAYERS] as const).map((layer) => (
            <Button
              key={layer}
              type="button"
              size="sm"
              variant={layerFilter === layer ? "default" : "outline"}
              data-exp-filter-layer={layer}
              onClick={() => setLayerFilter(layer)}
              className="h-7 px-2 text-[11px]"
            >
              {t(`layers.${layer}`)}
            </Button>
          ))}
        </div>

        <div className="h-4 w-px bg-border" />

        <div className="flex items-center gap-1.5 text-xs text-muted-foreground">
          <span>{t("filters.status")}</span>
        </div>
        <div className="flex flex-wrap items-center gap-1">
          {STATUS_FILTERS.map((st) => (
            <Button
              key={st}
              type="button"
              size="sm"
              variant={statusFilter === st ? "default" : "outline"}
              data-exp-filter-status={st}
              onClick={() => setStatusFilter(st)}
              className="h-7 px-2 text-[11px]"
            >
              {t(`statuses.${st}`)}
            </Button>
          ))}
        </div>

        {members.length > 0 && (
          <>
            <div className="h-4 w-px bg-border" />
            <label className="flex items-center gap-1.5 text-xs text-muted-foreground">
              <span>{t("filters.member")}</span>
              <select
                aria-label={t("filters.member")}
                value={memberFilter != null ? String(memberFilter) : ""}
                onChange={(e) => {
                  const val = e.target.value
                  setMemberOverride({
                    propKey: memberId,
                    value: val ? Number.parseInt(val, 10) : null,
                  })
                }}
                className="h-7 rounded-md border border-input bg-background px-2 text-xs text-foreground"
              >
                <option value="">{t("filters.allMembers")}</option>
                {members.map((m) => (
                  <option key={m.member_id} value={String(m.member_id)}>
                    {m.display_name} ({m.role_key})
                  </option>
                ))}
              </select>
            </label>
          </>
        )}

        {folderId != null && (
          <Badge variant="outline" className="ml-auto font-mono text-[10px]">
            {t("filters.projectScope", { folderId })}
          </Badge>
        )}
      </div>

      {/* Quick-add Candidate Form */}
      {showCreate && (
        <section
          data-exp-create-form="true"
          className="space-y-3 rounded-lg border border-primary/30 bg-card p-4"
        >
          <div className="flex items-center justify-between">
            <h3 className="text-xs font-semibold text-foreground">
              {t("create.heading")}
            </h3>
            <Button
              type="button"
              size="icon"
              variant="ghost"
              className="h-6 w-6"
              onClick={() => setShowCreate(false)}
              aria-label={t("actions.cancel")}
            >
              <X className="h-3.5 w-3.5" />
            </Button>
          </div>

          <div className="grid gap-3 md:grid-cols-3">
            <label className="space-y-1 text-xs">
              <span className="text-muted-foreground">{t("fields.layer")}</span>
              <select
                value={createLayer}
                onChange={(e) =>
                  setCreateLayer(e.target.value as ExperienceLayer)
                }
                className="h-8 w-full rounded-md border border-input bg-background px-2 text-xs"
              >
                {LAYERS.map((l) => (
                  <option key={l} value={l}>
                    {t(`layers.${l}`)}
                  </option>
                ))}
              </select>
            </label>
            <label className="space-y-1 text-xs">
              <span className="text-muted-foreground">
                {t("fields.moduleScope")}
              </span>
              <Input
                value={createModuleScope}
                onChange={(e) => setCreateModuleScope(e.target.value)}
                placeholder="src/auth"
                className="h-8 text-xs"
              />
            </label>
            <label className="space-y-1 text-xs">
              <span className="text-muted-foreground">
                {t("fields.taskType")}
              </span>
              <Input
                value={createTaskType}
                onChange={(e) => setCreateTaskType(e.target.value)}
                placeholder="bugfix"
                className="h-8 text-xs"
              />
            </label>
          </div>

          <label className="block space-y-1 text-xs">
            <span className="text-muted-foreground">{t("fields.title")}</span>
            <Input
              value={createTitle}
              onChange={(e) => setCreateTitle(e.target.value)}
              placeholder={t("create.titlePlaceholder")}
              className="h-8 text-xs"
            />
          </label>

          <label className="block space-y-1 text-xs">
            <span className="text-muted-foreground">{t("fields.body")}</span>
            <textarea
              rows={3}
              value={createBody}
              onChange={(e) => setCreateBody(e.target.value)}
              placeholder={t("create.bodyPlaceholder")}
              className="w-full rounded-md border border-input bg-background p-2 text-xs text-foreground"
            />
          </label>

          <div className="grid gap-3 md:grid-cols-2">
            <label className="space-y-1 text-xs">
              <span className="text-muted-foreground">
                {t("fields.applicability")}
              </span>
              <Input
                value={createApplicability}
                onChange={(e) => setCreateApplicability(e.target.value)}
                placeholder={t("create.applicabilityPlaceholder")}
                className="h-8 text-xs"
              />
            </label>
            <label className="space-y-1 text-xs">
              <span className="text-muted-foreground">
                {t("fields.keywords")}
              </span>
              <Input
                value={createKeywords}
                onChange={(e) => setCreateKeywords(e.target.value)}
                placeholder="oauth, refresh, mutex"
                className="h-8 text-xs"
              />
            </label>
          </div>

          <div className="flex flex-wrap items-center gap-4 text-xs">
            <label className="flex items-center gap-1.5">
              <input
                type="checkbox"
                checked={createPrivate}
                onChange={(e) => {
                  const checked = e.target.checked
                  setCreatePrivate(checked)
                  if (checked) setCreateCrossProject(false)
                }}
              />
              <span>{t("fields.privateMarked")}</span>
            </label>
            <label
              className={cn(
                "flex items-center gap-1.5",
                createPrivate && "opacity-50"
              )}
            >
              <input
                type="checkbox"
                disabled={createPrivate}
                checked={!createPrivate && createCrossProject}
                onChange={(e) => setCreateCrossProject(e.target.checked)}
              />
              <span>{t("fields.crossProjectAllowed")}</span>
            </label>
          </div>

          <div className="flex justify-end gap-2">
            <Button
              type="button"
              size="sm"
              variant="ghost"
              onClick={() => setShowCreate(false)}
              className="h-7 text-xs"
            >
              {t("actions.cancel")}
            </Button>
            <Button
              type="button"
              size="sm"
              disabled={busyKey === "create"}
              onClick={() => void handleCreateCandidate()}
              className="h-7 text-xs"
            >
              {t("actions.createCandidate")}
            </Button>
          </div>
        </section>
      )}

      {/* Inline Editor for Confirm-with-Edit or Versioned Edit */}
      {editDraft && (
        <section
          data-exp-editor="true"
          className="space-y-3 rounded-lg border border-primary/50 bg-card p-4"
        >
          <div className="flex items-center justify-between">
            <h3 className="text-xs font-semibold text-foreground">
              {editDraft.mode === "confirm"
                ? t("editor.confirmHeading")
                : t("editor.editHeading")}
            </h3>
            <Button
              type="button"
              size="icon"
              variant="ghost"
              className="h-6 w-6"
              onClick={() => setEditDraft(null)}
              aria-label={t("actions.cancel")}
            >
              <X className="h-3.5 w-3.5" />
            </Button>
          </div>

          <div className="grid gap-3 md:grid-cols-3">
            <label className="space-y-1 text-xs">
              <span className="text-muted-foreground">{t("fields.layer")}</span>
              <select
                value={editDraft.layer}
                onChange={(e) =>
                  setEditDraft({
                    ...editDraft,
                    layer: e.target.value as ExperienceLayer,
                  })
                }
                className="h-8 w-full rounded-md border border-input bg-background px-2 text-xs"
              >
                {LAYERS.map((l) => (
                  <option key={l} value={l}>
                    {t(`layers.${l}`)}
                  </option>
                ))}
              </select>
            </label>
            <label className="space-y-1 text-xs">
              <span className="text-muted-foreground">
                {t("fields.moduleScope")}
              </span>
              <Input
                value={editDraft.moduleScope}
                onChange={(e) =>
                  setEditDraft({ ...editDraft, moduleScope: e.target.value })
                }
                className="h-8 text-xs"
              />
            </label>
            <label className="space-y-1 text-xs">
              <span className="text-muted-foreground">
                {t("fields.taskType")}
              </span>
              <Input
                value={editDraft.taskType}
                onChange={(e) =>
                  setEditDraft({ ...editDraft, taskType: e.target.value })
                }
                className="h-8 text-xs"
              />
            </label>
          </div>

          <label className="block space-y-1 text-xs">
            <span className="text-muted-foreground">{t("fields.title")}</span>
            <Input
              aria-label={t("fields.title")}
              value={editDraft.title}
              onChange={(e) =>
                setEditDraft({ ...editDraft, title: e.target.value })
              }
              className="h-8 text-xs"
            />
          </label>

          <label className="block space-y-1 text-xs">
            <span className="text-muted-foreground">{t("fields.body")}</span>
            <textarea
              aria-label={t("fields.body")}
              rows={3}
              value={editDraft.body}
              onChange={(e) =>
                setEditDraft({ ...editDraft, body: e.target.value })
              }
              className="w-full rounded-md border border-input bg-background p-2 text-xs text-foreground"
            />
          </label>

          <div className="grid gap-3 md:grid-cols-2">
            <label className="space-y-1 text-xs">
              <span className="text-muted-foreground">
                {t("fields.applicability")}
              </span>
              <Input
                value={editDraft.applicability}
                onChange={(e) =>
                  setEditDraft({ ...editDraft, applicability: e.target.value })
                }
                className="h-8 text-xs"
              />
            </label>
            <label className="space-y-1 text-xs">
              <span className="text-muted-foreground">
                {t("fields.keywords")}
              </span>
              <Input
                value={editDraft.keywordsText}
                onChange={(e) =>
                  setEditDraft({ ...editDraft, keywordsText: e.target.value })
                }
                className="h-8 text-xs"
              />
            </label>
          </div>

          <div className="flex flex-wrap items-center gap-4 text-xs">
            <label className="flex items-center gap-1.5">
              <input
                type="checkbox"
                checked={editDraft.privateMarked}
                onChange={(e) => {
                  const checked = e.target.checked
                  setEditDraft({
                    ...editDraft,
                    privateMarked: checked,
                    crossProjectAllowed: checked
                      ? false
                      : editDraft.crossProjectAllowed,
                  })
                }}
              />
              <span>{t("fields.privateMarked")}</span>
            </label>
            <label
              className={cn(
                "flex items-center gap-1.5",
                editDraft.privateMarked && "opacity-50"
              )}
            >
              <input
                type="checkbox"
                disabled={editDraft.privateMarked}
                checked={
                  !editDraft.privateMarked && editDraft.crossProjectAllowed
                }
                onChange={(e) =>
                  setEditDraft({
                    ...editDraft,
                    crossProjectAllowed: e.target.checked,
                  })
                }
              />
              <span>{t("fields.crossProjectAllowed")}</span>
            </label>
            {editDraft.privateMarked && (
              <span className="text-[11px] text-muted-foreground">
                {t("hints.privateBlocksCrossProject")}
              </span>
            )}
          </div>

          <div className="flex justify-end gap-2">
            <Button
              type="button"
              size="sm"
              variant="ghost"
              onClick={() => setEditDraft(null)}
              className="h-7 text-xs"
            >
              {t("actions.cancel")}
            </Button>
            <Button
              type="button"
              size="sm"
              data-exp-editor-save="true"
              disabled={busyKey === `save:${editDraft.experienceUid}`}
              onClick={() => void handleSaveDraft()}
              className="h-7 text-xs"
            >
              {editDraft.mode === "confirm"
                ? t("actions.confirm")
                : t("actions.saveNewVersion")}
            </Button>
          </div>
        </section>
      )}

      {/* Candidate Review Queue */}
      <section className="space-y-2.5">
        <div className="flex items-center justify-between">
          <h3 className="text-xs font-semibold uppercase tracking-wider text-muted-foreground">
            {t("sections.candidates")} ({candidates.length})
          </h3>
        </div>

        {loading && items.length === 0 ? (
          <div className="flex items-center gap-2 rounded-lg border border-border p-4 text-xs text-muted-foreground">
            <Loader2 className="h-3.5 w-3.5 animate-spin" />
            <span>{t("loading")}</span>
          </div>
        ) : candidates.length === 0 ? (
          <div className="rounded-lg border border-dashed border-border p-4 text-xs text-muted-foreground">
            {t("empty.candidates")}
          </div>
        ) : (
          <div className="space-y-2.5">
            {candidates.map((item) => (
              <div
                key={item.id}
                data-exp-candidate-card={item.id}
                className="space-y-2.5 rounded-lg border border-border bg-card p-3.5"
              >
                <div className="flex flex-wrap items-start justify-between gap-2">
                  <div className="space-y-1">
                    <div className="flex flex-wrap items-center gap-1.5">
                      <Badge variant="outline" className="text-[10px]">
                        {t(`layers.${item.layer}`)}
                      </Badge>
                      <Badge
                        variant={statusBadgeVariant(item.status)}
                        className="text-[10px]"
                      >
                        {t(`statuses.${item.status}`)}
                      </Badge>
                      <Badge
                        variant="secondary"
                        className="font-mono text-[10px]"
                      >
                        v{item.version}
                      </Badge>
                      {item.private_marked && (
                        <Badge
                          variant="outline"
                          className="gap-1 text-[10px] text-amber-600 dark:text-amber-400"
                        >
                          <Lock className="h-2.5 w-2.5" />
                          {t("badges.private")}
                        </Badge>
                      )}
                      {item.source_task_id != null && (
                        <span className="font-mono text-[10px] text-muted-foreground">
                          {t("meta.sourceTask", {
                            taskId: item.source_task_id,
                            round: item.source_round ?? 1,
                          })}
                        </span>
                      )}
                    </div>
                    <div className="text-sm font-medium text-foreground">
                      {item.title}
                    </div>
                  </div>

                  <div className="flex shrink-0 items-center gap-1.5">
                    <Button
                      type="button"
                      size="sm"
                      variant="default"
                      data-exp-confirm={item.id}
                      disabled={busyKey === `confirm:${item.id}`}
                      onClick={() => void handleConfirmQuick(item)}
                      className="h-7 gap-1 px-2 text-xs"
                    >
                      <Check className="h-3 w-3" />
                      {t("actions.confirm")}
                    </Button>
                    <Button
                      type="button"
                      size="sm"
                      variant="outline"
                      data-exp-edit-candidate={item.id}
                      onClick={() => openEditor(item, "confirm")}
                      className="h-7 gap-1 px-2 text-xs"
                    >
                      <Pencil className="h-3 w-3" />
                      {t("actions.edit")}
                    </Button>
                    <Button
                      type="button"
                      size="sm"
                      variant="ghost"
                      data-exp-reject={item.id}
                      disabled={busyKey === `reject:${item.id}`}
                      onClick={() => void handleReject(item)}
                      className="h-7 gap-1 px-2 text-xs text-destructive hover:text-destructive"
                    >
                      <X className="h-3 w-3" />
                      {t("actions.reject")}
                    </Button>
                  </div>
                </div>

                <p className="whitespace-pre-wrap text-xs text-foreground/90">
                  {item.body}
                </p>

                {item.applicability && (
                  <p className="text-[11px] text-muted-foreground">
                    <span className="font-medium">
                      {t("fields.applicability")}:
                    </span>{" "}
                    {item.applicability}
                  </p>
                )}

                {/* Evidence Ref */}
                {item.evidence_ref && (
                  <div
                    data-exp-evidence={item.id}
                    className="rounded-md bg-muted/50 px-2.5 py-2 text-[11px] text-muted-foreground space-y-1"
                  >
                    <div className="flex flex-wrap items-center gap-2 font-medium text-foreground/80">
                      <FileCode2 className="h-3 w-3" />
                      <span>{t("evidence.label")}</span>
                      {item.evidence_ref.base_commit && (
                        <code className="rounded bg-background px-1 font-mono text-[10px]">
                          {item.evidence_ref.base_commit.slice(0, 10)}
                        </code>
                      )}
                      {item.evidence_ref.checksum && (
                        <span className="font-mono text-[10px]">
                          sha:{item.evidence_ref.checksum.slice(0, 8)}
                        </span>
                      )}
                    </div>
                    {item.evidence_ref.verification_summary && (
                      <div>{item.evidence_ref.verification_summary}</div>
                    )}
                    {item.evidence_ref.relative_paths.length > 0 && (
                      <div className="font-mono text-[10px]">
                        {item.evidence_ref.relative_paths.join(", ")}
                      </div>
                    )}
                  </div>
                )}

                {/* Conflict Warnings */}
                {item.conflicts.length > 0 && (
                  <div
                    role="alert"
                    data-exp-conflict-banner={item.id}
                    className="space-y-1 rounded-md border border-destructive/40 bg-destructive/10 px-3 py-2 text-xs text-destructive"
                  >
                    <div className="flex items-center gap-1.5 font-semibold">
                      <AlertTriangle className="h-3.5 w-3.5 shrink-0" />
                      <span>
                        {t("conflicts.bannerTitle", {
                          count: item.conflicts.length,
                        })}
                      </span>
                    </div>
                    <ul className="list-disc space-y-0.5 pl-4 text-[11px]">
                      {item.conflicts.map((c) => (
                        <li key={`${c.existing_uid}:${c.existing_version}`}>
                          {c.existing_title} (v{c.existing_version}) —{" "}
                          {c.reason}
                        </li>
                      ))}
                    </ul>
                  </div>
                )}
              </div>
            ))}
          </div>
        )}
      </section>

      {/* Confirmed / Active / Revoked Experiences */}
      <section className="space-y-2.5">
        <h3 className="text-xs font-semibold uppercase tracking-wider text-muted-foreground">
          {t("sections.active")} ({managedItems.length})
        </h3>

        {managedItems.length === 0 ? (
          <div className="rounded-lg border border-dashed border-border p-4 text-xs text-muted-foreground">
            {t("empty.active")}
          </div>
        ) : (
          <div className="space-y-2.5">
            {managedItems.map((item) => {
              const isConfirmed = item.status === "confirmed"
              return (
                <div
                  key={`${item.experience_uid}:${item.version}`}
                  data-exp-active-card={item.experience_uid}
                  className="space-y-2 rounded-lg border border-border bg-card p-3.5"
                >
                  <div className="flex flex-wrap items-start justify-between gap-2">
                    <div className="space-y-1">
                      <div className="flex flex-wrap items-center gap-1.5">
                        <Badge variant="outline" className="text-[10px]">
                          {t(`layers.${item.layer}`)}
                        </Badge>
                        <Badge
                          variant={statusBadgeVariant(item.status)}
                          className="text-[10px]"
                        >
                          {t(`statuses.${item.status}`)}
                        </Badge>
                        <Badge
                          variant="secondary"
                          className="font-mono text-[10px]"
                        >
                          v{item.version}
                        </Badge>
                        {item.private_marked && (
                          <Badge
                            variant="outline"
                            className="gap-1 text-[10px] text-amber-600 dark:text-amber-400"
                          >
                            <Lock className="h-2.5 w-2.5" />
                            {t("badges.private")}
                          </Badge>
                        )}
                        {item.cross_project_allowed && (
                          <Badge variant="secondary" className="text-[10px]">
                            {t("badges.crossProject")}
                          </Badge>
                        )}
                      </div>
                      <div className="text-sm font-medium text-foreground">
                        {item.title}
                      </div>
                    </div>

                    <div className="flex shrink-0 flex-wrap items-center gap-1.5">
                      {isConfirmed && (
                        <>
                          <label
                            className={cn(
                              "flex items-center gap-1.5 rounded-md border border-border px-2 py-1 text-[11px]",
                              item.private_marked
                                ? "cursor-not-allowed opacity-50"
                                : "cursor-pointer hover:bg-accent"
                            )}
                            title={
                              item.private_marked
                                ? t("hints.privateBlocksCrossProject")
                                : t("fields.crossProjectAllowed")
                            }
                          >
                            <input
                              type="checkbox"
                              data-exp-cross-toggle={item.experience_uid}
                              disabled={
                                item.private_marked ||
                                busyKey === `cross:${item.experience_uid}`
                              }
                              checked={item.cross_project_allowed}
                              onChange={() =>
                                void handleToggleCrossProject(item)
                              }
                            />
                            <span>{t("actions.crossProjectToggle")}</span>
                          </label>

                          <Button
                            type="button"
                            size="sm"
                            variant="outline"
                            data-exp-edit={item.experience_uid}
                            onClick={() => openEditor(item, "edit")}
                            className="h-7 gap-1 px-2 text-xs"
                          >
                            <Pencil className="h-3 w-3" />
                            {t("actions.editNewVersion")}
                          </Button>
                          <Button
                            type="button"
                            size="sm"
                            variant="outline"
                            data-exp-revoke={item.experience_uid}
                            disabled={
                              busyKey === `revoke:${item.experience_uid}`
                            }
                            onClick={() => void handleRevoke(item)}
                            className="h-7 gap-1 px-2 text-xs"
                          >
                            <Ban className="h-3 w-3" />
                            {t("actions.revoke")}
                          </Button>
                        </>
                      )}

                      <Button
                        type="button"
                        size="sm"
                        variant="ghost"
                        data-exp-delete={item.experience_uid}
                        disabled={busyKey === `delete:${item.experience_uid}`}
                        onClick={() => void handleDelete(item)}
                        className="h-7 gap-1 px-2 text-xs text-destructive hover:text-destructive"
                      >
                        <Trash2 className="h-3 w-3" />
                        {t("actions.delete")}
                      </Button>
                    </div>
                  </div>

                  {item.body && (
                    <p className="whitespace-pre-wrap text-xs text-foreground/90">
                      {item.body}
                    </p>
                  )}

                  <div className="flex flex-wrap items-center gap-2 text-[11px] text-muted-foreground">
                    {item.applicability && (
                      <span>
                        {t("fields.applicability")}: {item.applicability}
                      </span>
                    )}
                    {item.module_scope && (
                      <code className="rounded bg-muted px-1 font-mono text-[10px]">
                        {item.module_scope}
                      </code>
                    )}
                    {item.task_type && (
                      <code className="rounded bg-muted px-1 font-mono text-[10px]">
                        {item.task_type}
                      </code>
                    )}
                    {item.keywords.map((kw) => (
                      <Badge
                        key={kw}
                        variant="outline"
                        className="h-4 px-1.5 text-[10px]"
                      >
                        {kw}
                      </Badge>
                    ))}
                  </div>
                </div>
              )
            })}
          </div>
        )}
      </section>

      {/* Bottom Grid: Used in this task + Recall & Budget Preview Tester */}
      <div className="grid gap-4 lg:grid-cols-2">
        {/* Used in this task */}
        <section
          data-exp-task-used-panel="true"
          className="space-y-3 rounded-lg border border-border bg-card p-4"
        >
          <div className="flex items-center justify-between gap-2">
            <h3 className="flex items-center gap-1.5 text-xs font-semibold uppercase tracking-wider text-muted-foreground">
              <History className="h-3.5 w-3.5 text-primary" />
              {t("taskUsed.title")}
            </h3>
            <div className="flex items-center gap-1.5">
              <Input
                aria-label={t("taskUsed.dispatchIdLabel")}
                value={dispatchInput}
                onChange={(e) =>
                  setDispatchInputOverride({
                    propKey: dispatchId,
                    value: e.target.value,
                  })
                }
                placeholder={t("taskUsed.dispatchIdPlaceholder")}
                className="h-7 w-28 font-mono text-xs"
              />
              <Button
                type="button"
                size="sm"
                variant="outline"
                data-exp-load-task-used="true"
                disabled={loadingTaskUsed}
                onClick={handleFetchTaskUsed}
                className="h-7 px-2 text-xs"
              >
                {t("taskUsed.load")}
              </Button>
            </div>
          </div>

          {loadingTaskUsed ? (
            <div className="flex items-center gap-2 text-xs text-muted-foreground">
              <Loader2 className="h-3.5 w-3.5 animate-spin" />
              <span>{t("loading")}</span>
            </div>
          ) : taskUsed.length === 0 ? (
            <p className="rounded-md border border-dashed border-border p-3 text-xs text-muted-foreground">
              {loadedDispatchId != null
                ? t("taskUsed.emptyForDispatch", {
                    dispatchId: loadedDispatchId,
                  })
                : t("taskUsed.empty")}
            </p>
          ) : (
            <div className="space-y-2">
              {taskUsed.map((entry) => (
                <div
                  key={entry.recall_log_id}
                  data-exp-used-row={entry.experience_uid}
                  className="rounded-md border border-border bg-background/60 p-2.5 text-xs space-y-1"
                >
                  <div className="flex items-center justify-between gap-2">
                    <span className="font-medium text-foreground">
                      {entry.experience?.title ?? entry.experience_uid}
                    </span>
                    <div className="flex items-center gap-1.5 font-mono text-[10px] text-muted-foreground">
                      <Badge variant="secondary" className="text-[10px]">
                        v{entry.version}
                      </Badge>
                      <span>{entry.tokens_estimated} tok</span>
                    </div>
                  </div>
                  {entry.experience?.body && (
                    <p className="line-clamp-2 text-[11px] text-muted-foreground">
                      {entry.experience.body}
                    </p>
                  )}
                </div>
              ))}
            </div>
          )}
        </section>

        {/* Recall & Budget Preview Tester */}
        <section
          data-exp-recall-preview-panel="true"
          className="space-y-3 rounded-lg border border-border bg-card p-4"
        >
          <div className="flex items-center justify-between gap-2">
            <h3 className="flex items-center gap-1.5 text-xs font-semibold uppercase tracking-wider text-muted-foreground">
              <Eye className="h-3.5 w-3.5 text-primary" />
              {t("preview.title")}
            </h3>
            <Button
              type="button"
              size="sm"
              variant="default"
              data-exp-run-preview="true"
              disabled={previewLoading}
              onClick={() => void handleRunRecallPreview()}
              className="h-7 gap-1 px-2.5 text-xs"
            >
              {previewLoading && <Loader2 className="h-3 w-3 animate-spin" />}
              {t("preview.run")}
            </Button>
          </div>

          <div className="grid gap-2 sm:grid-cols-2">
            <Input
              aria-label={t("fields.moduleScope")}
              value={previewModuleScope}
              onChange={(e) => setPreviewModuleScope(e.target.value)}
              placeholder={t("preview.modulePlaceholder")}
              className="h-7 text-xs"
            />
            <Input
              aria-label={t("fields.taskType")}
              value={previewTaskType}
              onChange={(e) => setPreviewTaskType(e.target.value)}
              placeholder={t("preview.taskTypePlaceholder")}
              className="h-7 text-xs"
            />
            <Input
              aria-label={t("preview.queryLabel")}
              value={previewQuery}
              onChange={(e) => setPreviewQuery(e.target.value)}
              placeholder={t("preview.queryPlaceholder")}
              className="h-7 text-xs sm:col-span-2"
            />
            <Input
              aria-label={t("fields.keywords")}
              value={previewKeywords}
              onChange={(e) => setPreviewKeywords(e.target.value)}
              placeholder={t("preview.keywordsPlaceholder")}
              className="h-7 text-xs sm:col-span-2"
            />
          </div>

          <div className="grid grid-cols-2 gap-2 text-[11px] sm:grid-cols-5">
            <label className="space-y-0.5">
              <span className="text-muted-foreground">
                {t("preview.window")}
              </span>
              <Input
                value={previewTargetWindow}
                onChange={(e) => setPreviewTargetWindow(e.target.value)}
                className="h-7 font-mono text-[11px]"
              />
            </label>
            <label className="space-y-0.5">
              <span className="text-muted-foreground">
                {t("preview.occupied")}
              </span>
              <Input
                value={previewOccupied}
                onChange={(e) => setPreviewOccupied(e.target.value)}
                className="h-7 font-mono text-[11px]"
              />
            </label>
            <label className="space-y-0.5">
              <span className="text-muted-foreground">
                {t("preview.required")}
              </span>
              <Input
                value={previewRequiredInput}
                onChange={(e) => setPreviewRequiredInput(e.target.value)}
                className="h-7 font-mono text-[11px]"
              />
            </label>
            <label className="space-y-0.5">
              <span className="text-muted-foreground">
                {t("preview.attachments")}
              </span>
              <Input
                value={previewAttachmentTokens}
                onChange={(e) => setPreviewAttachmentTokens(e.target.value)}
                className="h-7 font-mono text-[11px]"
              />
            </label>
            <label className="space-y-0.5">
              <span className="text-muted-foreground">
                {t("preview.reserve")}
              </span>
              <Input
                value={previewWorkReserve}
                onChange={(e) => setPreviewWorkReserve(e.target.value)}
                className="h-7 font-mono text-[11px]"
              />
            </label>
          </div>

          <div className="flex flex-wrap items-center gap-4 text-[11px]">
            <label className="flex items-center gap-1.5">
              <input
                type="checkbox"
                checked={previewWindowReliable}
                onChange={(e) => setPreviewWindowReliable(e.target.checked)}
              />
              <span>{t("preview.windowReliable")}</span>
            </label>
            <label className="flex items-center gap-1.5">
              <input
                type="checkbox"
                checked={previewAllowCrossProject}
                onChange={(e) => setPreviewAllowCrossProject(e.target.checked)}
              />
              <span>{t("preview.allowCrossProject")}</span>
            </label>
          </div>

          {previewResult && (
            <div
              data-exp-preview-result="true"
              className="space-y-2 rounded-md border border-border bg-muted/40 p-3 text-xs"
            >
              <div className="flex flex-wrap items-center gap-2">
                <Badge
                  variant="default"
                  className="gap-1 font-mono text-[10px]"
                >
                  <ShieldCheck className="h-3 w-3" />
                  {t("preview.budgetFormula", {
                    budget: previewResult.budget.optional_budget,
                    hardCap: previewResult.budget.hard_token_cap,
                    percentCap: previewResult.budget.window_percent_cap,
                    remaining: previewResult.budget.remaining_tokens,
                  })}
                </Badge>
                <Badge variant="secondary" className="font-mono text-[10px]">
                  {t("preview.itemsCount", {
                    count: previewResult.items.length,
                    max: previewResult.budget.max_items,
                  })}
                </Badge>
                <Badge variant="outline" className="font-mono text-[10px]">
                  {t("preview.usedTokens", {
                    used: previewResult.budget.used_tokens,
                    budget: previewResult.budget.optional_budget,
                  })}
                </Badge>
              </div>

              {previewResult.prompt_block ? (
                <pre
                  data-exp-preview-block="true"
                  className="max-h-48 overflow-auto whitespace-pre-wrap rounded border border-border bg-background p-2 font-mono text-[10px] text-foreground"
                >
                  {previewResult.prompt_block}
                </pre>
              ) : (
                <p className="text-[11px] text-muted-foreground">
                  {t("preview.noItemsMatched")}
                </p>
              )}
            </div>
          )}
        </section>
      </div>
    </div>
  )
}
