import { cleanup, fireEvent, render, screen } from "@testing-library/react"
import { NextIntlClientProvider } from "next-intl"
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"

import enMessages from "@/i18n/messages/en.json"
import type { PersonalAgentSnapshot } from "@/lib/types"

const mocks = vi.hoisted(() => ({
  resume: vi.fn(),
  snapshot: null as unknown as PersonalAgentSnapshot,
}))

// The page's API surface, stood in for: the resume call is read, every
// other call is one that never answers.
vi.mock("@/lib/api", () => {
  const calls = new Map<string, unknown>()
  return new Proxy(
    {},
    {
      has: () => true,
      get: (_, name) => {
        if (name === "personalAgentResumeAutoCompact") return mocks.resume
        if (typeof name !== "string" || name === "then") return undefined
        if (!calls.has(name))
          calls.set(
            name,
            vi.fn(() => new Promise(() => {}))
          )
        return calls.get(name)
      },
    }
  )
})
vi.mock("@/contexts/personal-agent-context", () => ({
  usePersonalAgent: () => ({
    botId: 1,
    loading: false,
    rows: [],
    snapshot: mocks.snapshot,
  }),
  usePersonalAgentSwitch: () => ({ switching: false, to: null }),
  useBotId: () => 1,
}))
vi.mock("@/hooks/use-acp-agents", () => ({
  useAcpAgents: () => ({ agents: [] }),
}))
vi.mock("@/hooks/use-mobile", () => ({ useIsMobile: () => true }))
const { nothing } = vi.hoisted(() => ({ nothing: () => null }))
vi.mock("./message-list", () => ({ MessageList: nothing }))
vi.mock("./aux-panel", () => ({ PersonalAgentAuxPanel: nothing }))
vi.mock("./roster", () => ({
  PersonalAgentRoster: nothing,
  useRosterDialogs: () => ({}),
  useRosterUpkeep: () => {},
}))
vi.mock("./composer", () => ({ PersonalAgentComposer: nothing }))
vi.mock("./live-turn", () => ({ usePersonalAgentAttachment: () => {} }))
vi.mock("./activity-return-bar", () => ({ ActivityReturnBar: nothing }))
vi.mock("./history-search", () => ({
  HistorySearchButton: nothing,
  PersonalAgentHistorySearch: nothing,
}))
vi.mock("./settings/bot-page", () => ({ BotPage: nothing }))
vi.mock("./settings/identity-page", () => ({ IdentityPage: nothing }))
vi.mock("./settings/settings-view", () => ({ SettingsView: nothing }))
vi.mock("./work-drawer", () => ({ PersonalAgentWorkDrawer: nothing }))
vi.mock("./routine-editor", () => ({ RoutineEditor: nothing }))
vi.mock("./status-line", () => ({ StatusLine: nothing }))
vi.mock("./use-assistant-shortcuts", () => ({
  useAssistantShortcuts: () => {},
}))
vi.mock("./session-link", () => ({ useSessionLinkOpener: () => () => {} }))
vi.mock("./answer-bar", () => ({ useAnswerStanding: () => "unknown" }))
vi.mock("./chrome-actions", () => ({ PersonalAgentChromeActions: nothing }))
vi.mock("@/components/message/live-transcript-view", () => ({
  LiveTranscriptView: nothing,
}))
vi.mock("@/components/workbench/workbench-page-title", () => ({
  WorkbenchPageTitle: nothing,
}))

import { PersonalAgentPage } from "./personal-agent-page"

type PauseReason = "ineffective" | "failures"

function makeSnapshot(over: {
  paused: boolean
  reason?: PauseReason | null
  ended_at?: string | null
}): PersonalAgentSnapshot {
  return {
    agent: {
      id: 1,
      kind: "worker",
      name: "Nova",
      avatar: { kind: "face", shape: "ring", color: "black" },
      agent_type: "claude_code",
      work: null,
      workdir: "/pa/nova",
    },
    status: {
      engine: "here",
      configured: true,
      segment: {
        id: 5,
        seq: 2,
        agent_type: "claude_code",
        label_snapshot: { agent: "Claude Code", mode: null, options: [] },
        conversation_id: null,
        agent_session_id: null,
        start_reason: "manual",
        end_reason: null,
        pending_reason: null,
        started_at: "2026-12-10T09:00:00Z",
        ended_at: over.ended_at ?? null,
        handoff_size: null,
        handoff_trimmed: false,
        compactions_auto: 0,
        compactions_manual: 0,
        compactions_agent: 0,
        auto_compact_paused: over.paused,
        paused_reason: over.reason ?? null,
      },
      connection_id: null,
      connected: true,
      turn: null,
      usage: { percent: 42, used: null, size: null, source: "live" },
      auto_compact_percent: 50,
      compact_command: "compact",
      last_check: null,
      last_compaction: null,
      queued_messages: 0,
      pending_events: 0,
      unseen: 0,
      dispatch_running: 0,
      dispatch_queued: 0,
      dispatch_limit: 3,
      pending_permission: false,
      pending_question: false,
      last_error: null,
      workdir: null,
      live_reply: null,
    },
    account: {
      prefs: {},
      automation_level: "standard",
      disturb_level: "standard",
    },
  } as unknown as PersonalAgentSnapshot
}

function draw() {
  return render(
    <NextIntlClientProvider locale="en" messages={enMessages}>
      <PersonalAgentPage />
    </NextIntlClientProvider>
  )
}

const PAUSED = "Auto-compaction paused for this session"

beforeEach(() => {
  mocks.resume.mockReset()
  mocks.resume.mockResolvedValue(undefined)
})

afterEach(cleanup)

describe("compaction pause on the assistant's page", () => {
  it("says the pause where the conversation is read, not only in stats", () => {
    mocks.snapshot = makeSnapshot({ paused: true, reason: "failures" })
    draw()
    expect(screen.getByText(PAUSED)).toBeTruthy()
    expect(
      screen.getByText(
        "Two compactions in a row failed, so codeg paused it for this session."
      )
    ).toBeTruthy()
  })

  it("resumes the assistant from the page", () => {
    mocks.snapshot = makeSnapshot({ paused: true })
    draw()
    fireEvent.click(screen.getByRole("button", { name: /resume/i }))
    expect(mocks.resume).toHaveBeenCalledWith(1)
  })

  it("does not show a closed segment's pause", () => {
    mocks.snapshot = makeSnapshot({
      paused: true,
      reason: "failures",
      ended_at: "2026-12-10T10:00:00Z",
    })
    draw()
    expect(screen.queryByText(PAUSED)).toBeNull()
  })

  it("does not show a pause when the segment is not paused", () => {
    mocks.snapshot = makeSnapshot({ paused: false })
    draw()
    expect(screen.queryByText(PAUSED)).toBeNull()
  })
})
