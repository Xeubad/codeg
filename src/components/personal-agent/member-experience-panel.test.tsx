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
  ExperienceRecallResult,
  ExperienceView,
  TaskRecalledExperienceView,
} from "@/lib/types"

const api = vi.hoisted(() => ({
  experienceList: vi.fn(),
  experienceCreateCandidate: vi.fn(),
  experienceConfirm: vi.fn(),
  experienceReject: vi.fn(),
  experienceEdit: vi.fn(),
  experienceRevoke: vi.fn(),
  experienceDelete: vi.fn(),
  experienceRecallPreview: vi.fn(),
  experienceTaskUsed: vi.fn(),
}))

vi.mock("@/lib/api", () => api)
vi.mock("sonner", () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
    info: vi.fn(),
  },
}))

import { MemberExperiencePanel } from "./member-experience-panel"

const NOW = "2026-12-19T09:00:00Z"

const CANDIDATE_WITH_CONFLICT: ExperienceView = {
  id: 11,
  experience_uid: "exp_cand_11",
  version: 1,
  layer: "l3_member",
  folder_id: 10,
  member_id: 101,
  bot_id: 1,
  module_scope: "src/auth",
  task_type: "bugfix",
  keywords: ["oauth", "refresh"],
  title: "Avoid mutex on OAuth refresh",
  body: "Never acquire a mutex before refreshing OAuth tokens.",
  applicability: "src/auth refresh handlers",
  status: "candidate",
  source_task_id: 42,
  source_round: 2,
  evidence_ref: {
    task_id: 42,
    round: 2,
    base_commit: "abc123456789",
    relative_paths: ["src/auth/token_refresh.rs"],
    verification_summary: "cargo test auth::refresh passed",
    result_digest: "sha256:1122",
    checksum: "deadbeef12345678",
  },
  cross_project_allowed: false,
  private_marked: false,
  superseded_by_version: null,
  conflicts: [
    {
      existing_id: 1,
      existing_uid: "exp_active_1",
      existing_version: 2,
      existing_title: "Serialize OAuth token refresh per account",
      existing_status: "confirmed",
      reason: "contradictory_guidance_in_scope",
    },
  ],
  created_at: NOW,
  updated_at: NOW,
  revoked_at: null,
}

const ACTIVE_PRIVATE: ExperienceView = {
  id: 1,
  experience_uid: "exp_active_1",
  version: 2,
  layer: "l3_member",
  folder_id: 10,
  member_id: 101,
  bot_id: 1,
  module_scope: "src/auth",
  task_type: "bugfix",
  keywords: ["oauth", "refresh"],
  title: "Serialize OAuth token refresh per account",
  body: "Always acquire the per-account mutex before refreshing OAuth tokens.",
  applicability: "src/auth token refresh flows",
  status: "confirmed",
  source_task_id: 40,
  source_round: 1,
  evidence_ref: null,
  cross_project_allowed: false,
  private_marked: true,
  superseded_by_version: null,
  conflicts: [],
  created_at: NOW,
  updated_at: NOW,
  revoked_at: null,
}

const ACTIVE_SHAREABLE: ExperienceView = {
  id: 2,
  experience_uid: "exp_active_2",
  version: 1,
  layer: "l2_project",
  folder_id: 10,
  member_id: null,
  bot_id: 1,
  module_scope: "src/db",
  task_type: "migration",
  keywords: ["sqlite", "migration"],
  title: "Make SQLite migrations idempotent",
  body: "Always use if_not_exists on tables and indexes.",
  applicability: "src-tauri/src/db/migration",
  status: "confirmed",
  source_task_id: 41,
  source_round: 1,
  evidence_ref: null,
  cross_project_allowed: false,
  private_marked: false,
  superseded_by_version: null,
  conflicts: [],
  created_at: NOW,
  updated_at: NOW,
  revoked_at: null,
}

const TASK_USED_FIXTURE: TaskRecalledExperienceView[] = [
  {
    recall_log_id: 901,
    dispatch_id: 7001,
    conversation_id: 9001,
    experience_uid: "exp_active_1",
    version: 2,
    tokens_estimated: 74,
    recalled_at: NOW,
    experience: ACTIVE_PRIVATE,
  },
]

