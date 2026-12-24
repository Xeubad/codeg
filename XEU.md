# XEU.md — 本 fork 的本地规则

> **给所有 coding agent：改这个仓库之前先读完这一页。**
> 这里是 `Xeubad/codeg` 的个人定制版（`codeg-xeu`），不是上游。上游是 `spacering-net/codeg`。

## Personal Agent 开发入口（仅本 fork）

接到 PA、跨助手派发或项目开发团队任务时，先读 [开发入口与统筹派工词](docs/xeu/personal-agent/README.md) 和 [V1 修复验收](docs/xeu/personal-agent/V1.md)。先验证一个工作助手在正确项目的工作树交付，再按需读 [团队、手机与迁移路线](docs/xeu/personal-agent/ROADMAP.md)。路线图不是开工授权；不自动同步上游、不并行开发 Herdr。

## 仓库路径与 PR 去向

- **二开 checkout**：`/Users/xeu/Desktop/Work/Project/codeg`。`origin = Xeubad/codeg`，`upstream = spacering-net/codeg`；在这里日常二开、同步官方版本和独立发版。
- **官方对照（只读）**：本仓库里的本地分支 `upstream-main`，跟踪 `upstream/main`。看官方更新用：

  ```bash
  git switch upstream-main && git pull --ff-only
  ```

  **只读**：不在其中建分支、提交或改文件。不再使用 `/Users/xeu/Desktop/Work/Project/tmp/codeg`，该目录可以删除。上游补丁在二开 checkout 里从 `upstream/main` 拉 `upstream/<主题>` 分支做，推到 `Xeubad/codeg` 的功能分支，不直接推官方 `origin`。

**默认提自己的 fork**：二开功能、修复、文档和官方版本同步都走 `Xeubad/codeg:main`。只有 xeu 明确指定某项改动要贡献时，才另开 `spacering-net/codeg:main` 的上游 PR。两类 PR 的标题、正文都用中文。上游是否接收不影响 `codeg-xeu` 独立发版和更新。

## 三条线：上游贡献 / 二开发版 / 只读对照

三者互不借代码，别把其中一条当成另一条的工作区。

| 线 | 在哪里做 | 产出 | 硬规则 |
|---|---|---|---|
| **上游贡献** | 从 `upstream/main` 拉 `upstream/<主题>` 分支 | 提给 `spacering-net/codeg:main` 的补丁 | 只含功能改动；不含身份、版本、发布配置、fork 文档 |
| **二开发版** | fork `main` 上的功能分支 | 合并后打 `v*-xeu*` tag 发版 | 身份与功能分开提交；按自身节奏发版，不等上游 |
| **只读对照** | 本地分支 `upstream-main`（跟踪 `upstream/main`） | 读代码、比对官方更新 | **不在其中建分支、提交或改文件**；要动手就换到贡献线 |

**对照环境建议用 worktree，不要长期维持第二个 clone**：

```bash
git worktree add ../codeg-upstream upstream/main   # 干净官方树，随时可删
git worktree remove ../codeg-upstream              # 用完即弃
```

- 预览验证必须**与 PR 同源**：贡献分支的界面就用贡献分支跑，不要拿 fork 的桌面壳去加载官方前端，那种混搭既不像官方也不像二开，判断会被带偏。
- 上游贡献只改"触发/行为"这一类逻辑时，保持文件面尽量小（例如只改 1 个组件 + 它的测试），别顺手带视觉重做；视觉取舍属于二开。
- 上游迟迟不收、但 fork 里已经稳定的功能：以后要用时从 fork 取，见下节。

### 从 fork 里把功能再提给上游

可以，代价取决于"功能改动是否被后续同步搅在一起"。

1. 找到功能的原始提交：`git log --oneline upstream/main..main -- <功能文件>`；分主题提交过的，直接 `git cherry-pick <sha>` 到 `upstream/<主题>` 分支。
2. 冲突处理原则：功能文件取 fork 一侧的 hunk，身份/版本/发布文件保留上游一侧；不要整份 `--ours`/`--theirs`。
3. 若功能已被多次上游同步改写，先在该分支上跑测试，再人工比对行为（测试过 ≠ 行为对）。
4. 提交里不能出现身份文件：提交前 `git diff --stat upstream/main...HEAD` 只应看到功能文件。

这也是为什么"一个 commit 只装一类"要长期执行：将来要挑给上游时，挑选成本取决于当年拆得够不够干净。

