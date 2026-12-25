import { act, fireEvent, render, screen, waitFor } from "@testing-library/react"
import { toast } from "sonner"
import { NextIntlClientProvider } from "next-intl"
import { beforeEach, describe, expect, it, vi } from "vitest"

import enMessages from "@/i18n/messages/en.json"
import type { ProjectWorkbenchView, WorkbenchHomeView } from "@/lib/types"
import { useDevWorkbenchStore } from "@/stores/dev-workbench-store"

vi.mock("sonner", () => ({
  toast: { success: vi.fn(), message: vi.fn(), error: vi.fn() },
}))

const mockDevWorkbenchHome = vi.fn<() => Promise<WorkbenchHomeView>>()
const mockDevWorkbenchProject =
  vi.fn<(folderId: number) => Promise<ProjectWorkbenchView>>()
const mockUpsertMember = vi.fn()
const mockTerminalGet = vi.fn()
const mockTerminalCreate = vi.fn()
const mockTerminalStop = vi.fn()
const mockGhostty = vi.fn()
vi.mock("@/hooks/use-is-mac", () => ({ useIsMac: () => true }))
vi.mock("@/components/terminal/terminal-view", () => ({
  TerminalView: (props: {
    terminalId: string
    expectedGeneration: string
    attach: boolean
    spawnOnMissing: boolean
  }) => (
    <div data-testid="pty-view">{`${props.terminalId}/${props.expectedGeneration}/${props.attach}/${props.spawnOnMissing}`}</div>
  ),
}))
const mockPersonalAgentDispatchStop = vi.fn()
const mockProjectHandoffUpsert = vi.fn()
const mockProjectHandoffAcceptDraft = vi.fn()
const mockProjectTeamList = vi.fn()
const mockWorkTaskGet = vi.fn()
const mockSubscribe = vi.fn()
vi.mock("@/lib/platform", () => ({
  isLocalDesktop: () => true,
  subscribe: (...args: unknown[]) => mockSubscribe(...args),
}))
const mockProjectTeamTemplates = vi.fn()
const mockPersonalAgentBots = vi.fn()
const mockPlanStepSubsessionList = vi.fn()
const mockWorkTaskChangedFiles = vi.fn()
const mockWorkTaskDiff = vi.fn()
const mockWorkTaskEvents = vi.fn()
const mockOpenInWorkbench = vi.fn()
const mockOpenSession = vi.fn()

vi.mock("@/lib/api", () => ({
  devWorkbenchHome: () => mockDevWorkbenchHome(),
  devWorkbenchProject: (folderId: number) => mockDevWorkbenchProject(folderId),
  personalAgentDispatchStop: (...args: unknown[]) =>
    mockPersonalAgentDispatchStop(...args),
  projectHandoffUpsert: (...args: unknown[]) =>
    mockProjectHandoffUpsert(...args),
  projectHandoffAcceptDraft: (...args: unknown[]) =>
    mockProjectHandoffAcceptDraft(...args),
  projectTeamList: () => mockProjectTeamList(),
  workTaskGet: (id: number) => mockWorkTaskGet(id),
  projectTeamTemplates: () => mockProjectTeamTemplates(),
  personalAgentBots: () => mockPersonalAgentBots(),
  projectTeamEnable: vi.fn(),
  projectTeamMemberUpsert: (...args: unknown[]) => mockUpsertMember(...args),
  devWorkbenchTerminalGet: (...args: unknown[]) => mockTerminalGet(...args),
  devWorkbenchTerminalCreate: (...args: unknown[]) =>
    mockTerminalCreate(...args),
  devWorkbenchTerminalStop: (...args: unknown[]) => mockTerminalStop(...args),
  devWorkbenchOpenGhostty: (...args: unknown[]) => mockGhostty(...args),
  projectTeamConfirmPathChange: vi.fn(),
  planStepSubsessionList: (...args: unknown[]) =>
    mockPlanStepSubsessionList(...args),
  workTaskChangedFiles: (...args: unknown[]) =>
    mockWorkTaskChangedFiles(...args),
  workTaskDiff: (...args: unknown[]) => mockWorkTaskDiff(...args),
  workTaskEvents: (...args: unknown[]) => mockWorkTaskEvents(...args),
}))

vi.mock("@/components/personal-agent/shared", () => ({
  useOpenInWorkbench: () => mockOpenInWorkbench,
}))

vi.mock("@/components/personal-agent/session-link", () => ({
  useSessionLinkOpener: () => mockOpenSession,
}))

