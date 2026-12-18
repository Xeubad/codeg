import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react"
import { NextIntlClientProvider } from "next-intl"
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"

import enMessages from "@/i18n/messages/en.json"
import type {
  PersonalAgentSnapshot,
  PersonalAgentStatus,
  SegmentInfo,
} from "@/lib/types"

const api = vi.hoisted(() => ({
  personalAgentResumeAutoCompact: vi.fn(),
}))
vi.mock("@/lib/api", () => api)
const ctx = vi.hoisted(() => ({ botId: 7 as number | null }))
vi.mock("@/contexts/personal-agent-context", () => ({
  useBotId: () => ctx.botId,
}))
const toast = vi.hoisted(() => ({ error: vi.fn() }))
vi.mock("sonner", () => ({ toast }))

import { ContextSection } from "./context-section"

function segment(over: Partial<SegmentInfo> = {}): SegmentInfo {
  return {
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
    ended_at: null,
    handoff_size: null,
    handoff_trimmed: false,
    compactions_auto: 0,
    compactions_manual: 0,
    compactions_agent: 0,
    auto_compact_paused: false,
    ...over,
  }
}

type LastCompaction = NonNullable<PersonalAgentStatus["last_compaction"]>

function snapshot(
  over: {
    seg?: SegmentInfo | null
    last?: LastCompaction | null
    threshold?: number
  } = {}
): PersonalAgentSnapshot {
  return {
    agent: null,
    status: {
      engine: "here",
      configured: true,
      segment: over.seg === undefined ? segment() : over.seg,
      connection_id: null,
      connected: true,
      turn: null,
      usage: { percent: 42, used: null, size: null, source: "live" },
      auto_compact_percent: over.threshold ?? 50,
      compact_command: "compact",
      last_check: null,
      last_compaction: over.last ?? null,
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

function draw(snap: PersonalAgentSnapshot, readOnly = false) {
  return render(
    <NextIntlClientProvider locale="en" messages={enMessages}>
      <ContextSection snapshot={snap} readOnly={readOnly} />
    </NextIntlClientProvider>
  )
}

const PAUSED = "Auto-compaction paused for this session"

beforeEach(() => {
  ctx.botId = 7
  api.personalAgentResumeAutoCompact.mockReset()
  api.personalAgentResumeAutoCompact.mockResolvedValue(undefined)
  toast.error.mockReset()
})

afterEach(cleanup)

describe("ContextSection pause banner", () => {
  it("shows the pause and its named reason for an open segment", () => {
    const { container } = draw(
      snapshot({
        seg: segment({ auto_compact_paused: true, paused_reason: "failures" }),
      })
    )
    expect(screen.getByText(PAUSED)).toBeTruthy()
    expect(
      screen.getByText(
        "Two compactions in a row failed, so codeg paused it for this session."
      )
    ).toBeTruthy()
    expect(
      container.querySelector("[data-pa-context-pause-reason]")
    ).toBeTruthy()
  })

  it("derives the reason from a failed automatic compaction on old data", () => {
    draw(
      snapshot({
        seg: segment({ auto_compact_paused: true, compactions_auto: 2 }),
        last: {
          at: "2026-12-10T09:10:00Z",
          initiator: "auto",
          status: "failed",
          before_percent: 82,
          after_percent: null,
        },
      })
    )
    expect(
      screen.getByText(
        "Two compactions in a row failed, so codeg paused it for this session."
      )
    ).toBeTruthy()
  })

  it("derives an ineffective pause from past automatic compactions", () => {
    draw(
      snapshot({
        seg: segment({ auto_compact_paused: true, compactions_auto: 2 }),
      })
    )
    expect(
      screen.getByText(
        "Two compactions in a row freed little context, so codeg paused it for this session."
      )
    ).toBeTruthy()
  })

  it("says nothing rather than guess when no reason is known", () => {
    const { container } = draw(
      snapshot({ seg: segment({ auto_compact_paused: true }) })
    )
    expect(screen.getByText(PAUSED)).toBeTruthy()
    expect(container.querySelector("[data-pa-context-pause-reason]")).toBeNull()
  })

  it("does not show a closed segment's pause", () => {
    draw(
      snapshot({
        seg: segment({
          auto_compact_paused: true,
          paused_reason: "failures",
          ended_at: "2026-12-10T10:00:00Z",
        }),
      })
    )
    expect(screen.queryByText(PAUSED)).toBeNull()
  })

  it("does not show a pause when neither segment nor compaction paused", () => {
    draw(snapshot())
    expect(screen.queryByText(PAUSED)).toBeNull()
  })
})

describe("ContextSection resume", () => {
  it("resumes the assistant the page shows", () => {
    draw(snapshot({ seg: segment({ auto_compact_paused: true }) }))
    fireEvent.click(screen.getByRole("button", { name: /resume/i }))
    expect(api.personalAgentResumeAutoCompact).toHaveBeenCalledWith(7)
  })

  it("resumes the primary assistant with null", () => {
    ctx.botId = null
    draw(snapshot({ seg: segment({ auto_compact_paused: true }) }))
    fireEvent.click(screen.getByRole("button", { name: /resume/i }))
    expect(api.personalAgentResumeAutoCompact).toHaveBeenCalledWith(null)
  })

  it("is disabled with an explanation in a read-only host", () => {
    draw(snapshot({ seg: segment({ auto_compact_paused: true }) }), true)
    const button = screen.getByRole("button", { name: /resume/i })
    expect(button).toBeDisabled()
    expect(button.getAttribute("title")).toBe(
      "Resume it from the codeg process that runs this assistant."
    )
    fireEvent.click(button)
    expect(api.personalAgentResumeAutoCompact).not.toHaveBeenCalled()
  })

  it("takes one click per assistant while the request is in flight", async () => {
    let resolve!: () => void
    api.personalAgentResumeAutoCompact.mockReturnValue(
      new Promise<void>((r) => (resolve = r))
    )
    draw(snapshot({ seg: segment({ auto_compact_paused: true }) }))
    const button = screen.getByRole("button", { name: /resume/i })
    fireEvent.click(button)
    await waitFor(() => expect(button.getAttribute("aria-busy")).toBe("true"))
    fireEvent.click(button)
    expect(api.personalAgentResumeAutoCompact).toHaveBeenCalledTimes(1)
    resolve()
  })

  it("keeps the pause and says why when resuming fails", async () => {
    api.personalAgentResumeAutoCompact.mockRejectedValue(new Error("offline"))
    draw(snapshot({ seg: segment({ auto_compact_paused: true }) }))
    fireEvent.click(screen.getByRole("button", { name: /resume/i }))
    await waitFor(() => expect(toast.error).toHaveBeenCalled())
    expect(screen.getByText(PAUSED)).toBeTruthy()
  })
})

describe("ContextSection compaction line", () => {
  it("marks a failed compaction and says no reading followed", () => {
    draw(
      snapshot({
        last: {
          at: "2026-12-10T09:10:00Z",
          initiator: "auto",
          status: "failed",
          before_percent: 82,
          after_percent: null,
        },
      })
    )
    const line = screen.getByText(/Last tidied/)
    expect(line.className).toContain("text-destructive")
    expect(screen.getByText(/no reading after it/)).toBeTruthy()
  })

  it("says the reading after a compaction is still pending", () => {
    draw(
      snapshot({
        last: {
          at: "2026-12-10T09:10:00Z",
          initiator: "auto",
          status: "ok",
          before_percent: 82,
          after_percent: null,
        },
      })
    )
    expect(screen.getByText(/reading after it pending/)).toBeTruthy()
  })

  it("shows the before and after range once the reading lands", () => {
    draw(
      snapshot({
        last: {
          at: "2026-12-10T09:10:00Z",
          initiator: "auto",
          status: "ok",
          before_percent: 82,
          after_percent: 31,
        },
      })
    )
    expect(screen.getByText(/82% → 31%/)).toBeTruthy()
    expect(screen.queryByText(/reading after it pending/)).toBeNull()
  })
})
