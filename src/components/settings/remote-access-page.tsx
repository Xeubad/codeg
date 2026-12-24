"use client"

import { useCallback, useEffect, useState } from "react"
import { useTranslations } from "next-intl"
import {
  AlertTriangle,
  CheckCircle2,
  QrCode,
  ShieldOff,
  Wifi,
} from "lucide-react"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { ScrollArea } from "@/components/ui/scroll-area"
import { Badge } from "@/components/ui/badge"
import {
  remoteAccessRevokeAuth,
  remoteAccessSaveConfig,
  remoteAccessStatus,
  remoteAccessValidate,
} from "@/lib/api"
import type {
  EasyTierAdapterKind,
  RemoteAccessConfig,
  RemoteAccessMode,
  RemoteAccessStatusView,
  TlsMode,
  ValidatedEndpoint,
} from "@/lib/types"

const DEFAULT_CONFIG: RemoteAccessConfig = {
  mode: "local_only",
  selectedAddress: "127.0.0.1",
  port: 3080,
  externalUrl: null,
  tlsMode: "none",
  easytierAdapterKind: "external_existing",
  easytierNetworkName: null,
  easytierBinaryPath: null,
  allowWildcard: false,
  autoStart: false,
}

export function RemoteAccessPage() {
  const t = useTranslations("RemoteAccess")
  const [status, setStatus] = useState<RemoteAccessStatusView | null>(null)
  const [config, setConfig] = useState<RemoteAccessConfig>(DEFAULT_CONFIG)
  const [validation, setValidation] = useState<ValidatedEndpoint | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [notice, setNotice] = useState<string | null>(null)
  const [loading, setLoading] = useState(true)
  const [saving, setSaving] = useState(false)

  const refresh = useCallback(async () => {
    setLoading(true)
    setError(null)
    try {
      const view = await remoteAccessStatus()
      setStatus(view)
      setConfig(view.config)
      setValidation(view.validation)
      if (view.validationError) {
        setError(view.validationError.message)
      }
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setLoading(false)
    }
  }, [])

  useEffect(() => {
    let active = true
    remoteAccessStatus()
      .then((view) => {
        if (!active) return
        setStatus(view)
        setConfig(view.config)
        setValidation(view.validation)
        if (view.validationError) {
          setError(view.validationError.message)
        }
      })
      .catch((e) => {
        if (!active) return
        setError(e instanceof Error ? e.message : String(e))
      })
      .finally(() => {
        if (active) setLoading(false)
      })
    return () => {
      active = false
    }
  }, [])

  const handleValidate = async () => {
    setError(null)
    setNotice(null)
    try {
      const res = await remoteAccessValidate(config)
      setValidation(res)
      setNotice(t("validatedOk", { endpoint: res.actualListenEndpoint }))
    } catch (e) {
      setValidation(null)
      setError(e instanceof Error ? e.message : String(e))
    }
  }

  const handleSave = async () => {
    setSaving(true)
    setError(null)
    setNotice(null)
    try {
      await remoteAccessSaveConfig(config)
      setNotice(t("savedOk"))
      await refresh()
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setSaving(false)
    }
  }

  const handleRevokeAuth = async () => {
    setError(null)
    setNotice(null)
    try {
      await remoteAccessRevokeAuth()
      setNotice(t("authRevokedOk"))
      await refresh()
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    }
  }

  const modes: Array<{ value: RemoteAccessMode; label: string }> = [
    { value: "local_only", label: t("modeLocalOnly") },
    { value: "lan_explicit", label: t("modeLanExplicit") },
    { value: "easy_tier_only", label: t("modeEasyTierOnly") },
  ]

  const tlsModes: Array<{ value: TlsMode; label: string }> = [
    { value: "none", label: t("tlsNone") },
    { value: "proxy_tls", label: t("tlsProxy") },
  ]

  const adapterKinds: Array<{ value: EasyTierAdapterKind; label: string }> = [
    { value: "external_existing", label: t("adapterExternal") },
    { value: "app_managed", label: t("adapterManaged") },
  ]

  return (
    <ScrollArea className="h-full">
      <div className="mx-auto max-w-3xl space-y-6 p-6">
        <div className="flex items-start justify-between gap-4">
          <div>
            <h1 className="flex items-center gap-2 text-lg font-semibold">
              <Wifi className="h-5 w-5" />
              {t("title")}
            </h1>
            <p className="mt-1 text-sm text-muted-foreground">
              {t("subtitle")}
            </p>
          </div>
          <Button
            variant="outline"
            size="sm"
            onClick={() => void refresh()}
            disabled={loading}
          >
            {t("refresh")}
          </Button>
        </div>

        {error && (
          <div className="flex items-start gap-2 rounded-md border border-destructive/40 bg-destructive/10 p-3 text-sm text-destructive">
            <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" />
            <span>{error}</span>
          </div>
        )}

        {notice && (
          <div className="flex items-start gap-2 rounded-md border border-emerald-500/40 bg-emerald-500/10 p-3 text-sm text-emerald-700 dark:text-emerald-300">
            <CheckCircle2 className="mt-0.5 h-4 w-4 shrink-0" />
            <span>{notice}</span>
          </div>
        )}

        {/* Access mode & endpoint config */}
        <section className="space-y-4 rounded-lg border p-4">
          <h2 className="text-sm font-medium">{t("accessModeTitle")}</h2>
          <div className="flex flex-wrap gap-2">
            {modes.map((m) => (
              <Button
                key={m.value}
                type="button"
                size="sm"
                variant={config.mode === m.value ? "default" : "outline"}
                onClick={() =>
                  setConfig((prev) => ({ ...prev, mode: m.value }))
                }
              >
                {m.label}
              </Button>
            ))}
          </div>

          <div className="grid gap-4 sm:grid-cols-2">
            <div className="space-y-1.5">
              <Label htmlFor="ra-address">{t("selectedAddress")}</Label>
              <Input
                id="ra-address"
                value={config.selectedAddress ?? ""}
                onChange={(e) =>
                  setConfig((prev) => ({
                    ...prev,
                    selectedAddress: e.target.value || null,
                  }))
                }
                placeholder="127.0.0.1"
              />
            </div>
            <div className="space-y-1.5">
              <Label htmlFor="ra-port">{t("port")}</Label>
              <Input
                id="ra-port"
                type="number"
                value={config.port}
                onChange={(e) =>
                  setConfig((prev) => ({
                    ...prev,
                    port: Number(e.target.value) || 3080,
                  }))
                }
              />
            </div>
          </div>

          <div className="grid gap-4 sm:grid-cols-2">
            <div className="space-y-1.5">
              <Label htmlFor="ra-external-url">{t("externalUrl")}</Label>
              <Input
                id="ra-external-url"
                value={config.externalUrl ?? ""}
                onChange={(e) =>
                  setConfig((prev) => ({
                    ...prev,
                    externalUrl: e.target.value || null,
                  }))
                }
                placeholder="https://host.mesh.local:3080"
              />
            </div>
            <div className="space-y-1.5">
              <Label>{t("tlsMode")}</Label>
              <div className="flex gap-2">
                {tlsModes.map((m) => (
                  <Button
                    key={m.value}
                    type="button"
                    size="sm"
                    variant={
                      config.tlsMode === m.value ? "secondary" : "outline"
                    }
                    onClick={() =>
                      setConfig((prev) => ({ ...prev, tlsMode: m.value }))
                    }
                  >
                    {m.label}
                  </Button>
                ))}
              </div>
            </div>
          </div>

          {/* EasyTier adapter */}
          <div className="space-y-3 border-t pt-4">
            <h3 className="text-sm font-medium">{t("easytierTitle")}</h3>
            <div className="flex flex-wrap gap-2">
              {adapterKinds.map((k) => (
                <Button
                  key={k.value}
                  type="button"
                  size="sm"
                  variant={
                    config.easytierAdapterKind === k.value
                      ? "secondary"
                      : "outline"
                  }
                  onClick={() =>
                    setConfig((prev) => ({
                      ...prev,
                      easytierAdapterKind: k.value,
                    }))
                  }
                >
                  {k.label}
                </Button>
              ))}
            </div>
            <div className="grid gap-4 sm:grid-cols-2">
              <div className="space-y-1.5">
                <Label htmlFor="ra-mesh-name">{t("networkName")}</Label>
                <Input
                  id="ra-mesh-name"
                  value={config.easytierNetworkName ?? ""}
                  onChange={(e) =>
                    setConfig((prev) => ({
                      ...prev,
                      easytierNetworkName: e.target.value || null,
                    }))
                  }
                />
              </div>
              <div className="space-y-1.5">
                <Label htmlFor="ra-binary">{t("binaryPath")}</Label>
                <Input
                  id="ra-binary"
                  value={config.easytierBinaryPath ?? ""}
                  onChange={(e) =>
                    setConfig((prev) => ({
                      ...prev,
                      easytierBinaryPath: e.target.value || null,
                    }))
                  }
                />
              </div>
            </div>
            {status?.easytier.error && (
              <p className="text-xs text-muted-foreground">
                {status.easytier.error}
              </p>
            )}
          </div>

          <div className="flex flex-wrap gap-2 pt-2">
            <Button
              type="button"
              variant="outline"
              size="sm"
              onClick={() => void handleValidate()}
            >
              {t("validate")}
            </Button>
            <Button
              type="button"
              size="sm"
              onClick={() => void handleSave()}
              disabled={saving}
            >
              {t("save")}
            </Button>
          </div>
        </section>

        {/* Address-only QR status */}
        <section className="space-y-2 rounded-lg border p-4">
          <div className="flex items-center justify-between">
            <h2 className="flex items-center gap-2 text-sm font-medium">
              <QrCode className="h-4 w-4" />
              {t("qrTitle")}
            </h2>
            <Badge
              variant={
                validation?.qrValid && !status?.qrInvalidated
                  ? "default"
                  : "secondary"
              }
            >
              {validation?.qrValid && !status?.qrInvalidated
                ? t("qrValid")
                : t("qrInvalidated")}
            </Badge>
          </div>
          <p className="text-xs text-muted-foreground">
            {t("qrAddressOnlyNote")}
          </p>
          {validation?.qrPayload && !status?.qrInvalidated && (
            <code className="block rounded bg-muted px-2 py-1 text-xs">
              {validation.qrPayload}
            </code>
          )}
        </section>

        {/* Resident Host single-writer status */}
        <section className="space-y-2 rounded-lg border p-4">
          <div className="flex items-center justify-between">
            <h2 className="text-sm font-medium">{t("residentHostTitle")}</h2>
            <Badge
              variant={status?.residentHost.writable ? "default" : "secondary"}
            >
              {status?.residentHost.engineRole === "elsewhere"
                ? t("engineElsewhere")
                : t("engineHere")}
            </Badge>
          </div>
          {status?.residentHost && (
            <>
              <div className="text-xs text-muted-foreground">
                {t("lockState")}:{" "}
                {status.residentHost.writable ? t("writable") : t("readOnly")}
                {status.residentHost.lockHolder
                  ? ` (${status.residentHost.lockHolder})`
                  : ""}
              </div>
              <p className="text-xs text-muted-foreground">
                {status.residentHost.policyNote}
              </p>
            </>
          )}
        </section>

        {/* Mobile L3 capability matrix */}
        <section className="space-y-3 rounded-lg border p-4">
          <h2 className="text-sm font-medium">
            {t("mobileCapabilitiesTitle")}
          </h2>
          {status?.mobileCapabilities && (
            <div className="grid grid-cols-2 gap-2 text-xs sm:grid-cols-3">
              <div>
                {t("capCreateTask")}:{" "}
                <strong>
                  {status.mobileCapabilities.canCreateTask ? t("yes") : t("no")}
                </strong>
              </div>
              <div>
                {t("capApproveDispatch")}:{" "}
                <strong>
                  {status.mobileCapabilities.canApproveDispatch
                    ? t("yes")
                    : t("no")}
                </strong>
              </div>
              <div>
                {t("capStopRetryAccept")}:{" "}
                <strong>
                  {status.mobileCapabilities.canStopRetryAccept
                    ? t("yes")
                    : t("no")}
                </strong>
              </div>
              <div>
                {t("capMergePublish")}:{" "}
                <strong>
                  {status.mobileCapabilities.canMergePublishSeparately
                    ? t("yes")
                    : t("no")}
                </strong>
              </div>
              <div>
                {t("capTerminalWrite")}:{" "}
                <strong>
                  {status.mobileCapabilities.canTerminalWriteSeparately
                    ? t("yes")
                    : t("no")}
                </strong>
              </div>
            </div>
          )}
        </section>

        {/* Auth revocation */}
        <section className="flex items-center justify-between gap-4 rounded-lg border p-4">
          <div>
            <h2 className="text-sm font-medium">{t("revokeAuthTitle")}</h2>
            <p className="text-xs text-muted-foreground">
              {status?.authRevokedAt
                ? t("lastRevokedAt", { time: status.authRevokedAt })
                : t("revokeAuthDesc")}
            </p>
          </div>
          <Button
            type="button"
            variant="destructive"
            size="sm"
            onClick={() => void handleRevokeAuth()}
          >
            <ShieldOff className="mr-1.5 h-3.5 w-3.5" />
            {t("revokeAuthButton")}
          </Button>
        </section>
      </div>
    </ScrollArea>
  )
}
