import { act, render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { NextIntlClientProvider } from "next-intl"
import { beforeEach, describe, expect, it, vi } from "vitest"

import enMessages from "@/i18n/messages/en.json"

const mocks = vi.hoisted(() => ({
  shellCalls: [] as string[],
  quickActionsRendered: 0,
}))

vi.mock("@/lib/transport", () => ({
  isDesktop: () => true,
  getShellTransport: () => ({
    call: async (command: string) => {
      mocks.shellCalls.push(command)
      throw new Error(`unexpected shell call: ${command}`)
    },
    subscribe: async () => () => {},
  }),
}))

vi.mock("@/components/layout/quick-actions-menu", () => ({
  useQuickActions: () => ({}),
  QuickActionsItems: () => {
    mocks.quickActionsRendered += 1
    return <div data-testid="quick-actions-items">QUICK-ACTIONS</div>
  },
  QuickActionsDialogs: () => null,
}))

import { StatusBarQuickActions } from "./status-bar-quick-actions"

function mount() {
  return render(
    <NextIntlClientProvider locale="en" messages={enMessages}>
      <StatusBarQuickActions />
    </NextIntlClientProvider>
  )
}

beforeEach(() => {
  mocks.shellCalls.length = 0
  mocks.quickActionsRendered = 0
})

describe("StatusBarQuickActions (desktop local path)", () => {
  it("keeps the quick actions launcher without any SRN account entry", async () => {
    mount()
    expect(document.querySelector("[data-srn-status]")).toBeNull()
    const trigger = document.querySelector(
      "[data-quick-actions-status]"
    ) as HTMLElement
    expect(trigger).not.toBeNull()
    expect(trigger.getAttribute("aria-label")).toBeTruthy()

    await userEvent.click(trigger)
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 0))
    })
    expect(await screen.findByTestId("quick-actions-items")).toBeInTheDocument()
  })

  it("never calls any srn_* command or keychain-backed account API", () => {
    mount()
    expect(mocks.shellCalls).toEqual([])
    expect(mocks.quickActionsRendered).toBe(0)
  })
})
