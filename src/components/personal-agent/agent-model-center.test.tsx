import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react"
import { NextIntlClientProvider } from "next-intl"
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"

import enMessages from "@/i18n/messages/en.json"
import type {
  EffectiveModelPolicy,
  ModelPolicyOverview,
  PolicyEntrySummary,
  PolicyRowView,
} from "@/lib/types"

const api = vi.hoisted(() => ({
  modelPolicyOverview: vi.fn(),
  modelPolicyUpsert: vi.fn(),
  modelPolicyDelete: vi.fn(),
  modelPolicyResolveEffective: vi.fn(),
}))

vi.mock("@/lib/api", () => api)
vi.mock("sonner", () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
  },
}))

import { AgentModelCenter } from "./agent-model-center"

function makeEffective(
  over: Partial<EffectiveModelPolicy> = {}
): EffectiveModelPolicy {
  return {
    purpose: "work",
    configured: true,
    winning_scope: "project_default",
    mode: "fixed",
    executor_agent_type: "claude_code",
    channel_kind: "direct_provider",
    provider_id: 10,
    provider_name: "DeepSeek Direct",
    fixed_model: "deepseek-reasoner",
    magpie_group: null,
    reasoning_effort: "high",
    capabilities: ["read", "write"],
    fallback_policy: "none",
    budget_cap_usd: 4.5,
    max_tokens_cap: 120000,
    isolation_mode: "session_level",
    observable_guarantee: "verified_fixed",
    receipt_preview: {
      selected_model: "deepseek-reasoner",
      approved_policy: "project_default:fixed:deepseek-reasoner",
      observable_actual_model: "deepseek-reasoner",
    },
    layer_chain: [
      {
        layer: "project_member",
        scope_id: 1,
        role_key: "rei",
        present: false,
        won_selection: false,
        mode: null,
        executor_agent_type: null,
        channel_kind: null,
        provider_id: null,
        fixed_model: null,
        magpie_group: null,
        reasoning_effort: null,
        capabilities: null,
        fallback_policy: null,
        budget_limit_usd: null,
        max_tokens_per_task: null,
      },
      {
        layer: "project_default",
        scope_id: 1,
        role_key: "",
        present: true,
        won_selection: true,
        mode: "fixed",
        executor_agent_type: "claude_code",
        channel_kind: "direct_provider",
        provider_id: 10,
        fixed_model: "deepseek-reasoner",
        magpie_group: null,
        reasoning_effort: "high",
        capabilities: ["read", "write"],
        fallback_policy: "none",
        budget_limit_usd: 4.5,
        max_tokens_per_task: 120000,
      },
      {
        layer: "global_template",
        scope_id: 0,
        role_key: "rei",
        present: true,
        won_selection: false,
        mode: "fixed",
        executor_agent_type: "codex",
        channel_kind: "direct_provider",
        provider_id: 11,
        fixed_model: "gpt-5.4",
        magpie_group: null,
        reasoning_effort: "medium",
        capabilities: ["read", "write", "shell"],
        fallback_policy: "explicit_only",
        budget_limit_usd: 10.0,
        max_tokens_per_task: 250000,
      },
    ],
    warnings: [],
    ...over,
  }
}

function makePolicyRow(over: Partial<PolicyRowView> = {}): PolicyRowView {
  return {
    id: 1,
    scope_kind: "bot_brain",
    scope_id: 1,
    role_key: "",
    purpose: "brain",
    mode: "fixed",
    executor_agent_type: "claude_code",
    channel_kind: "direct_provider",
    provider_id: 10,
    fixed_model: "deepseek-reasoner",
    magpie_group: null,
    reasoning_effort: "high",
    capabilities: null,
    fallback_policy: "none",
    budget_limit_usd: 5.0,
    max_tokens_per_task: null,
    created_at: "2026-12-19T00:00:00Z",
    updated_at: "2026-12-19T00:00:00Z",
    ...over,
  }
}

