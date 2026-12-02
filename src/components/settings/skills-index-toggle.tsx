"use client"

/**
 * Opt-in switch for the generated skills index.
 *
 * The block is written into the agent's OWN global instructions file
 * (`CLAUDE.md`, `AGENTS.md`, `GEMINI.md` …), a file that belongs to the user and
 * the agent — so it is off by default and never turned on behind their back.
 * The backend rewrites the file in the same call that flips this switch, so the
 * two can never disagree.
 */

import { useCallback, useEffect, useState } from "react"
import { useTranslations } from "next-intl"
import { Loader2 } from "lucide-react"
import { toast } from "sonner"

import { Switch } from "@/components/ui/switch"
import { toErrorMessage } from "@/lib/app-error"
import { acpGetSkillsIndexEnabled, acpSetSkillsIndexEnabled } from "@/lib/api"
import type { AgentType } from "@/lib/types"

export function SkillsIndexToggle({ agentType }: { agentType: AgentType }) {
  const t = useTranslations("AcpAgentSettings")
  // Keyed by agent so switching agents does not need a state reset inside the
  // effect (`react-hooks/set-state-in-effect`); a missing key reads as "not
  // loaded yet", which keeps the switch disabled instead of guessing.
  const [loaded, setLoaded] = useState<Record<string, boolean>>({})
  const [busy, setBusy] = useState(false)
  const enabled = loaded[agentType] ?? null

  useEffect(() => {
    let cancelled = false
    acpGetSkillsIndexEnabled({ agentType })
      .then((value) => {
        if (!cancelled) {
          setLoaded((prev) => ({ ...prev, [agentType]: value }))
        }
      })
      .catch(() => {
        // Leave it unloaded: the switch stays disabled rather than showing off.
      })
    return () => {
      cancelled = true
    }
  }, [agentType])

  const toggle = useCallback(
    async (next: boolean) => {
      setBusy(true)
      // Optimistic: the backend call is what actually rewrites the file, and a
      // failure rolls the switch back.
      setLoaded((prev) => ({ ...prev, [agentType]: next }))
      try {
        await acpSetSkillsIndexEnabled({ agentType, enabled: next })
        toast.success(
          next ? t("skillsIndex.enabledToast") : t("skillsIndex.disabledToast")
        )
      } catch (error) {
        setLoaded((prev) => ({ ...prev, [agentType]: !next }))
        toast.error(
          t("skillsIndex.failedToast", { message: toErrorMessage(error) })
        )
      } finally {
        setBusy(false)
      }
    },
    [agentType, t]
  )

  const inputId = `skills-index-${agentType}`

  return (
    <div className="flex items-start justify-between gap-3 rounded-md border bg-muted/10 p-3">
      <div className="space-y-1">
        <label htmlFor={inputId} className="text-xs font-medium">
          {t("skillsIndex.label")}
        </label>
        <p className="text-2xs text-muted-foreground">
          {t("skillsIndex.hint")}
        </p>
      </div>
      <div className="flex shrink-0 items-center gap-2 pt-0.5">
        {busy && (
          <Loader2 className="h-3.5 w-3.5 animate-spin text-muted-foreground" />
        )}
        <Switch
          id={inputId}
          checked={enabled ?? false}
          disabled={busy || enabled === null}
          onCheckedChange={(checked) => void toggle(checked)}
        />
      </div>
    </div>
  )
}
