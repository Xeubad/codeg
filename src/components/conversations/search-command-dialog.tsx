"use client"

import { useState, useEffect, useRef, useCallback, useMemo } from "react"
import { formatDistanceToNow } from "date-fns"
import { enUS, zhCN, zhTW } from "date-fns/locale"
import { File, Folder } from "lucide-react"
import { useLocale, useTranslations } from "next-intl"
import { useAuxPanelContext } from "@/contexts/aux-panel-context"
import { useActiveFolder } from "@/contexts/active-folder-context"
import { useAppWorkspaceStore } from "@/stores/app-workspace-store"
import { useFolderTabsStore } from "@/stores/folder-tabs-store"
import { useTabActions } from "@/contexts/tab-context"
import { useWorkbenchRoute } from "@/contexts/workbench-route-context"
import { useWorkspaceActions } from "@/contexts/workspace-context"
import { listAllConversations } from "@/lib/api"
import type {
  AgentType,
  ConversationStatus,
  DbConversationSummary,
} from "@/lib/types"
import { useFileTree, type FlatFileEntry } from "@/hooks/use-file-tree"
import { useProjectFileSearch } from "@/hooks/use-project-file-search"
import { rankFileMatches } from "@/lib/file-search-match"
import { compareAgentType } from "@/lib/types"
import { getAgentLabel } from "@/lib/custom-agents"
import { AgentIcon } from "@/components/agent-icon"
import { ConversationStatusDot } from "@/components/conversations/conversation-status-dot"
import {
  CommandDialog,
  CommandInput,
  CommandList,
  CommandEmpty,
  CommandGroup,
  CommandItem,
} from "@/components/ui/command"
import { cn } from "@/lib/utils"
import { formatConversationTitle } from "@/lib/conversation-title"

type SearchTab = "conversations" | "files"
type SearchScope = "current" | "all"
type SearchFileMatch = FlatFileEntry & { folderId?: number }

interface SearchCommandDialogProps {
  open: boolean
  onOpenChange: (open: boolean) => void
}

function useConversationSearchMatches(
  query: string,
  agent: AgentType | null,
  conversations: DbConversationSummary[],
  literal: DbConversationSummary[] | null
): DbConversationSummary[] {
  const [pinyin, setPinyin] = useState<typeof import("@/lib/pinyin-match")>()
  const needsPinyin = !pinyin && /[a-z]/i.test(query.normalize("NFKC"))
  useEffect(() => {
    if (!needsPinyin) return
    let stale = false
    void import("@/lib/pinyin-match")
      .then((matcher) => {
        if (!stale) setPinyin(matcher)
      })
      .catch(() => {})
    return () => {
      stale = true
    }
  }, [needsPinyin])

  return useMemo(() => {
    if (!literal) return []
    const normalized = pinyin?.normalizePinyinQuery(query)
    if (!pinyin || !normalized) return literal
    const seen = new Set(literal.map((conv) => conv.id))
    const matches: { conversation: DbConversationSummary; cost: number }[] = []
    for (const conversation of conversations) {
      if (
        seen.has(conversation.id) ||
        (agent && conversation.agent_type !== agent)
      )
        continue
      const title = formatConversationTitle(conversation.title)
      const cost = title ? pinyin.pinyinMatchCost(normalized, title) : null
      if (cost != null) matches.push({ conversation, cost })
    }
    matches.sort((a, b) => a.cost - b.cost)
    return [
      ...literal,
      ...matches.slice(0, 100).map((match) => match.conversation),
    ]
  }, [agent, conversations, literal, pinyin, query])
}

