"use client"

import { useCallback, useEffect, useMemo, useState } from "react"
import {
  AlertOctagon,
  TerminalSquare,
  Bot,
  CheckCircle2,
  FolderGit2,
  Home,
  LayoutGrid,
  Loader2,
  PanelBottom,
  PanelRight,
  Pin,
  RefreshCw,
  Sliders,
  Sparkles,
  X,
} from "lucide-react"
import { useTranslations } from "next-intl"
import { toast } from "sonner"

import { AgentModelCenter } from "@/components/personal-agent/agent-model-center"
import { useShortcutSettings } from "@/hooks/use-shortcut-settings"
import { matchShortcutEvent } from "@/lib/keyboard-shortcuts"
import { isLocalDesktop } from "@/lib/platform"
import { useTaskTarget, GhosttyButton } from "./workbench-terminal"
import { useSessionLinkOpener } from "@/components/personal-agent/session-link"
import { useOpenInWorkbench } from "@/components/personal-agent/shared"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import type { WorkbenchChromeActionsProps } from "@/components/workbench/workbench-content"
import { devWorkbenchHome, devWorkbenchProject } from "@/lib/api"
import { toErrorMessage } from "@/lib/app-error"
import type {
  ProjectWorkbenchView,
  WorkbenchHomeView,
  WorkbenchMemberRunStatus,
  WorkbenchMemberStatus,
} from "@/lib/types"
import {
  selectSpaceState,
  useDevWorkbenchStore,
  type BottomPaneTab,
  type DevWorkbenchTaskBinding,
  type RightPaneTab,
} from "@/stores/dev-workbench-store"
import { cn } from "@/lib/utils"

import { BottomSplitPane, RightAuxiliaryPane } from "./auxiliary-panes"
import { HandoffEditor } from "./handoff-editor"
import { MemberSessionView } from "./member-session-view"
import { ProjectLeadOverview } from "./project-lead-overview"

const MEMBER_GROUPS: readonly WorkbenchMemberRunStatus[] = [
  "pending",
  "running",
  "delivered",
  "idle",
]

export function DevWorkbenchPageTitle() {
  const t = useTranslations("DevWorkbench")
  return (
    <div className="flex min-w-0 items-center gap-2">
      <LayoutGrid className="h-4 w-4 shrink-0 text-primary" />
      <span className="truncate text-sm font-semibold text-foreground">
        {t("title")}
      </span>
    </div>
  )
}

export function DevWorkbenchChromeActions({
  buttonClassName,
  iconClassName,
}: WorkbenchChromeActionsProps) {
  const t = useTranslations("DevWorkbench")
  const activeSpace = useDevWorkbenchStore((s) => s.activeSpace)
  const spaceState = useDevWorkbenchStore((s) =>
    selectSpaceState(s, s.activeSpace)
  )
  const toggleRightPane = useDevWorkbenchStore((s) => s.toggleRightPane)
  const toggleBottomPane = useDevWorkbenchStore((s) => s.toggleBottomPane)

  return (
    <div className="flex items-center gap-0.5">
      <Button
        type="button"
        variant="ghost"
        size="icon"
        className={cn(
          buttonClassName,
          spaceState.rightPaneOpen && "bg-primary/10 text-primary"
        )}
        onClick={() => toggleRightPane(activeSpace)}
        title={t("toolbar.toggleRightPane")}
        aria-label={t("toolbar.toggleRightPane")}
      >
        <PanelRight className={iconClassName} />
      </Button>
      <Button
        type="button"
        variant="ghost"
        size="icon"
        className={cn(
          buttonClassName,
          spaceState.bottomPaneOpen && "bg-primary/10 text-primary"
        )}
        onClick={() => toggleBottomPane(activeSpace)}
        title={t("toolbar.toggleBottomPane")}
        aria-label={t("toolbar.toggleBottomPane")}
      >
        <PanelBottom className={iconClassName} />
      </Button>
    </div>
  )
}