vi.mock("@/components/personal-agent/agent-model-center", () => ({
  AgentModelCenter: ({
    folderIdFilter,
  }: {
    folderIdFilter?: number | null
  }) => (
    <div data-testid="embedded-model-center">
      Models filter={String(folderIdFilter ?? "all")}
    </div>
  ),
}))

import { RightAuxiliaryPane } from "./auxiliary-panes"
import { DevWorkbenchPage } from "./dev-workbench-page"

const NOW = "2026-12-19T08:00:00Z"

const HOME_FIXTURE: WorkbenchHomeView = {
  projects: [
    {
      folder_id: 10,
      name: "acme",
      path: "/repos/team-a/acme",
      git_branch: "main",
      team_enabled: true,
      lead_bot_id: 1,
      running_count: 1,
      pending_decision_count: 1,
      blocker_count: 1,
      delivered_count: 1,
    },
    {
      folder_id: 20,
      name: "acme",
      path: "/repos/team-b/acme",
      git_branch: "release",
      team_enabled: true,
      lead_bot_id: 1,
      running_count: 0,
      pending_decision_count: 0,
      blocker_count: 0,
      delivered_count: 1,
    },
  ],
  active_handoffs: [],
  pending_decisions: [],
  last_synced_at: NOW,
  sync_fingerprint: "home-fp-1",
}

const PROJECT_10_FIXTURE: ProjectWorkbenchView = {
  project: {
    folder_id: 10,
    name: "acme",
    path: "/repos/team-a/acme",
    git_branch: "main",
    path_changed: false,
  },
  team: {
    id: 1,
    folder_id: 10,
    folder_name: "acme",
    folder_path: "/repos/team-a/acme",
    folder_path_snapshot: "/repos/team-a/acme",
    path_changed: false,
    enabled: true,
    lead_bot_id: 1,
    template_version: 1,
    members: [],
    created_at: NOW,
    updated_at: NOW,
  },
  members: [
    {
      member_id: 101,
      role_key: "mio",
      display_name: "Mio-A",
      nickname: null,
      bot_id: 2,
      enabled: true,
      configured: true,
      status: "running",
      active_dispatch_id: 501,
      stop_target: {
        owner_bot_id: 1,
        dispatch_id: 501,
        updated_at: NOW,
        run_seq: 1,
        task_updated_at: NOW,
      },
      active_work_task_id: 601,
      active_conversation_id: 701,
      active_worktree_folder_id: 910,
      has_unread: true,
      run_finished: false,
      acceptance_passed: false,
      duties: "Frontend implementation for Team A",
      non_goals: "No backend schema edits",
      work_instructions: "Follow UI tokens",
    },
  ],
  handoffs: [],
  plans: [
    {
      id: 301,
      bot_id: 1,
      title: "Acme A Release Plan",
      goal: "Ship Team A changes",
      state: "running",
      stuck_reason: null,
      done_steps: 0,
      total_steps: 1,
      created_at: NOW,
      updated_at: NOW,
      steps: [
        {
          id: 401,
          seq: 1,
          title: "Build UI",
          target_kind: "bot",
          target_id: 2,
          target_name: "Mio-A",
          mode: "task",
          project_id: 10,
          depends_on: [],
          state: "running",
          confirmed: true,
          dispatch_id: 501,
          work_task_id: 601,
          conversation_id: 701,
          worktree_folder_id: 910,
          subsession_count: 1,
          subsession_total_tokens: 1200,
          error: null,
          result: null,
          base_branch: "main",
          base_sha: "aaa111",
          base_dirty: false,
        },
      ],
    },
  ],
  pending_decisions: [],
  blockers: [
    {
      id: "branch_drift:301:1",
      folder_id: 10,
      kind: "branch_drift",
      title: "Acme A Release Plan · #1 Build UI",
      detail: "pinned branch 'main' drifted from current branch 'hotfix'",
      plan_id: 301,
      step_seq: 1,
      dispatch_id: 501,
      work_task_id: 601,
      conversation_id: 701,
      worktree_folder_id: 910,
    },
  ],
  deliveries: [
    {
      work_task_id: 601,
      dispatch_id: 501,
      conversation_id: 701,
      worktree_folder_id: 910,
      title: "Delivery A Unverified",
      status: "review",
      files_changed: 2,
      additions: 40,
      deletions: 5,
      acceptance_state: null,
      evidence_verified: false,
    },
  ],
  last_synced_at: NOW,
  sync_fingerprint: "proj-10-fp",
}

