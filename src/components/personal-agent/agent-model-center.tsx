"use client"

import { useCallback, useEffect, useMemo, useState } from "react"
import {
  AlertTriangle,
  Brain,
  CheckCircle2,
  Eye,
  Filter,
  Layers,
  Loader2,
  Pencil,
  RefreshCw,
  ShieldAlert,
  ShieldCheck,
  Sparkles,
  Trash2,
  Wrench,
  X,
} from "lucide-react"
import { useTranslations } from "next-intl"
import { toast } from "sonner"

import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { ScrollArea } from "@/components/ui/scroll-area"
import {
  modelPolicyDelete,
  modelPolicyOverview,
  modelPolicyResolveEffective,
  modelPolicyUpsert,
} from "@/lib/api"
import type {
  EffectiveModelPolicy,
  FallbackPolicy,
  IsolationMode,
  ModelPolicyOverview,
  ObservableGuarantee,
  PolicyChannelKind,
  PolicyEntrySummary,
  PolicyMode,
  PolicyPurpose,
  PolicyRowView,
  PolicyScopeKind,
  ResolutionLayerKind,
  UpsertModelPolicyRequest,
} from "@/lib/types"
import { cn } from "@/lib/utils"

type ScopeFilter =
  | "all"
  | "global_pa"
  | "global_templates"
  | `project:${number}`

interface EditorTarget {
  entry: PolicyEntrySummary
  purpose: PolicyPurpose
  scopeKind: PolicyScopeKind
  existing: PolicyRowView | null
}

interface EditorFormState {
  mode: PolicyMode
  channelKind: PolicyChannelKind
  executorAgentType: string
  providerId: string
  fixedModel: string
  magpieGroup: string
  reasoningEffort: string
  fallbackPolicy: FallbackPolicy
  budgetLimitUsd: string
  maxTokensPerTask: string
}

interface InspectState {
  title: string
  purpose: PolicyPurpose
  policy: EffectiveModelPolicy
  loading: boolean
}

export interface AgentModelCenterProps {
  /** Optional locked folder filter (e.g. when embedded in a project Dev Workbench). */
  folderIdFilter?: number | null
  /** Render compactly without full-height settings outer scroll wrapper. */
  embedded?: boolean
}

const MODEL_SUGGESTIONS = ["deepseek-reasoner", "deepseek-chat", "gpt-5.4"]

function guaranteeVariant(
  g: ObservableGuarantee
): "default" | "secondary" | "destructive" | "outline" {
  switch (g) {
    case "verified_fixed":
      return "default"
    case "routed_group":
      return "secondary"
    case "unverified_native_cli":
      return "destructive"
    case "unknown":
      return "outline"
  }
}

function initialFormFrom(existing: PolicyRowView | null): EditorFormState {
  return {
    mode: existing?.mode ?? "inherit",
    channelKind: existing?.channel_kind ?? "direct_provider",
    executorAgentType: existing?.executor_agent_type ?? "",
    providerId:
      existing?.provider_id != null ? String(existing.provider_id) : "",
    fixedModel: existing?.fixed_model ?? "",
    magpieGroup: existing?.magpie_group ?? "",
    reasoningEffort: existing?.reasoning_effort ?? "",
    fallbackPolicy: existing?.fallback_policy ?? "none",
    budgetLimitUsd:
      existing?.budget_limit_usd != null
        ? String(existing.budget_limit_usd)
        : "",
    maxTokensPerTask:
      existing?.max_tokens_per_task != null
        ? String(existing.max_tokens_per_task)
        : "",
  }
}

function formatBudgetSummary(policy: EffectiveModelPolicy): string | null {
  const parts: string[] = []
  if (policy.budget_cap_usd != null) {
    parts.push(`$${policy.budget_cap_usd.toFixed(2)}`)
  }
  if (policy.max_tokens_cap != null) {
    parts.push(`${policy.max_tokens_cap.toLocaleString()} tok`)
  }
  return parts.length > 0 ? parts.join(" · ") : null
}

