# XEU.md — 本 fork 的本地规则

> **给所有 coding agent：改这个仓库之前先读完这一页。**
> 这里是 `Xeubad/codeg` 的个人定制版（`codeg-xeu`），不是上游。上游是 `spacering-net/codeg`。

## 一句话主线

**纯自用 fork**：发布与更新全部走本仓库（GitHub Actions + 程序内更新），不向上游提 PR。
上游只用来「拉取更新 → 本地合并」。

## 身份文件 vs 功能文件

判断口诀：**改行为 → 可以给上游；改"我是谁" → 只有本地。**
当前不向上游提 PR，所以这份拆分**只在两种情况下才需要**：① 你哪天改主意想 PR；② 你想把某个功能单独 revert 掉。日常提交混着也没关系。

### 身份（永远不要出现在上游 PR 里）

| 文件 | 哪些内容 |
|---|---|
| `src-tauri/tauri.conf.json` | `identifier: app.codeg.xeu`、`productName: codeg-xeu`、`updater.endpoints`、`createUpdaterArtifacts`、`version` |
| `package.json` | `"name": "codeg-xeu"`、`"version": "0.47.0-xeu.N"` |
| `src-tauri/Cargo.toml` | `[package] name`、`version`、`default-run`、`[[bin]] name = "codeg-xeu"` |
| `src-tauri/Cargo.lock` | 跟随 Cargo.toml |
| `.github/workflows/release-xeu.yml` | 整个文件 |
| `.github/workflows/release.yml` | `!v*-xeu*` 排除、`MacOS/codeg-xeu` |
| `src-tauri/src/paths.rs` | `BUNDLE_ID = "app.codeg.xeu"` |
| `src-tauri/src/computer/agent.rs` | `CODEG_EXECUTABLES` 含 `codeg-xeu` |
| `src-tauri/tests/desktop_bundle_bins.rs` | 断言 `codeg-xeu` |
| `AGENTS.md`、`CLAUDE.md`、`XEU.md` | 本 fork 专属说明 |

> `Cargo.toml` 是混合文件：`[profile.dev]` 段可上游，`[package]` / `[[bin]]` 不可。

### 可上游（正常写、正常 PR）

`src/components/**`、`src/lib/**`、`src-tauri/src/skills/**`、`src-tauri/src/commands/**`、
`src-tauri/src/acp/**`、i18n 文案、除身份断言外的测试、`Cargo.toml` 的 `[profile]` 段。

## 提交前（每次都要）

要提上游之前，跑一次（日常提交不需要）：

```bash
node scripts/xeu/check-split.mjs      # 混装会列出两组文件并 exit 1
```

规则：

1. **一个 commit 只装一类。** 混了就拆：
   ```bash
   git restore --staged .          # 全部退回暂存区外
   git add <功能文件> && git commit -m "feat(scope): …"
   git add <身份文件> && git commit -m "chore(fork): …"
   ```
2. 可上游的 commit 里，`git show --stat` 不能出现身份文件。
3. 改了 Rust 跑 `cargo check --lib --bins`；改了前端跑 `npx tsc --noEmit` + `npx vitest run <目录>`。

## 版本号规则（拉上游 vs 自己开发）

版本格式：**`<上游基础版号>-xeu.<自编号>`**，例如 `0.47.0-xeu.1`。

| 场景 | 谁变 | 谁不变 | 命令 |
|---|---|---|---|
| **拉取上游合并后** | 基础版号 ← 上游的版本号 | `-xeu.N` 自编号保持原样 | `node scripts/xeu/bump-version.mjs upstream <上游版号>` |
| **自己开发/优化后** | 自编号 N + 1 | 基础版号不动 | `node scripts/xeu/bump-version.mjs self` |

