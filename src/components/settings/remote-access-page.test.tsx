import { render, screen, waitFor } from "@testing-library/react"
import { NextIntlClientProvider } from "next-intl"
import { describe, expect, it, vi } from "vitest"
import en from "@/i18n/messages/en.json"
import { RemoteAccessPage } from "./remote-access-page"

vi.mock("@/lib/api", () => ({
  remoteAccessStatus: vi.fn().mockResolvedValue({
    config: {
      mode: "easy_tier_only",
      selectedAddress: "10.144.144.2",
      port: 3080,
      externalUrl: "https://host.mesh.local:3080",
      tlsMode: "proxy_tls",
      easytierAdapterKind: "external_existing",
      easytierNetworkName: "my-mesh",
      easytierBinaryPath: null,
      allowWildcard: false,
      autoStart: false,
    },
    hostInterfaces: ["127.0.0.1", "10.144.144.2"],
    validation: {
      mode: "easy_tier_only",
      bindIp: "10.144.144.2",
      port: 3080,
      actualListenEndpoint: "10.144.144.2:3080",
      externalUrl: "https://host.mesh.local:3080",
      qrPayload: "https://host.mesh.local:3080",
      qrValid: true,
    },
    validationError: null,
    qrInvalidated: false,
    easytier: {
      adapterKind: "external_existing",
      installed: false,
      running: false,
      ownedByApp: false,
      virtualIp: null,
      networkName: "my-mesh",
      healthy: false,
      error: "External EasyTier status must be verified manually",
    },
    residentHost: {
      engineRole: "here",
      lockHolder: null,
      lockPath: "/tmp/codeg.db.tasks.lock",
      writable: true,
      reconnectSafe: true,
      policyNote:
        "Live ACP sessions cannot migrate across processes without reconciliation.",
    },
    mobileCapabilities: {
      apiVersion: "v1",
      reachable: true,
      authRequired: true,
      engineWritable: true,
      canCreateTask: true,
      canApproveDispatch: true,
      canStopRetryAccept: true,
      canMergePublishSeparately: true,
      canTerminalWriteSeparately: false,
    },
    authRevokedAt: null,
  }),
  remoteAccessValidate: vi.fn(),
  remoteAccessSaveConfig: vi.fn(),
  remoteAccessRevokeAuth: vi.fn(),
}))

describe("RemoteAccessPage", () => {
  it("renders remote access mode, address-only QR, resident host, and mobile capabilities", async () => {
    render(
      <NextIntlClientProvider locale="en" messages={en}>
        <RemoteAccessPage />
      </NextIntlClientProvider>
    )

    await waitFor(() => {
      expect(screen.getByText("Remote Access")).toBeTruthy()
    })
    expect(screen.getByText("EasyTier Only")).toBeTruthy()
    expect(screen.getByText("https://host.mesh.local:3080")).toBeTruthy()
    expect(screen.getByText("Here")).toBeTruthy()
    expect(screen.getByText("Revoke Auth")).toBeTruthy()
  })
})
