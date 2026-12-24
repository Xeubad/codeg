# Desktop MVP 阶段 2 · Mac 手动验收

按 D01 → D02 → D04 → D05 走同一个测试项目。每一项记录实际结果，不用模拟测试替代桌面实测。操作前确认当前没有需要保留的运行任务，避免误退出日常实例。

## 准备两个独立的测试环境

**应用环境**。在 `feat/desktop-mvp` 的独立工作树根目录打开终端。先检查分支与版本。若本工作树没有可用的前端依赖，先在这里执行 `pnpm install --frozen-lockfile`。不要从旧安装包或普通浏览器验收 PTY。

```zsh
git branch --show-current
git rev-parse --short HEAD
node -p "require('./src-tauri/tauri.conf.json').identifier"
```

预期分支 `feat/desktop-mvp`，阶段 2 开发基线 `2efce6f7f`，标识 `app.codeg.xeu`。本次改动未提交时，单独检出 `.5` 标签不会包含这些功能。

**任务环境**。在同一终端粘贴以下命令。它只给全新的临时样例库创建初始提交，不给 codeg 仓库提交。样例没有远端。

```zsh
export MVP_ROOT="$(mktemp -d "${TMPDIR:-/tmp}/xeu-desktop.XXXXXXXX")"
export CODEG_DATA_DIR="$MVP_ROOT/data"
export CODEG_HOME="$MVP_ROOT/home"
export MVP_REPO="$MVP_ROOT/项目 A"
mkdir -p "$CODEG_DATA_DIR" "$CODEG_HOME" "$MVP_REPO"
git -C "$MVP_REPO" init -b main
printf 'Run pnpm wrong-cmd\n' > "$MVP_REPO/README.md"
git -C "$MVP_REPO" add README.md
git -C "$MVP_REPO" -c user.name=Fixture -c user.email=fixture@example.invalid -c commit.gpgsign=false commit -m 'Fixture baseline'
printf '样例目录 %s\n数据目录 %s\n' "$MVP_REPO" "$CODEG_DATA_DIR"
pnpm tauri dev
```

保留这个终端和打印的路径。完全退出后在**原终端**重新执行 `pnpm tauri dev`，不要重新生成目录。桌面启动会先准备 sidecar。`CODEG_DATA_DIR` 和 `CODEG_HOME` 不隔离第三方 CLI 登录、钥匙串或自定义 PA 工作目录。请用专门的测试助手和可授权的执行配置，核对开发库 `codeg-dev.db`、助手目录和 CLI 配置，关闭自动合并、推送与发布。不能隔离时停在需要真实模型的步骤。

## D01 · 桌面账号与冻结入口

1. 启动开发版，进入本地工作区。切换到其他应用再切回。确认不要求 Codeg 或 SpaceRing 登录，不弹官方授权页面，底部快捷操作仍可用。
2. 查看设置。桌面保留 Web Service。新增远程访问项隐藏。数据同步仍有配置同步、基础备份与恢复，不展示 `.codegkb` 卡片。
3. 打开开发工作台，检查首页和项目侧栏均无经验入口。旧布局若保存了经验页，刷新后应回到可用标签。
4. 可选验证远程认证。仅在隔离实例中把既有 Web Service 配成回环监听，按设置里的实际端口从另一个终端运行 `curl -i -X POST http://127.0.0.1:端口/api/health`，替换端口后执行。不带令牌或带错误令牌都应返回 401。测完关闭临时服务。若没有启动服务，记录此项未测。

## D02 · 绑定真实成员与独立工作树

1. 将打印的「项目 A」加入工作区。在助手页准备一个主管和两个可区分的工作助手 A、B，均使用允许测试的配置。打开开发工作台，选择项目，启用团队，仅勾选一个文档角色。
2. 在「团队成员」行绑定 A。刷新后换成 B，再选「未绑定助手」。确认成员名称、职责不变，其他项目不受影响。
3. 进入工作台首页，向样例项目保存一张移交卡。目标可用下文。未绑定时，成员不可选，接收为草案被阻止。回项目绑定 A，刷新后重新进入首页，在移交卡选择该成员，接收为 Draft 计划。

   > 只在该任务独立工作树中把 README.md 的 pnpm wrong-cmd 改成 pnpm test。用 grep -n 'pnpm test' README.md 验证。不要改其他文件，不要提交、合并、推送或发布。

