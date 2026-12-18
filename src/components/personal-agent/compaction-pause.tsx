"use client"

/** Compaction paused for this session: one notice, one way to resume it,
 *  drawn wherever the assistant is read — on its page above the
 *  conversation and, in more words, in the stats. */

import { useState } from "react"
import { useTranslations } from "next-intl"
import { Play } from "lucide-react"
import { toast } from "sonner"
import { Button } from "@/components/ui/button"
import { useBotId } from "@/contexts/personal-agent-context"
import { personalAgentResumeAutoCompact } from "@/lib/api"
import { toErrorMessage } from "@/lib/app-error"
import type { PersonalAgentStatus, SegmentInfo } from "@/lib/types"
import { cn } from "@/lib/utils"

/** The open segment compaction paused for. A closed one is history, and
 *  its pause is not this session's. */
export function pausedSegment(status: PersonalAgentStatus): SegmentInfo | null {
  const seg = status.segment
  return seg && !seg.ended_at && seg.auto_compact_paused ? seg : null
}

/** Why automatic compaction paused the segment. The backend now names it
 *  (`paused_reason`); older snapshots leave it out, and the only evidence
 *  left is whether the last automatic compaction failed. With neither, say
 *  nothing rather than guess. */
export function pauseReasonOf(
  seg: SegmentInfo,
  last: PersonalAgentStatus["last_compaction"]
): "ineffective" | "failures" | null {
  if (seg.paused_reason) return seg.paused_reason
  if (last?.initiator === "auto" && last.status === "failed") return "failures"
  if (seg.compactions_auto > 0) return "ineffective"
  return null
}

export function CompactionPause({
  status,
  readOnly,
  className,
}: {
  status: PersonalAgentStatus
  readOnly: boolean
  className?: string
}) {
  const t = useTranslations("PersonalAgent.status")
  // Keyed by assistant, so a switch mid-request neither blocks the
  // assistant now shown nor hides that the old one is still resuming.
  const [resumingKey, setResumingKey] = useState<string | null>(null)
  const botId = useBotId()
  const botKey = botId == null ? "primary" : String(botId)
  const resuming = resumingKey === botKey
  const seg = pausedSegment(status)
  if (!seg) return null
  const pauseReason = pauseReasonOf(seg, status.last_compaction)
  return (
    <div
      data-pa-context-paused
      className={cn(
        "flex items-start justify-between gap-2 rounded-xl bg-amber-500/10 px-3 py-2 text-xs",
        className
      )}
    >
      <div className="flex min-w-0 flex-col gap-0.5">
        <span className="text-amber-800 dark:text-amber-200">
          {t("paused")}
        </span>
        {pauseReason ? (
          <span
            data-pa-context-pause-reason
            className="text-amber-700/80 dark:text-amber-300/80"
          >
            {t(`pauseReason.${pauseReason}`)}
          </span>
        ) : null}
      </div>
      <Button
        variant="outline"
        size="xs"
        className="shrink-0 gap-1 bg-background"
        disabled={resuming || readOnly}
        title={readOnly ? t("resumeReadOnly") : undefined}
        aria-busy={resuming}
        onClick={() => {
          // One click per assistant: the banner clears itself when the
          // backend's status event lands.
          setResumingKey(botKey)
          personalAgentResumeAutoCompact(botId)
            .catch((e) => toast.error(toErrorMessage(e)))
            .finally(() =>
              setResumingKey((key) => (key === botKey ? null : key))
            )
        }}
      >
        <Play aria-hidden />
        {t("resume")}
      </Button>
    </div>
  )
}