- 例：`0.47.0-xeu.1` 拉上游 0.51.1 → `0.51.1-xeu.1`；再自己改功能 → `0.51.1-xeu.2`。
- 脚本一次同步 4 个文件：`package.json`、`tauri.conf.json`、`Cargo.toml`、`Cargo.lock`。
- `CHANGELOG-xeu.md` **不自动改**——发版说明要人写，在顶部加对应版本的章节。
- 每次改完版本：确认 `CHANGELOG-xeu.md` 有该版本章节 → commit → 在顶部加 CHANGELOG → 打 tag `v<完整版本>` → push tag 触发 CI。
- 不要手动改这 4 个文件里的版本号，避免漏改一个导致 release 版本对不上。

## Test CI：macOS 桌面测试链接

PR 和推送 `main` 时，macOS 桌面任务只跑 `cargo clippy --all-targets --features test-utils -- -D warnings`，保留平台编译检查及测试目标的 lint。需要验证 macOS 测试二进制能链接时，在工作流进入默认分支后打开 Actions → **Test** → **Run workflow**，选择分支并勾选 `macos_test_link`。这会在原有矩阵中额外执行 macOS 的 `cargo test --features test-utils --no-run`，只构建和链接测试二进制。

macOS 任务默认上限为 120 分钟，勾选链接时为 300 分钟。Run `47529609734` 的链接步骤单独耗时 2 小时 57 分 46 秒，上限为手动检查留出余量。自动路径通过省掉链接步骤缩短耗时。

## 发布与程序内更新（自建闭环）

```
改代码 → pnpm dev 手测 → commit → push
      → git tag v<tauri.conf 里的 version> && git push origin <tag>
      → Actions: 构建 + 签名 → 发布 release（含 latest.json）
      → 客户端点「检查更新」→ 下载自己仓库的 .app.tar.gz → 签名校验 → 覆盖安装
```