const RECALL_PREVIEW_FIXTURE: ExperienceRecallResult = {
  items: [
    {
      id: 1,
      experience_uid: "exp_active_1",
      version: 2,
      layer: "l3_member",
      folder_id: 10,
      member_id: 101,
      title: "Serialize OAuth token refresh per account",
      body: "Always acquire the per-account mutex before refreshing OAuth tokens.",
      applicability: "src/auth token refresh flows",
      score: 110,
      tokens_estimated: 74,
      cross_project_reused: false,
    },
  ],
  prompt_block:
    '<recalled-experience-data advisory="true">\n  <experience uid="exp_active_1" version="2" layer="l3_member">\n    <title>Serialize OAuth token refresh per account</title>\n  </experience>\n</recalled-experience-data>',
  budget: {
    target_window: 128000,
    window_reliable: true,
    occupied_tokens: 4000,
    required_input_tokens: 12000,
    uncounted_attachment_tokens: 500,
    work_reserve_tokens: 16000,
    remaining_tokens: 95500,
    window_percent_cap: 2560,
    hard_token_cap: 512,
    optional_budget: 512,
    used_tokens: 68,
    max_items: 3,
    skipped_for_budget: 0,
    skipped_for_dedup: 0,
    skipped_for_scope: 0,
    skipped_for_relevance: 0,
    required_input_preserved: true,
  },
  model_calls: 0,
}

function renderPanel(props?: {
  folderId?: number | null
  memberId?: number | null
  dispatchId?: number | null
}) {
  return render(
    <NextIntlClientProvider locale="en" messages={enMessages}>
      <MemberExperiencePanel
        folderId={props?.folderId ?? 10}
        memberId={props?.memberId ?? 101}
        botId={1}
        dispatchId={props?.dispatchId ?? 7001}
        members={[{ member_id: 101, display_name: "Mio", role_key: "mio" }]}
      />
    </NextIntlClientProvider>
  )
}

