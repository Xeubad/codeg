"use client"

import { create } from "zustand"

/**
 * Herdr-style Dev Workbench local layout state store.
 *
 * Hard invariants:
 * - Strictly keyed by `"home"` or numeric `folderId` (`"folder:<id>"`) — NEVER by folder name.
 * - Strict layout-vs-control separation: switching spaces, opening/closing Peek,
 *   pinning (Keep) or closing a Tab ONLY updates local UI layout state. It NEVER
 *   cancels tasks, NEVER dispatches work, and NEVER drops drafts of any project.
 */

export type DevWorkbenchSpace = "home" | number

export type DevWorkbenchTabKind =
  | "overview"
  | "member_session"
  | "handoff"
  | "models"
  | "experience"

export type RightPaneTab = "files" | "diff" | "evidence"
export type BottomPaneTab = "terminal" | "output" | "logs"

export interface DevWorkbenchTaskBinding {
  folderId?: number
  runSeq?: number
  terminalId?: string
  generation?: string
  worktreePath?: string
  workTaskId: number | null
  worktreeFolderId: number | null
  dispatchId: number | null
  conversationId: number | null
  title?: string
}

export interface DevWorkbenchTab {
  id: string
  kind: DevWorkbenchTabKind
  title: string
  memberId?: number
  dispatchId?: number | null
  workTaskId?: number | null
  conversationId?: number | null
  worktreeFolderId?: number | null
}

export interface DevWorkbenchPeek extends DevWorkbenchTab {
  returnTabId: string
  returnTaskRef?: DevWorkbenchTaskBinding | null
}

function tabBinding(tab?: DevWorkbenchTab): DevWorkbenchTaskBinding | null {
  if (
    !tab ||
    (tab.workTaskId == null &&
      tab.worktreeFolderId == null &&
      tab.dispatchId == null &&
      tab.conversationId == null)
  )
    return null
  return {
    workTaskId: tab.workTaskId ?? null,
    worktreeFolderId: tab.worktreeFolderId ?? null,
    dispatchId: tab.dispatchId ?? null,
    conversationId: tab.conversationId ?? null,
    title: tab.title,
  }
}

export interface DevWorkbenchSpaceState {
  tabs: DevWorkbenchTab[]
  activeTabId: string
  peek: DevWorkbenchPeek | null
  draft: string
  rightPaneOpen: boolean
  rightPaneTab: RightPaneTab
  bottomPaneOpen: boolean
  bottomPaneTab: BottomPaneTab
  splitRatio: number
  focusedTaskRef: DevWorkbenchTaskBinding | null
}

export const DEV_WORKBENCH_STORAGE_KEY = "codeg:dev-workbench-layout:v1"

export function toSpaceKey(space: DevWorkbenchSpace): string {
  return space === "home" ? "home" : `folder:${space}`
}

export function createDefaultSpaceState(
  space: DevWorkbenchSpace
): DevWorkbenchSpaceState {
  const overviewTab: DevWorkbenchTab = {
    id: "overview",
    kind: "overview",
    title: space === "home" ? "Global PA" : "Project Lead",
  }
  return {
    tabs: [overviewTab],
    activeTabId: "overview",
    peek: null,
    draft: "",
    rightPaneOpen: false,
    rightPaneTab: "diff",
    bottomPaneOpen: false,
    bottomPaneTab: "output",
    splitRatio: 0.34,
    focusedTaskRef: null,
  }
}

function clampSplitRatio(ratio: number): number {
  if (!Number.isFinite(ratio)) return 0.34
  return Math.min(0.75, Math.max(0.2, ratio))
}

interface PersistedWorkbenchState {
  activeSpace: DevWorkbenchSpace
  spaces: Record<string, DevWorkbenchSpaceState>
}

