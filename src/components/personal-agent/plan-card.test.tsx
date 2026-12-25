/**
 * A plan's card (7.6): its steps, who carries each out, what each waits for
 * and how far it got; [Start] [Change] [Cancel] while shown first, [Stop]
 * [Change] while running, [Go on] with each step under way cancelable once
 * stopped; the changes with [Undo].
 */
import { cleanup, fireEvent, render, screen } from "@testing-library/react"
import { NextIntlClientProvider } from "next-intl"
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"

import enMessages from "@/i18n/messages/en.json"
import type { PlanStepView, PlanView, TimelineRow } from "@/lib/types"
import { usePersonalAgentActivity } from "@/stores/personal-agent-activity-store"
import { usePersonalAgentUi } from "@/stores/personal-agent-ui-store"

const api = vi.hoisted(() => ({
  personalAgentNoticeAct: vi.fn(async () => ({})),
}))
vi.mock("@/lib/api", () => api)
vi.mock("@/contexts/personal-agent-context", () => ({
  useBotId: () => null,
}))

import { buildMessageItems, type MessageItem } from "./message-items"
import { waitsForOwner } from "./message-list"
import { PlanCard, planOf, stepWord } from "./plan-card"
import { PageScopeContext, type PageScope } from "./shared"

function step(seq: number, over: Partial<PlanStepView> = {}): PlanStepView {
  return {
    seq,
    title: `Step ${seq}`,
    target_kind: "bot",
    target_id: 2,
    target_name: "Dev",
    face: { id: 2, name: "Dev", avatar: null, kind: "worker" },
    mode: null,
    project_id: null,
    project_name: null,
    deliverable: null,
    prompt: `Do ${seq}.`,
    done_when: null,
    depends_on: [],
    state: "pending",
    confirmed: true,
    ready: false,
    ladder: null,
    dispatch_id: null,
    message_id: null,
    work_task_id: null,
    conversation_id: null,
    conversation_folder_id: null,
    result: null,
    error: null,
    started_at: null,
    ended_at: null,
    ...over,
  }
}

function crossTaskStep(
  seq: number,
  over: Partial<PlanStepView> = {}
): PlanStepView {
  return step(seq, {
    target_kind: "bot",
    target_name: "Dev",
    mode: "task",
    project_id: 1,
    project_name: "codeg",
    deliverable: "change",
    agent_type: "codex",
    work_model: "gpt-5.4",
    ...over,
  })
}

function plan(over: Partial<PlanView> = {}): PlanView {
  return {
    id: 5,
    title: "Split the parser",
    goal: "A faster parser.",
    state: "running",
    stuck_reason: null,
    steps: [
      step(1, { state: "done", ready: true, result: "Slow: the tokenizer." }),
      step(2, {
        state: "running",
        ready: true,
        depends_on: [1],
        target_kind: "self",
        target_id: 3,
        target_name: "Nova",
        mode: "task",
        project_id: 1,
        project_name: "codeg",
        deliverable: "change",
        ladder: "checking",
        dispatch_id: 12,
      }),
      step(3, { depends_on: [1, 2] }),
    ],
    changes: [],
    done: 1,
    total: 3,
    created_at: "2026-11-14T01:00:00Z",
    started_at: "2026-11-14T01:00:00Z",
    ended_at: null,
    ...over,
  }
}

function card(p: PlanView): TimelineRow {
  return {
    id: 41,
    segment_id: 1,
    batch_id: 7,
    kind: "notice",
    status: null,
    body: `Plan #${p.id} "${p.title}"`,
    data: { notice: "plan", state: p.state, plan: p },
    dispatch_id: null,
    ref_id: "9",
    reply_to: null,
    read_at: null,
    event_id: null,
    seen_at: null,
    created_at: "2026-11-14T01:00:00Z",
    updated_at: "2026-11-14T01:00:00Z",
  }
}

const onQuote = vi.fn()
const scope: PageScope = {
  readOnly: false,
  agentName: "Aide",
  liveRowId: null,
  connectionId: null,
  agentType: null,
  onQuote,
  jumpTo: vi.fn(),
  rowsById: new Map(),
}

function draw(row: TimelineRow) {
  const item = buildMessageItems([row]).find((i) => i.kind === "notice")
  if (!item) throw new Error("no notice item")
  return render(
    <NextIntlClientProvider locale="en" messages={enMessages}>
      <PageScopeContext.Provider value={scope}>
        <PlanCard item={item as Extract<MessageItem, { kind: "notice" }>} />
      </PageScopeContext.Provider>
    </NextIntlClientProvider>
  )
}

