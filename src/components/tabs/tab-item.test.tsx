import { type ReactNode } from "react"
import { cleanup, fireEvent, render, waitFor } from "@testing-library/react"
import { NextIntlClientProvider } from "next-intl"
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"

import type { TabItem as TabItemData } from "@/contexts/tab-context"
import type { BlockingPromptKind } from "@/lib/blocking-prompts"
import enMessages from "@/i18n/messages/en.json"

// 这条标签页的等待状态来自连接 store；本次只验证「标记怎么说清原因」，
// 所以直接把那个 hook 的值换成测试用的等待种类。
const h = vi.hoisted(() => ({
  awaiting: null as BlockingPromptKind | null,
  generateTitle: vi.fn(),
  updateTitle: vi.fn(),
  cancelGeneration: vi.fn(),
}))

// 拖动机制是 motion 的，不是这里要验证的东西：保留 role / data-* / 事件，
// 丢掉只对 motion 有意义的属性。`useDragControls` 同样给个空实现。
vi.mock("motion/react", () => {
  const MOTION_ONLY = new Set([
    "as",
    "values",
    "onReorder",
    "axis",
    "drag",
    "dragControls",
    "dragListener",
    "whileDrag",
    "value",
    "onLayoutAnimationComplete",
  ])
  const passthrough = ({
    children,
    ...rest
  }: Record<string, unknown> & { children?: ReactNode }) => (
    <div
      {...Object.fromEntries(
        Object.entries(rest).filter(([key]) => !MOTION_ONLY.has(key))
      )}
    >
      {children}
    </div>
  )
  return {
    Reorder: { Group: passthrough, Item: passthrough },
    useDragControls: () => ({ start: () => {} }),
  }
})

vi.mock("@/hooks/use-conversation-attention", () => ({
  useAwaitingAnswer: () => h.awaiting,
}))

vi.mock("@/lib/api", () => ({
  generateConversationTitle: h.generateTitle,
  updateConversationTitle: h.updateTitle,
  cancelConversationTitleGeneration: h.cancelGeneration,
}))

import { TabItem } from "./tab-item"

const noop = () => {}

function conversationTab(): TabItemData {
  return {
    id: "conv-1",
    kind: "conversation",
    folderId: 1,
    conversationId: 1,
    agentType: "claude_code",
    title: "Refactor the parser",
    isPinned: false,
  }
}

function renderTab(tab = conversationTab()) {
  return render(
    <NextIntlClientProvider locale="en" messages={enMessages}>
      <TabItem
        tab={tab}
        isActive={false}
        isTileMode={false}
        folderName="repo"
        folderBranch="main"
        isSplit={false}
        canSplitMove={false}
        canMoveToGroup={false}
        moveTargets={[]}
        onSwitch={noop}
        onClose={noop}
        onCloseOthers={noop}
        onCloseAll={noop}
        onPin={noop}
        onToggleTile={noop}
        onSplit={noop}
        onMoveToGroup={noop}
        onToggleSplitOrientation={noop}
        onUnsplit={noop}
        onUnsplitAll={noop}
        isCoarsePointer={false}
        isTouchSorting={false}
        onTouchSortingStart={noop}
        onTouchSortingEnd={noop}
      />
    </NextIntlClientProvider>
  )
}

beforeEach(() => {
  h.awaiting = null
})

afterEach(cleanup)