export function SearchCommandDialog({
  open,
  onOpenChange,
}: SearchCommandDialogProps) {
  const t = useTranslations("Folder.search")
  const locale = useLocale()
  const dateFnsLocale =
    locale === "zh-CN" ? zhCN : locale === "zh-TW" ? zhTW : enUS
  const { activeFolder: folder, activeFolderId } = useActiveFolder()
  const allConversations = useAppWorkspaceStore((s) => s.conversations)
  const allFolders = useAppWorkspaceStore((s) => s.allFolders)
  const [scope, setScope] = useState<SearchScope>("current")
  const allProjects = scope === "all" || activeFolderId == null
  const folderId = allProjects ? null : activeFolderId
  const conversations = useMemo(
    () =>
      folderId == null
        ? allConversations
        : allConversations.filter((c) => c.folder_id === folderId),
    [allConversations, folderId]
  )
  const fileProjects = useMemo(
    () => allFolders.filter((project) => project.kind === "regular"),
    [allFolders]
  )
  const projectNames = useMemo(
    () => new Map(allFolders.map((f) => [f.id, f.alias || f.name])),
    [allFolders]
  )
  const { openTab } = useTabActions()
  const { openConversations } = useWorkbenchRoute()
  const { openFilePreview } = useWorkspaceActions()
  const { revealInFileTree } = useAuxPanelContext()

  const [activeTab, setActiveTab] = useState<SearchTab>("conversations")
  // The search box owns the keyboard: the dialog opens with the cursor in it,
  // and switching tabs or agent filters leaves it there, so typing always
  // searches.
  const inputRef = useRef<HTMLInputElement>(null)
  const switchTab = useCallback((tab: SearchTab) => {
    setActiveTab(tab)
    inputRef.current?.focus()
  }, [])
  const [query, setQuery] = useState("")
  const [agentFilter, setAgentFilter] = useState<AgentType | null>(null)
  const trimmedQuery = query.trim()
  const filesEnabled = open && activeTab === "files"
  const localFiles = useFileTree({
    folderPath: folder?.path,
    enabled: filesEnabled && !allProjects,
    query,
  })
  const { reset: resetFileTree } = localFiles
  const projectFiles = useProjectFileSearch(
    filesEnabled && allProjects,
    fileProjects,
    trimmedQuery
  )
  const filteredFiles = useMemo(
    () => rankFileMatches(query, localFiles.allFiles, 100),
    [query, localFiles.allFiles]
  )
  const fileMatches: SearchFileMatch[] = allProjects
    ? projectFiles.matches
    : filteredFiles
  const filesLoading = allProjects ? projectFiles.loading : localFiles.loading

  const availableAgents = useMemo(
    () =>
      Array.from(new Set(conversations.map((c) => c.agent_type))).sort(
        compareAgentType
      ),
    [conversations]
  )
  const agent =
    agentFilter && availableAgents.includes(agentFilter) ? agentFilter : null
  const conversationRequest = useMemo(() => {
    if (!open || activeTab !== "conversations" || (!trimmedQuery && !agent))
      return null
    return { folderId, query: trimmedQuery, agent }
  }, [open, activeTab, folderId, trimmedQuery, agent])
  const [literalSnapshot, setLiteralSnapshot] = useState<{
    request: NonNullable<typeof conversationRequest>
    matches: DbConversationSummary[]
  } | null>(null)
  const literalMatches =
    literalSnapshot?.request === conversationRequest
      ? literalSnapshot.matches
      : null
  const searching = Boolean(conversationRequest && !literalMatches)

  useEffect(() => {
    if (!conversationRequest) return
    const { folderId, query, agent } = conversationRequest
    let stale = false
    const timer = setTimeout(async () => {
      const matches = await listAllConversations({
        folder_ids: folderId == null ? null : [folderId],
        search: query || null,
        agent_type: agent,
      }).catch((): DbConversationSummary[] => [])
      if (!stale) setLiteralSnapshot({ request: conversationRequest, matches })
    }, 300)
    return () => {
      stale = true
      clearTimeout(timer)
    }
  }, [conversationRequest])

  const results = useConversationSearchMatches(
    conversationRequest?.query ?? "",
    agent,
    conversations,
    literalMatches
  )

  // Reset state when dialog closes. Kept in an effect because it also resets
  // the shared file-tree hook (`resetFileTree`), which is not this component's
  // own state and so cannot be adjusted during render.
  useEffect(() => {
    if (!open) {
      // eslint-disable-next-line react-hooks/set-state-in-effect -- reset on close alongside the file-tree hook reset
      setQuery("")
      setAgentFilter(null)
      setActiveTab("conversations")
      setScope("current")
      // Like the full re-list this replaced, each opening searches files as
      // they are now, not a native snapshot left over from before it opened.
      resetFileTree(true)
    }
  }, [open, resetFileTree])

  const handleSelectConversation = useCallback(
    (conv: DbConversationSummary) => {
      // Leave any workbench route (e.g. Automations) so the picked conversation
      // isn't stranded behind the route overlay — covers re-selecting the
      // already-active tab, which doesn't change activeTabId.
      openConversations()
      openTab(conv.folder_id, conv.id, conv.agent_type, true)
      onOpenChange(false)
    },
    [openTab, onOpenChange, openConversations]
  )

  const handleSelectFile = useCallback(
    (entry: SearchFileMatch) => {
      openConversations()
      const { folderId } = entry
      if (entry.kind === "dir") {
        revealInFileTree(entry.relativePath)
      } else {
        if (folderId != null && folderId !== activeFolderId) {
          useFolderTabsStore.getState().activateScope(folderId)
        } else {
          const lastSlash = entry.relativePath.lastIndexOf("/")
          if (lastSlash > 0) {
            revealInFileTree(entry.relativePath.slice(0, lastSlash))
          }
        }
        void openFilePreview(entry.relativePath, { folderId })
      }
      onOpenChange(false)
    },
    [
      activeFolderId,
      openConversations,
      revealInFileTree,
      openFilePreview,
      onOpenChange,
    ]
  )

  const placeholder =
    activeTab === "conversations"
      ? t("placeholder")
      : t(allProjects ? "projectFilePlaceholder" : "filePlaceholder")
  const title =
    folder && !allProjects
      ? t("dialogTitleWithFolder", { name: folder.alias || folder.name })
      : t("dialogTitle")

  return (
    <CommandDialog
      title={title}
      open={open}
      onOpenChange={onOpenChange}
      shouldFilter={false}
      // Not `autoFocus`: an input focused while mounting takes focus before
      // the focus trap starts listening, so the trap never records it and has
      // nothing to pull focus back to when the chat composer behind the dialog
      // refocuses itself at the end of a turn — the rest of the query would be
      // typed into the composer.
      onOpenAutoFocus={(event) => {
        event.preventDefault()
        inputRef.current?.focus()
      }}
    >
      {folder && (
        <div className="flex items-center gap-2 border-b px-4 py-2">
          <Folder className="size-4 shrink-0 text-muted-foreground" />
          {(["current", "all"] as const).map((option) => (
            <button
              key={option}
              type="button"
              aria-pressed={scope === option}
              title={option === "current" ? folder.path : undefined}
              onMouseDown={(event) => event.preventDefault()}
              onClick={() => {
                setScope(option)
                setAgentFilter(null)
                inputRef.current?.focus()
              }}
              className={cn(
                "min-w-0 truncate rounded-md px-2 py-1 text-xs",
                scope === option
                  ? "bg-secondary text-secondary-foreground"
                  : "text-muted-foreground hover:text-foreground"
              )}
            >
              {t(option === "current" ? "currentProject" : "allProjects")}
            </button>
          ))}
          {!allProjects && (
            <span
              className="ml-auto truncate text-xs text-muted-foreground"
              title={folder.path}
            >
              {folder.alias || folder.name}
            </span>
          )}
        </div>
      )}

      {/* Tabs */}
      <div className="flex items-center gap-0 border-b px-3">
        <button
          onMouseDown={(e) => e.preventDefault()}
          onClick={() => switchTab("conversations")}
          className={cn(
            "relative h-9 px-3 text-sm font-medium transition-colors",
            activeTab === "conversations"
              ? "text-foreground"
              : "text-muted-foreground hover:text-foreground"
          )}
        >
          {t("tabConversations")}
          {activeTab === "conversations" && (
            <span className="absolute bottom-0 left-3 right-3 h-0.5 bg-foreground rounded-full" />
          )}
        </button>
        <button
          onMouseDown={(e) => e.preventDefault()}
          onClick={() => switchTab("files")}
          className={cn(
            "relative h-9 px-3 text-sm font-medium transition-colors",
            activeTab === "files"
              ? "text-foreground"
              : "text-muted-foreground hover:text-foreground"
          )}
        >
          {t("tabFiles")}
          {activeTab === "files" && (
            <span className="absolute bottom-0 left-3 right-3 h-0.5 bg-foreground rounded-full" />
          )}
        </button>
      </div>

      <CommandInput
        ref={inputRef}
        placeholder={placeholder}
        value={query}
        onValueChange={setQuery}
      />

      {/* Agent filter (conversations tab only). Wraps: one chip per agent type
          present in the folder, each carrying a full name, so a workspace with
          a dozen enabled agents runs past the dialog — which is
          `overflow-hidden`, so the tail chips were clipped away and simply
          could not be clicked. Wrapping keeps every filter reachable and lets
          the block grow by a row instead of hiding options. */}
      {activeTab === "conversations" && availableAgents.length > 1 && (
        <div className="flex flex-wrap items-center gap-1 px-3 py-2 border-b">
          <button
            onMouseDown={(e) => e.preventDefault()}
            onClick={() => setAgentFilter(null)}
            className={cn(
              "h-6 shrink-0 text-xs px-2 rounded-md transition-colors",
              agent === null
                ? "bg-secondary text-secondary-foreground"
                : "text-muted-foreground hover:text-foreground"
            )}
          >
            {t("allAgents")}
          </button>
          {availableAgents.map((at) => (
            <button
              key={at}
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => setAgentFilter(at)}
              className={cn(
                "flex shrink-0 items-center gap-1.5 h-6 text-xs px-2 rounded-md transition-colors",
                agent === at
                  ? "bg-secondary text-secondary-foreground"
                  : "text-muted-foreground hover:text-foreground"
              )}
            >
              <AgentIcon agentType={at} className="w-3.5 h-3.5" />
              {getAgentLabel(at)}
            </button>
          ))}
        </div>
      )}

      <CommandList className="min-h-96">
        {/* Conversations tab */}
        {activeTab === "conversations" && (
          <>
            <CommandEmpty>
              {searching
                ? t("searching")
                : !trimmedQuery && !agent
                  ? t("typeToSearch")
                  : t("noResults")}
            </CommandEmpty>
            {results.length > 0 && (
              <CommandGroup>
                {results.map((conv) => (
                  <CommandItem
                    key={conv.id}
                    value={`${conv.id}-${formatConversationTitle(conv.title)}`}
                    onSelect={() => handleSelectConversation(conv)}
                  >
                    <ConversationStatusDot
                      status={conv.status as ConversationStatus}
                    />
                    <span className="flex-1 truncate">
                      {formatConversationTitle(conv.title) ||
                        t("untitledConversation")}
                    </span>
                    {allProjects && projectNames.has(conv.folder_id) && (
                      <span className="max-w-32 truncate text-xs text-muted-foreground">
                        {projectNames.get(conv.folder_id)}
                      </span>
                    )}
                    <span className="text-xs text-muted-foreground shrink-0">
                      {getAgentLabel(conv.agent_type)}
                    </span>
                    <span className="text-xs text-muted-foreground shrink-0">
                      {formatDistanceToNow(new Date(conv.created_at), {
                        addSuffix: true,
                        locale: dateFnsLocale,
                      })}
                    </span>
                  </CommandItem>
                ))}
              </CommandGroup>
            )}
          </>
        )}

        {/* Files tab */}
        {activeTab === "files" && (
          <>
            <CommandEmpty>
              {filesLoading
                ? t("searching")
                : !trimmedQuery
                  ? t(
                      allProjects
                        ? "typeToSearchProjectFiles"
                        : "typeToSearchFiles"
                    )
                  : t("noResults")}
            </CommandEmpty>
            {fileMatches.length > 0 && (
              <CommandGroup>
                {fileMatches.map((entry) => {
                  const { folderId, relativePath } = entry
                  const key =
                    folderId == null
                      ? relativePath
                      : `${folderId}:${relativePath}`
                  return (
                    <CommandItem
                      key={key}
                      value={key}
                      onSelect={() => handleSelectFile(entry)}
                    >
                      {entry.kind === "dir" ? (
                        <Folder className="w-4 h-4 shrink-0 text-blue-500" />
                      ) : (
                        <File className="w-4 h-4 shrink-0 text-muted-foreground" />
                      )}
                      <span className="flex-1 truncate">{entry.name}</span>
                      {folderId != null && (
                        <span className="max-w-32 truncate text-xs text-muted-foreground">
                          {projectNames.get(folderId)}
                        </span>
                      )}
                      <span className="text-xs text-muted-foreground shrink-0 truncate max-w-48">
                        {relativePath}
                      </span>
                    </CommandItem>
                  )
                })}
              </CommandGroup>
            )}
          </>
        )}
      </CommandList>
    </CommandDialog>
  )
}