function acts(container: HTMLElement): string[] {
  return Array.from(container.querySelectorAll("[data-pa-plan-act]")).map(
    (b) => b.getAttribute("data-pa-plan-act") ?? ""
  )
}

beforeEach(() => {
  api.personalAgentNoticeAct.mockClear()
  onQuote.mockClear()
})
afterEach(() => {
  cleanup()
  usePersonalAgentActivity.setState({ reads: {} })
  usePersonalAgentUi.setState({ work: null, workOpen: false })
})

describe("the plan card", () => {
  it("lists the steps with who, what they wait for and where they stand", () => {
    const { container } = draw(card(plan()))
    expect(screen.getByText("Split the parser")).toBeTruthy()
    expect(screen.getByText("1/3 steps")).toBeTruthy()
    const states = Array.from(
      container.querySelectorAll("[data-pa-plan-step]")
    ).map((li) => li.getAttribute("data-pa-plan-step-state"))
    expect(states).toEqual(["done", "running", "pending"])
    // A running step says where its work stands on the ladder.
    const two = container.querySelector("[data-pa-plan-step='2']")!
    expect(two.textContent).toContain("Being checked")
    expect(two.textContent).toContain("Kanban task · codeg")
    // Its own step: "itself", not its name; another's, by name.
    expect(
      two
        .querySelector("[data-pa-plan-step-who]")
        ?.getAttribute("data-pa-plan-step-who")
    ).toBe("self")
    expect(two.querySelector("[data-pa-plan-step-who]")?.textContent).toBe(
      "itself"
    )
    expect(two.textContent).toContain("after step 1")
    const three = container.querySelector("[data-pa-plan-step='3']")!
    expect(three.textContent).toContain("after step 1, 2")
    expect(three.textContent).toContain("waits for its steps")
    expect(screen.getByText("Slow: the tokenizer.")).toBeTruthy()
    // What a step is to do opens on a click.
    expect(screen.queryByText("Do 3.")).toBeNull()
    fireEvent.click(screen.getByText("Step 3"))
    expect(screen.getByText("Do 3.")).toBeTruthy()
  })

  it("shown first, it starts on Start; Change quotes the card", () => {
    const { container } = draw(card(plan({ state: "draft", done: 0 })))
    expect(acts(container)).toEqual(["start", "change", "cancel"])
    // The card's buttons on its last band, a step's own on its line.
    expect(
      container.querySelectorAll("[data-pa-sheet-actions] [data-pa-plan-act]")
    ).toHaveLength(3)
    // A card of its own: no bubble round it.
    const sheet = screen.getByText("Start").closest("[data-pa-card-message]")!
    expect(sheet).not.toBeNull()
    expect(sheet.closest(".pa-agent-bubble")).toBeNull()
    // How far it got, as a bar under its title.
    expect(sheet.querySelector("[data-pa-plan-progress]")).not.toBeNull()
    fireEvent.click(screen.getByText("Start"))
    expect(api.personalAgentNoticeAct).toHaveBeenCalledWith(9, "start", null)
    fireEvent.click(screen.getByText("Change"))
    expect(onQuote).toHaveBeenCalledWith(41)
  })

  it("running it stops; stopped it goes on and a step under way can be canceled", () => {
    const running = draw(card(plan()))
    expect(acts(running.container)).toEqual(["stop", "change"])
    cleanup()
    const { container } = draw(card(plan({ state: "stopped" })))
    expect(acts(container)).toEqual([
      "cancel_step:2",
      "start",
      "change",
      "cancel",
    ])
    expect(screen.getByText("Go on")).toBeTruthy()
    fireEvent.click(
      container.querySelector("[data-pa-plan-act='cancel_step:2']")!
    )
    expect(api.personalAgentNoticeAct).toHaveBeenCalledWith(
      9,
      "cancel_step:2",
      null
    )
  })

  it("a step the owner confirms first has Confirm, and the card waits for them", () => {
    const p = plan({
      steps: [
        step(1, { state: "done", ready: true }),
        step(2, { ready: true, confirmed: false, depends_on: [1] }),
      ],
      total: 2,
    })
    const { container } = draw(card(p))
    expect(stepWord(p.steps[1])).toBe("confirm")
    expect(acts(container)).toContain("confirm:2")
    expect(waitsForOwner(card(p))).toBe(true)
    expect(waitsForOwner(card(plan()))).toBe(false)
    expect(waitsForOwner(card(plan({ state: "stuck" })))).toBe(true)
    expect(waitsForOwner(card(plan({ state: "draft" })))).toBe(true)
  })

  it("a step sent back for a new config says why above its Confirm", () => {
    const why =
      "step 2 was approved on Dev's work config, and that config has changed since: it was not started. Confirm it again to run it on the new one."
    const p = plan({
      steps: [
        step(1, { state: "done", ready: true }),
        step(2, {
          ready: true,
          confirmed: false,
          depends_on: [1],
          error: why,
        }),
      ],
      total: 2,
    })
    const { container } = draw(card(p))
    expect(screen.getByText(why)).toBeTruthy()
    expect(acts(container)).toContain("confirm:2")
  })

  it("ignored as it stands, its buttons and its steps' fold away together", () => {
    usePersonalAgentActivity.setState({
      reads: {
        primary: {
          bot: null,
          at: 1,
          view: { capabilities: ["card_ignore"], ignored_cards: [41] } as never,
        },
      },
    })
    const p = plan({
      steps: [
        step(1, { state: "done", ready: true }),
        step(2, { ready: true, confirmed: false, depends_on: [1] }),
      ],
      total: 2,
    })
    const { container } = draw(card(p))
    expect(acts(container)).toEqual([])
    const fold = screen.getByRole("button", { name: "Ignored" })
    fireEvent.click(fold)
    expect(acts(container)).toContain("confirm:2")
    expect(acts(container)).toContain("stop")
    fireEvent.click(fold)
    expect(acts(container)).toEqual([])
  })

  it("stuck, it says on which step; done, it has nothing to press", () => {
    const stuck = plan({
      state: "stuck",
      steps: [
        step(1, { state: "failed", error: "boom" }),
        step(2, { depends_on: [1] }),
      ],
    })
    draw(card(stuck))
    expect(screen.getByText(/Stuck on step 1 “Step 1”: it failed/)).toBeTruthy()
    expect(screen.getByText("boom")).toBeTruthy()
    cleanup()
    const { container } = draw(card(plan({ state: "done", done: 3 })))
    expect(acts(container)).toEqual([])
  })

  it("lists the changes, with Undo where a step it touched has not started", () => {
    const p = plan({
      changes: [
        {
          index: 0,
          at: "2026-11-14T02:00:00Z",
          by: "assistant",
          items: [
            {
              kind: "changed",
              seq: 3,
              title: "Step 3",
              fields: ["prompt", "who"],
            },
            { kind: "added", seq: 4, title: "Release" },
          ],
          reason: "the owner asked",
          undoable: true,
          undone: false,
          kept: [],
        },
        {
          index: 1,
          at: "2026-11-14T03:00:00Z",
          by: "assistant",
          items: [{ kind: "removed", seq: 5, title: "Old" }],
          reason: null,
          undoable: false,
          undone: true,
          kept: [6],
        },
      ],
    })
    const { container } = draw(card(p))
    const first = container.querySelector("[data-pa-plan-change='0']")!
    expect(first.textContent).toContain(
      "changed step 3 “Step 3”: what to do, who does it, added step 4 “Release”"
    )
    expect(first.textContent).toContain("the owner asked")
    fireEvent.click(container.querySelector("[data-pa-plan-undo='0']")!)
    expect(api.personalAgentNoticeAct).toHaveBeenCalledWith(9, "undo:0", null)
    const second = container.querySelector("[data-pa-plan-change='1']")!
    expect(second.textContent).toContain("step 6 had started and kept it")
    expect(container.querySelector("[data-pa-plan-undo='1']")).toBeNull()
  })

  it("reads only what is a plan", () => {
    expect(planOf(null)).toBeNull()
    expect(planOf({ id: 1, title: "x", state: "weird", steps: [] })).toBeNull()
    expect(
      planOf({ id: 1, title: "x", state: "done", steps: [] })?.changes
    ).toEqual([])
  })

  it("shows self and cross-assistant task, session, chat, and pure message inquiry shapes", () => {
    const p = plan({
      state: "draft",
      done: 0,
      total: 6,
      steps: [
        step(1, {
          target_kind: "self",
          target_id: 1,
          target_name: "Aide",
          mode: "task",
          project_id: 1,
          project_name: "codeg",
          deliverable: "change",
          agent_type: "codex",
          work_model: "gpt-5.4",
          ready: true,
          confirmed: false,
        }),
        crossTaskStep(2, {
          target_id: 2,
          project_id: 2,
          project_name: "api-svc",
          ready: true,
          confirmed: false,
        }),
        crossTaskStep(3, {
          target_id: 3,
          target_name: "Reviewer",
          project_id: 2,
          project_name: "api-svc",
          deliverable: "report",
          agent_type: "claude_code",
          work_model: "claude-sonnet-4",
          ready: true,
          confirmed: false,
        }),
        step(4, {
          target_kind: "bot",
          target_id: 4,
          target_name: "Inspector",
          mode: "session",
          project_id: 3,
          project_name: "docs-site",
          deliverable: null,
          agent_type: "claude_code",
          work_model: "claude-opus-4",
          ready: true,
          confirmed: false,
        }),
        step(5, {
          target_kind: "bot",
          target_id: 5,
          target_name: "Advisor",
          mode: "chat",
          project_id: null,
          project_name: null,
          deliverable: null,
          agent_type: "codex",
          work_model: "gpt-5.4",
          ready: true,
          confirmed: false,
        }),
        step(6, {
          target_kind: "bot",
          target_id: 6,
          target_name: "Ops",
          mode: null,
          project_id: null,
          project_name: null,
          deliverable: null,
        }),
      ],
    })
    const { container } = draw(card(p))

    const s1 = container.querySelector("[data-pa-plan-step='1']")!
    expect(s1.querySelector("[data-pa-plan-step-who]")?.textContent).toBe(
      "itself"
    )
    expect(s1.textContent).toContain("Kanban task · codeg")
    expect(s1.textContent).toContain("isolated worktree")
    expect(s1.textContent).toContain("Code change")
    expect(s1.textContent).toContain("Work Agent: Codex")
    expect(s1.textContent).toContain("Model: gpt-5.4")

    const s2 = container.querySelector("[data-pa-plan-step='2']")!
    expect(s2.querySelector("[data-pa-plan-step-who]")?.textContent).toBe("Dev")
    expect(s2.textContent).toContain("Kanban task · api-svc")
    expect(s2.textContent).toContain("isolated worktree")
    expect(s2.textContent).toContain("Code change")
    expect(s2.textContent).toContain("Work Agent: Codex")
    expect(s2.textContent).toContain("Model: gpt-5.4")

    const s3 = container.querySelector("[data-pa-plan-step='3']")!
    expect(s3.querySelector("[data-pa-plan-step-who]")?.textContent).toBe(
      "Reviewer"
    )
    expect(s3.textContent).toContain("Kanban task · api-svc")
    expect(s3.textContent).toContain("isolated worktree")
    expect(s3.textContent).toContain("Report")
    expect(s3.textContent).toContain("Work Agent: Claude Code")
    expect(s3.textContent).toContain("Model: claude-sonnet-4")

    const s4 = container.querySelector("[data-pa-plan-step='4']")!
    expect(s4.querySelector("[data-pa-plan-step-who]")?.textContent).toBe(
      "Inspector"
    )
    expect(s4.textContent).toContain("Work session · docs-site")
    expect(s4.textContent).toContain("current checkout")
    expect(s4.textContent).toContain("Work Agent: Claude Code")
    expect(s4.textContent).toContain("Model: claude-opus-4")
    expect(s4.textContent).not.toContain("isolated worktree")
    expect(s4.textContent).not.toContain("Code change")

    const s5 = container.querySelector("[data-pa-plan-step='5']")!
    expect(s5.querySelector("[data-pa-plan-step-who]")?.textContent).toBe(
      "Advisor"
    )
    expect(s5.textContent).toContain("Chat")
    expect(s5.textContent).toContain("no project")
    expect(s5.textContent).toContain("Work Agent: Codex")
    expect(s5.textContent).toContain("Model: gpt-5.4")
    expect(s5.textContent).not.toContain("isolated worktree")
    expect(s5.textContent).not.toContain("current checkout")

    const s6 = container.querySelector("[data-pa-plan-step='6']")!
    expect(s6.querySelector("[data-pa-plan-step-who]")?.textContent).toBe("Ops")
    expect(s6.textContent).toContain("Message inquiry")
    expect(s6.textContent).not.toContain("Kanban task")
    expect(s6.textContent).not.toContain("Work session")
    expect(s6.textContent).not.toContain("isolated worktree")
    expect(s6.textContent).not.toContain("Work Agent:")
  })

  it("renders Unknown for missing historical work metadata and never leaks sensitive config", () => {
    const p = plan({
      state: "draft",
      done: 0,
      total: 2,
      steps: [
        crossTaskStep(1, {
          project_id: 9,
          project_name: null,
          deliverable: null,
          agent_type: undefined,
          work_model: null,
          work_instructions: "SECRET_PRIVATE_INSTRUCTIONS",
          raw_config: '{"api_key":"sk-secret-123"}',
          env: { SECRET_TOKEN: "tok-999" },
        } as unknown as Partial<PlanStepView>),
        step(2, {
          target_kind: "bot",
          target_name: "Inspector",
          mode: "session",
          project_id: 10,
          project_name: null,
          deliverable: null,
          agent_type: undefined,
        }),
      ],
    })
    const { container } = draw(card(p))

    const s1 = container.querySelector("[data-pa-plan-step='1']")!
    expect(s1.textContent).toContain("Kanban task · Unknown")
    expect(s1.textContent).toContain("isolated worktree")
    expect(s1.textContent).toContain("Deliverable: Unknown")
    expect(s1.textContent).toContain("Work Agent: Unknown")
    expect(s1.textContent).toContain("Model: Unknown")
    expect(container.textContent).not.toContain("SECRET_PRIVATE_INSTRUCTIONS")
    expect(container.textContent).not.toContain("sk-secret-123")
    expect(container.textContent).not.toContain("tok-999")
    expect(container.textContent).not.toContain("api_key")

    const s2 = container.querySelector("[data-pa-plan-step='2']")!
    expect(s2.textContent).toContain("Work session · Unknown")
    expect(s2.textContent).toContain("current checkout")
    expect(s2.textContent).toContain("Work Agent: Unknown")
    expect(s2.textContent).toContain("Model: Unknown")
  })

  it("shows re-confirmation reason and safe config change summary above Confirm", () => {
    const why =
      "step 2 was approved on Dev's work config, and that config has changed since."
    const summary = "Work Agent: Claude Code → Codex; Model: sonnet → gpt-5.4"
    const p = plan({
      steps: [
        step(1, { state: "done", ready: true }),
        crossTaskStep(2, {
          ready: true,
          confirmed: false,
          depends_on: [1],
          error: why,
          work_change_summary: summary,
          work_instructions: "PRIVATE_SYSTEM_PROMPT",
        } as unknown as Partial<PlanStepView>),
      ],
      total: 2,
    })
    const { container } = draw(card(p))

    const reasonEl = screen.getByText(why)
    const summaryEl = screen.getByText(`Config change: ${summary}`)
    const confirmBtn = container.querySelector(
      "[data-pa-plan-act='confirm:2']"
    )!
    expect(reasonEl).toBeTruthy()
    expect(summaryEl).toBeTruthy()
    expect(confirmBtn).toBeTruthy()
    expect(
      reasonEl.compareDocumentPosition(confirmBtn) &
        Node.DOCUMENT_POSITION_FOLLOWING
    ).toBeTruthy()
    expect(
      summaryEl.compareDocumentPosition(confirmBtn) &
        Node.DOCUMENT_POSITION_FOLLOWING
    ).toBeTruthy()
    expect(container.textContent).not.toContain("PRIVATE_SYSTEM_PROMPT")
  })

  it("opens the exact project work for same-name projects by project_id and work_task_id", () => {
    const p = plan({
      state: "running",
      done: 0,
      total: 2,
      steps: [
        crossTaskStep(1, {
          project_id: 101,
          project_name: "same-repo",
          work_model: undefined,
          state: "running",
          ready: true,
          dispatch_id: 501,
          work_task_id: 11,
        }),
        crossTaskStep(2, {
          project_id: 202,
          project_name: "same-repo",
          work_model: undefined,
          state: "running",
          ready: true,
          dispatch_id: 502,
          work_task_id: 22,
        }),
      ],
    })
    const { container } = draw(card(p))

    const openButtons = Array.from(container.querySelectorAll("button")).filter(
      (btn) => btn.textContent === "Open"
    )
    expect(openButtons).toHaveLength(2)

    fireEvent.click(openButtons[0])
    expect(usePersonalAgentUi.getState().workOpen).toBe(true)
    expect(usePersonalAgentUi.getState().work).toMatchObject({
      folderId: 101,
      workTaskId: 11,
      dispatchId: 501,
    })

    fireEvent.click(openButtons[1])
    expect(usePersonalAgentUi.getState().workOpen).toBe(true)
    expect(usePersonalAgentUi.getState().work).toMatchObject({
      folderId: 202,
      workTaskId: 22,
      dispatchId: 502,
    })
  })

  it("forwards plan.approval_version on start (Draft & Stopped) and step.approval_version on confirm (not work_snapshot_hash)", async () => {
    const p = plan({
      state: "draft",
      done: 0,
      total: 2,
      approval_version: "plan-av-draft-v1",
      steps: [
        crossTaskStep(1, {
          work_snapshot_hash: "hash-step-1",
          approval_version: "step-av-1",
          ready: true,
          confirmed: false,
        }),
        step(2, {
          target_kind: "bot",
          target_name: "Reviewer",
          mode: "chat",
          agent_type: "claude_code",
          work_model: "claude-sonnet-4",
          work_snapshot_hash: "hash-step-2",
          approval_version: "step-av-2",
          ready: true,
          confirmed: false,
        }),
      ],
    })
    const { container } = draw(card(p))

    fireEvent.click(container.querySelector("[data-pa-plan-act='confirm:2']")!)
    expect(api.personalAgentNoticeAct).toHaveBeenLastCalledWith(
      9,
      "confirm:2",
      null,
      undefined,
      null,
      "step-av-2"
    )
    await vi.waitFor(() => {
      expect(
        container
          .querySelector("[data-pa-plan-act='start']")
          ?.hasAttribute("disabled")
      ).toBe(false)
    })

    fireEvent.click(container.querySelector("[data-pa-plan-act='start']")!)
    expect(api.personalAgentNoticeAct).toHaveBeenLastCalledWith(
      9,
      "start",
      null,
      undefined,
      null,
      "plan-av-draft-v1"
    )

    cleanup()
    const stoppedPlan = plan({
      state: "stopped",
      done: 0,
      total: 1,
      approval_version: "plan-av-stopped-v2",
      steps: [
        step(1, {
          target_kind: "bot",
          target_name: "Dev",
          mode: "chat",
          agent_type: "codex",
          work_model: "gpt-5.4",
          work_snapshot_hash: "hash-step-1",
          approval_version: "step-av-1",
          state: "stopped",
          ready: true,
          confirmed: true,
        }),
      ],
    })
    const stopped = draw(card(stoppedPlan))
    fireEvent.click(
      stopped.container.querySelector("[data-pa-plan-act='start']")!
    )
    expect(api.personalAgentNoticeAct).toHaveBeenLastCalledWith(
      9,
      "start",
      null,
      undefined,
      null,
      "plan-av-stopped-v2"
    )
  })

  it("renders pinned base branch, short SHA, and dirty checkout warning when present", () => {
    const p = plan({
      state: "draft",
      done: 0,
      total: 2,
      steps: [
        crossTaskStep(1, {
          base_branch: "main",
          base_sha: "abcdef1234567890",
          base_dirty: true,
          ready: true,
          confirmed: false,
        }),
        crossTaskStep(2, {
          base_branch: "feature-x",
          base_sha: "9876543210fedcba",
          base_dirty: false,
          ready: true,
          confirmed: false,
        }),
      ],
    })
    const { container } = draw(card(p))

    const s1 = container.querySelector("[data-pa-plan-step='1']")!
    expect(s1.querySelector("[data-pa-plan-step-baseline]")?.textContent).toBe(
      "Base: main @ abcdef1"
    )
    expect(s1.querySelector("[data-pa-plan-step-dirty]")?.textContent).toBe(
      "Uncommitted changes in main checkout will not enter the new worktree"
    )

    const s2 = container.querySelector("[data-pa-plan-step='2']")!
    expect(s2.querySelector("[data-pa-plan-step-baseline]")?.textContent).toBe(
      "Base: feature-x @ 9876543"
    )
    expect(s2.querySelector("[data-pa-plan-step-dirty]")).toBeNull()
  })
})