- 工作流：`.github/workflows/release-xeu.yml`（macOS arm64 出 dmg；Linux x86_64 出 deb + AppImage；publish 合并成一份 latest.json）
- 更新源：`https://github.com/Xeubad/codeg/releases/latest/download/latest.json`
- release 必须是**已发布**（非 draft、非 prerelease），否则 `latest` 指向不到
- 版本号必须递增：`0.47.0-xeu.1 → .2 → .3`（semver 能正确比较）
- 复用[官方发布检查](https://github.com/spacering-net/codeg/blob/5dab9f01767b2b97d599959fd514f406d48427ee/.github/workflows/release.yml)：tag 必须匹配应用和构建产物版本，tag 的提交必须在默认分支历史上；全部资产上传到草稿后才公开。已公开的 Release 不覆盖。上传失败若留下草稿，确认仍为草稿后只删该草稿，保留 tag，再重跑对应 Actions run。
- 这里只发布桌面包。官方 `codeg-server` 和 Docker 用于无桌面常驻、浏览器访问或远程工作区；安装本 fork 的 macOS `.dmg` 或 Ubuntu `.deb` 不需要它们。

### Linux 两个更新通道（自 `0.51.1-xeu.3` 起）

`tauri-plugin-updater` 查清单时按 `{os}-{arch}-{installer}` → 回退 `{os}-{arch}`，
而 deb/rpm/AppImage 装出来的二进制类型不同（`tauri-bundler` 打包时把
`__TAURI_BUNDLE_TYPE` patch 成 `DEB` / `APP`），所以 `latest.json` 里要分两条：

| 键 | 装的是 | 更新方式 |
|---|---|---|
| `linux-x86_64` | AppImage | 下载**原样 AppImage**（不打包成 tar.gz）直接覆盖自身文件 |
| `linux-x86_64-deb` | deb | 下载 `.deb` → `pkexec dpkg -i`（弹一次系统密码框）→ 自动重启 |

- 两条各用**自己的签名**：`.AppImage.sig` 签的是 AppImage 文件，`.deb.sig` 签的是 deb，不能互换。
- AppImage 版先找 `linux-x86_64-appimage`（没建），回退到 `linux-x86_64`；deb 版先找 `linux-x86_64-deb`，命中即用。互不误伤。
- deb 首次安装走 `sudo apt install ./codeg-xeu_<ver>_x86_64.deb`（让 apt 解决 webkit 依赖）；之后的更新才走应用内。
- deb 装好后图标/桌面条目由系统管理（`/usr/share/icons/hicolor`、`/usr/share/applications`），AppImage 则需手动集成。
- 沿用官方 `ubuntu-22.04` 构建基线，不为验证兼容而提高构建环境版本。发布前在 `ubuntu-26.04` x86_64 runner 用 `apt` 安装同一份 `.deb`，检查包架构、安装状态、桌面入口及图标；失败就不公开 Release。此门禁不替代真机 GUI 启动和应用内更新验证。

### macOS 发版构建对照（只跑 Actions，不发版）

1. 打开 Actions → **Release (xeu)** → **Run workflow**，勾选 `benchmark`。对照跑两次：`benchmark_runner` 一次选 `macos-15-intel`（Intel 交叉编译），一次选 `macos-15`（原生 ARM）；两次都构建 `aarch64-apple-darwin`。
2. 两次选同一个不移动的 ref，并在 Summary 核对 checkout SHA 和 app 版本。`tag` 只校验 `v<app version>`，不切换 checkout。需要固定 Rust 时，两次填同一个 `benchmark_rust`（完整 `X.Y.Z`，可取基线 Summary 的 rustc 版本）；留空用 `stable`。Node 主版本为 24，pnpm/Tauri CLI 随仓库版本及锁文件；Node 补丁版、Xcode 和 runner 镜像并未锁定，比较前核对记录。
3. 做冷对照时两边都勾 `benchmark_cold`，跳过 Rust 与 pnpm 的 Actions 缓存读写（不清远端缓存，也不清 runner 镜像预装内容）。做暖对照时两边都不勾，可各先跑一次预热，再核对 Summary；`no exact hit` 既可能是完全 miss，也可能用了回退缓存，要看 restore 日志。不要拿一边冷、一边暖的结果比较。
4. 在 run 的 **Artifacts** 分别下载 `cargo-timings-sidecars` 和 `cargo-timings-desktop`，解压后各自打开 `cargo-timing.html`。Cargo 报告用于比较两轮 Rust 编译；前端、签名和打包开销看 Actions 步骤耗时，不能从 timings 推算总耗时。macOS 安装包另在 `dist-macos`。

两个标签都是 [GitHub 官方托管 runner](https://github.com/actions/runner-images#available-images)，硬件和镜像可能不同，测的是两套 runner 的实际构建表现，不是只隔离 CPU 架构。手动运行需要仓库写权限，工作流需已在默认分支注册；仅选可信 ref，因为 benchmark 仍使用现有 updater 签名 secrets，执行 ad-hoc 签名和完整打包。benchmark 明确跳过 Linux 和 Publish，构建 token 只有 `contents: read`，不会创建/替换 Release 或更新 `latest.json`。手动运行默认勾选 `benchmark`；取消勾选会跳过所有作业，也不会发版。正式发布只接受与应用版本一致的 `v*-xeu*` tag push，仍使用 Intel 和 stable。需要重跑已触发的发版时，从该 tag 的 Actions run 选择 **Re-run jobs**。

### 签名密钥（丢了就完蛋）

| 项 | 位置 |
|---|---|
| 私钥 | `~/.tauri/codeg-xeu.key`（+ GitHub Secret `TAURI_SIGNING_PRIVATE_KEY`） |
| 密码 | `~/.tauri/codeg-xeu.password`（+ GitHub Secret `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`） |
| 公钥 | 写死在 `tauri.conf.json` 的 `plugins.updater.pubkey` |

**私钥或密码丢失 = 所有已安装的客户端再也收不到更新**（只能手动重装）。所以：把这两个文件备份到密码管理器或另一台机器，别只放本机。

若哪天要提上游 PR（目前不做）：从 `upstream/main` 开分支、`git cherry-pick` 功能 commit，确保 diff 里没有身份文件，再用 `gh pr create --repo spacering-net/codeg`。

### 清理失败的 CI run（GH Actions 面板）

跑废的 run 会堆在 Actions 页，删掉让面板只剩 green。`gh run delete` 只接受
已结束的 run（正在跑的会拒绝），删是异步的，几秒后生效：

```bash
# 先列清单确认（不删）
gh api "repos/Xeubad/codeg/actions/runs?status=failure"   --jq '.workflow_runs[]|[.id,.name,.created_at]|@tsv'
gh api "repos/Xeubad/codeg/actions/runs?status=cancelled" --jq '.workflow_runs[]|[.id,.name,.created_at]|@tsv'

# 全部删除（failure + cancelled）
{ gh api "repos/Xeubad/codeg/actions/runs?status=failure"   --jq '.workflow_runs[].id'
  gh api "repos/Xeubad/codeg/actions/runs?status=cancelled" --jq '.workflow_runs[].id'; } \
  | while read -r id; do gh run delete "$id" --repo Xeubad/codeg; done

# 核对（应都为 0）
gh api "repos/Xeubad/codeg/actions/runs?status=failure"   --jq '.total_count'
gh api "repos/Xeubad/codeg/actions/runs?status=cancelled" --jq '.total_count'
```

2026-12-05 实测一次清掉 19 个（6 failure + 13 cancelled）。只删 run 记录，
不影响 release / tag / 产物。

## 合并上游

```bash
git switch main && git fetch upstream && git merge upstream/main
# 身份冲突一律保留本地
git checkout --ours src-tauri/tauri.conf.json package.json src-tauri/Cargo.toml
git add -A && git commit
# 更新版本：node scripts/xeu/bump-version.mjs upstream <上游版号>
```

合完立刻自检三件套：

```bash
node -p "require('./src-tauri/tauri.conf.json').identifier"   # app.codeg.xeu
node -p "require('./src-tauri/tauri.conf.json').productName"  # codeg-xeu
grep -n 'name = "codeg-xeu"' src-tauri/Cargo.toml
```

## 构建与数据

| 命令 | profile | 数据库 |
|---|---|---|
| `pnpm tauri dev` | debug | `codeg-dev.db` |
| `pnpm tauri build` | release | `codeg.db` |

- 数据在 `~/Library/Application Support/app.codeg.xeu/`，不在 `.app` 里；换包不丢，**改 identifier 才会"丢"**。
- 要装到本机时用一条命令，别手动拖：
  ```bash
  pnpm xeu:app        # 打包 → 退出旧实例 → 安装到 ~/Applications → 重新打开
  ```
  日常调 UI 用 `pnpm dev`（秒级热更新），只有要"装起来用"或"验证打包后行为"时才走 `xeu:app`。
- debug 与 release 是两个库，互相看不到。

## 磁盘铁律

1. **`out/` 不能删**——Tauri build script 校验 `bundle.resources`，删了 `cargo check` 直接失败。删了就 `mkdir -p out`。
2. 打包**不要**加 `--target aarch64-apple-darwin`（本机就是 arm64），否则多 2G 重复产物。
3. `Cargo.toml` 的 `[profile.dev] debug = "line-tables-only"` 与 `[profile.dev.package."*"] debug = false` 是省体积配置，别删。
4. 大扫除只清 debug：`rm -rf src-tauri/target/debug/incremental`（2026-12-05 实测一次清掉 43G，项目 70G→37G）。
5. **定期清增量**：`pnpm xeu:clean` 预览、`pnpm xeu:clean:apply` 执行（默认保留最新 2 套）。
   - 原因：`codeg_lib` 在不同 feature/target 组合（默认 / test-utils / server-bin / cli-bin）下
     各生成一套 `incremental/codeg_lib-<hash>/`（单套 3-8 GB）。反复跑不同 `cargo test`
     一天能堆 40 GB。这不是代码膨胀，是编译缓存。
   - 脚本只删 `codeg_lib-*/`，不碰 deps / release / 交叉编译 target。
   - 建议：每次跑完多组合的本地验证后执行一次；或发现 `target/debug` 超过 30G 时执行。

## 禁止

- 不要从 `main` 开分支提上游 PR（会带身份）。
- 不要为了"统一"把 `identifier` 改回 `app.codeg`。
- 不要把 `env`、凭据、个人路径写进任何提交给上游的文件。
- 不要删 `.alma-snapshots/` 之外的构建产物时顺手删 `out/`。
