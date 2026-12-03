#!/usr/bin/env node
/**
 * codeg-xeu 版本号管理。
 *
 * 规则（见 XEU.md「版本号规则」）：
 *   版本 = <上游基础版号>-xeu.<自编号>
 *
 *   upstream <base>  —— 拉取上游合并后运行：基础版号换成上游的，
 *                       自编号保持不变。0.47.0-xeu.1 + 0.51.1 → 0.51.1-xeu.1
 *   self             —— 自己开发优化后运行：基础版号不动，自编号 +1。
 *                       0.51.1-xeu.1 → 0.51.1-xeu.2
 *
 * 同步 4 个文件：package.json / tauri.conf.json / Cargo.toml / Cargo.lock。
 * CHANGELOG-xeu.md 不自动改——发版说明要人写。
 */
import { readFileSync, writeFileSync } from "node:fs"
import { resolve } from "node:path"

const ROOT = resolve(import.meta.dirname, "../..")
const VERSION_RE = /^(\d+\.\d+\.\d+)-xeu\.(\d+)$/

const FILES = [
  "package.json",
  "src-tauri/tauri.conf.json",
  "src-tauri/Cargo.toml",
  "src-tauri/Cargo.lock",
]

function currentVersion() {
  const pkg = JSON.parse(readFileSync(resolve(ROOT, "package.json"), "utf8"))
  const m = VERSION_RE.exec(pkg.version)
  if (!m) {
    console.error(
      `✗ package.json 当前版本 "${pkg.version}" 不符合 <base>-xeu.<n> 格式`
    )
    process.exit(1)
  }
  return { base: m[1], n: Number(m[2]), raw: pkg.version }
}

function writeVersion(next) {
  if (!VERSION_RE.test(next)) {
    console.error(`✗ 目标版本 "${next}" 不符合 <base>-xeu.<n> 格式`)
    process.exit(1)
  }
  for (const rel of FILES) {
    const path = resolve(ROOT, rel)
    const text = readFileSync(path, "utf8")
    let out
    if (rel.endsWith(".json")) {
      const obj = JSON.parse(text)
      obj.version = next
      out = JSON.stringify(obj, null, 2) + "\n"
    } else {
      // Cargo.toml / Cargo.lock: 只替换根包的 version（第一处 name = "codeg-xeu" 之后）
      out = text.replace(
        /version = "\d+\.\d+\.\d+-xeu\.\d+"/,
        `version = "${next}"`
      )
      if (out === text) {
        // lock 里若根包版本格式不同，按 name 定位
        out = text.replace(
          /(name = "codeg-xeu"\nversion = ")[^"]+(")/,
          `$1${next}$2`
        )
      }
    }
    if (out === text) {
      console.error(`✗ ${rel} 未找到可替换的版本号，已跳过（请手动检查）`)
      process.exit(1)
    }
    writeFileSync(path, out)
    console.log(`  ✓ ${rel}`)
  }
}

const [mode, arg] = process.argv.slice(2)
const cur = currentVersion()
let next

if (mode === "upstream" && arg) {
  if (!/^\d+\.\d+\.\d+$/.test(arg)) {
    console.error(`✗ 上游版号 "${arg}" 不符合 x.y.z 格式`)
    process.exit(1)
  }
  next = `${arg}-xeu.${cur.n}`
  console.log(`拉上游：${cur.raw} → ${next}（基础版号更新，自编号不变）`)
} else if (mode === "self" && !arg) {
  next = `${cur.base}-xeu.${cur.n + 1}`
  console.log(`自己开发：${cur.raw} → ${next}（自编号 +1）`)
} else {
  console.error(
    "用法：node scripts/xeu/bump-version.mjs upstream <base> | self"
  )
  process.exit(1)
}

writeVersion(next)
console.log(`\n✓ 版本已更新为 ${next}`)
console.log("  记得在 CHANGELOG-xeu.md 顶部加对应章节，再打 tag 发版。")