describe("MemberExperiencePanel", () => {
  beforeEach(() => {
    vi.clearAllMocks()
    api.experienceList.mockResolvedValue([
      CANDIDATE_WITH_CONFLICT,
      ACTIVE_PRIVATE,
      ACTIVE_SHAREABLE,
    ])
    api.experienceConfirm.mockResolvedValue({
      ...CANDIDATE_WITH_CONFLICT,
      status: "confirmed",
      conflicts: [],
    })
    api.experienceReject.mockResolvedValue({
      ...CANDIDATE_WITH_CONFLICT,
      status: "deleted",
      body: "",
    })
    api.experienceEdit.mockResolvedValue({
      ...ACTIVE_SHAREABLE,
      version: 2,
      cross_project_allowed: true,
    })
    api.experienceRevoke.mockResolvedValue({
      ...ACTIVE_SHAREABLE,
      status: "revoked",
      revoked_at: NOW,
    })
    api.experienceDelete.mockResolvedValue({
      ...ACTIVE_SHAREABLE,
      status: "deleted",
      body: "",
      revoked_at: NOW,
    })
    api.experienceTaskUsed.mockResolvedValue(TASK_USED_FIXTURE)
    api.experienceRecallPreview.mockResolvedValue(RECALL_PREVIEW_FIXTURE)
  })

  afterEach(() => {
    cleanup()
  })

  it("renders candidate evidence, conflict warning banner, and supports confirm and reject", async () => {
    renderPanel()

    await waitFor(() => {
      expect(
        document.querySelector('[data-exp-candidate-card="11"]')
      ).not.toBeNull()
    })

    // Evidence block renders commit + verification summary + relative path
    const evidence = document.querySelector('[data-exp-evidence="11"]')
    expect(evidence?.textContent).toContain("abc1234567")
    expect(evidence?.textContent).toContain("cargo test auth::refresh passed")
    expect(evidence?.textContent).toContain("src/auth/token_refresh.rs")

    // Conflict warning banner renders with conflicting active title + reason
    const conflictBanner = document.querySelector(
      '[data-exp-conflict-banner="11"]'
    )
    expect(conflictBanner).not.toBeNull()
    expect(conflictBanner?.textContent).toContain(
      "Conflict detected with 1 active experience(s)"
    )
    expect(conflictBanner?.textContent).toContain(
      "contradictory_guidance_in_scope"
    )

    // Confirm candidate
    fireEvent.click(
      document.querySelector('[data-exp-confirm="11"]') as HTMLButtonElement
    )
    await waitFor(() => {
      expect(api.experienceConfirm).toHaveBeenCalledWith(11, {})
    })

    // Reject candidate
    fireEvent.click(
      document.querySelector('[data-exp-reject="11"]') as HTMLButtonElement
    )
    await waitFor(() => {
      expect(api.experienceReject).toHaveBeenCalledWith(11)
    })
  })

  it("disables cross-project reuse toggle on private experiences and supports revoke/delete/edit", async () => {
    renderPanel()

    await waitFor(() => {
      expect(
        document.querySelector('[data-exp-active-card="exp_active_1"]')
      ).not.toBeNull()
    })

    // Private experience MUST have cross-project toggle disabled!
    const privateCrossToggle = document.querySelector(
      '[data-exp-cross-toggle="exp_active_1"]'
    ) as HTMLInputElement
    expect(privateCrossToggle).not.toBeNull()
    expect(privateCrossToggle.disabled).toBe(true)

    // Non-private experience can toggle cross-project reuse (calls edit -> v+1)
    const shareableCrossToggle = document.querySelector(
      '[data-exp-cross-toggle="exp_active_2"]'
    ) as HTMLInputElement
    expect(shareableCrossToggle.disabled).toBe(false)
    fireEvent.click(shareableCrossToggle)
    await waitFor(() => {
      expect(api.experienceEdit).toHaveBeenCalledWith("exp_active_2", {
        cross_project_allowed: true,
      })
    })

    // Revoke active experience
    fireEvent.click(
      document.querySelector(
        '[data-exp-revoke="exp_active_2"]'
      ) as HTMLButtonElement
    )
    await waitFor(() => {
      expect(api.experienceRevoke).toHaveBeenCalledWith("exp_active_2")
    })

    // Delete active experience
    fireEvent.click(
      document.querySelector(
        '[data-exp-delete="exp_active_2"]'
      ) as HTMLButtonElement
    )
    await waitFor(() => {
      expect(api.experienceDelete).toHaveBeenCalledWith("exp_active_2")
    })
  })

  it("displays 'Used in This Task' and runs Recall & Budget preview with non-authoritative data block", async () => {
    renderPanel({ dispatchId: 7001 })

    // Task-used panel automatically loads dispatch 7001
    await waitFor(() => {
      expect(api.experienceTaskUsed).toHaveBeenCalledWith(7001)
      expect(
        document.querySelector('[data-exp-used-row="exp_active_1"]')
      ).not.toBeNull()
    })
    const usedRow = document.querySelector('[data-exp-used-row="exp_active_1"]')
    expect(usedRow?.textContent).toContain("v2")
    expect(usedRow?.textContent).toContain("74 tok")

    // Run Recall & Budget Preview
    fireEvent.click(
      document.querySelector(
        '[data-exp-run-preview="true"]'
      ) as HTMLButtonElement
    )

    await waitFor(() => {
      expect(api.experienceRecallPreview).toHaveBeenCalledTimes(1)
      expect(
        document.querySelector('[data-exp-preview-result="true"]')
      ).not.toBeNull()
    })

    const previewBox = document.querySelector(
      '[data-exp-preview-result="true"]'
    )
    expect(previewBox?.textContent).toContain(
      "Budget 512 = min(512, 2%=2560, rem=95500)"
    )
    expect(previewBox?.textContent).toContain("Items 1/3")
    expect(previewBox?.textContent).toContain("Used 68/512 tok")

    const previewBlock = document.querySelector(
      '[data-exp-preview-block="true"]'
    )
    expect(previewBlock?.textContent).toContain(
      '<recalled-experience-data advisory="true">'
    )
    expect(screen.getByText("0 model calls")).toBeInTheDocument()
  })
})
