"use client"

import { useEffect, useId, useState } from "react"
import { Loader2 } from "lucide-react"
import { useTranslations } from "next-intl"
import { Button } from "@/components/ui/button"
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog"
import { Input } from "@/components/ui/input"
import {
  cancelConversationTitleGeneration,
  generateConversationTitle,
  updateConversationTitle,
  type ConversationTitleGuard,
} from "@/lib/api"
import {
  extractAppCommandError,
  toLocalizedErrorMessage,
} from "@/lib/app-error"
import { randomUUID } from "@/lib/utils"

export function ConversationTitleDialog({
  conversationId,
  onClose,
}: {
  conversationId: number
  onClose: () => void
}) {
  const t = useTranslations("ConversationTitleGeneration")
  const inputId = useId()
  const [attempt, setAttempt] = useState(0)
  const [title, setTitle] = useState("")
  const [guard, setGuard] = useState<ConversationTitleGuard | null>(null)
  const [generating, setGenerating] = useState(true)
  const [saving, setSaving] = useState(false)
  const [error, setError] = useState<{ cause: unknown } | null>(null)

  useEffect(() => {
    const requestId = randomUUID()
    let active = true
    let pending = true
    generateConversationTitle(conversationId, requestId)
      .then((result) => {
        if (!active) return
        setTitle(result.title)
        setGuard(result.title_guard)
      })
      .catch((error) => {
        if (active) setError({ cause: error })
      })
      .finally(() => {
        pending = false
        if (active) setGenerating(false)
      })
    return () => {
      active = false
      if (pending)
        void cancelConversationTitleGeneration(requestId).catch(() => {})
    }
  }, [attempt, conversationId])

  const retry = () => {
    setGuard(null)
    setTitle("")
    setError(null)
    setGenerating(true)
    setAttempt((previous) => previous + 1)
  }

  const save = async () => {
    if (!guard || !title.trim() || saving) return
    setError(null)
    setSaving(true)
    try {
      await updateConversationTitle(conversationId, title.trim(), guard)
      onClose()
    } catch (error) {
      if (extractAppCommandError(error)?.i18n_key === "errors.titleChanged") {
        setGuard(null)
      }
      setError({ cause: error })
    } finally {
      setSaving(false)
    }
  }

  return (
    <Dialog open onOpenChange={(open) => !open && !saving && onClose()}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>{t("title")}</DialogTitle>
          <DialogDescription>{t("description")}</DialogDescription>
        </DialogHeader>
        <form
          className="space-y-4"
          onSubmit={(event) => {
            event.preventDefault()
            void save()
          }}
        >
          {generating && (
            <p role="status" className="flex items-center gap-2 text-sm">
              <Loader2 className="size-4 animate-spin" aria-hidden />
              {t("generating")}
            </p>
          )}
          {!generating && (guard || title) && (
            <div className="space-y-1.5">
              <label htmlFor={inputId} className="text-sm font-medium">
                {t("suggestedTitle")}
              </label>
              <Input
                id={inputId}
                dir="auto"
                value={title}
                disabled={saving || !guard}
                onChange={(event) => setTitle(event.target.value)}
              />
            </div>
          )}
          {error && (
            <p role="alert" className="text-sm text-destructive">
              {toLocalizedErrorMessage(error.cause, (key) => {
                const messageKey = key as Parameters<typeof t>[0]
                return t.has(messageKey) ? t(messageKey) : key
              })}
            </p>
          )}
          <DialogFooter>
            <Button
              type="button"
              variant="outline"
              onClick={onClose}
              disabled={saving}
            >
              {t("cancel")}
            </Button>
            {error && !guard && (
              <Button type="button" variant="outline" onClick={retry}>
                {t("retry")}
              </Button>
            )}
            <Button type="submit" disabled={!guard || !title.trim() || saving}>
              {t("save")}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}
