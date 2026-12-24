# codeg-xeu · Personal Agent 开发入口

2026-12-18｜**当前先证明一条跨助手项目派发可以交付。** 本文记录设计与验收约定，实施和验收均待单独安排。

[已确认的产品方向](ROADMAP.md#architecture-20261217) 包括独立常驻、项目主管统筹、项目隔离、移动端远程开发、整单确认与风险审批、混合模型。交互沿用 Herdr 式工作区。[交接与汇报](ROADMAP.md#handoff) 共用工作记录，[远程访问](ROADMAP.md#easytier) 在 codeg-xeu 内集成可选 EasyTier，手动添加自己的服务，暂缓自动发现。V1 保留原计划归属，网络和移动端不阻塞首轮派发验证。

**12 月 18 日补充**。主线为 Personal Agent 与 Herdr 式定制界面。主管归属沿用方案 B，选模采用[方案 C 与单成员分会话](ROADMAP.md#agent-policy)，首用由用户选一个可用的 DeepSeek 或 GPT 固定型号。项目成员的[经验、上下文开销与换机](AGENT-MEMORY.md)按需读，数值为待测建议。用 Antigravity 开发时复制[分阶段提示词](ANTIGRAVITY.md)，从只读阶段开始，每次只取一段。

先读 [XEU.md](../../../XEU.md) 和 [AGENTS.md](../../../AGENTS.md)，再读 [首轮修复与验收](V1.md)。[团队产品与迁移边界](ROADMAP.md) 只在需要时展开。交给下一位 Agent 时，用下方派工词。

**后续待办，不纳入首轮**：[V5 团队统筹与目标验收、V6 上下文预算与项目记忆](V5-V6.md)。后续按问题选参考：Alma 看会话跟进，DS-Bot 看团队交接，MiniMax Code / Bunny 看[长期事项与模型分工](ROADMAP.md)及[换会话后的工作恢复](V5-V6.md)。这些不是 V1 前置调研或执行授权。

**V7 两条平行待办，均未启用**：[A 自动代码审查](V7-A.md) 只判断变更质量；[B 自主项目维护](V7-B.md) 从 Issue / PR 价值分析走向按授权交付。只读指定路线及 [解耦验收矩阵](ROADMAP.md#v7)，不得自动启动另一条或改变现行发布规则。

**ACP 维护按需查阅**：[接入与兼容性维护手册](ACP.md) 收录声明版本与实际运行版本的区别、升级/回退、定向测试和故障定位。沿用 ACP 主路径；参考 T3 的能力判断和 Orca 的工作树接管，不要求 V1 重建驱动。

## 首次自用要看见什么

> 我在一个开发项目里对自己的 PA 说：「让负责文档的成员修正 README 中一处过时命令，附验证结果。不要提交、推送或发版。」

1. 确认前，卡片让我知道**哪个项目、哪个成员、用什么 Agent、在哪改、交付什么**。我可以拒绝，不产生执行。
2. 确认后，已有工作助手用自己的 Work Agent 在项目独立工作树改文档。原 PA 保留计划、跟进和停止权。能打开实际工作、看 Diff 和测试结果。
3. 失败就显示原因；待人工处理就如实停在那里。示例项目禁用自动合并和外发，交给我查看不等于已合并。第一批验收到“证据可检查、状态诚实”，不要为了绿灯改变产品的完成语义。

先在有初始提交的临时 Git 仓库中跑，再由用户选一个日常项目试用。**不等新团队页面、六套人格、移动端重做或 Herdr 编译完成。** BoX 是示例名，不把私人资料写入产品。

## 派给 Alma 统筹模式或单个 coding agent

```text
目标仓库 Xeubad/codeg，默认分支 main。先核实项目根和实际 HEAD，完整读取 XEU.md、AGENTS.md、docs/xeu/personal-agent/README.md 与 V1.md。已存在同一任务就先接续，不重复派发。使用统筹模式时，主会话只派发、核证和纠偏；实际读写、构建、测试由有权限的子会话完成。没有统筹工具时由单一执行者承担，不伪造复核。

本轮仅做 V1 的“首次自用批”：FIX-01、FIX-02 只读基线检查 → FIX-05 卡片信息 → FIX-04 的 task 主路径 → FIX-06 / FIX-07 中影响此路径的拒收用例 → 隔离演示。先返回工作树分组、最小写入清单、已知阻塞和第一个能失败的测试。若已明确授权开发且可安全隔离，继续最小实现和验证，不只写计划；若只授权分析则停在方案。未经授权不整理现有 Git 历史、不切换脏工作树、不下载或安装、不调用付费 Agent、不访问真实用户数据、不对外提交或发布。不得漏掉现有未跟踪迁移和测试。无法获得包含本地 PA 改动的安全开发基线时，先列最小授权请求。

完成后交付：针对哪个 SHA 和哪些未提交改动、变更文件、实际命中的测试名/数量/结果、拒收负例、隔离演示的项目与执行归属、仍缺的证据、用户如何复测。单测、模拟执行、真实 Agent 分开汇报。遇到新阻塞先定位，不顺手重构。达到首次自用验收或需要我决策时停下。其余 V1 项、V2 团队、V3 统筹与手机、独立 Review、上游同步、Herdr 都不自动启动。
```

<a id="local-account-boundary"></a>

## 桌面本地路径与官方账号边界（2026-12-24）

**本轮范围**：桌面本地（Tauri 桌面主窗口）进入工作区和日常使用不再依赖官方 Codeg/SpaceRing 账号登录态。Codeg Web 的浏览器 SRN 会话入口与 Web/API/移动端认证均保留，不随本轮关闭。其余远期计划（V5/V6、V7、V2 团队、V3 统筹与手机等）仍为**待定 / 未启用**，不因本轮自动启动。

**已禁用的桌面官方登录态行为**：

- 后端启动不调用 `srn::desktop::start` 的有效路径（直接跳过），窗口聚焦不再调用 `srn::desktop::window_focused` 的在线检查；`Desktop` 的 `AccountService` 以 `official_account_disabled: true` 构造，`state` / `startup` / `sign_in` / `reopen` / `cancel` / `check` / `sign_out` 均直接返回 `signedOut`（或 `remote: notSignedIn`），不读/写/删系统钥匙串，不请求 SpaceRing，也不打开授权页。`srn_*` 桌面命令保留注册以兼容旧前端，但按禁用态应答；`srn_open_manage_connections` 为无操作。
- 前端桌面状态栏只挂载 `StatusBarQuickActions`（保留快捷操作菜单），不再挂载 `StatusBarSrn`，因此不发起 `srn_account` / `srn_check_online` 等调用，不显示官方登录/绑定入口。Codeg Web 仍使用 `StatusBarSrn`。
- 既有钥匙串中的官方登录记录不会被读取、刷新、删除或覆盖；本地数据库、设置与模型凭据不受影响。

**保留的安全边界**：

- Codeg Web 的 SRN 登录路由仍在 [srn/web/routes.rs](../../../src-tauri/src/srn/web/routes.rs)，`/api/account/srn`、`/api/account/srn/login`、`/api/account/srn/logout` 仍经过实例认证，回调只完成同一浏览器已发起的流程。
- Web / API / 移动端入口认证不变：[web/auth.rs](../../../src-tauri/src/web/auth.rs) 的 `require_token` / `require_auth`、[web/proxy_auth.rs](../../../src-tauri/src/web/proxy_auth.rs)、[src/app/login/page.tsx](../../../src/app/login/page.tsx) 与 [web-auth.ts](../../../src/lib/transport/web-auth.ts) 的令牌流程均保留。
- 模型凭据仍由 provider 配置与凭据存储管理（[model_provider.rs](../../../src-tauri/src/db/entities/model_provider.rs)、[commands/model_provider.rs](../../../src-tauri/src/commands/model_provider.rs)、[config_sync/credentials.rs](../../../src-tauri/src/commands/config_sync/credentials.rs)、[provider_binding.rs](../../../src-tauri/src/acp/provider_binding.rs)），与官方账号登录态分离，未删除或改写。
- 本地身份、设备认证与系统钥匙串中的其他条目（GitHub、频道、WebDAV 等）不属于官方登录态，未改动。

**可复现验收步骤**（只使用测试/临时数据目录，不动真实用户数据）：

1. 桌面全新状态：设置独立 `CODEG_DATA_DIR`（如 `/tmp/codeg-xeu-verify`）启动桌面，确认直接进入 `/workspace` 本地使用路径、不需要官方登录、不弹出官方授权页；打开底部状态栏菜单可正常看到并使用快捷操作，但无 SRN 登录/账号入口。
2. 既有状态启动不自动恢复/刷新：Rust 定向用例用内存钥匙串预置登录记录，以 `official_account_disabled: true` 运行 `startup`、`state`、`check`、`sign_in`、`sign_out`，断言状态始终 `signedOut`、无 SpaceRing 请求与登录请求、钥匙串记录原样保留且日志中没有任何 `store get/set/delete`。
3. 既有本地数据可读：在临时数据目录放入/复用测试数据库启动，核对原会话/设置/模型配置仍可读；不改动真实 `~/Library/Application Support/app.codeg.xeu/`。
4. 受保护远程入口仍要求认证：不带 Bearer 的 `POST /api/health` 与实例 API 返回 401（`WWW-Authenticate: Bearer realm="codeg"`）；带错误令牌仍 401；`web::auth` 与 `srn::web` 定向测试保持通过。

## 状态与交接

- 新会话核对 `git status -sbuall`、暂存差异、相关源码、已跑测试及对应提交。新 worktree 只带已提交内容；如果缺少本地 PA 变更或本文，不得当成同一基线。未明确授权不提交这些文档。
- 每次报告一行：`卡号 | 基线/差异 | not_started / in_progress / blocked / passing | 命令与结果 | 人工证据 | 未验证项 | 下一步`。只有客观证据齐全才通过。首次自用不是完整 V1，更不是公开发布。
- 收尾优先让用户实际试一次，记录一次“我不得不离开 PA 去找信息”的具体动作，下一轮只解决最频繁的那一个。不要用功能数量决定要不要换宿主。