export function DevWorkbenchPage() {
  const t = useTranslations("DevWorkbench")
  const openInWorkbench = useOpenInWorkbench()
  const openSession = useSessionLinkOpener()

  const activeSpace = useDevWorkbenchStore((s) => s.activeSpace)
  const spaces = useDevWorkbenchStore((s) => s.spaces)
  const hydrate = useDevWorkbenchStore((s) => s.hydrate)
  const selectSpace = useDevWorkbenchStore((s) => s.selectSpace)
  const setActiveTab = useDevWorkbenchStore((s) => s.setActiveTab)
  const openOrFocusTab = useDevWorkbenchStore((s) => s.openOrFocusTab)
  const openPeek = useDevWorkbenchStore((s) => s.openPeek)
  const closePeek = useDevWorkbenchStore((s) => s.closePeek)
  const keepPeekAsTab = useDevWorkbenchStore((s) => s.keepPeekAsTab)
  const closeTab = useDevWorkbenchStore((s) => s.closeTab)
  const setDraft = useDevWorkbenchStore((s) => s.setDraft)
  const setFocusedTaskRef = useDevWorkbenchStore((s) => s.setFocusedTaskRef)
  const toggleRightPane = useDevWorkbenchStore((s) => s.toggleRightPane)
  const setRightPaneTab = useDevWorkbenchStore((s) => s.setRightPaneTab)
  const toggleBottomPane = useDevWorkbenchStore((s) => s.toggleBottomPane)
  const setBottomPaneTab = useDevWorkbenchStore((s) => s.setBottomPaneTab)
  const setSplitRatio = useDevWorkbenchStore((s) => s.setSplitRatio)

  const currentSpace = useMemo(
    () => selectSpaceState({ spaces }, activeSpace),
    [spaces, activeSpace]
  )

  const [homeData, setHomeData] = useState<WorkbenchHomeView | null>(null)
  const [projectViews, setProjectViews] = useState<
    Record<number, ProjectWorkbenchView>
  >({})
  const [loadingHome, setLoadingHome] = useState(true)
  const [loadingProject, setLoadingProject] = useState(false)
  const [refreshing, setRefreshing] = useState(false)

  useEffect(() => {
    hydrate()
  }, [hydrate])

  const loadHome = useCallback(async (silent = false) => {
    if (silent) {
      setRefreshing(true)
    } else {
      setLoadingHome(true)
    }
    try {
      const data = await devWorkbenchHome()
      setHomeData(data)
    } catch (e) {
      toast.error(toErrorMessage(e))
    } finally {
      setLoadingHome(false)
      setRefreshing(false)
    }
  }, [])

  const loadProject = useCallback(async (folderId: number, silent = false) => {
    if (silent) {
      setRefreshing(true)
    } else {
      setLoadingProject(true)
    }
    try {
      const view = await devWorkbenchProject(folderId)
      setProjectViews((prev) => ({ ...prev, [folderId]: view }))
    } catch (e) {
      toast.error(toErrorMessage(e))
    } finally {
      setLoadingProject(false)
      setRefreshing(false)
    }
  }, [])

  useEffect(() => {
    let active = true
    devWorkbenchHome()
      .then((data) => {
        if (active) setHomeData(data)
      })
      .catch((e) => {
        if (active) toast.error(toErrorMessage(e))
      })
      .finally(() => {
        if (active) setLoadingHome(false)
      })
    return () => {
      active = false
    }
  }, [])

  useEffect(() => {
    if (typeof activeSpace !== "number") return
    let active = true
    devWorkbenchProject(activeSpace)
      .then((view) => {
        if (active) {
          setProjectViews((prev) => ({ ...prev, [activeSpace]: view }))
        }
      })
      .catch((e) => {
        if (active) toast.error(toErrorMessage(e))
      })
      .finally(() => {
        if (active) setLoadingProject(false)
      })
    return () => {
      active = false
    }
  }, [activeSpace])

  // Esc keyboard shortcut closes Peek and restores exact prior pinned Lead tab.
  useEffect(() => {
    if (!currentSpace.peek) return
    const handleKeyDown = (event: KeyboardEvent) => {
      if (
        event.target instanceof Element &&
        event.target.closest("[data-task-pty]")
      )
        return
      if (event.key === "Escape" && !event.isComposing) {
        event.preventDefault()
        closePeek(activeSpace)
      }
    }
    window.addEventListener("keydown", handleKeyDown)
    return () => window.removeEventListener("keydown", handleKeyDown)
  }, [activeSpace, closePeek, currentSpace.peek])

  const activeProjectView: ProjectWorkbenchView | null =
    typeof activeSpace === "number" ? (projectViews[activeSpace] ?? null) : null

  const handleRefresh = useCallback(async () => {
    await loadHome(true)
    if (typeof activeSpace === "number") {
      await loadProject(activeSpace, true)
    }
  }, [activeSpace, loadHome, loadProject])

  const handleOpenMemberPeek = useCallback(
    (member: WorkbenchMemberStatus) => {
      if (typeof activeSpace !== "number") return
      openPeek(activeSpace, {
        id: `member:${member.member_id}`,
        kind: "member_session",
        title: member.display_name,
        memberId: member.member_id,
        dispatchId: member.active_dispatch_id,
        workTaskId: member.active_work_task_id,
        conversationId: member.active_conversation_id,
        worktreeFolderId: member.active_worktree_folder_id,
      })
    },
    [activeSpace, openPeek]
  )

  const handleOpenRightPane = useCallback(
    (tab: RightPaneTab, binding: DevWorkbenchTaskBinding) => {
      setFocusedTaskRef(activeSpace, binding)
      setRightPaneTab(activeSpace, tab)
    },
    [activeSpace, setFocusedTaskRef, setRightPaneTab]
  )

  const handleOpenBottomPane = useCallback(
    (tab: BottomPaneTab, binding: DevWorkbenchTaskBinding) => {
      setFocusedTaskRef(activeSpace, binding)
      setBottomPaneTab(activeSpace, tab)
    },
    [activeSpace, setBottomPaneTab, setFocusedTaskRef]
  )

  const handleJumpToTask = useCallback(
    (workTaskId: number, folderId: number) => {
      openInWorkbench({
        dispatchId: null,
        mode: "task",
        folderId,
        workTaskId,
        conversationId: null,
        agentType: null,
        title: null,
        assistantName: null,
        prompt: null,
        connectionId: null,
        state: null,
      })
    },
    [openInWorkbench]
  )

  const handleJumpToConversation = useCallback(
    (conversationId: number) => {
      openSession(conversationId)
    },
    [openSession]
  )

  const activeSurface = useMemo(() => {
    if (currentSpace.peek) {
      return { item: currentSpace.peek, isPeek: true }
    }
    const found =
      currentSpace.tabs.find((tab) => tab.id === currentSpace.activeTabId) ??
      currentSpace.tabs[0]
    return { item: found, isPeek: false }
  }, [currentSpace.activeTabId, currentSpace.peek, currentSpace.tabs])

  const activeTaskBinding: DevWorkbenchTaskBinding | null = useMemo(() => {
    const item = activeSurface.item
    // A pinned member follows the latest project snapshot, not the task it had when pinned.
    if (item?.kind === "member_session") {
      const member = activeProjectView?.members.find(
        (m) => m.member_id === item.memberId
      )
      if (!member) return null
      return {
        workTaskId: member.active_work_task_id,
        worktreeFolderId: member.active_worktree_folder_id,
        dispatchId: member.active_dispatch_id,
        conversationId: member.active_conversation_id,
        title: member.display_name,
      }
    }
    if (currentSpace.focusedTaskRef) return currentSpace.focusedTaskRef
    if (
      item &&
      (item.workTaskId != null ||
        item.worktreeFolderId != null ||
        item.dispatchId != null)
    ) {
      return {
        workTaskId: item.workTaskId ?? null,
        worktreeFolderId: item.worktreeFolderId ?? null,
        dispatchId: item.dispatchId ?? null,
        conversationId: item.conversationId ?? null,
        title: item.title,
      }
    }
    return null
  }, [activeSurface.item, activeProjectView, currentSpace.focusedTaskRef])

  const groupedMembers = useMemo(() => {
    const groups: Record<WorkbenchMemberRunStatus, WorkbenchMemberStatus[]> = {
      pending: [],
      running: [],
      delivered: [],
      idle: [],
    }
    if (!activeProjectView) return groups
    for (const m of activeProjectView.members) {
      groups[m.status].push(m)
    }
    return groups
  }, [activeProjectView])

  const projects = homeData?.projects ?? []
  const { shortcuts } = useShortcutSettings()
  const [expanded, setExpanded] = useState(false)
  const local = isLocalDesktop()
  const resolved = useTaskTarget(
    typeof activeSpace === "number" ? activeSpace : null,
    activeTaskBinding
  )
  const target = resolved?.target ?? null
  const terminalVisible =
    currentSpace.bottomPaneOpen && currentSpace.bottomPaneTab === "terminal"
  const focused = expanded && terminalVisible && typeof activeSpace === "number"
  useEffect(() => {
    if (!local || activeSpace === "home") return
    const keydown = (event: KeyboardEvent) => {
      if (
        event.isComposing ||
        event.defaultPrevented ||
        document.querySelector('[role="dialog"][data-state="open"]')
      )
        return
      const inTerminal =
        event.target instanceof Element &&
        event.target.closest("[data-task-pty]")
      if (inTerminal && event.ctrlKey && !event.metaKey) return
      if (matchShortcutEvent(event, shortcuts.toggle_terminal)) {
        if (terminalVisible) toggleBottomPane(activeSpace, false)
        else setBottomPaneTab(activeSpace, "terminal")
      } else if (matchShortcutEvent(event, shortcuts.toggle_aux_panel)) {
        if (currentSpace.rightPaneOpen && currentSpace.rightPaneTab === "diff")
          toggleRightPane(activeSpace, false)
        else setRightPaneTab(activeSpace, "diff")
      } else if (
        inTerminal &&
        matchShortcutEvent(event, shortcuts.close_current_terminal_tab)
      ) {
        toggleBottomPane(activeSpace, false)
      } else return
      event.preventDefault()
      event.stopImmediatePropagation()
    }
    window.addEventListener("keydown", keydown, true)
    return () => window.removeEventListener("keydown", keydown, true)
  }, [
    activeSpace,
    currentSpace.rightPaneOpen,
    currentSpace.rightPaneTab,
    local,
    setBottomPaneTab,
    setRightPaneTab,
    shortcuts,
    terminalVisible,
    toggleBottomPane,
    toggleRightPane,
  ])

  return (
    <div
      data-dw-root="true"
      className="flex h-full min-h-0 w-full overflow-hidden bg-background text-foreground"
    >
      {/* Left Navigation: Space Switcher + Active Project Agent Sidebar */}
      <aside className="flex h-full w-52 shrink-0 flex-col border-r border-border bg-muted/20">
        {/* Global Home PA pinned at top */}
        <div className="border-b border-border p-2 space-y-1">
          <button
            type="button"
            data-dw-space="home"
            onClick={() => selectSpace("home")}
            className={cn(
              "flex w-full items-center justify-between gap-2 rounded-md px-2.5 py-2 text-left text-xs font-medium transition-colors",
              activeSpace === "home"
                ? "bg-primary/10 text-primary"
                : "text-foreground hover:bg-accent"
            )}
          >
            <span className="flex items-center gap-2 truncate">
              <Home className="h-3.5 w-3.5 shrink-0" />
              <span className="truncate">{t("nav.homeGlobalPa")}</span>
            </span>
            {homeData && homeData.pending_decisions.length > 0 && (
              <Badge variant="secondary" className="h-4 px-1.5 text-[10px]">
                {homeData.pending_decisions.length}
              </Badge>
            )}
          </button>
        </div>

        {/* Project Switcher (strictly keyed by numeric folder_id) */}
        <div className="flex-1 overflow-y-auto p-1.5 space-y-2">
          <div className="space-y-1">
            <div className="px-2 text-[10px] font-semibold uppercase tracking-wider text-muted-foreground">
              {t("nav.projects")} ({projects.length})
            </div>
            {loadingHome && projects.length === 0 ? (
              <div className="flex items-center gap-1.5 px-2 py-2 text-xs text-muted-foreground">
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
                <span>{t("loading")}</span>
              </div>
            ) : projects.length === 0 ? (
              <p className="px-2 py-1 text-xs text-muted-foreground">
                {t("nav.noOpenProjects")}
              </p>
            ) : (
              projects.map((p) => {
                const isSelected = activeSpace === p.folder_id
                return (
                  <button
                    key={p.folder_id}
                    type="button"
                    data-dw-space={String(p.folder_id)}
                    onClick={() => selectSpace(p.folder_id)}
                    className={cn(
                      "w-full rounded-md px-2.5 py-2 text-left transition-colors",
                      isSelected
                        ? "bg-primary/10 text-primary"
                        : "text-foreground hover:bg-accent/70"
                    )}
                  >
                    <div className="flex items-center justify-between gap-1">
                      <span className="flex min-w-0 items-center gap-1.5 truncate text-xs font-medium">
                        <FolderGit2 className="h-3.5 w-3.5 shrink-0 text-muted-foreground" />
                        <span className="truncate">{p.name}</span>
                      </span>
                      <div className="flex shrink-0 items-center gap-1">
                        {p.blocker_count > 0 && (
                          <span
                            title={t("sections.blockers")}
                            className="inline-flex h-4 min-w-4 items-center justify-center rounded-full bg-destructive/15 px-1 font-mono text-[10px] text-destructive"
                          >
                            {p.blocker_count}
                          </span>
                        )}
                        {p.pending_decision_count > 0 && (
                          <span
                            title={t("sections.pendingDecisions")}
                            className="inline-flex h-4 min-w-4 items-center justify-center rounded-full bg-primary/15 px-1 font-mono text-[10px] text-primary"
                          >
                            {p.pending_decision_count}
                          </span>
                        )}
                        {p.running_count > 0 && (
                          <span
                            title={t("memberStatus.running")}
                            className="inline-flex h-4 min-w-4 items-center justify-center rounded-full bg-secondary px-1 font-mono text-[10px] text-secondary-foreground"
                          >
                            {p.running_count}
                          </span>
                        )}
                      </div>
                    </div>
                    <div
                      title={p.path}
                      className="mt-0.5 truncate font-mono text-[10px] text-muted-foreground"
                    >
                      {p.path}
                    </div>
                  </button>
                )
              })
            )}
          </div>

          {/* Active Project Sidebar: Project Lead + Grouped Members */}
          {typeof activeSpace === "number" && (
            <div className="space-y-2 border-t border-border pt-3">
              <div className="px-2 text-[10px] font-semibold uppercase tracking-wider text-muted-foreground">
                {t("nav.projectWorkspace")}
              </div>

              <button
                type="button"
                data-dw-nav-lead={activeSpace}
                onClick={() => setActiveTab(activeSpace, "overview")}
                className={cn(
                  "flex w-full items-center gap-2 rounded-md px-2.5 py-1.5 text-left text-xs font-medium transition-colors",
                  !currentSpace.peek && currentSpace.activeTabId === "overview"
                    ? "bg-primary/10 text-primary"
                    : "text-foreground hover:bg-accent"
                )}
              >
                <Bot className="h-3.5 w-3.5 shrink-0" />
                <span className="truncate">{t("nav.projectLead")}</span>
              </button>

              <button
                type="button"
                data-dw-nav-models={activeSpace}
                onClick={() =>
                  openOrFocusTab(activeSpace, {
                    id: "models",
                    kind: "models",
                    title: t("tabs.models"),
                  })
                }
                className={cn(
                  "flex w-full items-center gap-2 rounded-md px-2.5 py-1.5 text-left text-xs font-medium transition-colors",
                  !currentSpace.peek && currentSpace.activeTabId === "models"
                    ? "bg-primary/10 text-primary"
                    : "text-foreground hover:bg-accent"
                )}
              >
                <Sliders className="h-3.5 w-3.5 shrink-0" />
                <span className="truncate">{t("tabs.models")}</span>
              </button>

              {MEMBER_GROUPS.map((status) => {
                const list = groupedMembers[status]
                if (list.length === 0) return null
                return (
                  <div key={status} className="space-y-1 pt-1">
                    <div className="px-2 text-[10px] font-medium uppercase tracking-wider text-muted-foreground">
                      {t(`memberStatus.${status}`)} ({list.length})
                    </div>
                    {list.map((m) => {
                      const isPeeked =
                        currentSpace.peek?.memberId === m.member_id
                      const isPinnedActive =
                        !currentSpace.peek &&
                        currentSpace.activeTabId === `member:${m.member_id}`
                      return (
                        <button
                          key={m.member_id}
                          type="button"
                          data-dw-member-item={m.member_id}
                          onClick={() => handleOpenMemberPeek(m)}
                          className={cn(
                            "flex w-full items-center justify-between gap-1.5 rounded-md px-2.5 py-1.5 text-left text-xs transition-colors",
                            isPeeked || isPinnedActive
                              ? "bg-primary/10 text-primary"
                              : "text-foreground hover:bg-accent/70"
                          )}
                        >
                          <span className="flex min-w-0 items-center gap-1.5 truncate">
                            {m.has_unread && (
                              <span
                                aria-label={t("member.unread")}
                                className="h-1.5 w-1.5 shrink-0 rounded-full bg-primary"
                              />
                            )}
                            <span className="truncate">{m.display_name}</span>
                          </span>
                          <span className="flex shrink-0 items-center gap-1">
                            {!m.configured && (
                              <Badge
                                variant="outline"
                                className="h-4 px-1 text-[9px] text-muted-foreground"
                              >
                                {t("member.unconfigured")}
                              </Badge>
                            )}
                            {m.acceptance_passed && (
                              <CheckCircle2
                                aria-label={t("member.accepted")}
                                className="h-3 w-3 text-primary"
                              />
                            )}
                            {m.run_finished && !m.acceptance_passed && (
                              <Badge
                                variant="secondary"
                                className="h-4 px-1 text-[9px]"
                              >
                                {t("member.finished")}
                              </Badge>
                            )}
                          </span>
                        </button>
                      )
                    })}
                  </div>
                )
              })}
            </div>
          )}
        </div>
      </aside>

      {/* Main Column: Tab Strip + Center Content + Bottom Split Pane */}
      <div className="flex min-w-0 flex-1 flex-col overflow-hidden">
        {/* Top Tab + Peek + Keep Bar */}
        <header className="flex h-9 shrink-0 items-center justify-between gap-1 border-b border-border px-1.5">
          <div className="flex min-w-0 flex-1 items-center gap-1 overflow-x-auto">
            {currentSpace.tabs.map((tab) => {
              const isActive =
                !currentSpace.peek && currentSpace.activeTabId === tab.id
              return (
                <div
                  key={tab.id}
                  data-dw-tab={tab.id}
                  data-dw-tab-active={isActive ? "true" : "false"}
                  className={cn(
                    "flex h-7 shrink-0 items-center gap-1 rounded border-b px-2 text-xs transition-colors",
                    isActive
                      ? "border-primary/40 bg-primary/10 text-primary font-medium"
                      : "border-transparent bg-transparent text-muted-foreground hover:bg-accent hover:text-foreground"
                  )}
                >
                  <button
                    type="button"
                    onClick={() => setActiveTab(activeSpace, tab.id)}
                    className="truncate max-w-36"
                  >
                    {tab.kind === "overview"
                      ? activeSpace === "home"
                        ? t("nav.homeGlobalPa")
                        : t("nav.projectLead")
                      : tab.title}
                  </button>
                  {tab.id !== "overview" && (
                    <button
                      type="button"
                      data-dw-close-tab={tab.id}
                      aria-label={t("tabs.closeTab")}
                      onClick={(e) => {
                        e.stopPropagation()
                        closeTab(activeSpace, tab.id)
                      }}
                      className="rounded p-0.5 hover:bg-accent"
                    >
                      <X className="h-3 w-3" />
                    </button>
                  )}
                </div>
              )
            })}

            {/* Peek pill with Keep + Close (Esc) */}
            {currentSpace.peek && (
              <div
                data-dw-peek-pill={currentSpace.peek.id}
                className="flex h-7 shrink-0 items-center gap-1.5 rounded-md border border-dashed border-primary/60 bg-primary/5 px-2 text-xs text-primary"
              >
                <span className="text-[10px] uppercase tracking-wider opacity-75">
                  {t("tabs.peek")}
                </span>
                <span className="max-w-36 truncate font-medium">
                  {currentSpace.peek.title}
                </span>
                <Button
                  type="button"
                  size="sm"
                  variant="secondary"
                  data-dw-keep-peek="true"
                  onClick={() => keepPeekAsTab(activeSpace)}
                  className="h-5 gap-1 px-1.5 text-[10px]"
                >
                  <Pin className="h-2.5 w-2.5" />
                  {t("tabs.keep")}
                </Button>
                <button
                  type="button"
                  data-dw-close-peek="true"
                  aria-label={t("tabs.closePeek")}
                  onClick={() => closePeek(activeSpace)}
                  className="rounded p-0.5 hover:bg-primary/15"
                >
                  <X className="h-3 w-3" />
                </button>
              </div>
            )}
          </div>

          <div className="flex shrink-0 items-center gap-1">
            {local && activeSpace !== "home" && (
              <div className="flex items-center gap-0.5 rounded bg-muted/60 p-0.5">
                <button
                  type="button"
                  aria-pressed={!focused}
                  className="rounded px-2 py-1 text-xs aria-pressed:bg-background"
                  onClick={() => {
                    setExpanded(false)
                    toggleBottomPane(activeSpace, false)
                  }}
                >
                  {t("pty.session")}
                </button>
                <button
                  type="button"
                  aria-pressed={focused}
                  className="flex items-center gap-1 rounded px-2 py-1 text-xs aria-pressed:bg-background"
                  onClick={() => {
                    setExpanded(true)
                    setBottomPaneTab(activeSpace, "terminal")
                  }}
                >
                  <TerminalSquare className="size-3.5" />
                  {t("bottomPane.terminal")}
                </button>
              </div>
            )}
            {activeSpace === "home" && (
              <>
                <Button
                  type="button"
                  size="sm"
                  variant="ghost"
                  onClick={() =>
                    openOrFocusTab("home", {
                      id: "models",
                      kind: "models",
                      title: t("tabs.models"),
                    })
                  }
                  className="h-7 gap-1 px-2 text-xs text-muted-foreground"
                >
                  <Sparkles className="h-3.5 w-3.5" />
                  {t("tabs.models")}
                </Button>
              </>
            )}
            <Button
              type="button"
              size="icon"
              variant="ghost"
              data-dw-toggle-right-pane="true"
              className={cn(
                "h-7 w-7 text-muted-foreground",
                currentSpace.rightPaneOpen && "bg-primary/10 text-primary"
              )}
              onClick={() => toggleRightPane(activeSpace)}
              title={t("toolbar.toggleRightPane")}
              aria-label={t("toolbar.toggleRightPane")}
            >
              <PanelRight className="h-3.5 w-3.5" />
            </Button>
            <Button
              type="button"
              size="icon"
              variant="ghost"
              data-dw-toggle-bottom-pane="true"
              className={cn(
                "h-7 w-7 text-muted-foreground",
                currentSpace.bottomPaneOpen && "bg-primary/10 text-primary"
              )}
              onClick={() => toggleBottomPane(activeSpace)}
              title={t("toolbar.toggleBottomPane")}
              aria-label={t("toolbar.toggleBottomPane")}
            >
              <PanelBottom className="h-3.5 w-3.5" />
            </Button>
            <Button
              type="button"
              size="icon"
              variant="ghost"
              disabled={refreshing}
              className="h-7 w-7 text-muted-foreground"
              onClick={handleRefresh}
              title={t("toolbar.refresh")}
              aria-label={t("toolbar.refresh")}
            >
              <RefreshCw
                className={cn("h-3.5 w-3.5", refreshing && "animate-spin")}
              />
            </Button>
          </div>
        </header>

        {/* Middle Row: Central Scrollable Body + Right Auxiliary Panel */}
        <div className="flex min-h-0 flex-1 overflow-hidden">
          <div className="flex min-w-0 flex-1 flex-col overflow-hidden">
            <main hidden={focused} className="min-h-0 flex-1 overflow-y-auto">
              {/* Embedded AgentModelCenter tab */}
              {activeSurface.item?.kind === "models" ? (
                <div className="p-4">
                  <AgentModelCenter
                    folderIdFilter={
                      typeof activeSpace === "number" ? activeSpace : null
                    }
                    embedded
                  />
                </div>
              ) : activeSpace === "home" ? (
                /* Home Global PA View */
                <div data-dw-home-view="true" className="space-y-5 p-4">
                  <div className="space-y-1">
                    <h2 className="text-base font-semibold text-foreground">
                      {t("home.heading")}
                    </h2>
                    <p className="text-xs text-muted-foreground">
                      {t("home.subtitle")}
                    </p>
                  </div>

                  {/* Project progress cards */}
                  <section className="space-y-2">
                    <h3 className="text-xs font-semibold uppercase tracking-wide text-muted-foreground">
                      {t("home.projectProgress")} ({projects.length})
                    </h3>
                    {projects.length === 0 ? (
                      <div className="rounded-lg border border-dashed border-border p-4 text-xs text-muted-foreground">
                        {t("nav.noOpenProjects")}
                      </div>
                    ) : (
                      <div className="grid gap-3 md:grid-cols-2">
                        {projects.map((p) => (
                          <button
                            key={p.folder_id}
                            type="button"
                            onClick={() => selectSpace(p.folder_id)}
                            className="rounded-lg border border-border bg-card p-3 text-left transition-colors hover:border-primary/40 hover:bg-accent/40"
                          >
                            <div className="flex items-center justify-between gap-2">
                              <span className="truncate text-sm font-semibold text-foreground">
                                {p.name}
                              </span>
                              <Badge
                                variant={p.team_enabled ? "default" : "outline"}
                                className="text-[10px]"
                              >
                                {p.team_enabled
                                  ? t("team.enabledBadge")
                                  : t("team.optInBadge")}
                              </Badge>
                            </div>
                            <p className="mt-0.5 truncate font-mono text-[11px] text-muted-foreground">
                              {p.path}
                            </p>
                            <div className="mt-2 flex flex-wrap items-center gap-2 text-[11px] text-muted-foreground">
                              <span>
                                {t("home.counts.running", {
                                  count: p.running_count,
                                })}
                              </span>
                              <span>·</span>
                              <span>
                                {t("home.counts.decisions", {
                                  count: p.pending_decision_count,
                                })}
                              </span>
                              <span>·</span>
                              <span
                                className={cn(
                                  p.blocker_count > 0 &&
                                    "font-medium text-destructive"
                                )}
                              >
                                {t("home.counts.blockers", {
                                  count: p.blocker_count,
                                })}
                              </span>
                              <span>·</span>
                              <span>
                                {t("home.counts.delivered", {
                                  count: p.delivered_count,
                                })}
                              </span>
                            </div>
                          </button>
                        ))}
                      </div>
                    )}
                  </section>

                  {/* Handoff Card Editor & Active Handoffs */}
                  <HandoffEditor
                    projects={projects}
                    handoffs={homeData?.active_handoffs ?? []}
                    draft={currentSpace.draft}
                    onDraftChange={(val) => setDraft("home", val)}
                    onChanged={handleRefresh}
                    onOpenProject={(folderId) => selectSpace(folderId)}
                  />

                  {/* Global Pending Decisions */}
                  <section className="space-y-2">
                    <h3 className="flex items-center gap-1.5 text-xs font-semibold uppercase tracking-wide text-muted-foreground">
                      <AlertOctagon className="h-3.5 w-3.5 text-primary" />
                      {t("home.globalPendingDecisions")} (
                      {homeData?.pending_decisions.length ?? 0})
                    </h3>
                    {!homeData || homeData.pending_decisions.length === 0 ? (
                      <p className="rounded-lg border border-dashed border-border p-3 text-xs text-muted-foreground">
                        {t("sections.noPendingDecisions")}
                      </p>
                    ) : (
                      <div className="space-y-1.5">
                        {homeData.pending_decisions.map((d) => (
                          <button
                            key={d.id}
                            type="button"
                            onClick={() => selectSpace(d.folder_id)}
                            className="flex w-full items-center justify-between gap-2 rounded-lg border border-border bg-card p-2.5 text-left text-xs hover:bg-accent/50"
                          >
                            <span className="flex min-w-0 items-center gap-2">
                              <Badge
                                variant="secondary"
                                className="text-[10px]"
                              >
                                {d.kind}
                              </Badge>
                              <span className="truncate font-medium text-foreground">
                                {d.title}
                              </span>
                            </span>
                            <span className="shrink-0 font-mono text-[10px] text-muted-foreground">
                              #{d.folder_id}
                            </span>
                          </button>
                        ))}
                      </div>
                    )}
                  </section>
                </div>
              ) : activeSurface.item?.kind === "member_session" &&
                activeProjectView ? (
                /* Member Peek or Pinned Tab View */
                (() => {
                  const member = activeProjectView.members.find(
                    (m) => m.member_id === activeSurface.item?.memberId
                  )
                  if (!member) {
                    return (
                      <div className="p-4 text-xs text-muted-foreground">
                        {t("member.notFound")}
                      </div>
                    )
                  }
                  return (
                    <MemberSessionView
                      worktreeAction={<GhosttyButton target={target} />}
                      folderId={activeSpace}
                      member={member}
                      plans={activeProjectView.plans}
                      isPeek={activeSurface.isPeek}
                      onKeepAsTab={
                        activeSurface.isPeek
                          ? () => keepPeekAsTab(activeSpace)
                          : undefined
                      }
                      onCloseLayout={() => {
                        if (activeSurface.isPeek) {
                          closePeek(activeSpace)
                        } else if (activeSurface.item) {
                          closeTab(activeSpace, activeSurface.item.id)
                        }
                      }}
                      onOpenRightPane={handleOpenRightPane}
                      onOpenBottomPane={handleOpenBottomPane}
                      onJumpToTask={handleJumpToTask}
                      onJumpToConversation={handleJumpToConversation}
                      onRefresh={handleRefresh}
                    />
                  )
                })()
              ) : loadingProject && !activeProjectView ? (
                <div className="flex items-center gap-2 p-6 text-xs text-muted-foreground">
                  <Loader2 className="h-4 w-4 animate-spin" />
                  <span>{t("loading")}</span>
                </div>
              ) : activeProjectView ? (
                /* Project Lead Overview */
                <ProjectLeadOverview
                  view={activeProjectView}
                  draft={currentSpace.draft}
                  onDraftChange={(val) => setDraft(activeSpace, val)}
                  onOpenMemberPeek={handleOpenMemberPeek}
                  onOpenRightPane={handleOpenRightPane}
                  onOpenModelsTab={() =>
                    openOrFocusTab(activeSpace, {
                      id: "models",
                      kind: "models",
                      title: t("tabs.models"),
                    })
                  }
                  onJumpToTask={handleJumpToTask}
                  onJumpToConversation={handleJumpToConversation}
                  onRefresh={handleRefresh}
                />
              ) : (
                <div className="p-6 text-xs text-muted-foreground">
                  {t("project.notLoaded")}
                </div>
              )}
            </main>

            {/* Bottom Split Pane */}
            <BottomSplitPane
              target={target}
              targetError={resolved?.error}
              expanded={focused}
              onExpand={() => setExpanded(!focused)}
              open={currentSpace.bottomPaneOpen}
              activeTab={currentSpace.bottomPaneTab}
              splitRatio={currentSpace.splitRatio}
              onTabChange={(tab) => {
                if (tab !== "terminal") setExpanded(false)
                setBottomPaneTab(activeSpace, tab)
              }}
              onSplitRatioChange={(ratio) => setSplitRatio(activeSpace, ratio)}
              onClose={() => {
                setExpanded(false)
                toggleBottomPane(activeSpace, false)
              }}
              binding={activeTaskBinding}
            />
          </div>

          {/* Right Auxiliary Pane */}
          <RightAuxiliaryPane
            key={`${activeSpace}:${activeSurface.item?.id}:${activeProjectView?.last_synced_at}`}
            open={currentSpace.rightPaneOpen}
            activeTab={currentSpace.rightPaneTab}
            onTabChange={(tab) => setRightPaneTab(activeSpace, tab)}
            onClose={() => toggleRightPane(activeSpace, false)}
            binding={activeTaskBinding}
            deliveries={activeProjectView?.deliveries ?? []}
          />
        </div>
      </div>
    </div>
  )
}
