# Skill 交付要求

Skill 是唯一的 Agent 接入方式。本地 CLI 提供建模、检查和导出能力；`.iforge` 是可重建的设计源。每次调用独立运行，显式传入源文件和输出路径。

## 安装与更新

- **离线包**：从[下载页](../README.zh-CN.md#下载)选择平台，解压后复制整个 `fanshape/` 到 Agent 的技能目录。更新时整目录替换。用 `manifest.json` 的 `cli` 定位程序，检查 `--version` 和 `doctor --json`。
- **仓库版或聚合平台**：抓取完成[四平台同步](Build.md#仓库-skill-同步)的 `skills/fanshape/` 整个目录，保留可执行权限。根据系统和架构选 `bin/<平台>/manifest.json`，从同目录运行 `cli`。PowerShell 可用 `scripts/Resolve-FanShape.ps1` 自动选择并检查。运行库缺失、平台或版本不符时停止，不混用安装目录。
- **纯源码版**：仅在没有 `bin/` 和根清单时，才用 `FANSHAPE_CLI` 指向可信的兼容程序绝对路径，或[从源码打包](Build.md#构建)。

CLI 发现更新时通过 JSON 的 `update_available` 或文本模式的 stderr 提醒 Agent。先告知版本和发布页，未经同意不安装。要求离线时，在解析程序路径前设置 `FANSHAPE_NO_UPDATE_CHECK=1`。见[版本提醒](Agent.md#版本提醒)。

## 按任务查阅

从 [SKILL.md](../skills/fanshape/SKILL.md) 开始。简单改参只需[核心操作](../skills/fanshape/references/core/editing.md)。涉及公差、紧固或制造时查[工程方法](../skills/fanshape/references/engineering/index.md)；涉及具体产品时再查[领域指南](../skills/fanshape/references/domains/index.md)。维护者可参考[分层与扩展规则](SkillDomains.md)。

## 能力边界

| 任务 | Skill：本地文件工作流 |
|---|---|
| 发现能力 | `SKILL.md`、包内参考、`spec --topic` |
| 添加与发现本地零件库 | 用户授权后 `library add`，独立进程 `library list`；选型前 `parts search` 联查启用的库 |
| 复用候选 | `parts show` 核对产品与变体，`parts prepare` 验证明确选择；项目只引用显式文件和摘要 |
| 建模、改参、增量编辑 | CLI `eval`、`--set` 或 `--patch`，用 `--save` 另存 |
| 参考图还原 | `references/core/reconstruction.md`、本地 PNG、另存改参副本复测 |
| 大型 CAD 浏览 | `inspect STEP --query` 使用 `tree/node/reference/batch`；`preview STEP/STP/BREP --out` 可用 `--cad-cache`，`--show-partial` 仅作残面诊断，`inspect --member-timeout-ms` 超时须报告 `indeterminate`，不验收。见[工作流](Agent.md#大型装配浏览与预览) |
| 局部检查 | 读项目文件、`inspect SOURCE --query`、`lint` |
| 机构建模与检查 | [模板、双侧闭环和测量](../skills/fanshape/references/core/mechanisms.md)，从 `assembly` 与 `motion` 区分测量、干涉和未检查样本 |
| 批量验收 | `inspect SOURCE --query` 传 `kind=acceptance`；`eval --checks @文件 --require-pass --json` 在同一精确构建交付前复查接触链、滑动配合和工作空间，见[实跑与反例](Agent.md#接触链工作空间和发布条件) |
| 多工况 | `inspect SOURCE --query` 传 `kind=study`，核查工况、连接点、固定构造及全体干涉；`coverage` 核对机构范围；`--steps DIR` 逐工况核验后交付 STEP，`--table` 保留每工况实际读数、刚性及干涉覆盖 |
| 自动化留证 | `--receipt 新文件.json --issues-only --json`，验收、试算、研究或交换核验可用 `--require-pass`，未达标退出 6；见[完整留证](Agent.md#完整留证和批量交付) |
| 参数试算 | `inspect SOURCE --query` 传 `kind=trial`；选定后从原文件 `--set` 另存 |
| 纠错与恢复 | 留存原文件，丢弃失败候选，重新打开选定版本 |
| 交付 | `--no-overwrite` 逐文件保护、`inspect --against` 独立回读摘要，`--query` 可选材料差与接口 |

新增能力要说明如何发现、执行、验证和恢复。用 `--json` 读取未舍入的数值、警告和错误；保留原文件，另存新版本。交付部分失败时，逐项检查文件是否存在，从成功保存的源重试缺失的输出。

`library` 的用户级注册表是显式配置，不是后台进程或会话记忆。它只服务于发现和选型；`eval`、`inspect` 和 `export` 不应根据库内容重新选型。支持同一配置目录下多个会话和项目，禁止随包携带用户库、路径及缓存。见[本地零件库](Agent.md#本地零件库)。

## 分发与验收

- **Skill**：根目录 `fanshape/` 与元数据名称一致；入口、界面元数据、按需参考、可编辑样例、辅助脚本的引用必须在目录内闭合。完整包另含 `bin/`、运行清单及必要许可证。不捆绑项目开发与发布文档、回归测试工具。
- **验收**：运行 `tests/skill.ps1` 检查资源和示例。`scripts/package.ps1` 解压后调用 `tests/verify.ps1`，从无关目录检查真实 CLI 的版本、主题、建模、连续文件编辑、原件保护、装配检查、工程试算、保存重建、部分交付失败和 STEP/BREP 回读。
- **禁止假通过**：不能依赖开发机 SDK、全局安装、残留输出。固定回放只测预设操作，不能视作 Skill 的实际使用评测。平台和宿主兼容性按实测范围报告。