describe("TabItem AI title menu", () => {
  const storageKey = "settings:conversation-title-enabled"
  const menuName = /Generate title with AI/

  beforeEach(() => {
    h.generateTitle.mockReset()
    h.updateTitle.mockReset().mockResolvedValue(undefined)
    h.cancelGeneration.mockReset().mockResolvedValue(undefined)
  })

  afterEach(() => localStorage.removeItem(storageKey))

  it("updates the existing conversation menu when the settings window toggles the option", () => {
    const view = renderTab()
    fireEvent.contextMenu(view.getByRole("tab"))
    expect(view.queryByRole("menuitem", { name: menuName })).toBeNull()

    localStorage.setItem(storageKey, "true")
    fireEvent(window, new StorageEvent("storage", { key: storageKey }))
    expect(view.getByRole("menuitem", { name: menuName })).toBeEnabled()

    localStorage.setItem(storageKey, "false")
    fireEvent(window, new StorageEvent("storage", { key: storageKey }))
    expect(view.queryByRole("menuitem", { name: menuName })).toBeNull()
  })

  it("saves an edited candidate only after confirmation, for the tab clicked", async () => {
    localStorage.setItem(storageKey, "true")
    const titleGuard = { title: "Original", title_locked: false }
    h.generateTitle.mockResolvedValueOnce({
      title: "Parser cleanup",
      title_guard: titleGuard,
    })
    const view = renderTab()
    fireEvent.contextMenu(view.getByRole("tab"))
    fireEvent.click(view.getByRole("menuitem", { name: menuName }))

    const input = await view.findByDisplayValue("Parser cleanup")
    expect(h.generateTitle).toHaveBeenCalledWith(1, expect.any(String))
    expect(h.updateTitle).not.toHaveBeenCalled()
    fireEvent.change(input, { target: { value: "Parser refactor" } })
    fireEvent.click(view.getByRole("button", { name: "Save" }))
    expect(h.updateTitle).toHaveBeenCalledWith(1, "Parser refactor", titleGuard)
    await waitFor(() => expect(view.queryByRole("dialog")).toBeNull())
  })

  it.each(["cancel", "disable"])(
    "cancels an in-flight generation on %s",
    (action) => {
      localStorage.setItem(storageKey, "true")
      h.generateTitle.mockReturnValueOnce(new Promise(() => {}))
      const view = renderTab()
      fireEvent.contextMenu(view.getByRole("tab"))
      fireEvent.click(view.getByRole("menuitem", { name: menuName }))
      const requestId = h.generateTitle.mock.calls[0][1]
      if (action === "cancel") {
        fireEvent.click(view.getByRole("button", { name: "Cancel" }))
      } else {
        localStorage.setItem(storageKey, "false")
        fireEvent(window, new StorageEvent("storage", { key: storageKey }))
        localStorage.setItem(storageKey, "true")
        fireEvent(window, new StorageEvent("storage", { key: storageKey }))
      }
      expect(h.cancelGeneration).toHaveBeenCalledWith(requestId)
      expect(h.generateTitle).toHaveBeenCalledTimes(1)
      expect(h.updateTitle).not.toHaveBeenCalled()
      expect(view.queryByRole("dialog")).toBeNull()
    }
  )

  it("requires a fresh candidate after another client renames the conversation", async () => {
    localStorage.setItem(storageKey, "true")
    h.generateTitle.mockResolvedValueOnce({
      title: "Parser cleanup",
      title_guard: { title: "Original", title_locked: false },
    })
    h.updateTitle.mockRejectedValueOnce({
      code: "invalid_input",
      message: "Conflict",
      i18n_key: "errors.titleChanged",
    })
    const view = renderTab()
    fireEvent.contextMenu(view.getByRole("tab"))
    fireEvent.click(view.getByRole("menuitem", { name: menuName }))
    await view.findByDisplayValue("Parser cleanup")
    fireEvent.click(view.getByRole("button", { name: "Save" }))
    expect(await view.findByRole("alert")).toHaveTextContent(
      "The title changed"
    )
    expect(view.getByRole("button", { name: "Save" })).toBeDisabled()

    h.generateTitle.mockResolvedValueOnce({
      title: "Parser changes",
      title_guard: { title: "Manual rename", title_locked: true },
    })
    fireEvent.click(view.getByRole("button", { name: "Try again" }))
    expect(await view.findByDisplayValue("Parser changes")).toBeEnabled()
    expect(h.updateTitle).toHaveBeenCalledTimes(1)
  })

  it("keeps the AI title menu hidden for drafts even when enabled", () => {
    localStorage.setItem(storageKey, "true")
    const view = renderTab({ ...conversationTab(), conversationId: null })
    fireEvent.contextMenu(view.getByRole("tab"))
    expect(view.getByRole("menuitem", { name: "Close" })).toBeInTheDocument()
    expect(view.queryByRole("menuitem", { name: menuName })).toBeNull()
  })
})

describe("TabItem awaiting-answer mark", () => {
  it("says in a tooltip WHICH decision the tab is parked on", () => {
    // 标签页只有一个状态点，没有文案的位置；悬停标题上原本只有文件夹、分支和
    // 标题，说不出"在等什么"。三种原因复用侧栏已有的翻译，不新增文案。
    for (const [kind, label] of [
      ["permission", "Needs your permission"],
      ["question", "Needs your answer"],
      ["plan", "Needs your approval"],
    ] as const) {
      h.awaiting = kind
      const view = renderTab()
      const dot = view.container.querySelector("[data-attention]")
      expect(dot?.getAttribute("data-attention")).toBe(kind)
      expect(dot?.getAttribute("title")).toBe(label)
      // 带上文案就不再是纯装饰，不能被无障碍树隐藏。
      expect(dot?.getAttribute("aria-hidden")).toBeNull()
      view.unmount()
    }
  })

  it("leaves an idle tab's dot silent", () => {
    const view = renderTab()
    expect(view.container.querySelector("[data-attention]")).toBeNull()
    // 标题自身的悬停提示仍然在（空白会被规范化，所以按正则匹配），且没有多出
    // 任何等待原因。
    expect(
      view.getByTitle(/repo · main\s+—\s+Refactor the parser/)
    ).toBeTruthy()
    expect(view.queryByTitle("Needs your permission")).toBeNull()
    expect(view.queryByTitle("Needs your answer")).toBeNull()
    expect(view.queryByTitle("Needs your approval")).toBeNull()
  })
})