function makeOverview(): ModelPolicyOverview {
  const globalPa: PolicyEntrySummary = {
    entry_key: "global_pa:1",
    entry_kind: "global_pa",
    label: "Nova PA",
    subtitle: "Global Personal Agent",
    folder_id: null,
    folder_name: null,
    bot_id: 1,
    member_id: null,
    role_key: null,
    brain_scope_kind: "bot_brain",
    work_scope_kind: "bot_work",
    scope_id: 1,
    scope_role_key: "",
    brain_policy: makePolicyRow({
      id: 101,
      scope_kind: "bot_brain",
      scope_id: 1,
      purpose: "brain",
      fixed_model: "deepseek-reasoner",
    }),
    work_policy: makePolicyRow({
      id: 102,
      scope_kind: "bot_work",
      scope_id: 1,
      purpose: "work",
      executor_agent_type: "codex",
      fixed_model: "gpt-5.4",
    }),
    brain_effective: makeEffective({
      purpose: "brain",
      winning_scope: "bot_brain",
      fixed_model: "deepseek-reasoner",
    }),
    work_effective: makeEffective({
      purpose: "work",
      winning_scope: "bot_work",
      executor_agent_type: "codex",
      fixed_model: "gpt-5.4",
    }),
  }

  const projectLead: PolicyEntrySummary = {
    entry_key: "project_lead:7",
    entry_kind: "project_lead",
    label: "Alpha Lead",
    subtitle: "alpha-app · Project Default",
    folder_id: 7,
    folder_name: "alpha-app",
    bot_id: 2,
    member_id: null,
    role_key: null,
    brain_scope_kind: "project_default",
    work_scope_kind: "project_default",
    scope_id: 7,
    scope_role_key: "",
    brain_policy: null,
    work_policy: makePolicyRow({
      id: 201,
      scope_kind: "project_default",
      scope_id: 7,
      purpose: "work",
      fixed_model: "deepseek-reasoner",
    }),
    brain_effective: makeEffective({
      purpose: "brain",
      configured: false,
      winning_scope: null,
      mode: "inherit",
      fixed_model: null,
      observable_guarantee: "unknown",
      isolation_mode: "unsupported_concurrent",
      receipt_preview: {
        selected_model: null,
        approved_policy: "unconfigured",
        observable_actual_model: "unknown",
      },
      warnings: ["policy_unconfigured"],
    }),
    work_effective: makeEffective({
      purpose: "work",
      winning_scope: "project_default",
      fixed_model: "deepseek-reasoner",
    }),
  }

  const projectMember: PolicyEntrySummary = {
    entry_key: "project_member:7:rei",
    entry_kind: "project_member",
    label: "Rei Backend",
    subtitle: "rei",
    folder_id: 7,
    folder_name: "alpha-app",
    bot_id: 3,
    member_id: 31,
    role_key: "rei",
    brain_scope_kind: "project_member",
    work_scope_kind: "project_member",
    scope_id: 7,
    scope_role_key: "rei",
    brain_policy: null,
    work_policy: null,
    brain_effective: makeEffective({
      purpose: "brain",
      winning_scope: "global_template",
      channel_kind: "native_cli",
      fixed_model: "native-unverified",
      isolation_mode: "unsupported_concurrent",
      observable_guarantee: "unverified_native_cli",
      budget_cap_usd: 4.5,
      max_tokens_cap: 120000,
      receipt_preview: {
        selected_model: "native-unverified",
        approved_policy: "global_template:fixed:native-unverified",
        observable_actual_model: "unknown",
      },
      warnings: [
        "unverified_native_cli: native CLI model selection cannot be verified statically",
      ],
    }),
    work_effective: makeEffective({
      purpose: "work",
      winning_scope: "project_default",
      fixed_model: "deepseek-reasoner",
      budget_cap_usd: 4.5,
      max_tokens_cap: 120000,
    }),
  }

  const templateEntry: PolicyEntrySummary = {
    entry_key: "global_template:rei",
    entry_kind: "global_template",
    label: "Rei Template",
    subtitle: "Backend Engineer",
    folder_id: null,
    folder_name: null,
    bot_id: null,
    member_id: null,
    role_key: "rei",
    brain_scope_kind: "global_template",
    work_scope_kind: "global_template",
    scope_id: 0,
    scope_role_key: "rei",
    brain_policy: null,
    work_policy: null,
    brain_effective: makeEffective({
      purpose: "brain",
      configured: false,
      winning_scope: null,
      mode: "inherit",
      fixed_model: null,
      observable_guarantee: "unknown",
    }),
    work_effective: makeEffective({
      purpose: "work",
      winning_scope: "global_template",
      fixed_model: "gpt-5.4",
    }),
  }

  return {
    folder_id_filter: null,
    global_pa: globalPa,
    global_templates: [templateEntry],
    projects: [
      {
        folder_id: 7,
        folder_name: "alpha-app",
        folder_path: "/repos/alpha-app",
        team_enabled: true,
        lead_bot_id: 2,
        lead: projectLead,
        members: [projectMember],
      },
    ],
    direct_providers: [
      {
        id: 10,
        name: "DeepSeek Direct",
        preset_id: "deepseek",
        is_magpie: false,
        protocols: ["anthropic_messages"],
        models: ["deepseek-reasoner", "deepseek-chat"],
      },
      {
        id: 11,
        name: "OpenAI Direct",
        preset_id: "openai",
        is_magpie: false,
        protocols: ["openai_responses"],
        models: ["gpt-5.4"],
      },
    ],
    magpie_providers: [],
    magpie_available: false,
    available_executors: ["claude_code", "codex", "open_code", "gemini"],
  }
}

