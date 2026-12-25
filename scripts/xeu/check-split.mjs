#!/usr/bin/env node
/**
 * 提交前自检：一个 commit 里不许同时出现「身份改动」和「功能改动」。
 *
 * 为什么要有它：这个仓库是 codeg 的个人 fork，身份改动（identifier /
 * productName / 版本号 / release 流水线）永远不能进上游 PR。混在同一个
 * commit 里，以后 cherry-pick 就必须手动挑文件，迟早漏一个。
 *
 * 用法：
 *   pnpm xeu:check            # 检查暂存区（commit 之前跑）
 *   pnpm xeu:check HEAD       # 检查某个 commit（默认 HEAD~1..HEAD）
 *
 * 退出码：0 = 只有一类；1 = 混在一起；身份文件清单见 XEU.md。
 */

import { execSync } from "node:child_process"

/** 整个文件都属于 fork 身份。 */
const IDENTITY_FILES = new Set([
  "src-tauri/tauri.conf.json",
  ".github/workflows/release-xeu.yml",
  "src-tauri/src/paths.rs",
  "src-tauri/tests/desktop_bundle_bins.rs",
  "AGENTS.md",
  "CLAUDE.md",
  "XEU.md",
  "scripts/xeu/check-split.mjs",
  "CHANGELOG-xeu.md",
])

/** 这些文件可能只改了一部分，要按内容判断。 */
const IDENTITY_PATTERNS = {
  "package.json": [/^\+\s*"name"\s*:/m, /^\+\s*"version"\s*:/m],
  "src-tauri/Cargo.toml": [
    /^\+\s*name\s*=/m,
    /^\+\s*version\s*=/m,
    /^\+\s*default-run\s*=/m,
    /^\+\s*\[\[bin\]\]/m,
  ],
  "src-tauri/Cargo.lock": [
    /^\+name\s*=/m,
    /^\+version = "\d+\.\d+\.\d+-xeu\.\d+"$/m,
  ],
  "src-tauri/src/computer/agent.rs": [
    /^\+.*CODEG_EXECUTABLES/m,
    /^\+.*codeg-xeu/m,
  ],
  ".github/workflows/release.yml": [/^\+.*xeu/m, /^\+.*codeg-xeu/m],
}

const git = (args) => execSync(`git ${args}`, { encoding: "utf8" })

function stagedFiles() {
  return git("diff --cached --name-only").split("\n").filter(Boolean)
}

function commitFiles(rev) {
  return git(`show --name-only --pretty=format: ${rev}`)
    .split("\n")
    .filter(Boolean)
}

function diffFor(rev, file) {
  const args = rev
    ? `show ${rev} -- ${JSON.stringify(file)}`
    : `diff --cached -- ${JSON.stringify(file)}`
  try {
    return git(args)
  } catch {
    return ""
  }
}

function classify(file, diff) {
  if (IDENTITY_FILES.has(file)) return "identity"
  const patterns = IDENTITY_PATTERNS[file]
  if (!patterns) return "feature"
  return patterns.some((re) => re.test(diff)) ? "identity" : "feature"
}

const rev = process.argv[2] ?? null
const files = rev ? commitFiles(rev) : stagedFiles()

if (files.length === 0) {
  console.log("✓ 没有待检查的改动（暂存区为空）")
  process.exit(0)
}

const identity = []
const feature = []
for (const file of files) {
  const kind = classify(file, diffFor(rev, file))
  if (kind === "identity") identity.push(file)
  else feature.push(file)
}

const scope = rev ? `commit ${rev}` : "暂存区"

if (identity.length > 0 && feature.length > 0) {
  console.error(`✗ ${scope} 里身份改动和功能改动混在一起了。\n`)
  console.error("  身份（只留本地）：")
  for (const f of identity) console.error(`    - ${f}`)
  console.error("\n  功能（可提上游）：")
  for (const f of feature) console.error(`    - ${f}`)
  console.error(`
拆成两个 commit 再提交：

  git restore --staged .
  git add ${feature.slice(0, 3).join(" ")}${feature.length > 3 ? " …" : ""}
  git commit -m "feat(<scope>): …"
  git add ${identity.join(" ")}
  git commit -m "chore(fork): …"

规则见 XEU.md。`)
  process.exit(1)
}

if (identity.length > 0) {
  console.log(
    `✓ ${scope}：身份改动（${identity.length} 个文件）——不会提上游，符合预期。`
  )
} else {
  console.log(
    `✓ ${scope}：功能改动（${feature.length} 个文件）——可以 cherry-pick 到上游分支。`
  )
}
