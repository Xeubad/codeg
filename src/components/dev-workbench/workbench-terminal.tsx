"use client"

import { useEffect, useRef, useState } from "react"
import { ArrowUpRight, Plus, Square } from "lucide-react"
import { useTranslations } from "next-intl"
import { toast } from "sonner"
import { TerminalView } from "@/components/terminal/terminal-view"
import { useIsMac } from "@/hooks/use-is-mac"
import { useShortcutSettings } from "@/hooks/use-shortcut-settings"
import { matchShortcutEvent } from "@/lib/keyboard-shortcuts"
import {
  devWorkbenchOpenGhostty,
  devWorkbenchTerminalCreate,
  devWorkbenchTerminalGet,
  devWorkbenchTerminalStop,
  workTaskGet,
} from "@/lib/api"
import { extractAppCommandError, toErrorMessage } from "@/lib/app-error"
import { isLocalDesktop, subscribe } from "@/lib/platform"
import type {
  WorkbenchTerminalTarget,
  WorkbenchTerminalSession,
} from "@/lib/types"
import type { DevWorkbenchTaskBinding } from "@/stores/dev-workbench-store"

// Only the live task can supply the run number. A layout restored from disk is never proof of a PTY.
export function useTaskTarget(
  folderId: number | null,
  binding: DevWorkbenchTaskBinding | null
) {
  const id = binding?.workTaskId
  const wt = binding?.worktreeFolderId
  const key = `${folderId}:${id}:${wt}:${binding?.dispatchId}`
  const [resolved, setResolved] = useState<{
    key: string
    target: WorkbenchTerminalTarget | null
    error?: string
  } | null>(null)
  const t = useTranslations("DevWorkbench")
  const local = isLocalDesktop()
  useEffect(() => {
    if (!local || folderId == null || id == null || wt == null) return
    let disposed = false
    let revision = 0
    const refresh = async () => {
      const request = ++revision
      try {
        const task = await workTaskGet(id)
        if (disposed || request !== revision) return
        if (
          task.id !== id ||
          task.folder_id !== folderId ||
          task.worktree_folder_id !== wt ||
          task.worktree_missing ||
          !Number.isInteger(task.run_seq)
        )
          throw new Error(t("rightPane.taskChanged"))
        setResolved((prev) =>
          prev?.key === key && prev.target?.expectRunSeq === task.run_seq
            ? prev
            : {
                key,
                target: {
                  folderId,
                  workTaskId: id,
                  expectWorktreeFolderId: wt,
                  expectRunSeq: task.run_seq,
                },
              }
        )
      } catch (error) {
        if (!disposed && request === revision)
          setResolved({ key, target: null, error: toErrorMessage(error) })
      }
    }
    const listener = subscribe<{ id?: number; kind: string }>(
      "task://changed",
      (event) => {
        if (!disposed && (event.id === id || event.kind === "refresh"))
          void refresh()
      }
    )
    void listener.then(
      () => {
        if (!disposed) void refresh()
      },
      (error) => {
        if (!disposed)
          setResolved({ key, target: null, error: toErrorMessage(error) })
      }
    )
    return () => {
      disposed = true
      void listener.then(
        (off) => off(),
        () => undefined
      )
    }
  }, [key, folderId, id, wt, local, t])
  return local && resolved?.key === key ? resolved : null
}

export function GhosttyButton({
  target,
}: {
  target: WorkbenchTerminalTarget | null
}) {
  const t = useTranslations("DevWorkbench.pty")
  const mac = useIsMac()
  const [pending, setPending] = useState(false)
  if (!mac || !isLocalDesktop() || !target) return null
  const open = async () => {
    setPending(true)
    try {
      await devWorkbenchOpenGhostty(target)
    } catch (error) {
      toast.error(
        extractAppCommandError(error)?.i18n_key ===
          "DevWorkbench.pty.notInstalled"
          ? t("notInstalled")
          : toErrorMessage(error)
      )
    } finally {
      setPending(false)
    }
  }
  return (
    <button
      type="button"
      disabled={pending}
      title={t("external")}
      onClick={() => void open()}
      className="inline-flex shrink-0 items-center gap-1 rounded px-1.5 py-1 text-xs hover:bg-muted hover:text-foreground disabled:opacity-50"
    >
      <ArrowUpRight className="size-3.5" />
      {t("ghostty")}
    </button>
  )
}

