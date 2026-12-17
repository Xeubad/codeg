# codeg-xeu｜ACP 接入与兼容性维护手册

[开发入口](README.md) · [产品路线](ROADMAP.md) · [V1 隔离验收](V1.md) · [fork 规则](../../../XEU.md)

**决策：保留 ACP 主路径，先验证能力与版本组合，不重写接入层。** 本文是维护建议与验收标准，不是版本升级、执行付费任务、改配置或发布的授权。2026-12-14 核对本地 `6c5589741` 加未提交工作树；行号仅用于定位，升级或拆 crate 后按符号重查。未做真实 Agent 联调，不把源码声明写成运行结论。

## 哪些变化不靠合并 codeg 上游解决

合并上游能带回宿主代码、依赖声明和内置分发定义，不能保证某台后端实际启动的程序、用户自定义注册、模型能力、历史会话或 fork 私有改动与它相容。只追自己常用的执行路径和本次变更波及的路径，不接手全部厂商适配器的发布工作。

| 层 | 这次看到的源码基线 | 维护时核对什么 |
|---|---|---|
| 宿主与协议库 | [Cargo.toml](../../../src-tauri/Cargo.toml#L195) 启用会话 fork 和回合用量相关的实验特性；[Cargo.lock](../../../src-tauri/Cargo.lock#L47) 的 `agent-client-protocol` 为 `3.4.0`、[schema](../../../src-tauri/Cargo.lock#L74) 为 `1.12.0` | 依赖约束、实际锁定版本、特性和反序列化变化一起审。库版本不等于线上的协议版本 |
| 连接协商 | [initialize](../../../src-tauri/src/acp/connection.rs#L9509) 使用 `ProtocolVersion::V1`；[能力读取](../../../src-tauri/src/acp/connection.rs#L9594) 包含 load、fork、resume、close 和扩展 rewind | 记录请求与响应、声明及实际效果；不凭依赖版本宣称支持 ACP v2 |
| 桥接型 | [Claude 适配器](../../../src-tauri/src/acp/registry.rs#L4012) `0.115.0`，声明 Node ≥22.0.0；[Codex 适配器](../../../src-tauri/src/acp/registry.rs#L5758) `2.13.0`，声明 Node ≥20.3.0 | 区分适配包、其实际调用的 SDK/运行时、系统 CLI 和 Node。CLI 正常不等于桥接正常；依赖可能内嵌，不把全局版本当实际子进程版本 |
| 原生 ACP | [OpenCode](../../../src-tauri/src/acp/registry.rs#L6496) 内置分发 `2.4.5`、`opencode acp`；[MiniMax Code](../../agents/minimax-code.md) 使用后端安装的 `mcode acp` | 核对启动来源、工作目录、模型选项和恢复要求。能接 `mcode` 不代表能控制 Bunny 桌面功能 |
| 实例与环境 | [内置与桥接区别](../../../src-tauri/src/acp/registry.rs#L429)、[自定义注册](../../../src-tauri/src/acp/custom_registry.rs#L1)、[启动预检](../../../src-tauri/src/acp/preflight.rs)、[缓存版本](../../../src-tauri/src/acp/binary_cache.rs#L726) | 分清内置、用户指定、受管缓存及系统安装；在真正运行后端的机器检查。桌面和服务进程不一定继承交互终端的 PATH；未观测到的版本填未知 |
| fork 产品行为 | [进程与 cwd](../../../src-tauri/src/acp/agent_process.rs#L1)、[会话事件](../../../src-tauri/src/acp/agent_session.rs#L3)、[子会话委派](../../../src-tauri/src/acp/delegation/broker.rs#L3)、[PA 派发](../../../src-tauri/src/personal_agent/dispatch.rs) | 验证派发归属、隔离工作树、审批、事件重放和证据。协议握手成功只说明能通信，不等于可交付 |

## 维护节奏与最小操作

1. **首次建立基线**：只选日常主力桥接 Agent 和一条原生 ACP 对照路径。例如平时用 Claude、Codex 就分别记两行；无第三个已装 Agent 时先用合成回放，不为凑矩阵安装。保留最近一次通过组合与失败样本。
2. **按事件复核**：应用、适配器、SDK、底层 CLI、Node、注册来源或运行主机变化，或出现启动、恢复、权限、用量异常时先比对基线。平时按需看 [Claude 适配器发布](https://github.com/agentclientprotocol/claude-agent-acp/releases) 和 [Codex 适配器发布](https://github.com/agentclientprotocol/codex-acp/releases)。有新版不是升级理由；明确要修复的问题、兼容要求或收益再试，不设自动追新任务。
3. **升级前**：按 V1 保全混合工作树。核对目标系统与运行环境要求、发布说明、安装来源、旧会话格式兼容性和可用的回退版本。用独立基线和合成数据，一次只改一层；若适配器捆绑运行时，作为一组变化记录。不要全量更新依赖、清全局缓存、覆盖用户注册或在日常数据库试降级。
4. **升级中**：内置分发变动核对包名、版本、运行要求、平台分发和相关断言；修改 Rust 依赖时核对锁文件和实验特性。核实实际启动版本，而非只看注册表。先回放、再按授权跑真实 Agent，最后走一次 PA 的 `task` 路径。普通会话与 PA 分开出结果。
5. **失败时**：暂停受影响的自动派发，保存脱敏证据，确认旧任务是否已产生外部效果，不能因超时盲目重试。仅还原本轮改动的版本组合或覆盖设置，重启受影响的测试进程，用相同输入复测。旧版读不了新会话时保留原件，改用升级前的隔离副本；不要重置工作树或删用户历史。已公开的应用版本按 fork 规则另发修复版。
6. **保留或撤销**：候选解决目标问题且原有关键路径通过才推广。上游已修复且本地回放也通过，就去掉临时补丁。未联调的端标“未验证”，不把 macOS 桌面结果外推至服务器或 Windows。

**每次留一行证据**（示例字段，不写真实对话、绝对私有路径、凭据或原始环境变量）：

```text
日期 / 宿主 SHA+本地差异 / 平台与实例别名 / 来源与启动器 / 适配器+实际运行时+Node / 请求与协商版本 / 能力差异 / 测试名与命中数 / 真实执行证据或未测原因 / 结论 / 可回退组合
```

## 仓库内复核命令

仓库根运行，先做只读盘点。`git diff HEAD` 不包含未跟踪文件，配合 status。下面只检查分发声明，不能代替进程观测。

```bash
git rev-parse --short HEAD
git --no-optional-locks status -sbuall
git diff --stat HEAD -- src-tauri/src/acp src-tauri/src/personal_agent src-tauri/Cargo.toml src-tauri/Cargo.lock
rg -n -A1 '^name = "agent-client-protocol(-schema)?"' src-tauri/Cargo.lock
rg -n 'package: .*agentclientprotocol/(claude-agent-acp|codex-acp)@|cmd: "opencode"' src-tauri/src/acp/registry.rs
rg -n 'InitializeRequest::new|let supports_(fork|resume|close|rewind)' src-tauri/src/acp/connection.rs
```

下列是**未来改动时**的最小回归命令，会编译并占用磁盘。只在已授权的隔离工作区使用，先看 [项目测试约定](../../../AGENTS.md) 和 `out/` 要求。保留 `--locked`；锁文件需要变更时先单独审查。每条都要看到对应测试真实运行且非零命中，不能只看退出码；改到服务端、前端或 PA 再补对应检查。

```bash
(
  set -e
  cd src-tauri
  export RUST_MIN_STACK=8388608
  cargo test --locked --features test-utils --lib registry_pins_current_acp_agent_versions
  cargo test --locked --features test-utils --lib an_attached_session_receives_updates_the_agent_sent_before_the_response
  cargo test --locked --features test-utils --lib counters_are_not_guessed_for_unknown_or_cumulative_adapters
  cargo test --locked --features test-utils --lib resuming_an_assistant_child_replays_its_snapshot
)
```

以上分别检查版本声明、早到事件、计数器语义和委派恢复快照。它们不启动整套真实 Agent，也不能替代以下场景。若升级后模块迁移或测试改名，先按行为重新定位，不接受零命中。

## 回归矩阵：至少看一次失败路径

使用可丢弃的合成仓库与隔离 `CODEG_DATA_DIR`；该变量不隔离外部 CLI 的用户目录，另核对 Agent 配置、工作目录与外发权限。无授权只做离线样本，不用日常会话试错。

| 场景 | 通过证据 | 拒收条件 |
|---|---|---|
| 启动与能力 | 预检 → initialize → 新会话 → 一条提示 → 有效终态；缺失能力显示不可用或未知 | 无响应一直显示运行、异常退出当成功、未知权限自动允许 |
| 流式输出与审批 | 重放早到、重复、迟到的更新；拒绝一次合成文件写入，检查实际文件未变；批准一次只执行一次 | 输出丢失/重复、越过拒绝、旧卡批准新任务 |
| 断线与恢复 | 同一执行实例和项目按已协商能力验证 load/resume；不支持时明确提示新开会话，保留原工作引用 | 换实例或工作树后静默续错任务、重放历史造成二次执行 |
| 并行与取消 | 两个合成工作树并行，子任务先结束，停止其中一个，核对另一任务、进程与最终 Diff | 父任务被提前结算、串任务、停止后继续写入 |
| 用量与压缩 | 对比原始样本、适配器解释、PA 决策及真实压缩次数，分别测未知、累计、重复、过期样本 | 把缺失用量当零、把累计当增量、冷却后仍拿旧样本反复触发 |
| PA 自用 | 一个成员按 [V1](V1.md) 在正确工作树修正文档，核对实际执行器、Diff 与检查结果 | 仅有聊天回复、缺证据却通过、未经授权合并或外发 |

## 排障先找出错层

- **CLI 可以用但 codeg 连不上**：比对后端实际启动来源、Node、桥接包和 cwd，再分辨进程未启动、握手失败、会话创建失败。只升级系统 `codex` 不一定改变适配器实际驱动的版本。
- **能聊天，不能续接或中途补充**：检查 `load`、`resume`、运行中追加是否分别支持；对照实例、目录、原始会话标识。不能追加就明确排队或请求重派，不能伪装已送达。
- **上下文反复压缩**：先分清 [回合用量](../../../src-tauri/src/acp/reported_usage.rs#L1) 与实际窗口占用，再检查 [PA 压缩判断](../../../src-tauri/src/personal_agent/compaction.rs#L1)。用同一采样跨过 120 秒冷却做负例；这是待验风险，不预设问题出在 ACP。
- **界面与落盘不一致**：先对比同一任务的结构化事件、会话回放、工作树和前端状态。保留最小合成样本，记录事件顺序和预期终态；按首个出现偏差的层修复，不在 PA 层堆厂商判断。

## 从同类产品借什么

- [T3 驱动边界](https://github.com/pingdotgg/t3code/blob/ed917ee4b86d6c7f555fc1a43686b8e64b04ec45/docs/internals/03_providers.md)：把协议差异收在接入层，按实例区分能力，用真实顺序的脱敏事件做回放。通用 ACP 不默认接受某家私有语义。其 [ACP v2 预览与回退](https://github.com/pingdotgg/t3code/blob/ed917ee4b86d6c7f555fc1a43686b8e64b04ec45/docs/user/providers-acp.md) 只作研究参考；先验证本地 SDK、对端和 V1 回退，不全局切换。
- [Orca 原生聊天与终端](https://orca.dev/docs/agents/native-chat)：区分结构化会话、终端记录视图和原生终端，显示同一工作树的接管入口。终端能输入不等于能结构化取消、恢复或自动验收。保留原入口，不把现有会话暗换驱动。
- [Zed 外部 Agent](https://zed.dev/docs/ai/external-agents) 与 [JetBrains ACP](https://www.jetbrains.com/help/ai-assistant/acp.html)：参考注册、安装和诊断体验。自定义注册与内置分发分别验证，不因名称相同而继承后者的专属扩展或权限。

**何时考虑原生驱动**：只有高频操作能稳定复现 ACP 缺口，升级或最小兼容补丁仍无效，且同输入对照证明厂商原生接口可解决，才单独提案。先试一个 Agent、一个能力，写清维护成本、禁用开关、历史兼容和退路。没有证据，不另起多驱动框架。
