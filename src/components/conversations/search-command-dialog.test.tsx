import { act, render, screen, waitFor } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { NextIntlClientProvider } from "next-intl"
import { beforeEach, describe, expect, it, vi } from "vitest"

import { SearchCommandDialog } from "./search-command-dialog"
import enMessages from "@/i18n/messages/en.json"
import type { DbConversationSummary, WorkspaceFileEntry } from "@/lib/types"

// The active folder and its conversations, per test: the agent filter chips
// only render once the folder holds more than one agent type.
const workspace = vi.hoisted(() => ({
  activeFolderId: null as number | null,
  conversations: [] as DbConversationSummary[],
  folders: [
    { id: 1, name: "Project One", path: "/one", kind: "regular" },
    { id: 2, name: "Project Two", path: "/two", kind: "regular" },
  ],
  listConversations: vi.fn<() => Promise<DbConversationSummary[]>>(),
  searchFiles: vi.fn<(root: string) => Promise<WorkspaceFileEntry[]>>(),
  openTab: vi.fn(),
  openFilePreview: vi.fn(),
}))

vi.mock("@/components/agent-icon", () => ({ AgentIcon: () => null }))

vi.mock("@/lib/api", () => ({
  listAllConversations: workspace.listConversations,
  searchWorkspaceFiles: workspace.searchFiles,
}))

vi.mock("@/contexts/tab-context", () => ({
  useTabActions: () => ({ openTab: workspace.openTab }),
}))

vi.mock("@/contexts/workbench-route-context", () => ({
  useWorkbenchRoute: () => ({ openConversations: vi.fn() }),
}))

vi.mock("@/contexts/workspace-context", () => ({
  useWorkspaceActions: () => ({ openFilePreview: workspace.openFilePreview }),
}))

vi.mock("@/contexts/aux-panel-context", () => ({
  useAuxPanelContext: () => ({ revealInFileTree: vi.fn() }),
  useOptionalAuxPanelContext: () => null,
}))

vi.mock("@/contexts/active-folder-context", () => ({
  useActiveFolder: () => ({
    activeFolder:
      workspace.folders.find(
        (folder) => folder.id === workspace.activeFolderId
      ) ?? null,
    activeFolderId: workspace.activeFolderId,
  }),
}))

vi.mock("@/stores/app-workspace-store", () => ({
  useAppWorkspaceStore: (selector: (s: unknown) => unknown) =>
    selector({
      conversations: workspace.conversations,
      folders: workspace.folders,
      allFolders: workspace.folders,
    }),
}))

const fileTree = vi.hoisted(() => ({ reset: vi.fn() }))

vi.mock("@/hooks/use-file-tree", () => ({
  useFileTree: () => ({ allFiles: [], loading: false, reset: fileTree.reset }),
}))

function dialog(open: boolean) {
  return (
    <NextIntlClientProvider locale="en" messages={enMessages}>
      <SearchCommandDialog open={open} onOpenChange={() => {}} />
    </NextIntlClientProvider>
  )
}

function renderDialog() {
  return render(dialog(true))
}

function conversation(
  id: number,
  folderId: number,
  title: string,
  agent: DbConversationSummary["agent_type"] = "claude_code"
): DbConversationSummary {
  return {
    id,
    folder_id: folderId,
    title,
    title_locked: false,
    agent_type: agent,
    status: "pending",
    kind: "regular",
    model: null,
    git_branch: null,
    external_id: null,
    message_count: 0,
    child_count: 0,
    created_at: "2026-01-01T00:00:00Z",
    updated_at: "2026-01-01T00:00:00Z",
    pinned_at: null,
  }
}

beforeEach(() => {
  workspace.activeFolderId = null
  workspace.conversations = []
  workspace.listConversations.mockReset().mockResolvedValue([])
  workspace.searchFiles.mockReset().mockResolvedValue([])
  workspace.openTab.mockClear()
  workspace.openFilePreview.mockClear()
  fileTree.reset.mockReset()
})

describe("SearchCommandDialog focus", () => {
  it("opens with the cursor in the search box, so typing searches", async () => {
    const user = userEvent.setup()
    renderDialog()

    const input = await screen.findByPlaceholderText(
      enMessages.Folder.search.placeholder
    )
    expect(input).toHaveFocus()

    await user.keyboard("auth")
    expect(input).toHaveValue("auth")
  })

  it("keeps the cursor in the search box when switching tabs", async () => {
    workspace.activeFolderId = 1
    const user = userEvent.setup()
    renderDialog()

    await user.click(
      screen.getByRole("button", { name: enMessages.Folder.search.tabFiles })
    )

    expect(
      await screen.findByPlaceholderText(
        enMessages.Folder.search.filePlaceholder
      )
    ).toHaveFocus()
  })

  it("keeps the cursor in the search box when picking an agent filter", async () => {
    workspace.activeFolderId = 1
    workspace.conversations = [
      conversation(1, 1, "One"),
      conversation(2, 1, "Two", "codex"),
    ]
    const user = userEvent.setup()
    renderDialog()

    const input = await screen.findByPlaceholderText(
      enMessages.Folder.search.placeholder
    )
    await user.click(screen.getByRole("button", { name: "Codex" }))
    expect(input).toHaveFocus()

    await user.click(
      screen.getByRole("button", { name: enMessages.Folder.search.allAgents })
    )
    expect(input).toHaveFocus()
  })

  it("pulls the cursor back when the chat composer behind it takes focus", async () => {
    // The composer refocuses itself when an agent turn ends, whether or not
    // the dialog is open over it. The dialog's focus trap must bring the
    // cursor back, or the rest of the query is typed into the composer.
    const composer = document.createElement("textarea")
    document.body.appendChild(composer)
    try {
      const user = userEvent.setup()
      renderDialog()

      const input = await screen.findByPlaceholderText(
        enMessages.Folder.search.placeholder
      )
      act(() => composer.focus())
      expect(input).toHaveFocus()

      await user.keyboard("auth")
      expect(input).toHaveValue("auth")
      expect(composer).toHaveValue("")
    } finally {
      composer.remove()
    }
  })

  it("asks for a native snapshot newer than each opening once it closes", () => {
    const { rerender } = render(dialog(false))
    expect(fileTree.reset).toHaveBeenLastCalledWith(true)
    rerender(dialog(true))
    fileTree.reset.mockClear()
    rerender(dialog(false))
    expect(fileTree.reset).toHaveBeenCalledExactlyOnceWith(true)
  })
})