## 二开 PR：进 `Xeubad/codeg:main`

1. 从干净、已对齐 `origin/main` 的 fork 主线拉功能分支；按主题提交，不把未提交改动直接并进 `main`。
2. 按改动范围跑相关测试、类型检查和 lint；仅文档就检查 diff。把真实结果和未覆盖项写进中文 PR。推分支到 fork 的 `origin`，创建 PR 时明确 `--repo Xeubad/codeg --base main`。
3. 由 xeu 审阅并合并，或按本次明确授权代办。回查 GitHub 上的合并 SHA 和目标 `main`，本地 `main` 用 `git pull --ff-only origin main` 对齐。需要验收 Actions 时查该次合并对应的 run，不拿别的提交的绿灯充数。若 xeu 指定「合并完成后就行／不等 Actions」，只记录当时状态，不阻塞交付，也不把未完成的检查写成通过。
4. 只有要求发版时才按下文更新版本与说明、打 fork tag；开 PR 或合并本身不等于已发布。

## 上游贡献 PR：进 `spacering-net/codeg:main`

1. 在二开 checkout 里先 `git fetch upstream main`，从 `upstream/main` 创建 `upstream/<主题>` 分支；不要从 fork `main` 拉贡献分支，也不要在只读对照目录里建分支。需要并排看两棵树时才用 `git worktree add ../codeg-upstream upstream/main`，看完删掉；日常看更新切到 `upstream-main` 即可。
2. 只移植本次获准贡献的行为和回归测试。仅当功能 commit 干净且官方语义兼容时才 `cherry-pick`；否则按官方实现做最小补丁。比如侧栏排序要保留已有的空分组投放和移出分组，不能整段覆盖。
3. 验证后提交，用 `git log --oneline origin/main..HEAD` 与 `git diff --stat origin/main...HEAD` 检查 PR 范围；版本号、签名/更新源、fork CI、用户数据目录及本文件都不进上游。没有真机验证就如实注明。
4. 将当前分支推到自有 fork，再以该分支为 source、官方 `main` 为 target。下面用侧栏 PR 的分支名举例（新 PR 换成实际分支名）：

   ```bash
   branch=fix/sidebar-folder-drag-intent
   git push https://github.com/Xeubad/codeg.git "HEAD:refs/heads/${branch}"
   gh api "repos/Xeubad/codeg/git/ref/heads/${branch}" --jq .object.sha
   gh pr create --repo spacering-net/codeg --base main --head "Xeubad:${branch}"
   ```

   远端 SHA 应与本地 `git rev-parse HEAD` 一致；创建后用 `gh pr view <编号> --repo spacering-net/codeg --json state,url,baseRefName,headRefName,headRefOid` 回查，确认 `OPEN`、目标 `main` 和正确的提交。只在本地 commit 或只推了分支，都不算已开 PR。已跑通的例子：[上游 PR #1439](https://github.com/spacering-net/codeg/pull/1439)。

### 推送超时：在实际执行 Git 的 shell 检查代理

`proxy_on` 是交互式 zsh 的函数，不是全局开关。`whence -w proxy_on` 只能确认函数存在；真正生效要看该进程的代理环境和 GitHub 连通性。Alma 非交互命令可能没继承终端代理，即使 `gh api` 可通，Git HTTPS 仍可能超时。

```bash
/bin/zsh -lic 'whence -w proxy_on; for k in http_proxy https_proxy all_proxy HTTP_PROXY HTTPS_PROXY ALL_PROXY; do printenv "$k" >/dev/null && printf "%s 已设置\n" "$k"; done; curl -sS -o /dev/null --connect-timeout 8 --max-time 15 -w "CONNECT=%{http_connect} HTTP=%{http_code}\n" https://github.com/Xeubad/codeg'
```

在 macOS 本机，已经用同一个 `zsh -lic` 环境测到 `CONNECT=200 HTTP=200` 并成功推送。如果变量没加载，在当前交互式终端运行 `proxy_on` 后复测，并在同一个 shell 执行 Git；不要改 Git 全局配置，也不要打印带账号或密码的代理地址。zsh 拼接 refspec 时用 `${branch}`，避免冒号被解析成变量修饰符。推送失败先回查 fork 分支和 PR 是否实际存在，再决定重试。

## 桌面本地路径与官方账号边界

- **桌面本地不依赖官方 Codeg/SpaceRing 登录态**：启动不自动读取/刷新系统钥匙串中的官方账号，窗口聚焦不触发在线检查，桌面状态栏不显示官方登录/账号绑定入口，只保留快捷操作菜单。`srn_*` 桌面命令在禁用态直接应答 `signedOut`，不读写钥匙串、不访问 SpaceRing。实现见 [src-tauri/src/srn/desktop.rs](src-tauri/src/srn/desktop.rs)、[src-tauri/src/srn/account.rs](src-tauri/src/srn/account.rs)、[commands/srn.rs](src-tauri/src/commands/srn.rs) 与 [status-bar-quick-actions.tsx](src/components/layout/status-bar-quick-actions.tsx)。
- **不要误删保留项**：Codeg Web 的 SRN 登录路由（`srn::web`）、Web/API/移动端认证（`web/auth.rs`、`web/proxy_auth.rs`、`/login` 令牌流）、模型 provider 凭据与钥匙串中其他条目均属独立边界，继续保持原样并按需验证。详见 [桌面本地路径与官方账号边界](docs/xeu/personal-agent/README.md#local-account-boundary)。

## 身份文件 vs 功能文件

判断口诀：**改行为 → 可以给上游；改"我是谁" → 只有本地。**
身份改动与功能改动分开提交，方便挑选上游补丁或单独回退。可上游不等于默认发给上游，PR 去向按上文判断。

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

## 提交前检查

在 fork checkout 可用以下命令检查暂存区或候选功能提交：

```bash
node scripts/xeu/check-split.mjs       # 检查暂存区；身份与功能混装会退出 1
node scripts/xeu/check-split.mjs HEAD  # 检查已提交的改动
```

脚本只做初筛：即使返回 0，也可能是纯身份改动；上游 PR 仍需人工核对完整 diff。官方 checkout 不依赖 fork 脚本。

规则：

1. **一个 commit 只装一类。** 混了就拆：
   ```bash
   git restore --staged .          # 全部退回暂存区外
   git add <功能文件> && git commit -m "feat(scope): …"
   git add <身份文件> && git commit -m "chore(fork): …"
   ```
2. 可上游的 commit 里，`git show --stat` 不能出现身份文件。
3. 改了 Rust 跑 `cargo check --manifest-path src-tauri/Cargo.toml --lib --bins`；改了前端用 `pnpm exec tsc --noEmit`、`pnpm exec vitest run <相关路径>` 和 `pnpm exec eslint <改动文件>`。

## 版本号规则（拉上游 vs 自己开发）

版本格式：**`<上游基础版号>-xeu.<自编号>`**，例如 `0.47.0-xeu.1`。

| 场景 | 谁变 | 谁不变 | 命令 |
|---|---|---|---|
| **拉取上游合并后** | 基础版号 ← 上游的版本号 | `-xeu.N` 自编号保持原样 | `node scripts/xeu/bump-version.mjs upstream <上游版号>` |
| **自己开发/优化后** | 自编号 N + 1 | 基础版号不动 | `node scripts/xeu/bump-version.mjs self` |

- 例：`0.47.0-xeu.1` 拉上游 0.51.1 → `0.51.1-xeu.1`；再自己改功能 → `0.51.1-xeu.2`。
- 脚本一次同步 4 个文件：`package.json`、`tauri.conf.json`、`Cargo.toml`、`Cargo.lock`。
- `CHANGELOG-xeu.md` **不自动改**——发版说明要人写，在顶部加对应版本的章节。
- 项目版号由 Agent 根据上述规则和远端已发布版本、已有 tag 自行确定。发版说明和版本改动分开提交到同一个 fork PR。仅文档或不发版时无需 bump。发布仍需明确授权。
- 不要手动改这 4 个文件里的版本号，避免漏改一个导致 release 版本对不上。

## Test CI：macOS 桌面测试链接

PR 和推送 `main` 时，macOS 桌面任务只跑 `cargo clippy --all-targets --features test-utils -- -D warnings`，保留平台编译检查及测试目标的 lint。需要验证 macOS 测试二进制能链接时，在工作流进入默认分支后打开 Actions → **Test** → **Run workflow**，选择分支并勾选 `macos_test_link`。这会在原有矩阵中额外执行 macOS 的 `cargo test --features test-utils --no-run`，只构建和链接测试二进制。

macOS 任务默认上限为 120 分钟，勾选链接时为 300 分钟。Run `47529609734` 的链接步骤单独耗时 2 小时 57 分 46 秒，上限为手动检查留出余量。自动路径通过省掉链接步骤缩短耗时。

## 发布与程序内更新（自建闭环）

### 预览通道

合并 fork PR 后核对远端 `main` 的 SHA 和版号。预览版沿用 `X.Y.Z-xeu.N`，使用比当前正式版和已有预览版更高的版本。预览与正式发布分别使用独立的 tag，下一次有代码变化时继续递增版号。

- 在 Actions → **Release (xeu)** → **Run workflow** 选择 `main`，取消 `benchmark`，勾选 `preview`，填写 `tag` 为 `preview-v<完整版本>`。也可对该合并提交直接推送同名预览 tag，两种方式只选一种。
- 手动预览仅接受 fork 的 `main` 和匹配的预览 tag。双平台构建与安装检查通过后，在同一次运行中创建标签、签名包对应的预发布和更新清单。发布后核验预览元数据、清单和正式版 Latest。已公开后若核验失败，先检查线上资产，禁止覆盖已发布版本。
- 从 `.5` 起在「设置 → 系统 → 更新通道」选择「预览」并检查更新。客户端按版本选取正式版与预览版中的较新者，同版优先正式版。预览清单来自 `releases/download/preview-v<完整版本>/latest.json`。切回正式通道不会降级。

### 正式通道

```
改代码 → 定向测试 / pnpm dev 手测 → commit → fork PR → 合并并核对 main
      → 对合并提交打 v<tauri.conf 里的 version> → git push origin <tag>
      → Actions: 构建 + 签名 → 发布 release（含 latest.json）
      → 客户端点「检查更新」→ 下载对应平台的更新包 → 签名校验 → 覆盖安装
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

两个标签都是 [GitHub 官方托管 runner](https://github.com/actions/runner-images#available-images)，硬件和镜像可能不同，测的是两套 runner 的实际构建表现，不是只隔离 CPU 架构。手动运行需要仓库写权限，工作流需已在默认分支注册；仅选可信 ref，因为 benchmark 仍使用现有 updater 签名 secrets，执行 ad-hoc 签名和完整打包。benchmark 明确跳过 Linux 和 Publish，构建 token 只有 `contents: read`，不会创建/替换 Release 或更新 `latest.json`。手动运行默认勾选 `benchmark`，与 `preview` 互斥。两者都不选会跳过构建和发布。正式发布只接受与应用版本一致的 `v*-xeu*` tag push，默认使用原生 ARM 和 stable。需要重跑已触发的发版时，从该 tag 的 Actions run 选择 **Re-run jobs**。

### 签名密钥（丢了就完蛋）

| 项 | 位置 |
|---|---|
| 私钥 | `~/.tauri/codeg-xeu.key`（+ GitHub Secret `TAURI_SIGNING_PRIVATE_KEY`） |
| 密码 | `~/.tauri/codeg-xeu.password`（+ GitHub Secret `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`） |
| 公钥 | 写死在 `tauri.conf.json` 的 `plugins.updater.pubkey` |

**私钥或密码丢失 = 所有已安装的客户端再也收不到更新**（只能手动重装）。所以：把这两个文件备份到密码管理器或另一台机器，别只放本机。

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

## 同步官方版本到 fork（不是上游贡献 PR）

在二开 checkout 操作：从已对齐 `origin/main` 的 fork 主线拉 `sync/upstream-<版本>` 分支，再合并所选官方 release tag 或已核对的 `upstream/main`。保留 Git 合并祖先关系，不把同步 PR squash/rebase 到 fork `main`，方便下次继续合并。

解决冲突时，保留 fork 的身份、数据目录、更新源、签名和发布配置，同时逐项吸收官方改动；`package.json`、`Cargo.toml` 等混合文件不能整份选 `ours`。用 `node scripts/xeu/bump-version.mjs upstream <上游版号>` 更新基础号并保留 `-xeu.N`，需要发版时同时补 `CHANGELOG-xeu.md`。提交后开中文 PR 到 `Xeubad/codeg:main`，合并、核对 SHA 后再按授权发版。

同步分支提交前自检三件套：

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

- 不要从二开 checkout 的 `main` 开分支提上游 PR；使用上文的官方 checkout 和官方 `origin/main`。
- 不要为了"统一"把 `identifier` 改回 `app.codeg`。
- 不要把 `env`、凭据、个人路径写进任何提交给上游的文件。
- 不要删 `.alma-snapshots/` 之外的构建产物时顺手删 `out/`。