function loadPersistedState(): PersistedWorkbenchState {
  const fallback: PersistedWorkbenchState = {
    activeSpace: "home",
    spaces: {
      home: createDefaultSpaceState("home"),
    },
  }
  if (typeof window === "undefined") return fallback
  try {
    const raw = window.localStorage.getItem(DEV_WORKBENCH_STORAGE_KEY)
    if (!raw) return fallback
    const parsed = JSON.parse(raw) as Partial<PersistedWorkbenchState> | null
    if (!parsed || typeof parsed !== "object") return fallback

    const activeSpace: DevWorkbenchSpace =
      parsed.activeSpace === "home" ||
      (typeof parsed.activeSpace === "number" &&
        Number.isInteger(parsed.activeSpace) &&
        parsed.activeSpace > 0)
        ? parsed.activeSpace
        : "home"

    const spaces: Record<string, DevWorkbenchSpaceState> = {
      home: createDefaultSpaceState("home"),
    }
    if (parsed.spaces && typeof parsed.spaces === "object") {
      for (const [key, val] of Object.entries(parsed.spaces)) {
        if (key !== "home" && !/^folder:\d+$/.test(key)) continue
        if (!val || typeof val !== "object") continue
        const spaceForDefault: DevWorkbenchSpace =
          key === "home" ? "home" : Number.parseInt(key.slice(7), 10)
        const base = createDefaultSpaceState(spaceForDefault)
        const tabs =
          Array.isArray(val.tabs) && val.tabs.length > 0
            ? val.tabs.filter(
                (t): t is DevWorkbenchTab =>
                  Boolean(t) &&
                  typeof t.id === "string" &&
                  typeof t.kind === "string" &&
                  t.kind !== "experience" &&
                  typeof t.title === "string"
              )
            : base.tabs
        const ensureTabs = tabs.some((t) => t.id === "overview")
          ? tabs
          : [base.tabs[0], ...tabs]
        const activeTabId =
          typeof val.activeTabId === "string" &&
          ensureTabs.some((t) => t.id === val.activeTabId)
            ? val.activeTabId
            : "overview"
        spaces[key] = {
          tabs: ensureTabs,
          activeTabId,
          peek:
            val.peek &&
            typeof val.peek === "object" &&
            val.peek.kind !== "experience" &&
            typeof val.peek.id === "string" &&
            typeof val.peek.returnTabId === "string"
              ? val.peek
              : null,
          draft: typeof val.draft === "string" ? val.draft : "",
          rightPaneOpen: Boolean(val.rightPaneOpen),
          rightPaneTab:
            val.rightPaneTab === "files" ||
            val.rightPaneTab === "diff" ||
            val.rightPaneTab === "evidence"
              ? val.rightPaneTab
              : "diff",
          bottomPaneOpen: Boolean(val.bottomPaneOpen),
          bottomPaneTab:
            val.bottomPaneTab === "terminal" ||
            val.bottomPaneTab === "output" ||
            val.bottomPaneTab === "logs"
              ? val.bottomPaneTab
              : "output",
          splitRatio: clampSplitRatio(
            typeof val.splitRatio === "number" ? val.splitRatio : 0.34
          ),
          focusedTaskRef:
            activeTabId === val.activeTabId &&
            val.peek?.kind !== "experience" &&
            val.focusedTaskRef &&
            typeof val.focusedTaskRef === "object"
              ? val.focusedTaskRef
              : null,
        }
      }
    }

    return { activeSpace, spaces }
  } catch {
    return fallback
  }
}

function persistState(state: PersistedWorkbenchState): void {
  if (typeof window === "undefined") return
  try {
    window.localStorage.setItem(
      DEV_WORKBENCH_STORAGE_KEY,
      JSON.stringify({
        activeSpace: state.activeSpace,
        spaces: state.spaces,
      })
    )
  } catch {
    // Storage quota or private browsing; keep in-memory state working.
  }
}

export interface DevWorkbenchStoreState {
  activeSpace: DevWorkbenchSpace
  spaces: Record<string, DevWorkbenchSpaceState>
  hydrated: boolean
  hydrate: () => void
  selectSpace: (space: DevWorkbenchSpace) => void
  setActiveTab: (space: DevWorkbenchSpace, tabId: string) => void
  openOrFocusTab: (space: DevWorkbenchSpace, tab: DevWorkbenchTab) => void
  openPeek: (
    space: DevWorkbenchSpace,
    peek: Omit<DevWorkbenchPeek, "returnTabId">
  ) => void
  closePeek: (space?: DevWorkbenchSpace) => void
  keepPeekAsTab: (space?: DevWorkbenchSpace) => void
  closeTab: (space: DevWorkbenchSpace, tabId: string) => void
  setDraft: (space: DevWorkbenchSpace, draft: string) => void
  setFocusedTaskRef: (
    space: DevWorkbenchSpace,
    ref: DevWorkbenchTaskBinding | null
  ) => void
  toggleRightPane: (space?: DevWorkbenchSpace, open?: boolean) => void
  setRightPaneTab: (space: DevWorkbenchSpace, tab: RightPaneTab) => void
  toggleBottomPane: (space?: DevWorkbenchSpace, open?: boolean) => void
  setBottomPaneTab: (space: DevWorkbenchSpace, tab: BottomPaneTab) => void
  setSplitRatio: (space: DevWorkbenchSpace, ratio: number) => void
  resetStore: () => void
}

function getOrCreateSpace(
  spaces: Record<string, DevWorkbenchSpaceState>,
  space: DevWorkbenchSpace
): DevWorkbenchSpaceState {
  const key = toSpaceKey(space)
  return spaces[key] ?? createDefaultSpaceState(space)
}