/** Keyed by the exact project/task/run. Detaching only disposes the emulator. */
export function WorkbenchTerminal({
  target,
  binding,
}: {
  target: WorkbenchTerminalTarget
  binding: DevWorkbenchTaskBinding
}) {
  const t = useTranslations("DevWorkbench.pty")
  const [session, setSession] = useState<WorkbenchTerminalSession | null>(null)
  const [busy, setBusy] = useState(true)
  const [error, setError] = useState<string | null>(null)
  const { shortcuts } = useShortcutSettings()
  const createRef = useRef<HTMLButtonElement>(null)
  useEffect(() => {
    let active = true
    devWorkbenchTerminalGet(target)
      .then(
        (value) => {
          if (active) setSession(value)
        },
        (err) => {
          if (active) setError(toErrorMessage(err))
        }
      )
      .finally(() => {
        if (active) setBusy(false)
      })
    return () => {
      active = false
    }
  }, [target])
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (
        e.isComposing ||
        (e.ctrlKey && !e.metaKey) ||
        !(e.target instanceof Element) ||
        !e.target.closest("[data-task-pty]")
      )
        return
      if (matchShortcutEvent(e, shortcuts.new_terminal_tab)) {
        e.preventDefault()
        e.stopImmediatePropagation()
        createRef.current?.click()
      }
    }
    window.addEventListener("keydown", key, true)
    return () => window.removeEventListener("keydown", key, true)
  }, [shortcuts])
  const change = async () => {
    if (busy) return
    setBusy(true)
    setError(null)
    try {
      if (session?.alive) {
        await devWorkbenchTerminalStop(
          target,
          session.terminalId,
          session.generation
        )
        setSession({ ...session, alive: false })
      } else setSession(await devWorkbenchTerminalCreate(target))
    } catch (err) {
      setError(toErrorMessage(err))
    } finally {
      setBusy(false)
    }
  }
  const linked: DevWorkbenchTaskBinding = {
    ...binding,
    folderId: target.folderId,
    runSeq: target.expectRunSeq,
    terminalId: session?.terminalId,
    generation: session?.generation,
    worktreePath: session?.worktreePath,
  }
  const valid =
    session &&
    session.folderId === target.folderId &&
    session.workTaskId === target.workTaskId &&
    session.runSeq === target.expectRunSeq &&
    session.worktreeFolderId === target.expectWorktreeFolderId
  if (session && !valid) return <p role="alert">{t("stale")}</p>
  return (
    <div
      data-task-pty="true"
      onKeyDown={(event) => {
        if (event.ctrlKey && !event.metaKey) event.stopPropagation()
      }}
      className="flex h-full min-h-0 flex-col bg-[#101216] text-[#d8dee9]"
    >
      <div className="flex min-h-8 shrink-0 items-center gap-2 border-b border-white/10 px-2 text-xs">
        <span
          className="min-w-0 flex-1 truncate font-mono"
          title={linked.worktreePath}
        >
          {linked.worktreePath ?? `wt #${linked.worktreeFolderId}`} · #
          {linked.workTaskId} / {linked.runSeq}
        </span>
        <GhosttyButton target={target} />
        <button
          type="button"
          ref={session?.alive ? undefined : createRef}
          disabled={busy}
          onClick={() => void change()}
          className="inline-flex items-center gap-1 rounded px-1.5 py-1 hover:bg-white/10 disabled:opacity-60"
        >
          {session?.alive ? (
            <Square className="size-3" />
          ) : (
            <Plus className="size-3.5" />
          )}
          {session?.alive ? t("stop") : t("create")}
        </button>
      </div>
      {error && (
        <p role="alert" className="px-3 py-1 text-xs text-red-300">
          {error}
        </p>
      )}
      <div className="relative min-h-0 flex-1">
        {session &&
        linked.terminalId &&
        linked.generation &&
        linked.worktreePath ? (
          <TerminalView
            key={linked.generation}
            terminalId={linked.terminalId}
            expectedGeneration={linked.generation}
            workingDir={linked.worktreePath}
            attach
            spawnOnMissing={false}
            reuseCompleted
            isVisible
            isActive
            workbenchPreset
            onProcessExited={(id) =>
              setSession((prev) =>
                prev?.terminalId === id ? { ...prev, alive: false } : prev
              )
            }
          />
        ) : (
          <div className="grid h-full place-items-center text-xs text-[#a4aebd]">
            {busy ? "…" : t("unbound")}
          </div>
        )}
      </div>
      <span className="truncate px-3 py-1 text-[11px] text-[#9aa5b5]">
        {t("external")}
      </span>
    </div>
  )
}