describe("SearchCommandDialog project scope", () => {
  it("searches all project files when there is no active project", async () => {
    const user = userEvent.setup()
    renderDialog()

    await user.click(
      screen.getByRole("button", { name: enMessages.Folder.search.tabFiles })
    )
    const input = screen.getByPlaceholderText(
      enMessages.Folder.search.projectFilePlaceholder
    )
    expect(input).toHaveFocus()
    await user.type(input, "index")

    await waitFor(() => {
      const roots = workspace.searchFiles.mock.calls.map(([root]) => root)
      expect(roots).toEqual(["/one", "/two"])
    })
  })

  it.each(["szr", "shuziren"])(
    "adds pinyin results for %s below literal matches and opens their owning project",
    async (query) => {
      workspace.activeFolderId = 1
      const literal = conversation(1, 1, `auth ${query}`)
      const han = conversation(2, 2, "数字人")
      workspace.conversations = [literal, han]
      workspace.listConversations.mockResolvedValue([literal])
      const user = userEvent.setup()
      renderDialog()

      const input = screen.getByPlaceholderText(
        enMessages.Folder.search.placeholder
      )
      await user.type(input, query)
      await screen.findByText(literal.title!)
      expect(screen.queryByText(han.title!)).not.toBeInTheDocument()
      expect(workspace.listConversations).toHaveBeenLastCalledWith({
        folder_ids: [1],
        search: query,
        agent_type: null,
      })

      await user.click(screen.getByRole("button", { name: "All projects" }))
      expect(input).toHaveFocus()
      await screen.findByText(han.title!)
      const options = screen.getAllByRole("option")
      expect(options[0]).toHaveTextContent(literal.title!)
      expect(options[1]).toHaveTextContent("Project Two")
      expect(workspace.listConversations).toHaveBeenLastCalledWith({
        folder_ids: null,
        search: query,
        agent_type: null,
      })
      await user.click(options[1])
      expect(workspace.openTab).toHaveBeenCalledWith(2, 2, "claude_code", true)
    }
  )

  it("ignores an earlier conversation response after switching projects", async () => {
    workspace.activeFolderId = 1
    let resolvePrevious!: (items: DbConversationSummary[]) => void
    workspace.listConversations.mockReturnValueOnce(
      new Promise((resolve) => {
        resolvePrevious = resolve
      })
    )
    workspace.listConversations.mockResolvedValue([
      conversation(2, 2, "New auth"),
    ])
    const user = userEvent.setup()
    renderDialog()

    await user.type(
      screen.getByPlaceholderText(enMessages.Folder.search.placeholder),
      "auth"
    )
    await waitFor(() =>
      expect(workspace.listConversations).toHaveBeenCalledTimes(1)
    )
    await user.click(screen.getByRole("button", { name: "All projects" }))
    await screen.findByText("New auth")
    await act(async () => {
      resolvePrevious([conversation(1, 1, "Old auth")])
    })
    expect(screen.queryByText("Old auth")).not.toBeInTheDocument()
    expect(screen.getByText("New auth")).toBeInTheDocument()
  })

  it("refreshes a repeated cross-project query after leaving the Files tab", async () => {
    workspace.searchFiles.mockResolvedValueOnce([
      { name: "old-index.ts", path: "old-index.ts", kind: "file" },
    ])
    const user = userEvent.setup()
    renderDialog()

    const filesTab = screen.getByRole("button", {
      name: enMessages.Folder.search.tabFiles,
    })
    await user.click(filesTab)
    await user.keyboard("index")
    await screen.findByRole("option", { name: /old-index\.ts/ })
    await user.click(
      screen.getByRole("button", {
        name: enMessages.Folder.search.tabConversations,
      })
    )
    await user.click(filesTab)

    expect(
      screen.queryByRole("option", { name: /old-index\.ts/ })
    ).not.toBeInTheDocument()
    await waitFor(() => expect(workspace.searchFiles).toHaveBeenCalledTimes(4))
  })

  it("opens identical relative file paths in the project shown on each result", async () => {
    workspace.activeFolderId = 1
    workspace.searchFiles.mockResolvedValue([
      { name: "index.ts", path: "src/index.ts", kind: "file" },
    ])
    const user = userEvent.setup()
    renderDialog()

    await user.click(screen.getByRole("button", { name: "All projects" }))
    await user.click(
      screen.getByRole("button", { name: enMessages.Folder.search.tabFiles })
    )
    await user.keyboard("index")

    await screen.findByRole("option", { name: /index\.ts.*Project Two/ })
    expect(await screen.findAllByRole("option")).toHaveLength(2)
    await user.click(
      screen.getByRole("option", { name: /index\.ts.*Project Two/ })
    )
    expect(workspace.openFilePreview).toHaveBeenCalledWith("src/index.ts", {
      folderId: 2,
    })
  })
})