4. 查看主管的计划卡。交接只生成草案，批准前不产生工作树。可先用一张单独的草案验证取消，再用新卡执行正例。核对计划所有者、执行助手、目标项目、`task` 模式和工作配置，点击「开始」。若配置或基线变化，核对差异后再确认。若主管没有对应计划卡，记录阻塞，不另建同一任务掩盖问题。
5. 刷新项目，核对成员、Task ID、Worktree ID、原执行会话和真实助手。另开一个终端进入原样例目录，执行 `git worktree list` 和 `git status --short`。预期多一棵任务工作树，原目录干净。重复打开工作台不创建第二份工作。等成员结束写入后再继续。

## D04 · 可信 Diff

1. 在对应成员或任务点「查看 Diff」。打开右栏文件列表与补丁，确认只出现本轮样例变化。在该任务工作树中用 `git diff HEAD -- README.md` 和 `git status --short` 交叉核对。若本轮已有提交，改用原任务基线核对。
2. 在确认没有 Agent 继续写入的样例工作树中，创建一个未跟踪的 `临时验证.txt`，内容写入 `only-A`。刷新工作台或收起再打开 Diff，确认列表与补丁可见。普通 `git diff` 默认不列出未跟踪文件，另用 `git status --short` 核对。
3. 换到没有绑定任务的成员，再退出 Peek。无任务时不应显示 A 的补丁，返回时恢复 A 的任务与证据。有第二个同名样例项目时，分别写不同内容快速切换，旧响应不能覆盖当前任务。
4. 在另一份未改动的测试任务检查空态。没有工作树、缺少基线、读取失败必须与成功无改动分开。不要手工破坏日常工作树或数据库制造错误。无法通过界面构造缺基线或读取失败时，将这两项记为自动化用例覆盖、手动未测。

## D05 · 内嵌 PTY、Ghostty 和关闭恢复

1. 选中 D02 的工作任务，按 `⌘J` 显示底部终端。首次应显示「未关联终端」，不自动启动 shell。点击「新建终端」，输入以下命令并记录目录、当前分支、PID 和 TTY。

   ```zsh
   pwd -P
   git branch --show-current
   echo "PID=$$"
   tty
   export MVP_MARKER=embedded-only
   printf '中文输入测试 ✓\n'
   ```

2. 用聚焦和恢复分屏按钮切换底部与主视口，再用 `⌘J` 隐藏和恢复。切到输出、日志、其他成员、固定标签后再返回。输入 `echo "$$ $MVP_MARKER"`，PID 与变量应保留。按 `⌘E` 打开 Diff 不应启动新进程。默认快捷键如被自定义，以本机设置为准。
3. 在 shell 里运行 `cat`，输入中文并回车，用 `Ctrl+C` 退出。检查 `Ctrl+J` 不收起终端。终端输入时 `Esc` 应交给终端程序。焦点移回页面时，`Esc` 关闭 Peek。`⌘W` 在终端区域用于隐藏视图。
4. 分别用 Worktree 头部和终端栏的「在 Ghostty 中打开」。在新窗口执行 `pwd -P`、`git branch --show-current`、`echo "PID=$$"`、`tty` 和 `echo "${MVP_MARKER:-unset}"`。目录与分支应一致，PID、TTY 独立，不复制内嵌变量。退出 Ghostty 不应关闭内嵌 PTY。未安装分支只在没有 Ghostty 的测试机上验，不要卸载日常应用。
5. 关闭方式设为最小化到托盘。关闭主窗口后重新打开同一任务，重复 PID 与变量检查。点击「终止终端」，确认仅对应终端退出。重开或切换不会自动执行上一条命令。
6. 如有安全的测试重跑条件，先显式终止旧轮次中不再需要的 shell，再重跑任务。新轮次应显示未关联，不应把旧进程作为新轮次终端。最后新建一个测试终端，设置变量后完全退出应用，再用相同测试目录启动。旧进程不应自动重建，必须主动点击新建。

## 记录

每项记录 `通过 / 失败 / 未测`，附版本、任务与工作树标识、轮次、现象和必要的脱敏证据。计划卡存在、PTY 能运行、真实成员改过文件三件事分别核实。不要将令牌、真实私聊或密钥粘贴进报告。
