#!/usr/bin/env node
// Clean Rust incremental compilation cache. Keeps the newest N codeg_lib
// incremental sets, deletes the rest. See XEU.md for why this is needed.
//
// Usage (from repo root):
//   node scripts/xeu/clean-incremental.mjs                  # dry run, keep 2
//   node scripts/xeu/clean-incremental.mjs --apply          # actually delete
//   node scripts/xeu/clean-incremental.mjs --apply --keep 1 # keep only newest
//
// Safety: only removes src-tauri/target/debug/incremental/codeg_lib-*/ dirs.

import { readdirSync, rmSync, statSync } from "node:fs"
import { join, resolve } from "node:path"

const ROOT = resolve(import.meta.dirname, "../..")
const INCREMENTAL = join(ROOT, "src-tauri/target/debug/incremental")
const PREFIX = "codeg_lib-"

const argv = process.argv.slice(2)
const apply = argv.includes("--apply")
const keepIdx = argv.indexOf("--keep")
const keep = keepIdx >= 0 ? Number(argv[keepIdx + 1]) : 2

if (!Number.isInteger(keep) || keep < 0) {
  console.error("--keep must be an integer >= 0")
  process.exit(1)
}

function dirSize(path) {
  let total = 0
  for (const entry of readdirSync(path, { withFileTypes: true })) {
    const full = join(path, entry.name)
    if (entry.isDirectory()) total += dirSize(full)
    else if (entry.isFile()) total += statSync(full).size
  }
  return total
}

function human(bytes) {
  const gb = bytes / 1024 / 1024 / 1024
  return gb >= 0.1
    ? gb.toFixed(1) + " GB"
    : (bytes / 1024 / 1024).toFixed(0) + " MB"
}

let entries
try {
  entries = readdirSync(INCREMENTAL, { withFileTypes: true })
    .filter((e) => e.isDirectory() && e.name.startsWith(PREFIX))
    .map((e) => {
      const full = join(INCREMENTAL, e.name)
      return {
        name: e.name,
        path: full,
        mtime: statSync(full).mtimeMs,
        size: dirSize(full),
      }
    })
    .sort((a, b) => b.mtime - a.mtime)
} catch (e) {
  if (e.code === "ENOENT") {
    console.log("No incremental directory, nothing to clean.")
    process.exit(0)
  }
  throw e
}

if (entries.length === 0) {
  console.log("No codeg_lib incremental sets, nothing to clean.")
  process.exit(0)
}

const toDelete = entries.slice(keep)
const total = toDelete.reduce((sum, e) => sum + e.size, 0)

console.log(
  "Found " +
    entries.length +
    " codeg_lib incremental sets; keeping newest " +
    keep +
    "."
)
console.log("")
console.log("KEEP:")
for (const e of entries.slice(0, keep)) {
  console.log(
    "  " +
      new Date(e.mtime).toLocaleString() +
      "  " +
      human(e.size).padStart(9) +
      "  " +
      e.name
  )
}
console.log("")
console.log(
  (apply ? "DELETE" : "WOULD DELETE") +
    " " +
    toDelete.length +
    " sets (" +
    human(total) +
    "):"
)
for (const e of toDelete) {
  console.log(
    "  " +
      new Date(e.mtime).toLocaleString() +
      "  " +
      human(e.size).padStart(9) +
      "  " +
      e.name
  )
}

if (!apply) {
  console.log("")
  console.log("[dry-run] Nothing deleted. Add --apply to delete.")
  process.exit(0)
}

for (const e of toDelete) {
  rmSync(e.path, { recursive: true, force: true })
}
console.log("")
console.log(
  "Done. Deleted " + toDelete.length + " sets, freed " + human(total) + "."
)