export const useDevWorkbenchStore = create<DevWorkbenchStoreState>((set) => ({
  activeSpace: "home",
  spaces: {
    home: createDefaultSpaceState("home"),
  },
  hydrated: false,

  hydrate: () =>
    set((state) => {
      if (state.hydrated) return state
      const loaded = loadPersistedState()
      return {
        ...state,
        activeSpace: loaded.activeSpace,
        spaces: loaded.spaces,
        hydrated: true,
      }
    }),

  selectSpace: (space) =>
    set((state) => {
      const key = toSpaceKey(space)
      const nextSpaces = state.spaces[key]
        ? state.spaces
        : { ...state.spaces, [key]: createDefaultSpaceState(space) }
      const next = { activeSpace: space, spaces: nextSpaces }
      persistState(next)
      return next
    }),

  setActiveTab: (space, tabId) =>
    set((state) => {
      const key = toSpaceKey(space)
      const current = getOrCreateSpace(state.spaces, space)
      if (!current.tabs.some((t) => t.id === tabId)) return state
      const nextSpaces = {
        ...state.spaces,
        [key]: {
          ...current,
          activeTabId: tabId,
          focusedTaskRef: tabBinding(current.tabs.find((t) => t.id === tabId)),
          peek: null,
        },
      }
      persistState({ activeSpace: state.activeSpace, spaces: nextSpaces })
      return { spaces: nextSpaces }
    }),

  openOrFocusTab: (space, tab) =>
    set((state) => {
      const key = toSpaceKey(space)
      const current = getOrCreateSpace(state.spaces, space)
      const exists = current.tabs.some((t) => t.id === tab.id)
      const tabs = exists
        ? current.tabs.map((t) => (t.id === tab.id ? { ...t, ...tab } : t))
        : [...current.tabs, tab]
      const nextSpaces = {
        ...state.spaces,
        [key]: {
          ...current,
          tabs,
          activeTabId: tab.id,
          focusedTaskRef: tabBinding(tabs.find((t) => t.id === tab.id)),
          peek: null,
        },
      }
      persistState({ activeSpace: state.activeSpace, spaces: nextSpaces })
      return { spaces: nextSpaces }
    }),

  openPeek: (space, peek) =>
    set((state) => {
      const key = toSpaceKey(space)
      const current = getOrCreateSpace(state.spaces, space)
      // Preserve the original pinned tab as return target when jumping between Peeks.
      const returnTabId = current.peek?.returnTabId ?? current.activeTabId
      const returnTaskRef = current.peek
        ? current.peek.returnTaskRef
        : current.focusedTaskRef
      const nextSpaces = {
        ...state.spaces,
        [key]: {
          ...current,
          peek: { ...peek, returnTabId, returnTaskRef },
          focusedTaskRef: tabBinding(peek),
        },
      }
      persistState({ activeSpace: state.activeSpace, spaces: nextSpaces })
      return { spaces: nextSpaces }
    }),

  closePeek: (space) =>
    set((state) => {
      const targetSpace = space ?? state.activeSpace
      const key = toSpaceKey(targetSpace)
      const current = getOrCreateSpace(state.spaces, targetSpace)
      if (!current.peek) return state
      const returnTabId = current.tabs.some(
        (t) => t.id === current.peek?.returnTabId
      )
        ? current.peek.returnTabId
        : "overview"
      const nextSpaces = {
        ...state.spaces,
        [key]: {
          ...current,
          peek: null,
          activeTabId: returnTabId,
          focusedTaskRef:
            current.peek.returnTabId === returnTabId &&
            current.peek.returnTaskRef !== undefined
              ? current.peek.returnTaskRef
              : tabBinding(current.tabs.find((tab) => tab.id === returnTabId)),
        },
      }
      persistState({ activeSpace: state.activeSpace, spaces: nextSpaces })
      return { spaces: nextSpaces }
    }),

  keepPeekAsTab: (space) =>
    set((state) => {
      const targetSpace = space ?? state.activeSpace
      const key = toSpaceKey(targetSpace)
      const current = getOrCreateSpace(state.spaces, targetSpace)
      if (!current.peek) return state
      const {
        returnTabId: _ignored,
        returnTaskRef: _returnTaskRef,
        ...tabData
      } = current.peek
      void _ignored
      void _returnTaskRef
      const exists = current.tabs.some((t) => t.id === tabData.id)
      const tabs = exists
        ? current.tabs.map((t) =>
            t.id === tabData.id ? { ...t, ...tabData } : t
          )
        : [...current.tabs, tabData]
      const nextSpaces = {
        ...state.spaces,
        [key]: {
          ...current,
          tabs,
          activeTabId: tabData.id,
          peek: null,
        },
      }
      persistState({ activeSpace: state.activeSpace, spaces: nextSpaces })
      return { spaces: nextSpaces }
    }),

  closeTab: (space, tabId) =>
    set((state) => {
      if (tabId === "overview") return state
      const key = toSpaceKey(space)
      const current = getOrCreateSpace(state.spaces, space)
      const idx = current.tabs.findIndex((t) => t.id === tabId)
      if (idx === -1) return state
      const tabs = current.tabs.filter((t) => t.id !== tabId)
      const nextActive =
        current.activeTabId === tabId
          ? (tabs[Math.max(0, idx - 1)]?.id ?? "overview")
          : current.activeTabId
      const nextSpaces = {
        ...state.spaces,
        [key]: {
          ...current,
          tabs,
          activeTabId: nextActive,
          focusedTaskRef:
            current.peek || nextActive === current.activeTabId
              ? current.focusedTaskRef
              : tabBinding(tabs.find((tab) => tab.id === nextActive)),
        },
      }
      persistState({ activeSpace: state.activeSpace, spaces: nextSpaces })
      return { spaces: nextSpaces }
    }),

  setDraft: (space, draft) =>
    set((state) => {
      const key = toSpaceKey(space)
      const current = getOrCreateSpace(state.spaces, space)
      const nextSpaces = {
        ...state.spaces,
        [key]: { ...current, draft },
      }
      persistState({ activeSpace: state.activeSpace, spaces: nextSpaces })
      return { spaces: nextSpaces }
    }),

  setFocusedTaskRef: (space, ref) =>
    set((state) => {
      const key = toSpaceKey(space)
      const current = getOrCreateSpace(state.spaces, space)
      const nextSpaces = {
        ...state.spaces,
        [key]: { ...current, focusedTaskRef: ref },
      }
      persistState({ activeSpace: state.activeSpace, spaces: nextSpaces })
      return { spaces: nextSpaces }
    }),

  toggleRightPane: (space, open) =>
    set((state) => {
      const targetSpace = space ?? state.activeSpace
      const key = toSpaceKey(targetSpace)
      const current = getOrCreateSpace(state.spaces, targetSpace)
      const nextOpen = open ?? !current.rightPaneOpen
      const nextSpaces = {
        ...state.spaces,
        [key]: { ...current, rightPaneOpen: nextOpen },
      }
      persistState({ activeSpace: state.activeSpace, spaces: nextSpaces })
      return { spaces: nextSpaces }
    }),

  setRightPaneTab: (space, tab) =>
    set((state) => {
      const key = toSpaceKey(space)
      const current = getOrCreateSpace(state.spaces, space)
      const nextSpaces = {
        ...state.spaces,
        [key]: { ...current, rightPaneOpen: true, rightPaneTab: tab },
      }
      persistState({ activeSpace: state.activeSpace, spaces: nextSpaces })
      return { spaces: nextSpaces }
    }),

  toggleBottomPane: (space, open) =>
    set((state) => {
      const targetSpace = space ?? state.activeSpace
      const key = toSpaceKey(targetSpace)
      const current = getOrCreateSpace(state.spaces, targetSpace)
      const nextOpen = open ?? !current.bottomPaneOpen
      const nextSpaces = {
        ...state.spaces,
        [key]: { ...current, bottomPaneOpen: nextOpen },
      }
      persistState({ activeSpace: state.activeSpace, spaces: nextSpaces })
      return { spaces: nextSpaces }
    }),

  setBottomPaneTab: (space, tab) =>
    set((state) => {
      const key = toSpaceKey(space)
      const current = getOrCreateSpace(state.spaces, space)
      const nextSpaces = {
        ...state.spaces,
        [key]: { ...current, bottomPaneOpen: true, bottomPaneTab: tab },
      }
      persistState({ activeSpace: state.activeSpace, spaces: nextSpaces })
      return { spaces: nextSpaces }
    }),

  setSplitRatio: (space, ratio) =>
    set((state) => {
      const key = toSpaceKey(space)
      const current = getOrCreateSpace(state.spaces, space)
      const nextSpaces = {
        ...state.spaces,
        [key]: { ...current, splitRatio: clampSplitRatio(ratio) },
      }
      persistState({ activeSpace: state.activeSpace, spaces: nextSpaces })
      return { spaces: nextSpaces }
    }),

  resetStore: () =>
    set(() => {
      if (typeof window !== "undefined") {
        try {
          window.localStorage.removeItem(DEV_WORKBENCH_STORAGE_KEY)
        } catch {
          // ignore
        }
      }
      return {
        activeSpace: "home",
        spaces: { home: createDefaultSpaceState("home") },
        hydrated: true,
      }
    }),
}))

export function selectSpaceState(
  state: Pick<DevWorkbenchStoreState, "spaces">,
  space: DevWorkbenchSpace
): DevWorkbenchSpaceState {
  return state.spaces[toSpaceKey(space)] ?? createDefaultSpaceState(space)
}
