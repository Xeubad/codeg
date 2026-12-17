"use client"

import { useEffect, useMemo, useRef, useState } from "react"
import { searchWorkspaceFiles } from "@/lib/api"
import { rankFileMatches } from "@/lib/file-search-match"
import type { FlatFileEntry } from "@/hooks/use-file-tree"
import type { FolderDetail } from "@/lib/types"

const RESULT_LIMIT = 100
const MAX_CONCURRENT_ROOTS = 4

type SearchProject = Pick<FolderDetail, "id" | "path">

interface ProjectFileMatch extends FlatFileEntry {
  folderId: number
  kind: "file"
}

interface SearchRequest {
  projects: readonly SearchProject[]
  query: string
}

interface SearchSnapshot {
  request: SearchRequest
  matches: ProjectFileMatch[]
  complete: boolean
}

/** Query each distinct project through the bounded native file index. */
export function useProjectFileSearch(
  enabled: boolean,
  projects: readonly SearchProject[],
  query: string
) {
  const request = useMemo<SearchRequest | null>(
    () => (enabled && query && projects.length ? { projects, query } : null),
    [enabled, projects, query]
  )
  const [snapshot, setSnapshot] = useState<SearchSnapshot | null>(null)
  const freshSince = useRef(0)

  useEffect(() => {
    if (enabled) freshSince.current = performance.now()
  }, [enabled])

  useEffect(() => {
    if (!request) return
    const { projects, query } = request
    const abort = new AbortController()
    const roots = Array.from(new Map(projects.map((p) => [p.path, p])).values())
    const queue = roots.values()
    const since = freshSince.current
    let matches: ProjectFileMatch[] = []

    const searchNextRoots = async () => {
      for (const project of queue) {
        if (abort.signal.aborted) return
        try {
          const entries = await searchWorkspaceFiles(project.path, query, {
            filesOnly: true,
            limit: RESULT_LIMIT,
            maxAgeMs: Math.max(0, Math.floor(performance.now() - since)),
            signal: abort.signal,
          })
          if (abort.signal.aborted) return
          const next = entries.map(
            (entry): ProjectFileMatch => ({
              folderId: project.id,
              name: entry.name,
              relativePath: entry.path,
              kind: "file",
              lowerName: entry.name.toLowerCase(),
              lowerPath: entry.path.toLowerCase(),
            })
          )
          matches = rankFileMatches(query, [...matches, ...next], RESULT_LIMIT)
          setSnapshot({ request, matches, complete: false })
        } catch {
          // An unavailable root does not hide matches from other projects.
        }
      }
    }

    const timer = setTimeout(() => {
      void Promise.all(
        Array.from(
          { length: Math.min(roots.length, MAX_CONCURRENT_ROOTS) },
          () => searchNextRoots()
        )
      ).then(() => {
        if (!abort.signal.aborted) {
          setSnapshot({ request, matches, complete: true })
        }
      })
    }, 150)

    return () => {
      clearTimeout(timer)
      abort.abort()
    }
  }, [request])

  const current = snapshot?.request === request ? snapshot : null
  return {
    matches: current?.matches ?? [],
    loading: Boolean(request && !current?.complete),
  }
}