export function AgentModelCenter({
  folderIdFilter = null,
  embedded = false,
}: AgentModelCenterProps) {
  const t = useTranslations("AgentModelCenter")

  const [overview, setOverview] = useState<ModelPolicyOverview | null>(null)
  const [loading, setLoading] = useState(true)
  const [refreshing, setRefreshing] = useState(false)
  const [scopeFilter, setScopeFilter] = useState<ScopeFilter>(
    folderIdFilter != null ? `project:${folderIdFilter}` : "all"
  )
  const [editorTarget, setEditorTarget] = useState<EditorTarget | null>(null)
  const [form, setForm] = useState<EditorFormState>(initialFormFrom(null))
  const [saving, setSaving] = useState(false)
  const [inspectState, setInspectState] = useState<InspectState | null>(null)

  const loadOverview = useCallback(
    async (silent = false) => {
      if (silent) {
        setRefreshing(true)
      } else {
        setLoading(true)
      }
      try {
        const data = await modelPolicyOverview(folderIdFilter)
        setOverview(data)
      } catch {
        toast.error(t("loadFailed"))
      } finally {
        setLoading(false)
        setRefreshing(false)
      }
    },
    [folderIdFilter, t]
  )

  useEffect(() => {
    let active = true
    modelPolicyOverview(folderIdFilter)
      .then((data) => {
        if (active) setOverview(data)
      })
      .catch(() => {
        if (active) toast.error(t("loadFailed"))
      })
      .finally(() => {
        if (active) setLoading(false)
      })
    return () => {
      active = false
    }
  }, [folderIdFilter, t])

  const layerLabel = useCallback(
    (layer: ResolutionLayerKind | null) => {
      if (!layer) return t("layers.none")
      return t(`layers.${layer}`)
    },
    [t]
  )

  const guaranteeLabel = useCallback(
    (g: ObservableGuarantee) => t(`guarantees.${g}`),
    [t]
  )

  const isolationLabel = useCallback(
    (mode: IsolationMode) => t(`isolation.${mode}`),
    [t]
  )

  const openEditor = useCallback(
    (entry: PolicyEntrySummary, purpose: PolicyPurpose) => {
      const existing =
        purpose === "brain" ? entry.brain_policy : entry.work_policy
      const scopeKind =
        purpose === "brain" ? entry.brain_scope_kind : entry.work_scope_kind
      setEditorTarget({ entry, purpose, scopeKind, existing })
      setForm(initialFormFrom(existing))
    },
    []
  )

  const closeEditor = useCallback(() => {
    setEditorTarget(null)
  }, [])

  const handleSave = useCallback(async () => {
    if (!editorTarget) return
    const trimmedModel = form.fixedModel.trim()
    const trimmedGroup = form.magpieGroup.trim()

    if (form.mode === "fixed" && !trimmedModel) {
      toast.error(t("validation.fixedModelRequired"))
      return
    }
    if (form.mode === "magpie_group" && !trimmedGroup) {
      toast.error(t("validation.magpieGroupRequired"))
      return
    }

    const parsedUsd =
      form.budgetLimitUsd.trim() !== ""
        ? Number(form.budgetLimitUsd.trim())
        : null
    if (parsedUsd !== null && (!Number.isFinite(parsedUsd) || parsedUsd < 0)) {
      toast.error(t("validation.invalidBudget"))
      return
    }
    const parsedTokens =
      form.maxTokensPerTask.trim() !== ""
        ? Number.parseInt(form.maxTokensPerTask.trim(), 10)
        : null
    if (
      parsedTokens !== null &&
      (!Number.isFinite(parsedTokens) || parsedTokens <= 0)
    ) {
      toast.error(t("validation.invalidTokens"))
      return
    }

    const channelKind: PolicyChannelKind =
      form.mode === "magpie_group" ? "magpie" : form.channelKind

    const req: UpsertModelPolicyRequest = {
      scope_kind: editorTarget.scopeKind,
      scope_id: editorTarget.entry.scope_id,
      role_key: editorTarget.entry.scope_role_key,
      purpose: editorTarget.purpose,
      mode: form.mode,
      executor_agent_type: form.executorAgentType.trim() || null,
      channel_kind: channelKind,
      provider_id: form.providerId ? Number(form.providerId) : null,
      fixed_model: form.mode === "fixed" ? trimmedModel : null,
      magpie_group: form.mode === "magpie_group" ? trimmedGroup : null,
      reasoning_effort: form.reasoningEffort.trim() || null,
      fallback_policy: form.fallbackPolicy,
      budget_limit_usd: parsedUsd,
      max_tokens_per_task: parsedTokens,
    }

    setSaving(true)
    try {
      await modelPolicyUpsert(req)
      toast.success(t("saveSuccess"))
      setEditorTarget(null)
      await loadOverview(true)
    } catch (err: unknown) {
      const msg = err instanceof Error ? err.message : String(err)
      toast.error(msg || t("saveFailed"))
    } finally {
      setSaving(false)
    }
  }, [editorTarget, form, loadOverview, t])

  const handleDeleteOverride = useCallback(async () => {
    if (!editorTarget?.existing) return
    setSaving(true)
    try {
      await modelPolicyDelete({ id: editorTarget.existing.id })
      toast.success(t("resetSuccess"))
      setEditorTarget(null)
      await loadOverview(true)
    } catch (err: unknown) {
      const msg = err instanceof Error ? err.message : String(err)
      toast.error(msg || t("saveFailed"))
    } finally {
      setSaving(false)
    }
  }, [editorTarget, loadOverview, t])

  const handleInspect = useCallback(
    async (entry: PolicyEntrySummary, purpose: PolicyPurpose) => {
      const fallbackEffective =
        purpose === "brain" ? entry.brain_effective : entry.work_effective
      setInspectState({
        title: entry.label,
        purpose,
        policy: fallbackEffective,
        loading: true,
      })
      try {
        const fresh = await modelPolicyResolveEffective({
          purpose,
          folder_id: entry.folder_id,
          role_key: entry.role_key,
          bot_id: entry.bot_id,
        })
        setInspectState({
          title: entry.label,
          purpose,
          policy: fresh,
          loading: false,
        })
      } catch {
        setInspectState({
          title: entry.label,
          purpose,
          policy: fallbackEffective,
          loading: false,
        })
      }
    },
    []
  )

  const matchingProviders = useMemo(() => {
    if (!overview) return []
    if (form.mode === "magpie_group" || form.channelKind === "magpie") {
      return overview.magpie_providers
    }
    return overview.direct_providers
  }, [overview, form.mode, form.channelKind])

  const modelSuggestions = useMemo(() => {
    const set = new Set<string>()
    for (const p of matchingProviders) {
      for (const m of p.models) {
        if (m.trim()) set.add(m.trim())
      }
    }
    for (const preset of MODEL_SUGGESTIONS) {
      set.add(preset)
    }
    return Array.from(set)
  }, [matchingProviders])

  const showGlobalPa =
    folderIdFilter == null &&
    (scopeFilter === "all" || scopeFilter === "global_pa") &&
    overview?.global_pa != null

  const showTemplates =
    folderIdFilter == null &&
    (scopeFilter === "all" || scopeFilter === "global_templates")

  const visibleProjects = useMemo(() => {
    if (!overview) return []
    if (scopeFilter === "global_pa" || scopeFilter === "global_templates") {
      return []
    }
    if (scopeFilter.startsWith("project:")) {
      const fid = Number(scopeFilter.slice("project:".length))
      return overview.projects.filter((p) => p.folder_id === fid)
    }
    return overview.projects
  }, [overview, scopeFilter])

  const renderPolicyCell = (
    entry: PolicyEntrySummary,
    purpose: PolicyPurpose
  ) => {
    const effective =
      purpose === "brain" ? entry.brain_effective : entry.work_effective
    const ownPolicy =
      purpose === "brain" ? entry.brain_policy : entry.work_policy
    const budgetText = formatBudgetSummary(effective)
    const isBrain = purpose === "brain"

    return (
      <div
        className="flex flex-col justify-between gap-2 rounded-md border bg-muted/20 p-2.5"
        data-testid={`policy-cell-${entry.entry_key}-${purpose}`}
      >
        <div className="space-y-1.5">
          <div className="flex items-center justify-between gap-2">
            <span className="inline-flex items-center gap-1 text-xs font-medium text-muted-foreground">
              {isBrain ? (
                <Brain className="h-3.5 w-3.5" />
              ) : (
                <Wrench className="h-3.5 w-3.5" />
              )}
              {isBrain ? t("columns.brain") : t("columns.work")}
            </span>
            <Badge
              variant={guaranteeVariant(effective.observable_guarantee)}
              className="text-[10px]"
            >
              {guaranteeLabel(effective.observable_guarantee)}
            </Badge>
          </div>

          <div className="space-y-0.5">
            <div className="text-xs font-semibold truncate">
              {effective.configured
                ? effective.mode === "magpie_group"
                  ? `Magpie: ${effective.magpie_group}`
                  : (effective.fixed_model ?? t("unconfigured"))
                : t("unconfigured")}
            </div>
            <div className="flex flex-wrap items-center gap-1 text-[11px] text-muted-foreground">
              <span>
                {t("winningSource")}: {layerLabel(effective.winning_scope)}
              </span>
              {effective.executor_agent_type && (
                <span>· {effective.executor_agent_type}</span>
              )}
              {effective.channel_kind && (
                <span>· {t(`channels.${effective.channel_kind}`)}</span>
              )}
            </div>
            {budgetText && (
              <div className="text-[11px] text-muted-foreground">
                {t("budgetCap")}: {budgetText}
              </div>
            )}
            {effective.warnings.length > 0 && (
              <div className="inline-flex items-center gap-1 text-[11px] text-amber-600 dark:text-amber-400">
                <AlertTriangle className="h-3 w-3 shrink-0" />
                <span className="truncate">
                  {t("warningsCount", { count: effective.warnings.length })}
                </span>
              </div>
            )}
          </div>
        </div>

        <div className="flex items-center gap-1.5 pt-1">
          <Button
            type="button"
            variant="outline"
            size="sm"
            className="h-7 px-2 text-xs"
            onClick={() => openEditor(entry, purpose)}
          >
            <Pencil className="mr-1 h-3 w-3" />
            {ownPolicy ? t("actions.editOverride") : t("actions.configure")}
          </Button>
          <Button
            type="button"
            variant="ghost"
            size="sm"
            className="h-7 px-2 text-xs"
            onClick={() => handleInspect(entry, purpose)}
          >
            <Eye className="mr-1 h-3 w-3" />
            {t("actions.inspectEffective")}
          </Button>
        </div>
      </div>
    )
  }

  const renderEntryCard = (entry: PolicyEntrySummary) => (
    <div
      key={entry.entry_key}
      className="rounded-lg border bg-card p-3 space-y-2.5"
      data-testid={`policy-entry-${entry.entry_key}`}
    >
      <div className="flex items-center justify-between gap-2">
        <div className="min-w-0">
          <div className="flex items-center gap-2">
            <span className="text-sm font-medium truncate">{entry.label}</span>
            <Badge variant="outline" className="text-[10px]">
              {t(`entryKinds.${entry.entry_kind}`)}
            </Badge>
          </div>
          {entry.subtitle && (
            <p className="text-xs text-muted-foreground truncate">
              {entry.subtitle}
            </p>
          )}
        </div>
      </div>

      <div className="grid grid-cols-1 gap-2 md:grid-cols-2">
        {renderPolicyCell(entry, "brain")}
        {renderPolicyCell(entry, "work")}
      </div>
    </div>
  )

  const content = (
    <div
      className={cn(
        "space-y-4",
        embedded ? "p-2" : "px-3 py-3 md:px-4 md:py-4"
      )}
    >
      {/* Header */}
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div>
          <h1 className="flex items-center gap-2 text-sm font-semibold">
            <Layers className="h-4 w-4" />
            {t("sectionTitle")}
          </h1>
          <p className="text-xs text-muted-foreground mt-0.5">
            {t("sectionDescription")}
          </p>
        </div>
        <Button
          type="button"
          variant="outline"
          size="sm"
          disabled={refreshing}
          onClick={() => loadOverview(true)}
        >
          <RefreshCw
            className={cn("mr-1.5 h-3.5 w-3.5", refreshing && "animate-spin")}
          />
          {t("actions.refresh")}
        </Button>
      </div>

      {/* Channel status + Scope filter bar */}
      {overview && (
        <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg border bg-muted/20 px-3 py-2">
          <div className="flex flex-wrap items-center gap-2 text-xs">
            <Badge variant="secondary">
              {t("providers.directCount", {
                count: overview.direct_providers.length,
              })}
            </Badge>
            {overview.magpie_available ? (
              <Badge variant="default" className="gap-1">
                <Sparkles className="h-3 w-3" />
                {t("providers.magpieConnected", {
                  count: overview.magpie_providers.length,
                })}
              </Badge>
            ) : (
              <Badge variant="outline" className="text-muted-foreground">
                {t("providers.magpieOptionalUninstalled")}
              </Badge>
            )}
          </div>

          {folderIdFilter == null && (
            <div className="flex items-center gap-2">
              <Filter className="h-3.5 w-3.5 text-muted-foreground" />
              <select
                aria-label={t("filters.scopeLabel")}
                value={scopeFilter}
                onChange={(e) => setScopeFilter(e.target.value as ScopeFilter)}
                className="h-8 rounded-md border bg-background px-2 text-xs"
              >
                <option value="all">{t("filters.all")}</option>
                <option value="global_pa">{t("filters.globalPa")}</option>
                <option value="global_templates">
                  {t("filters.globalTemplates")}
                </option>
                {overview.projects.map((p) => (
                  <option key={p.folder_id} value={`project:${p.folder_id}`}>
                    {t("filters.projectOption", { name: p.folder_name })}
                  </option>
                ))}
              </select>
            </div>
          )}
        </div>
      )}

      {/* Scoped Policy Editor Panel */}
      {editorTarget && overview && (
        <div
          role="dialog"
          aria-label={t("editor.title")}
          className="rounded-lg border-2 border-primary/40 bg-card p-4 space-y-3 shadow-sm"
          data-testid="policy-editor-panel"
        >
          <div className="flex items-center justify-between gap-2">
            <div>
              <h2 className="text-sm font-semibold">
                {t("editor.editingTitle", {
                  name: editorTarget.entry.label,
                  purpose:
                    editorTarget.purpose === "brain"
                      ? t("columns.brain")
                      : t("columns.work"),
                })}
              </h2>
              <p className="text-xs text-muted-foreground">
                {t("editor.isolationNotice")}
              </p>
            </div>
            <Button
              type="button"
              variant="ghost"
              size="icon"
              onClick={closeEditor}
              aria-label={t("actions.close")}
            >
              <X className="h-4 w-4" />
            </Button>
          </div>

          <div className="grid grid-cols-1 gap-3 md:grid-cols-3">
            {/* Mode */}
            <label className="space-y-1 text-xs">
              <span className="font-medium">{t("editor.mode")}</span>
              <select
                aria-label={t("editor.mode")}
                value={form.mode}
                onChange={(e) => {
                  const nextMode = e.target.value as PolicyMode
                  setForm((prev) => ({
                    ...prev,
                    mode: nextMode,
                    channelKind:
                      nextMode === "magpie_group"
                        ? "magpie"
                        : prev.channelKind === "magpie" && nextMode === "fixed"
                          ? "direct_provider"
                          : prev.channelKind,
                  }))
                }}
                className="h-8 w-full rounded-md border bg-background px-2 text-xs"
              >
                <option value="inherit">{t("modes.inherit")}</option>
                <option value="fixed">{t("modes.fixed")}</option>
                <option value="magpie_group">{t("modes.magpie_group")}</option>
              </select>
            </label>

            {/* Channel */}
            <label className="space-y-1 text-xs">
              <span className="font-medium">{t("editor.channel")}</span>
              <select
                aria-label={t("editor.channel")}
                value={form.channelKind}
                disabled={form.mode === "magpie_group"}
                onChange={(e) =>
                  setForm((prev) => ({
                    ...prev,
                    channelKind: e.target.value as PolicyChannelKind,
                  }))
                }
                className="h-8 w-full rounded-md border bg-background px-2 text-xs"
              >
                <option value="direct_provider">
                  {t("channels.direct_provider")}
                </option>
                <option value="magpie">{t("channels.magpie")}</option>
                <option value="native_cli">{t("channels.native_cli")}</option>
              </select>
            </label>

            {/* Executor */}
            <label className="space-y-1 text-xs">
              <span className="font-medium">{t("editor.executor")}</span>
              <select
                aria-label={t("editor.executor")}
                value={form.executorAgentType}
                onChange={(e) =>
                  setForm((prev) => ({
                    ...prev,
                    executorAgentType: e.target.value,
                  }))
                }
                className="h-8 w-full rounded-md border bg-background px-2 text-xs"
              >
                <option value="">{t("editor.inheritOption")}</option>
                {overview.available_executors.map((ex) => (
                  <option key={ex} value={ex}>
                    {ex}
                  </option>
                ))}
              </select>
            </label>

            {/* Provider */}
            {form.channelKind !== "native_cli" && (
              <label className="space-y-1 text-xs">
                <span className="font-medium">{t("editor.provider")}</span>
                <select
                  aria-label={t("editor.provider")}
                  value={form.providerId}
                  onChange={(e) =>
                    setForm((prev) => ({
                      ...prev,
                      providerId: e.target.value,
                    }))
                  }
                  className="h-8 w-full rounded-md border bg-background px-2 text-xs"
                >
                  <option value="">{t("editor.noneOption")}</option>
                  {matchingProviders.map((p) => (
                    <option key={p.id} value={String(p.id)}>
                      {p.name}
                    </option>
                  ))}
                </select>
              </label>
            )}

            {/* Fixed Model */}
            {form.mode === "fixed" && (
              <div className="space-y-1 text-xs md:col-span-2">
                <label className="block space-y-1">
                  <span className="font-medium">{t("editor.fixedModel")}</span>
                  <Input
                    aria-label={t("editor.fixedModel")}
                    value={form.fixedModel}
                    onChange={(e) =>
                      setForm((prev) => ({
                        ...prev,
                        fixedModel: e.target.value,
                      }))
                    }
                    placeholder={t("editor.fixedModelPlaceholder")}
                    className="h-8 text-xs"
                  />
                </label>
                <div className="flex flex-wrap items-center gap-1 pt-0.5">
                  <span className="text-[11px] text-muted-foreground">
                    {t("editor.quickPresets")}:
                  </span>
                  {modelSuggestions.map((m) => (
                    <button
                      key={m}
                      type="button"
                      onClick={() =>
                        setForm((prev) => ({ ...prev, fixedModel: m }))
                      }
                      className="rounded border px-1.5 py-0.5 text-[11px] hover:bg-muted"
                    >
                      {m}
                    </button>
                  ))}
                </div>
              </div>
            )}

            {/* Magpie Group */}
            {form.mode === "magpie_group" && (
              <div className="space-y-1 text-xs md:col-span-2">
                <label className="block space-y-1">
                  <span className="font-medium">{t("editor.magpieGroup")}</span>
                  <Input
                    aria-label={t("editor.magpieGroup")}
                    value={form.magpieGroup}
                    onChange={(e) =>
                      setForm((prev) => ({
                        ...prev,
                        magpieGroup: e.target.value,
                      }))
                    }
                    placeholder={t("editor.magpieGroupPlaceholder")}
                    className="h-8 text-xs"
                  />
                </label>
                {!overview.magpie_available && (
                  <p className="text-[11px] text-amber-600 dark:text-amber-400">
                    {t("editor.magpieMissingHint")}
                  </p>
                )}
              </div>
            )}

            {/* Reasoning Effort */}
            <label className="space-y-1 text-xs">
              <span className="font-medium">{t("editor.reasoningEffort")}</span>
              <select
                aria-label={t("editor.reasoningEffort")}
                value={form.reasoningEffort}
                onChange={(e) =>
                  setForm((prev) => ({
                    ...prev,
                    reasoningEffort: e.target.value,
                  }))
                }
                className="h-8 w-full rounded-md border bg-background px-2 text-xs"
              >
                <option value="">{t("editor.inheritOption")}</option>
                <option value="low">low</option>
                <option value="medium">medium</option>
                <option value="high">high</option>
                <option value="xhigh">xhigh</option>
              </select>
            </label>

            {/* Fallback Policy */}
            <label className="space-y-1 text-xs">
              <span className="font-medium">{t("editor.fallbackPolicy")}</span>
              <select
                aria-label={t("editor.fallbackPolicy")}
                value={form.fallbackPolicy}
                onChange={(e) =>
                  setForm((prev) => ({
                    ...prev,
                    fallbackPolicy: e.target.value as FallbackPolicy,
                  }))
                }
                className="h-8 w-full rounded-md border bg-background px-2 text-xs"
              >
                <option value="none">{t("fallbacks.none")}</option>
                <option value="explicit_only">
                  {t("fallbacks.explicit_only")}
                </option>
                <option value="approved_group">
                  {t("fallbacks.approved_group")}
                </option>
              </select>
            </label>

            {/* Budget USD */}
            <label className="space-y-1 text-xs">
              <span className="font-medium">{t("editor.budgetUsd")}</span>
              <Input
                aria-label={t("editor.budgetUsd")}
                type="number"
                step="0.5"
                min="0"
                value={form.budgetLimitUsd}
                onChange={(e) =>
                  setForm((prev) => ({
                    ...prev,
                    budgetLimitUsd: e.target.value,
                  }))
                }
                placeholder="e.g. 5.0"
                className="h-8 text-xs"
              />
            </label>

            {/* Max Tokens */}
            <label className="space-y-1 text-xs">
              <span className="font-medium">{t("editor.maxTokens")}</span>
              <Input
                aria-label={t("editor.maxTokens")}
                type="number"
                step="10000"
                min="1"
                value={form.maxTokensPerTask}
                onChange={(e) =>
                  setForm((prev) => ({
                    ...prev,
                    maxTokensPerTask: e.target.value,
                  }))
                }
                placeholder="e.g. 200000"
                className="h-8 text-xs"
              />
            </label>
          </div>

          {form.channelKind === "native_cli" && (
            <div className="flex items-start gap-2 rounded-md border border-amber-500/40 bg-amber-500/10 p-2 text-xs text-amber-700 dark:text-amber-300">
              <ShieldAlert className="mt-0.5 h-4 w-4 shrink-0" />
              <span>{t("editor.nativeCliWarning")}</span>
            </div>
          )}

          <div className="flex items-center justify-between gap-2 pt-1">
            <div>
              {editorTarget.existing && (
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  disabled={saving}
                  onClick={handleDeleteOverride}
                  className="text-destructive hover:text-destructive"
                >
                  <Trash2 className="mr-1.5 h-3.5 w-3.5" />
                  {t("actions.clearOverride")}
                </Button>
              )}
            </div>
            <div className="flex items-center gap-2">
              <Button
                type="button"
                variant="outline"
                size="sm"
                disabled={saving}
                onClick={closeEditor}
              >
                {t("actions.cancel")}
              </Button>
              <Button
                type="button"
                size="sm"
                disabled={saving}
                onClick={handleSave}
              >
                {saving && (
                  <Loader2 className="mr-1.5 h-3.5 w-3.5 animate-spin" />
                )}
                {t("actions.save")}
              </Button>
            </div>
          </div>
        </div>
      )}

      {/* Inspect Effective Config Panel */}
      {inspectState && (
        <div
          role="dialog"
          aria-label={t("inspect.title")}
          className="rounded-lg border-2 border-blue-500/40 bg-card p-4 space-y-3 shadow-sm"
          data-testid="inspect-effective-panel"
        >
          <div className="flex items-center justify-between gap-2">
            <div>
              <h2 className="text-sm font-semibold">
                {t("inspect.heading", {
                  name: inspectState.title,
                  purpose:
                    inspectState.purpose === "brain"
                      ? t("columns.brain")
                      : t("columns.work"),
                })}
              </h2>
              <p className="text-xs text-muted-foreground">
                {t("inspect.subtitle")}
              </p>
            </div>
            <Button
              type="button"
              variant="ghost"
              size="icon"
              onClick={() => setInspectState(null)}
              aria-label={t("actions.close")}
            >
              <X className="h-4 w-4" />
            </Button>
          </div>

          {inspectState.loading ? (
            <div className="flex items-center gap-2 py-4 text-xs text-muted-foreground">
              <Loader2 className="h-4 w-4 animate-spin" />
              {t("loading")}
            </div>
          ) : (
            <div className="space-y-3">
              {/* Summary grid */}
              <div className="grid grid-cols-1 gap-2 sm:grid-cols-2 lg:grid-cols-4">
                <div className="rounded-md border p-2 text-xs space-y-0.5">
                  <div className="text-muted-foreground">
                    {t("inspect.winningLayer")}
                  </div>
                  <div className="font-semibold">
                    {layerLabel(inspectState.policy.winning_scope)}
                  </div>
                </div>

                <div className="rounded-md border p-2 text-xs space-y-0.5">
                  <div className="text-muted-foreground">
                    {t("inspect.observableGuarantee")}
                  </div>
                  <div className="flex items-center gap-1.5 font-semibold">
                    {inspectState.policy.observable_guarantee ===
                    "verified_fixed" ? (
                      <ShieldCheck className="h-3.5 w-3.5 text-emerald-500" />
                    ) : (
                      <ShieldAlert className="h-3.5 w-3.5 text-amber-500" />
                    )}
                    <span>
                      {guaranteeLabel(inspectState.policy.observable_guarantee)}
                    </span>
                  </div>
                </div>

                <div className="rounded-md border p-2 text-xs space-y-0.5">
                  <div className="text-muted-foreground">
                    {t("inspect.isolationLevel")}
                  </div>
                  <div className="font-semibold">
                    {isolationLabel(inspectState.policy.isolation_mode)}
                  </div>
                </div>

                <div className="rounded-md border p-2 text-xs space-y-0.5">
                  <div className="text-muted-foreground">
                    {t("inspect.budgetIntersection")}
                  </div>
                  <div className="font-semibold">
                    {formatBudgetSummary(inspectState.policy) ??
                      t("inspect.noCap")}
                  </div>
                </div>
              </div>

              {/* Receipt preview */}
              <div className="rounded-md border bg-muted/20 p-2.5 text-xs space-y-1">
                <div className="font-medium">{t("inspect.receiptPreview")}</div>
                <div className="grid grid-cols-1 gap-1 sm:grid-cols-3">
                  <div>
                    <span className="text-muted-foreground">
                      {t("inspect.selectedModel")}:{" "}
                    </span>
                    <code className="font-mono">
                      {inspectState.policy.receipt_preview.selected_model ??
                        t("unconfigured")}
                    </code>
                  </div>
                  <div>
                    <span className="text-muted-foreground">
                      {t("inspect.approvedPolicy")}:{" "}
                    </span>
                    <code className="font-mono">
                      {inspectState.policy.receipt_preview.approved_policy}
                    </code>
                  </div>
                  <div>
                    <span className="text-muted-foreground">
                      {t("inspect.observableActualModel")}:{" "}
                    </span>
                    <code className="font-mono">
                      {
                        inspectState.policy.receipt_preview
                          .observable_actual_model
                      }
                    </code>
                  </div>
                </div>
              </div>

              {/* Warnings */}
              {inspectState.policy.warnings.length > 0 && (
                <div className="rounded-md border border-amber-500/40 bg-amber-500/10 p-2.5 text-xs space-y-1">
                  <div className="font-medium text-amber-700 dark:text-amber-300">
                    {t("inspect.warnings")}
                  </div>
                  <ul className="list-disc pl-4 space-y-0.5 text-amber-800 dark:text-amber-200">
                    {inspectState.policy.warnings.map((w, i) => (
                      <li key={i}>{w}</li>
                    ))}
                  </ul>
                </div>
              )}

              {/* 4-Layer Chain */}
              <div className="space-y-1.5">
                <div className="text-xs font-medium">
                  {t("inspect.layerChain")}
                </div>
                <div className="space-y-1">
                  {inspectState.policy.layer_chain.map((step, idx) => (
                    <div
                      key={`${step.layer}-${step.scope_id}-${step.role_key}-${idx}`}
                      className={cn(
                        "flex flex-wrap items-center justify-between gap-2 rounded-md border px-2.5 py-1.5 text-xs",
                        step.won_selection
                          ? "border-primary bg-primary/5"
                          : "bg-background"
                      )}
                    >
                      <div className="flex items-center gap-2">
                        {step.won_selection && (
                          <CheckCircle2 className="h-3.5 w-3.5 text-primary" />
                        )}
                        <span className="font-medium">
                          {layerLabel(step.layer)}
                        </span>
                        {step.role_key && (
                          <Badge variant="outline" className="text-[10px]">
                            {step.role_key}
                          </Badge>
                        )}
                        {step.won_selection && (
                          <Badge variant="default" className="text-[10px]">
                            {t("inspect.winnerBadge")}
                          </Badge>
                        )}
                      </div>
                      <div className="text-muted-foreground">
                        {step.present ? (
                          <span>
                            {step.mode === "fixed"
                              ? step.fixed_model
                              : step.mode === "magpie_group"
                                ? `magpie:${step.magpie_group}`
                                : t("modes.inherit")}
                            {step.budget_limit_usd != null
                              ? ` · $${step.budget_limit_usd.toFixed(2)}`
                              : ""}
                            {step.max_tokens_per_task != null
                              ? ` · ${step.max_tokens_per_task.toLocaleString()} tok`
                              : ""}
                          </span>
                        ) : (
                          <span>{t("inspect.notSet")}</span>
                        )}
                      </div>
                    </div>
                  ))}
                </div>
              </div>
            </div>
          )}
        </div>
      )}

      {/* Main content body */}
      {loading ? (
        <div className="flex items-center justify-center py-12 text-xs text-muted-foreground">
          <Loader2 className="mr-2 h-4 w-4 animate-spin" />
          {t("loading")}
        </div>
      ) : !overview ? (
        <div className="py-8 text-center text-xs text-muted-foreground">
          {t("loadFailed")}
        </div>
      ) : (
        <div className="space-y-5">
          {/* Global Personal Agent */}
          {showGlobalPa && overview.global_pa && (
            <section className="space-y-2">
              <h2 className="text-xs font-semibold uppercase tracking-wider text-muted-foreground">
                {t("sections.globalPa")}
              </h2>
              {renderEntryCard(overview.global_pa)}
            </section>
          )}

          {/* Projects (Lead + Members) */}
          {visibleProjects.length > 0 && (
            <section className="space-y-3">
              <h2 className="text-xs font-semibold uppercase tracking-wider text-muted-foreground">
                {t("sections.projects")}
              </h2>
              {visibleProjects.map((project) => (
                <div
                  key={project.folder_id}
                  className="space-y-2 rounded-lg border bg-muted/10 p-3"
                >
                  <div className="flex items-center justify-between gap-2">
                    <div>
                      <div className="text-sm font-semibold">
                        {project.folder_name}
                      </div>
                      <div className="text-[11px] text-muted-foreground truncate">
                        {project.folder_path}
                      </div>
                    </div>
                    <Badge
                      variant={project.team_enabled ? "secondary" : "outline"}
                    >
                      {project.team_enabled
                        ? t("projectStatus.enabled")
                        : t("projectStatus.disabled")}
                    </Badge>
                  </div>
                  <div className="space-y-2">
                    {renderEntryCard(project.lead)}
                    {project.members.map(renderEntryCard)}
                  </div>
                </div>
              ))}
            </section>
          )}

          {/* Global Role Templates */}
          {showTemplates && overview.global_templates.length > 0 && (
            <section className="space-y-2">
              <h2 className="text-xs font-semibold uppercase tracking-wider text-muted-foreground">
                {t("sections.globalTemplates")}
              </h2>
              <div className="space-y-2">
                {overview.global_templates.map(renderEntryCard)}
              </div>
            </section>
          )}
        </div>
      )}
    </div>
  )

  if (embedded) {
    return content
  }

  return <ScrollArea className="h-full">{content}</ScrollArea>
}
