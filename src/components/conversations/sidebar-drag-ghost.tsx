"use client"

import { useLayoutEffect } from "react"
import { createPortal } from "react-dom"
import type { RefObject } from "react"
import { FolderOpen, Layers } from "lucide-react"

/**
 * The chip that follows the pointer from the instant a folder/group reorder
 * arms. It exists because the collapsed drag surface immediately moves the
 * grabbed row to its target slot — which is also what makes "which row am I
 * holding?" ambiguous once the pointer is a few rows away from that slot. The
 * chip answers it at the pointer itself, where the eye already is.
 *
 * Portalled to <body> for the same reason `TabDragGhost` is: ancestors animate
 * with transforms, and a transform re-anchors `position: fixed` to the ancestor
 * instead of the viewport.
 *
 * Position is written imperatively (`transform`, not `left`/`top`) — this chip
 * is updated on every pointermove, and a React state write per move would
 * re-render the entire sidebar at pointer frequency. `x`/`y` are only the
 * mount-time anchor; `positionSidebarDragGhost` owns everything after that.
 */
export function SidebarDragGhost({
  kind,
  label,
  x,
  y,
  ghostRef,
}: {
  kind: "folder" | "group"
  label: string
  /** Mount-time pointer position; later moves are written to the node. */
  x: number
  y: number
  ghostRef: RefObject<HTMLDivElement | null>
}) {
  const Icon = kind === "group" ? Layers : FolderOpen

  useLayoutEffect(() => {
    const node = ghostRef.current
    if (!node) return
    // The anchor passes through the same offset the live moves use, so the chip
    // does not jump the first time the pointer moves.
    node.style.transform = `translate3d(${x + GHOST_OFFSET_X}px, ${y + GHOST_OFFSET_Y}px, 0)`
    // Mount-time anchor only — subsequent moves are imperative.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [])

  return createPortal(
    <div
      ref={ghostRef}
      aria-hidden
      className="pointer-events-none fixed left-0 top-0 z-[100] flex max-w-64 items-center gap-1.5 rounded-full border border-sidebar-primary/50 bg-background/95 px-3 py-1 text-[0.8125rem] font-medium text-sidebar-foreground shadow-xl ring-2 ring-sidebar-primary/25 backdrop-blur-sm data-[cancelled=true]:border-destructive/60 data-[cancelled=true]:text-destructive data-[cancelled=true]:ring-destructive/30"
      style={{ transform: "translate3d(-10000px, -10000px, 0)" }}
      data-sidebar-drag-ghost={kind}
    >
      <Icon className="h-[0.875rem] w-[0.875rem] shrink-0 text-sidebar-primary" />
      <span className="truncate">{label}</span>
    </div>,
    document.body
  )
}

/** Offset from the pointer, so the chip never sits under the cursor itself. */
export const GHOST_OFFSET_X = 14
export const GHOST_OFFSET_Y = 10

/**
 * Paint the chip as "release cancels" once the pointer leaves the folder
 * column, and clear it again on the way back in. Written straight to the node
 * for the same reason the position is: it changes at pointer frequency.
 */
export function markSidebarDragGhostCancelled(
  node: HTMLDivElement | null,
  cancelled: boolean
): void {
  if (!node) return
  if (cancelled) node.dataset.cancelled = "true"
  else delete node.dataset.cancelled
}

/**
 * Move the mounted chip to a client-space point. No-op when no chip is mounted
 * (an unarmed press still registers a pointerdown).
 */
export function positionSidebarDragGhost(
  node: HTMLDivElement | null,
  clientX: number,
  clientY: number
): void {
  if (!node) return
  node.style.transform = `translate3d(${clientX + GHOST_OFFSET_X}px, ${clientY + GHOST_OFFSET_Y}px, 0)`
}
