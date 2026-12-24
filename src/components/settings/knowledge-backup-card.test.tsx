import { render, screen, fireEvent, waitFor } from "@testing-library/react"
import { NextIntlClientProvider } from "next-intl"
import { describe, expect, it, vi } from "vitest"

import messages from "@/i18n/messages/en.json"
import { KnowledgeBackupCard } from "./knowledge-backup-card"

const mockExport = vi.fn()
const mockPreview = vi.fn()
const mockImport = vi.fn()

vi.mock("@/lib/api", () => ({
  knowledgeBackupExport: (...args: unknown[]) => mockExport(...args),
  knowledgeBackupPreview: (...args: unknown[]) => mockPreview(...args),
  knowledgeBackupImport: (...args: unknown[]) => mockImport(...args),
}))

function renderCard() {
  return render(
    <NextIntlClientProvider locale="en" messages={messages}>
      <KnowledgeBackupCard />
    </NextIntlClientProvider>
  )
}

describe("KnowledgeBackupCard", () => {
  it("renders title and explicit no-credentials notice", () => {
    renderCard()
    expect(screen.getByText("Personal Knowledge Backup")).toBeTruthy()
    expect(
      screen.getByText(/No API keys, SSH keys, device pairings/)
    ).toBeTruthy()
  })

  it("exports, previews with rebind hints, and imports a package", async () => {
    mockExport.mockResolvedValueOnce({
      path: "/tmp/out.codegkb",
      encrypted: true,
      format_version: 1,
      pa_files_count: 2,
      teams_count: 1,
      members_count: 1,
      policies_count: 0,
      experiences_count: 3,
      secret_warnings: [],
    })
    mockPreview.mockResolvedValueOnce({
      format_version: 1,
      app_version: "0.1.0",
      exported_at: "2026-01-01T00:00:00Z",
      source_host_hint: "macos",
      encrypted: true,
      included_scopes: {
        include_global_pa_persona: true,
        include_global_pa_memory: true,
        include_project_knowledge: true,
        include_team_config: true,
        include_member_experiences: true,
        include_minimal_evidence: true,
      },
      counts: {
        pa_files: 2,
        project_teams: 1,
        team_members: 1,
        model_policies: 0,
        experiences: 3,
      },
      duplicate_experiences: [],
      conflicts: [],
      tombstones: [],
      missing_evidence: [],
      secret_warnings: [],
      folder_rebind_hints: [
        { old_folder_id: 7, folder_path_hint: "/old/repo" },
      ],
      bot_rebind_hints: [],
      no_credentials_inherited: true,
    })
    mockImport.mockResolvedValueOnce({
      applied_pa_files: 2,
      applied_teams: 1,
      applied_members: 1,
      applied_policies: 0,
      applied_experiences: 3,
      skipped_duplicates: 0,
      skipped_revoked_precedence: 0,
      marked_needs_review: 1,
      marked_confirmed: 2,
      rolled_back: false,
      secret_warnings: [],
    })

    renderCard()

    fireEvent.change(screen.getByLabelText("Destination Path"), {
      target: { value: "/tmp/out.codegkb" },
    })
    fireEvent.click(screen.getByRole("button", { name: /Export Package/i }))
    await waitFor(() => expect(mockExport).toHaveBeenCalledTimes(1))

    fireEvent.change(screen.getByLabelText("Package Path"), {
      target: { value: "/tmp/out.codegkb" },
    })
    fireEvent.click(screen.getByRole("button", { name: /Preview Package/i }))
    await waitFor(() => expect(screen.getByText("Import Preview")).toBeTruthy())
    expect(screen.getByText(/#7 \(\/old\/repo\)/)).toBeTruthy()

    fireEvent.click(screen.getByRole("button", { name: /Apply Import/i }))
    await waitFor(() => expect(mockImport).toHaveBeenCalledTimes(1))
    expect(screen.getByText(/2 confirmed, 1 needs review/)).toBeTruthy()
  })
})
