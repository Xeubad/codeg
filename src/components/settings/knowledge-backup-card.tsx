"use client"

import { useState } from "react"
import { ShieldCheck, Upload, Download, AlertTriangle } from "lucide-react"
import { useTranslations } from "next-intl"

import {
  knowledgeBackupExport,
  knowledgeBackupImport,
  knowledgeBackupPreview,
} from "@/lib/api"
import type {
  KnowledgeBackupScope,
  KnowledgeExportResult,
  KnowledgeImportPreview,
  KnowledgeImportResult,
} from "@/lib/types"
import { Button } from "@/components/ui/button"
import { Checkbox } from "@/components/ui/checkbox"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"

const DEFAULT_SCOPE: KnowledgeBackupScope = {
  include_global_pa_persona: true,
  include_global_pa_memory: true,
  include_project_knowledge: true,
  include_team_config: true,
  include_member_experiences: true,
  include_minimal_evidence: true,
}

export function KnowledgeBackupCard() {
  const t = useTranslations("KnowledgeBackup")
  const [scope, setScope] = useState<KnowledgeBackupScope>(DEFAULT_SCOPE)
  const [exportPath, setExportPath] = useState("")
  const [exportPassphrase, setExportPassphrase] = useState("")
  const [exportResult, setExportResult] =
    useState<KnowledgeExportResult | null>(null)
  const [importPath, setImportPath] = useState("")
  const [importPassphrase, setImportPassphrase] = useState("")
  const [preview, setPreview] = useState<KnowledgeImportPreview | null>(null)
  const [folderRebinds, setFolderRebinds] = useState<Record<number, string>>({})
  const [botRebinds, setBotRebinds] = useState<Record<number, string>>({})
  const [confirmVerified, setConfirmVerified] = useState(true)
  const [importResult, setImportResult] =
    useState<KnowledgeImportResult | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)

  const toggleScope = (key: keyof Omit<KnowledgeBackupScope, "folder_ids">) => {
    setScope((prev) => ({ ...prev, [key]: !prev[key] }))
  }

  const handleExport = async () => {
    if (!exportPath.trim()) return
    setBusy(true)
    setError(null)
    try {
      const res = await knowledgeBackupExport({
        dest_path: exportPath.trim(),
        scope,
        passphrase: exportPassphrase || null,
      })
      setExportResult(res)
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setBusy(false)
    }
  }

  const handlePreview = async () => {
    if (!importPath.trim()) return
    setBusy(true)
    setError(null)
    setImportResult(null)
    try {
      const res = await knowledgeBackupPreview({
        package_path: importPath.trim(),
        passphrase: importPassphrase || null,
      })
      setPreview(res)
      const fMap: Record<number, string> = {}
      for (const h of res.folder_rebind_hints) {
        fMap[h.old_folder_id] = String(h.old_folder_id)
      }
      setFolderRebinds(fMap)
      const bMap: Record<number, string> = {}
      for (const h of res.bot_rebind_hints) {
        bMap[h.old_bot_id] = String(h.old_bot_id)
      }
      setBotRebinds(bMap)
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
      setPreview(null)
    } finally {
      setBusy(false)
    }
  }

  const handleImport = async () => {
    if (!importPath.trim()) return
    setBusy(true)
    setError(null)
    try {
      const rebindFolders: Record<number, number> = {}
      for (const [k, v] of Object.entries(folderRebinds)) {
        const n = Number(v)
        if (Number.isFinite(n) && n > 0) rebindFolders[Number(k)] = n
      }
      const rebindBots: Record<number, number> = {}
      for (const [k, v] of Object.entries(botRebinds)) {
        const n = Number(v)
        if (Number.isFinite(n) && n > 0) rebindBots[Number(k)] = n
      }
      const res = await knowledgeBackupImport({
        package_path: importPath.trim(),
        passphrase: importPassphrase || null,
        rebind_folders: rebindFolders,
        rebind_bots: rebindBots,
        confirm_verified_evidence: confirmVerified,
      })
      setImportResult(res)
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setBusy(false)
    }
  }

  const scopeItems: Array<{
    key: keyof Omit<KnowledgeBackupScope, "folder_ids">
    label: string
  }> = [
    { key: "include_global_pa_persona", label: t("scopes.persona") },
    { key: "include_global_pa_memory", label: t("scopes.memory") },
    { key: "include_project_knowledge", label: t("scopes.project") },
    { key: "include_team_config", label: t("scopes.team") },
    { key: "include_member_experiences", label: t("scopes.experiences") },
    { key: "include_minimal_evidence", label: t("scopes.evidence") },
  ]

  return (
    <div className="mt-6 space-y-4 rounded-lg border p-4">
      <div className="flex items-start gap-2">
        <ShieldCheck className="mt-0.5 h-4 w-4 text-muted-foreground" />
        <div>
          <h3 className="text-sm font-medium">{t("title")}</h3>
          <p className="text-xs text-muted-foreground">{t("description")}</p>
        </div>
      </div>

      <div className="rounded-md bg-muted/50 px-3 py-2 text-xs text-muted-foreground">
        {t("noCredentialsNotice")}
      </div>

      {error ? (
        <div
          role="alert"
          className="flex items-center gap-2 rounded-md border border-destructive/40 bg-destructive/10 px-3 py-2 text-xs text-destructive"
        >
          <AlertTriangle className="h-3.5 w-3.5 shrink-0" />
          <span>{error}</span>
        </div>
      ) : null}

      {/* Export */}
      <div className="space-y-3 border-t pt-3">
        <div className="text-xs font-medium">{t("export.heading")}</div>
        <div className="grid grid-cols-2 gap-2 sm:grid-cols-3">
          {scopeItems.map((item) => (
            <label
              key={item.key}
              className="flex items-center gap-2 text-xs text-foreground"
            >
              <Checkbox
                checked={scope[item.key]}
                onCheckedChange={() => toggleScope(item.key)}
              />
              <span>{item.label}</span>
            </label>
          ))}
        </div>
        <div className="grid gap-2 sm:grid-cols-2">
          <div className="space-y-1">
            <Label htmlFor="kb-export-path" className="text-xs">
              {t("export.pathLabel")}
            </Label>
            <Input
              id="kb-export-path"
              value={exportPath}
              onChange={(e) => setExportPath(e.target.value)}
              placeholder="/path/to/knowledge.codegkb"
            />
          </div>
          <div className="space-y-1">
            <Label htmlFor="kb-export-pass" className="text-xs">
              {t("export.passphraseLabel")}
            </Label>
            <Input
              id="kb-export-pass"
              type="password"
              value={exportPassphrase}
              onChange={(e) => setExportPassphrase(e.target.value)}
              placeholder={t("export.passphrasePlaceholder")}
            />
          </div>
        </div>
        <Button
          size="sm"
          disabled={busy || !exportPath.trim()}
          onClick={handleExport}
        >
          <Download className="mr-1.5 h-3.5 w-3.5" />
          {t("export.button")}
        </Button>
        {exportResult ? (
          <p className="text-xs text-muted-foreground">
            {t("export.done", {
              path: exportResult.path,
              count: exportResult.experiences_count,
              warnings: exportResult.secret_warnings.length,
            })}
          </p>
        ) : null}
      </div>

      {/* Preview & Import */}
      <div className="space-y-3 border-t pt-3">
        <div className="text-xs font-medium">{t("import.heading")}</div>
        <div className="grid gap-2 sm:grid-cols-2">
          <div className="space-y-1">
            <Label htmlFor="kb-import-path" className="text-xs">
              {t("import.pathLabel")}
            </Label>
            <Input
              id="kb-import-path"
              value={importPath}
              onChange={(e) => setImportPath(e.target.value)}
              placeholder="/path/to/knowledge.codegkb"
            />
          </div>
          <div className="space-y-1">
            <Label htmlFor="kb-import-pass" className="text-xs">
              {t("import.passphraseLabel")}
            </Label>
            <Input
              id="kb-import-pass"
              type="password"
              value={importPassphrase}
              onChange={(e) => setImportPassphrase(e.target.value)}
              placeholder={t("import.passphrasePlaceholder")}
            />
          </div>
        </div>
        <Button
          size="sm"
          variant="outline"
          disabled={busy || !importPath.trim()}
          onClick={handlePreview}
        >
          {t("import.previewButton")}
        </Button>

        {preview ? (
          <div className="space-y-2 rounded-md border bg-muted/20 p-3 text-xs">
            <div className="font-medium">{t("import.previewTitle")}</div>
            <div className="grid grid-cols-2 gap-1 sm:grid-cols-3">
              <span>PA: {preview.counts.pa_files}</span>
              <span>Teams: {preview.counts.project_teams}</span>
              <span>Members: {preview.counts.team_members}</span>
              <span>Policies: {preview.counts.model_policies}</span>
              <span>Experiences: {preview.counts.experiences}</span>
              <span>Duplicates: {preview.duplicate_experiences.length}</span>
              <span>Conflicts: {preview.conflicts.length}</span>
              <span>Tombstones: {preview.tombstones.length}</span>
              <span>Warnings: {preview.secret_warnings.length}</span>
            </div>

            {preview.folder_rebind_hints.length > 0 ? (
              <div className="space-y-1 pt-2">
                <div className="font-medium">{t("import.rebindFolders")}</div>
                {preview.folder_rebind_hints.map((h) => (
                  <div
                    key={h.old_folder_id}
                    className="flex items-center gap-2"
                  >
                    <span className="min-w-0 flex-1 truncate text-muted-foreground">
                      #{h.old_folder_id} ({h.folder_path_hint || "-"})
                    </span>
                    <Input
                      className="h-7 w-24"
                      value={folderRebinds[h.old_folder_id] ?? ""}
                      onChange={(e) =>
                        setFolderRebinds((prev) => ({
                          ...prev,
                          [h.old_folder_id]: e.target.value,
                        }))
                      }
                    />
                  </div>
                ))}
              </div>
            ) : null}

            <label className="flex items-center gap-2 pt-1">
              <Checkbox
                checked={confirmVerified}
                onCheckedChange={(v) => setConfirmVerified(Boolean(v))}
              />
              <span>{t("import.confirmVerified")}</span>
            </label>

            <Button size="sm" disabled={busy} onClick={handleImport}>
              <Upload className="mr-1.5 h-3.5 w-3.5" />
              {t("import.applyButton")}
            </Button>
          </div>
        ) : null}

        {importResult ? (
          <p className="text-xs text-muted-foreground">
            {t("import.done", {
              confirmed: importResult.marked_confirmed,
              needsReview: importResult.marked_needs_review,
              skipped:
                importResult.skipped_duplicates +
                importResult.skipped_revoked_precedence,
            })}
          </p>
        ) : null}
      </div>
    </div>
  )
}