const PROJECT_20_FIXTURE: ProjectWorkbenchView = {
  project: {
    folder_id: 20,
    name: "acme",
    path: "/repos/team-b/acme",
    git_branch: "release",
    path_changed: false,
  },
  team: {
    id: 2,
    folder_id: 20,
    folder_name: "acme",
    folder_path: "/repos/team-b/acme",
    folder_path_snapshot: "/repos/team-b/acme",
    path_changed: false,
    enabled: true,
    lead_bot_id: 1,
    template_version: 1,
    members: [],
    created_at: NOW,
    updated_at: NOW,
  },
  members: [
    {
      member_id: 202,
      role_key: "rei",
      display_name: "Rei-B",
      nickname: null,
      bot_id: null,
      enabled: true,
      configured: false,
      status: "idle",
      active_dispatch_id: 502,
      stop_target: null,
      active_work_task_id: 602,
      active_conversation_id: 702,
      active_worktree_folder_id: 920,
      has_unread: false,
      run_finished: false,
      acceptance_passed: false,
      duties: "Backend APIs for Team B",
      non_goals: "",
      work_instructions: "",
    },
  ],
  handoffs: [],
  plans: [],
  pending_decisions: [],
  blockers: [],
  deliveries: [
    {
      work_task_id: 602,
      dispatch_id: 502,
      conversation_id: 702,
      worktree_folder_id: 920,
      title: "Delivery B Verified",
      status: "done",
      files_changed: 1,
      additions: 12,
      deletions: 2,
      acceptance_state: "accepted",
      evidence_verified: true,
    },
  ],
  last_synced_at: NOW,
  sync_fingerprint: "proj-20-fp",
}

function renderPage() {
  return render(
    <NextIntlClientProvider locale="en" messages={enMessages}>
      <DevWorkbenchPage />
    </NextIntlClientProvider>
  )
}