function renderCenter() {
  return render(
    <NextIntlClientProvider locale="en" messages={enMessages}>
      <AgentModelCenter />
    </NextIntlClientProvider>
  )
}

describe("AgentModelCenter", () => {
  beforeEach(() => {
    vi.clearAllMocks()
    api.modelPolicyOverview.mockResolvedValue(makeOverview())
    api.modelPolicyUpsert.mockResolvedValue(makePolicyRow())
    api.modelPolicyDelete.mockResolvedValue(true)
    api.modelPolicyResolveEffective.mockResolvedValue(makeEffective())
  })

  afterEach(() => {
    cleanup()
  })

  it("renders Global PA, Project Lead, Project Members, and Templates with Brain vs Work columns and works with 0 Magpie channels", async () => {
    renderCenter()

    expect(await screen.findByText("Nova PA")).toBeTruthy()
    expect(screen.getByText("Alpha Lead")).toBeTruthy()
    expect(screen.getByText("Rei Backend")).toBeTruthy()
    expect(screen.getByText("Rei Template")).toBeTruthy()

    // Zero Magpie channels installed badge is clearly displayed
    expect(screen.getByText("Magpie not configured (optional)")).toBeTruthy()
    expect(screen.getByText("Direct providers: 2")).toBeTruthy()

    // Brain and Work Agent columns exist independently for Global PA
    const paBrainCell = screen.getByTestId("policy-cell-global_pa:1-brain")
    const paWorkCell = screen.getByTestId("policy-cell-global_pa:1-work")
    expect(within(paBrainCell).getByText("Brain")).toBeTruthy()
    expect(within(paBrainCell).getByText("deepseek-reasoner")).toBeTruthy()
    expect(within(paWorkCell).getByText("Work Agent")).toBeTruthy()
    expect(within(paWorkCell).getByText("gpt-5.4")).toBeTruthy()
  })

  it("opens Inspect Effective Config showing winning layer, budget intersection, isolation level, and explicit Unverified Native CLI warning", async () => {
    const unverifiedEffective = makeEffective({
      purpose: "brain",
      winning_scope: "global_template",
      channel_kind: "native_cli",
      fixed_model: "native-unverified",
      isolation_mode: "unsupported_concurrent",
      observable_guarantee: "unverified_native_cli",
      budget_cap_usd: 4.5,
      max_tokens_cap: 120000,
      receipt_preview: {
        selected_model: "native-unverified",
        approved_policy: "global_template:fixed:native-unverified",
        observable_actual_model: "unknown",
      },
      warnings: [
        "unverified_native_cli: native CLI model selection cannot be verified statically",
      ],
    })
    api.modelPolicyResolveEffective.mockResolvedValue(unverifiedEffective)

    renderCenter()
    await screen.findByText("Rei Backend")

    const memberBrainCell = screen.getByTestId(
      "policy-cell-project_member:7:rei-brain"
    )
    fireEvent.click(
      within(memberBrainCell).getByRole("button", {
        name: /Inspect effective config/i,
      })
    )

    const panel = await screen.findByTestId("inspect-effective-panel")
    expect(api.modelPolicyResolveEffective).toHaveBeenCalledWith({
      purpose: "brain",
      folder_id: 7,
      role_key: "rei",
      bot_id: 3,
    })

    await waitFor(() => {
      expect(
        within(panel).getAllByText("Global Template").length
      ).toBeGreaterThan(0)
    })
    expect(within(panel).getByText("Unverified Native CLI")).toBeTruthy()
    expect(
      within(panel).getByText("Concurrent Heterogeneous Restricted")
    ).toBeTruthy()
    expect(within(panel).getByText("$4.50 · 120,000 tok")).toBeTruthy()
    expect(within(panel).getByText("unknown")).toBeTruthy()
    expect(within(panel).getByText(/unverified_native_cli/i)).toBeTruthy()
  })

  it("calls modelPolicyUpsert with scoped override coordinates for a project member without touching unrelated rows", async () => {
    renderCenter()
    await screen.findByText("Rei Backend")

    const memberWorkCell = screen.getByTestId(
      "policy-cell-project_member:7:rei-work"
    )
    fireEvent.click(
      within(memberWorkCell).getByRole("button", { name: /Configure/i })
    )

    const editor = await screen.findByTestId("policy-editor-panel")
    fireEvent.change(within(editor).getByLabelText("Mode"), {
      target: { value: "fixed" },
    })
    fireEvent.change(within(editor).getByLabelText("Channel"), {
      target: { value: "direct_provider" },
    })
    fireEvent.change(within(editor).getByLabelText("Executor"), {
      target: { value: "codex" },
    })
    fireEvent.change(within(editor).getByLabelText("Provider"), {
      target: { value: "11" },
    })
    fireEvent.change(within(editor).getByLabelText("Fixed Model"), {
      target: { value: "gpt-5.4" },
    })
    fireEvent.change(within(editor).getByLabelText("Reasoning Effort"), {
      target: { value: "high" },
    })
    fireEvent.change(within(editor).getByLabelText("Budget Cap (USD)"), {
      target: { value: "3.5" },
    })
    fireEvent.change(within(editor).getByLabelText("Max Tokens / Task"), {
      target: { value: "150000" },
    })

    fireEvent.click(
      within(editor).getByRole("button", { name: /Save policy/i })
    )

    await waitFor(() => {
      expect(api.modelPolicyUpsert).toHaveBeenCalledTimes(1)
    })

    expect(api.modelPolicyUpsert).toHaveBeenCalledWith({
      scope_kind: "project_member",
      scope_id: 7,
      role_key: "rei",
      purpose: "work",
      mode: "fixed",
      executor_agent_type: "codex",
      channel_kind: "direct_provider",
      provider_id: 11,
      fixed_model: "gpt-5.4",
      magpie_group: null,
      reasoning_effort: "high",
      fallback_policy: "none",
      budget_limit_usd: 3.5,
      max_tokens_per_task: 150000,
    })
  })
})
