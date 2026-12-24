"use client"

/**
 * The status bar's leading entry on the desktop local path: quick actions
 * only. The official Codeg/SpaceRing account entry is disabled there, so this
 * menu keeps the always-on launcher (workbench routes and the launch group)
 * without mounting the SRN account UI or calling any `srn_*` command.
 */

import { useId, useState } from "react"
import { useTranslations } from "next-intl"
import { Menu } from "lucide-react"

import {
  QuickActionsDialogs,
  QuickActionsItems,
  useQuickActions,
} from "@/components/layout/quick-actions-menu"
import { MENU_FADES_UNDER_SUBMENU } from "@/components/layout/status-bar-menu-rows"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"

export function StatusBarQuickActions({
  compact = false,
}: {
  compact?: boolean
}) {
  const tQuick = useTranslations("Folder.statusBar.quickActions")
  const [open, setOpen] = useState(false)
  const quick = useQuickActions()
  const descriptionId = useId()
  const label = tQuick("title")

  return (
    <>
      <DropdownMenu open={open} onOpenChange={setOpen}>
        <DropdownMenuTrigger asChild>
          <button
            type="button"
            aria-label={label}
            aria-describedby={descriptionId}
            title={label}
            data-quick-actions-status=""
            className="flex h-6 min-w-0 items-center rounded-full text-muted-foreground transition-colors outline-none hover:bg-foreground/10 hover:text-foreground focus-visible:ring-[3px] focus-visible:ring-ring/50 aria-expanded:bg-foreground/10 aria-expanded:text-foreground"
            data-compact={compact ? "true" : "false"}
          >
            <span
              data-quick-actions-box=""
              className="relative flex size-6 shrink-0 items-center justify-center"
            >
              <Menu className="size-3.5" />
            </span>
          </button>
        </DropdownMenuTrigger>
        <DropdownMenuContent
          side="top"
          align="start"
          className={`w-76 max-w-[calc(100vw-1rem)] ${MENU_FADES_UNDER_SUBMENU}`}
        >
          <QuickActionsItems actions={quick} />
        </DropdownMenuContent>
      </DropdownMenu>
      <span id={descriptionId} hidden>
        {label}
      </span>
      <QuickActionsDialogs actions={quick} />
    </>
  )
}