describe("DevWorkbenchPage (Herdr-style workbench)", () => {
  beforeEach(() => {
    vi.clearAllMocks()
    useDevWorkbenchStore.getState().resetStore()
    mockDevWorkbenchHome.mockResolvedValue(HOME_FIXTURE)
    mockDevWorkbenchProject.mockImplementation(async (folderId: number) => {
      if (folderId === 10) return PROJECT_10_FIXTURE
      if (folderId === 20) return PROJECT_20_FIXTURE
      throw new Error(`Unexpected folderId ${folderId}`)
    })
    mockSubscribe.mockResolvedValue(() => {})
    mockTerminalGet.mockResolvedValue(null)
    mockTerminalStop.mockResolvedValue(undefined)
    mockGhostty.mockResolvedValue(undefined)
    mockProjectTeamList.mockResolvedValue([])
    mockWorkTaskGet.mockImplementation(async (id: number) => ({
      id,
      run_seq: 1,
      folder_id: 10,
      worktree_folder_id: id + 309,
    }))
    mockProjectTeamTemplates.mockResolvedValue([])
    mockPersonalAgentBots.mockResolvedValue([])
    mockPlanStepSubsessionList.mockResolvedValue({
      plan_id: 301,
      step_id: 401,
      total_input_tokens: 800,
      total_output_tokens: 400,
      subsessions: [],
    })
    mockWorkTaskChangedFiles.mockResolvedValue([
      { file: "src/app.tsx", additions: 40, deletions: 5 },
    ])
    mockWorkTaskDiff.mockResolvedValue("diff --git a/src/app.tsx b/src/app.tsx")
    mockWorkTaskEvents.mockResolvedValue([
      {
        id: 1,
        task_id: 601,
        kind: "started",
        actor: "engine",
        payload: { ok: true },
        created_at: NOW,
      },
    ])
  })

  async function openProject() {
    renderPage()
    await waitFor(() =>
      expect(document.querySelector('[data-dw-space="10"]')).not.toBeNull()
    )
    fireEvent.click(document.querySelector('[data-dw-space="10"]')!)
    await screen.findByText("Acme A Release Plan")
  }

  it("binds, replaces and clears an existing worker without changing role settings", async () => {
    mockPersonalAgentBots.mockResolvedValue([
      { id: 1, kind: "primary", name: "Lead" },
      { id: 77, kind: "worker", name: "Real worker" },
    ])
    const role = {
      id: 101,
      team_id: 1,
      role_key: "mio",
      display_name: "Mio-A",
      nickname: "M",
      avatar_json: null,
      duties: "Frontend",
      non_goals: "no release",
      work_instructions: "keep",
      enabled: true,
      sort_order: 3,
      custom_edited: true,
      template_version: 1,
      created_at: NOW,
      updated_at: NOW,
    }
    let bot: number | null = 2
    mockDevWorkbenchProject.mockImplementation(async () => ({
      ...PROJECT_10_FIXTURE,
      team: {
        ...PROJECT_10_FIXTURE.team!,
        members: [{ ...role, bot_id: bot, configured: bot !== null }],
      },
    }))
    mockUpsertMember.mockImplementation(async (req) => {
      bot = req.bot_id
      return req
    })
    await openProject()
    const select = await screen.findByRole("combobox", { name: /Mio-A/ })
    await screen.findByRole("option", { name: /Real worker/ })
    for (const value of ["77", "", "77"]) {
      fireEvent.change(select, { target: { value } })
      await waitFor(() =>
        expect(mockUpsertMember).toHaveBeenLastCalledWith(
          expect.objectContaining({
            folder_id: 10,
            member_id: 101,
            bot_id: value ? 77 : null,
            nickname: "M",
            work_instructions: "keep",
            duties: "Frontend",
          })
        )
      )
      await waitFor(() => expect(select).toBeEnabled())
    }
    expect(mockUpsertMember).toHaveBeenCalledTimes(3)
  })

  it("keeps experience hidden in both home and project navigation", async () => {
    renderPage()
    expect(document.querySelector("[data-dw-home-experience]")).toBeNull()
    await waitFor(() =>
      expect(document.querySelector('[data-dw-space="10"]')).not.toBeNull()
    )
    fireEvent.click(document.querySelector('[data-dw-space="10"]')!)
    await screen.findByText("Acme A Release Plan")
    expect(document.querySelector("[data-dw-nav-experience]")).toBeNull()
  })

  it("creates only on request, reattaches after hiding and passes the task to Ghostty", async () => {
    const target = {
      folderId: 10,
      workTaskId: 601,
      expectRunSeq: 1,
      expectWorktreeFolderId: 910,
    }
    const session = {
      folderId: 10,
      workTaskId: 601,
      runSeq: 1,
      worktreeFolderId: 910,
      worktreePath: "/tmp/work tree",
      terminalId: "pty-1",
      generation: "g1",
      alive: true,
    }
    mockTerminalCreate.mockResolvedValue(session)
    await openProject()
    fireEvent.click(document.querySelector('[data-dw-member-item="101"]')!)
    await screen.findByText("Frontend implementation for Team A")
    fireEvent.keyDown(window, { key: "j", metaKey: true })
    await screen.findByText("No terminal linked")
    expect(mockTerminalCreate).not.toHaveBeenCalled()
    fireEvent.click(screen.getByRole("button", { name: "New terminal" }))
    expect(await screen.findByTestId("pty-view")).toHaveTextContent(
      "pty-1/g1/true/false"
    )
    expect(mockTerminalCreate).toHaveBeenCalledWith(target)
    mockTerminalGet.mockResolvedValue(session)
    expect(
      screen.getAllByRole("button", { name: "Open in Ghostty" })
    ).toHaveLength(2)
    const original = screen.getByTestId("pty-view")
    fireEvent.keyDown(original, { key: "j", ctrlKey: true })
    expect(screen.getByTestId("pty-view")).toBe(original)
    fireEvent.click(screen.getByRole("button", { name: "Focus terminal" }))
    expect(screen.getByTestId("pty-view")).toBe(original)
    fireEvent.click(screen.getByRole("button", { name: "Restore split view" }))
    expect(screen.getByTestId("pty-view")).toBe(original)
    fireEvent.click(
      screen.getAllByRole("button", { name: "Open in Ghostty" })[0]
    )
    await waitFor(() => expect(mockGhostty).toHaveBeenCalledWith(target))
    fireEvent.keyDown(window, { key: "j", metaKey: true })
    expect(screen.queryByTestId("pty-view")).toBeNull()
    fireEvent.keyDown(window, { key: "j", metaKey: true })
    await screen.findByTestId("pty-view")
    expect(mockTerminalCreate).toHaveBeenCalledTimes(1)
    expect(mockTerminalStop).not.toHaveBeenCalled()
    fireEvent.click(screen.getByRole("button", { name: "Stop terminal" }))
    await waitFor(() =>
      expect(mockTerminalStop).toHaveBeenCalledWith(target, "pty-1", "g1")
    )
    await screen.findByRole("button", { name: "New terminal" })
  })

  it("does not attach a stale generation returned for the previous task run", async () => {
    mockTerminalGet.mockResolvedValue({
      folderId: 10,
      workTaskId: 601,
      runSeq: 1,
      worktreeFolderId: 910,
      worktreePath: "/tmp/task",
      terminalId: "old",
      generation: "g1",
      alive: true,
    })
    await openProject()
    fireEvent.click(document.querySelector('[data-dw-member-item="101"]')!)
    fireEvent.keyDown(window, { key: "j", metaKey: true })
    await screen.findByTestId("pty-view")
    mockWorkTaskGet.mockResolvedValue({
      id: 601,
      folder_id: 10,
      worktree_folder_id: 910,
      run_seq: 2,
    })
    await act(async () => {
      for (const [name, fn] of mockSubscribe.mock.calls)
        if (name === "task://changed") fn({ kind: "upsert", id: 601 })
    })
    await screen.findByText(enMessages.DevWorkbench.pty.stale)
    expect(screen.queryByTestId("pty-view")).toBeNull()
    expect(mockTerminalCreate).not.toHaveBeenCalled()
  })

  it("isolates two same-name projects (folder_id 10 vs 20) with independent drafts, tabs, and worktree/evidence bindings", async () => {
    renderPage()

    // Both same-name projects appear with disambiguating paths in the space switcher
    await waitFor(() => {
      expect(document.querySelector('[data-dw-space="10"]')).not.toBeNull()
      expect(document.querySelector('[data-dw-space="20"]')).not.toBeNull()
    })
    const proj10Btn = document.querySelector(
      '[data-dw-space="10"]'
    ) as HTMLButtonElement
    const proj20Btn = document.querySelector(
      '[data-dw-space="20"]'
    ) as HTMLButtonElement
    expect(proj10Btn.textContent).toContain("/repos/team-a/acme")
    expect(proj20Btn.textContent).toContain("/repos/team-b/acme")

    // Enter project 10, write draft, open Mio-A Peek -> Keep as tab -> inspect Evidence
    fireEvent.click(proj10Btn)
    await screen.findByText("Acme A Release Plan")

    const draft10 = screen.getByLabelText("Project Lead Notes & Draft")
    fireEvent.change(draft10, {
      target: { value: "Draft strictly for Team A" },
    })

    fireEvent.click(
      document.querySelector('[data-dw-member-item="101"]') as HTMLButtonElement
    )
    await screen.findByText("Frontend implementation for Team A")
    fireEvent.click(screen.getByRole("button", { name: "Inspect Diff" }))

    await waitFor(() => {
      expect(
        document.querySelector('[data-dw-bound-worktree="910"]')
      ).not.toBeNull()
    })
    fireEvent.click(
      document.querySelector('[data-dw-keep-peek="true"]') as HTMLButtonElement
    )
    expect(document.querySelector('[data-dw-tab="member:101"]')).not.toBeNull()

    // Switch to project 20 (same name "acme", distinct folder_id 20)
    fireEvent.click(proj20Btn)
    await screen.findByText("Delivery B Verified")

    // Project 20 must NOT inherit Project 10's draft, pinned tab, or worktree #910
    const draft20 = screen.getByLabelText(
      "Project Lead Notes & Draft"
    ) as HTMLTextAreaElement
    expect(draft20.value).toBe("")
    expect(document.querySelector('[data-dw-tab="member:101"]')).toBeNull()

    fireEvent.change(draft20, {
      target: { value: "Draft strictly for Team B" },
    })
    fireEvent.click(screen.getByRole("button", { name: "Evidence" }))
    await waitFor(() => {
      expect(
        document.querySelector('[data-dw-bound-worktree="920"]')
      ).not.toBeNull()
    })

    // Switch back to project 10 -> pinned tab, worktree 910, and draft are restored intact
    fireEvent.click(proj10Btn)
    await waitFor(() => {
      expect(
        document.querySelector('[data-dw-tab="member:101"]')
      ).not.toBeNull()
      expect(
        document.querySelector('[data-dw-bound-worktree="910"]')
      ).not.toBeNull()
    })
    fireEvent.click(
      document.querySelector('[data-dw-nav-lead="10"]') as HTMLButtonElement
    )
    const draft10Again = (await screen.findByLabelText(
      "Project Lead Notes & Draft"
    )) as HTMLTextAreaElement
    expect(draft10Again.value).toBe("Draft strictly for Team A")
  })

  it.each(["changed", "board_refused", "stopped"])(
    "stops through the dispatch owner with the displayed run and handles %s",
    async (outcome) => {
      mockPersonalAgentDispatchStop.mockResolvedValueOnce({ outcome })
      renderPage()
      await waitFor(() =>
        expect(document.querySelector('[data-dw-space="10"]')).not.toBeNull()
      )
      fireEvent.click(document.querySelector('[data-dw-space="10"]')!)
      await screen.findByText("Acme A Release Plan")
      fireEvent.click(document.querySelector('[data-dw-member-item="101"]')!)
      fireEvent.click(
        await screen.findByRole("button", { name: "Stop Dispatch" })
      )
      fireEvent.click(screen.getByRole("button", { name: "Confirm Stop" }))
      await waitFor(() =>
        expect(mockPersonalAgentDispatchStop).toHaveBeenCalledWith(1, 501, {
          updatedAt: NOW,
          runSeq: 1,
          taskUpdatedAt: NOW,
        })
      )
      if (outcome === "stopped") expect(toast.success).toHaveBeenCalled()
      else {
        expect(toast.success).not.toHaveBeenCalled()
        expect(toast.message).toHaveBeenCalledWith(
          enMessages.PersonalAgent.taskCard[
            outcome === "changed" ? "changed" : "boardRefused"
          ]
        )
      }
    }
  )

  it("supports Peek -> Esc return to exact prior Lead tab, Peek -> Keep pin, and layout-only close with 0 stop/dispatch calls", async () => {
    renderPage()

    await waitFor(() => {
      expect(document.querySelector('[data-dw-space="10"]')).not.toBeNull()
    })
    const proj10Btn = document.querySelector(
      '[data-dw-space="10"]'
    ) as HTMLButtonElement
    fireEvent.click(proj10Btn)
    await screen.findByText("Acme A Release Plan")

    // Write a draft so we verify layout actions never drop it
    fireEvent.change(screen.getByLabelText("Project Lead Notes & Draft"), {
      target: { value: "Keep this draft safe" },
    })

    // Open Models tab first so we verify Esc returns to exact prior active tab ("models")
    fireEvent.click(
      document.querySelector('[data-dw-nav-models="10"]') as HTMLButtonElement
    )
    expect(
      await screen.findByTestId("embedded-model-center")
    ).toHaveTextContent("Models filter=10")

    // Open member Peek from Models tab
    fireEvent.click(
      document.querySelector('[data-dw-member-item="101"]') as HTMLButtonElement
    )
    expect(
      document.querySelector('[data-dw-peek-pill="member:101"]')
    ).not.toBeNull()
    expect(
      await screen.findByText("Frontend implementation for Team A")
    ).toBeInTheDocument()

    // Press Escape -> Peek closes and returns to exact prior tab ("models")
    fireEvent.keyDown(window, { key: "Escape" })
    await waitFor(() => {
      expect(
        document.querySelector('[data-dw-peek-pill="member:101"]')
      ).toBeNull()
    })
    expect(screen.getByTestId("embedded-model-center")).toBeInTheDocument()

    // Open Peek again, click Keep -> pinned as Tab
    fireEvent.click(
      document.querySelector('[data-dw-member-item="101"]') as HTMLButtonElement
    )
    fireEvent.click(
      document.querySelector('[data-dw-keep-peek="true"]') as HTMLButtonElement
    )
    expect(
      document.querySelector('[data-dw-peek-pill="member:101"]')
    ).toBeNull()
    expect(document.querySelector('[data-dw-tab="member:101"]')).not.toBeNull()

    // Close the pinned Tab -> purely layout action: 0 stop/dispatch calls!
    fireEvent.click(
      document.querySelector(
        '[data-dw-close-tab="member:101"]'
      ) as HTMLButtonElement
    )
    expect(document.querySelector('[data-dw-tab="member:101"]')).toBeNull()
    expect(mockPersonalAgentDispatchStop).not.toHaveBeenCalled()
    expect(mockProjectHandoffUpsert).not.toHaveBeenCalled()

    // Draft is preserved on Lead Overview
    fireEvent.click(
      document.querySelector('[data-dw-nav-lead="10"]') as HTMLButtonElement
    )
    const draftEl = (await screen.findByLabelText(
      "Project Lead Notes & Draft"
    )) as HTMLTextAreaElement
    expect(draftEl.value).toBe("Keep this draft safe")
  })

  it("renders Needs verification for evidence_verified: false, real blocker cards, and toggles right/bottom split panes", async () => {
    renderPage()

    await waitFor(() => {
      expect(document.querySelector('[data-dw-space="10"]')).not.toBeNull()
    })
    const proj10Btn = document.querySelector(
      '[data-dw-space="10"]'
    ) as HTMLButtonElement
    fireEvent.click(proj10Btn)
    await screen.findByText("Delivery A Unverified")

    // Unverified delivery is explicitly badged "Needs verification"
    expect(screen.getByText("Needs verification")).toBeInTheDocument()

    // Real blocker card renders with detail
    const blockerCard = document.querySelector(
      '[data-dw-blocker="branch_drift:301:1"]'
    )
    expect(blockerCard).not.toBeNull()
    expect(blockerCard?.textContent).toContain("branch_drift")
    expect(blockerCard?.textContent).toContain(
      "pinned branch 'main' drifted from current branch 'hotfix'"
    )

    // Right and bottom panes toggle open and closed cleanly
    expect(document.querySelector('[data-dw-right-pane="open"]')).toBeNull()
    expect(document.querySelector('[data-dw-bottom-pane="open"]')).toBeNull()

    fireEvent.click(
      document.querySelector(
        '[data-dw-toggle-right-pane="true"]'
      ) as HTMLButtonElement
    )
    fireEvent.click(
      document.querySelector(
        '[data-dw-toggle-bottom-pane="true"]'
      ) as HTMLButtonElement
    )

    expect(document.querySelector('[data-dw-right-pane="open"]')).not.toBeNull()
    expect(
      document.querySelector('[data-dw-bottom-pane="open"]')
    ).not.toBeNull()

    // Toggle both closed again
    fireEvent.click(
      document.querySelector(
        '[data-dw-toggle-right-pane="true"]'
      ) as HTMLButtonElement
    )
    fireEvent.click(
      document.querySelector(
        '[data-dw-toggle-bottom-pane="true"]'
      ) as HTMLButtonElement
    )
    expect(document.querySelector('[data-dw-right-pane="open"]')).toBeNull()
    expect(document.querySelector('[data-dw-bottom-pane="open"]')).toBeNull()
  })

  function prepareHandoff() {
    mockDevWorkbenchHome.mockResolvedValue({
      ...HOME_FIXTURE,
      active_handoffs: [
        {
          id: 82,
          handoff_uid: "ho",
          version: 1,
          folder_id: 10,
          target_lead_bot_id: 1,
          title: "Fix tests",
          goal: "Fix tests",
          state: "handed_off",
          plan_id: null,
          constraints: [],
          non_goals: [],
          acceptance: [],
          allowed_materials: [],
          approval_scope: [],
          source_bot_id: null,
          source_row_id: null,
          created_at: NOW,
          updated_at: NOW,
        },
      ],
    })
  }

  it("blocks acceptance and explains when all project roles are unbound", async () => {
    prepareHandoff()
    mockProjectTeamList.mockResolvedValue([
      {
        ...PROJECT_10_FIXTURE.team,
        members: [
          {
            id: 42,
            display_name: "Writer",
            enabled: true,
            configured: false,
            bot_id: null,
          },
        ],
      },
    ])
    renderPage()
    await screen.findByText(enMessages.DevWorkbench.handoff.noBoundMember)
    const accept = screen.getByRole("button", { name: "Accept to Draft Plan" })
    expect(accept).toBeDisabled()
    fireEvent.click(accept)
    expect(mockProjectHandoffAcceptDraft).not.toHaveBeenCalled()
  })

  it("requires a bound member from the handoff project and sends its member ID", async () => {
    prepareHandoff()
    const role = {
      id: 41,
      display_name: "Writer",
      configured: true,
      enabled: true,
      bot_id: 77,
    }
    mockProjectTeamList.mockResolvedValue([
      {
        ...PROJECT_10_FIXTURE.team,
        members: [
          role,
          {
            ...role,
            id: 42,
            display_name: "Empty",
            bot_id: null,
            configured: false,
          },
        ],
      },
      {
        ...PROJECT_20_FIXTURE.team,
        members: [{ ...role, id: 43, display_name: "Wrong project" }],
      },
    ])
    mockProjectHandoffAcceptDraft.mockResolvedValue({ plan_id: 88 })
    renderPage()
    const accept = await screen.findByRole("button", {
      name: "Accept to Draft Plan",
    })
    expect(accept).toBeDisabled()
    const picker = await screen.findByRole("combobox", {
      name: "Executing member",
    })
    expect(screen.queryByText(/Wrong project/)).toBeNull()
    expect(
      screen.getByRole("option", { name: /Empty.*not bound/i })
    ).toBeDisabled()
    fireEvent.change(picker, { target: { value: "41" } })
    fireEvent.click(accept)
    await waitFor(() =>
      expect(mockProjectHandoffAcceptDraft).toHaveBeenCalledWith(82, [
        expect.objectContaining({
          member_id: 41,
          mode: "task",
          deliverable: "change",
        }),
      ])
    )
  })

  it("restores the selected task after nested Peek and switching pinned tabs", () => {
    const store = useDevWorkbenchStore.getState()
    const task = (id: number) => ({
      id: `member:${id}`,
      kind: "member_session" as const,
      title: `M${id}`,
      workTaskId: id,
    })
    const current = () =>
      useDevWorkbenchStore.getState().spaces["folder:10"].focusedTaskRef
        ?.workTaskId
    store.openOrFocusTab(10, task(1))
    store.openPeek(10, task(2))
    store.openPeek(10, task(3))
    store.closePeek(10)
    expect(current()).toBe(1)
    store.openPeek(10, task(2))
    store.keepPeekAsTab(10)
    store.setActiveTab(10, "member:1")
    expect(current()).toBe(1)
    store.closeTab(10, "member:1")
    expect(current()).toBeUndefined()
  })

  const pane = (id: number, tab: "files" | "diff" = "diff") => (
    <NextIntlClientProvider locale="en" messages={enMessages}>
      <RightAuxiliaryPane
        open
        activeTab={tab}
        onTabChange={vi.fn()}
        onClose={vi.fn()}
        deliveries={[]}
        binding={{
          workTaskId: id,
          worktreeFolderId: id + 309,
          dispatchId: 501,
          conversationId: 701,
        }}
      />
    </NextIntlClientProvider>
  )

  it.each(["files", "diff"] as const)(
    "shows %s errors without an empty-state claim",
    async (tab) => {
      const read = tab === "files" ? mockWorkTaskChangedFiles : mockWorkTaskDiff
      read.mockRejectedValueOnce(new Error("git read failed"))
      render(pane(601, tab))
      expect(await screen.findByRole("alert")).toHaveTextContent(
        "git read failed"
      )
      expect(screen.queryByText(/No changed files|No unified diff/)).toBeNull()
    }
  )

  it("separates missing baseline from successful empty changes", async () => {
    const missing = {
      code: "not_found",
      message: "missing",
      i18n_key: "DevWorkbench.rightPane.missingBaseline",
    }
    mockWorkTaskChangedFiles.mockRejectedValueOnce(missing)
    mockWorkTaskDiff.mockRejectedValueOnce(missing)
    const view = render(pane(601))
    expect(await screen.findByRole("alert")).toHaveTextContent(/baseline/i)
    mockWorkTaskChangedFiles.mockResolvedValue([])
    mockWorkTaskDiff.mockResolvedValue("")
    view.rerender(pane(602))
    expect(
      await screen.findByText(enMessages.DevWorkbench.rightPane.noChangedFiles)
    ).toBeInTheDocument()
    expect(screen.queryByRole("alert")).toBeNull()
  })

  it("rejects a patch if the run changes during the Git read, even without an event", async () => {
    mockWorkTaskGet
      .mockResolvedValueOnce({ id: 601, worktree_folder_id: 910, run_seq: 3 })
      .mockResolvedValueOnce({ id: 601, worktree_folder_id: 910, run_seq: 4 })
    mockWorkTaskDiff.mockResolvedValueOnce("wrong generation")
    render(pane(601))
    expect(await screen.findByRole("alert")).toHaveTextContent(
      /run or worktree changed/i
    )
    expect(screen.queryByText("wrong generation")).toBeNull()
  })

  it("ignores late failures when a different task is selected", async () => {
    let rejectOld!: (error: Error) => void
    mockWorkTaskDiff
      .mockReturnValueOnce(
        new Promise<string>((_, reject) => {
          rejectOld = reject
        })
      )
      .mockResolvedValueOnce("current patch")
    const view = render(pane(601))
    await waitFor(() => expect(mockWorkTaskDiff).toHaveBeenCalledWith(601))
    view.rerender(pane(602))
    await screen.findByText("current patch")
    await act(async () => rejectOld(new Error("wrong error")))
    expect(screen.getByText("current patch")).toBeInTheDocument()
    expect(screen.queryByRole("alert")).toBeNull()
  })

  it("discards late results after a rerun of the same task", async () => {
    let resolveOld!: (value: string) => void
    mockWorkTaskDiff
      .mockReturnValueOnce(
        new Promise<string>((r) => {
          resolveOld = r
        })
      )
      .mockResolvedValue("second run")
    render(pane(601))
    await waitFor(() => expect(mockWorkTaskDiff).toHaveBeenCalledWith(601))
    mockWorkTaskGet.mockResolvedValue({
      id: 601,
      worktree_folder_id: 910,
      run_seq: 2,
    })
    const listen = mockSubscribe.mock.calls.find(
      ([name]) => name === "task://changed"
    )
    expect(listen).toBeDefined()
    act(() => listen![1]({ kind: "upsert", id: 601 }))
    await screen.findByText("second run")
    await act(async () => resolveOld("stale first run"))
    expect(screen.queryByText("stale first run")).toBeNull()
    expect(screen.getByText("second run")).toBeInTheDocument()
  })
})
