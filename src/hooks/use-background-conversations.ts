"use client"

import { useEffect, useState } from "react"
import { acpListConnections } from "@/lib/api"
import {
  isDocumentVisible,
  subscribeDocumentVisibility,
} from "@/lib/document-visibility"

const POLL_INTERVAL_MS = 5_000

/** One poll for all sidebar rows, including conversations with closed tabs. */
export function useBackgroundConversations(): ReadonlySet<number> {
  const [running, setRunning] = useState<ReadonlySet<number>>(() => new Set())

  useEffect(() => {
    let disposed = false
    let pending = false
    const refresh = async () => {
      if (pending || !isDocumentVisible()) return
      pending = true
      try {
        const connections = await acpListConnections()
        if (disposed) return
        const next = new Set<number>()
        for (const connection of connections) {
          if (
            connection.background_running &&
            connection.conversation_id != null
          ) {
            next.add(connection.conversation_id)
          }
        }
        setRunning((previous) =>
          previous.size === next.size &&
          [...next].every((id) => previous.has(id))
            ? previous
            : next
        )
      } catch {
        // Retain the last snapshot until a successful request confirms a change.
      } finally {
        pending = false
      }
    }
    const tick = () => void refresh()
    const timer = setInterval(tick, POLL_INTERVAL_MS)
    const unsubscribe = subscribeDocumentVisibility(tick)
    tick()
    return () => {
      disposed = true
      clearInterval(timer)
      unsubscribe()
    }
  }, [])

  return running
}
