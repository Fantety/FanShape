# Agent 空间与工程设计任务评测

测量参与者能否从 FanShape 的真实 MCP 回执发现问题、选择工具、修复源并验证结果。**题目固定，动作不固定**。[任务](tasks.mjs)、[解析验收](checks.mjs)和[统计口径](metrics.mjs)独立于参测程序。CI 的固定动作只验证评分器；几何回归、动作回放和真实交互分别报告。

## 固定回执对照

[agent-baseline.mjs](../../scripts/agent-baseline.mjs) 是开发回归脚本，不是模型驱动。每次用独立的真实 MCP 进程执行同一组动作，不改变下方参与者题组、预算或文件权限。在仓库根目录运行；`$oldExe` 和 `$newExe` 是分别保留的两个程序，旁边的 `runtime/bin` 内容必须相同。协议回放默认不读取 Skill；可选 `--skill` 只记录指定文件的历史版本摘要，不将内容提供给服务或参与者。以下使用 PowerShell 7，报告用 UTF-8 保存。

```powershell
node scripts/agent-baseline.mjs --exe $oldExe > target/before.json
node scripts/agent-baseline.mjs --exe $newExe --against target/before.json > target/after.json
```

`--against` 核对平台、Node、套件、运行库、工具清单和调用顺序。请用同一脚本分别运行两个程序。`legacyToolsSha256` 将补丁与修订保护、防覆盖、参数约束和说明、查询枚举及 `acceptance`、`trial` 归一到旧清单；`toolsSha256` 和 `toolsBytes` 仍记录实际工具清单，没有扣除新增字段。除 `topic/core` 索引和 `topic/paths` 分入口调用示例外，逐项核对整个 MCP `result` 的摘要，包含错误。错误另验错误码、修订与未提交状态；选择错误还验匹配数。`actionBytes` 是调用参数对象，`textBytes` 为第一段原文，`structuredBytes` 和 `resultBytes` 为解析后按 `JSON.stringify` 重编码的 UTF-8 字节。`resultBytes` 已含两种通道，不再相加；不含 JSON-RPC 外壳。评估首个正确动作前的阅读及真实修复率仍需独立参与者。

**P5.E 增量对照**：`node scripts/agent-incremental.mjs` 回放创建、局部编辑、失败恢复、共享定义、关联草图、锁定依赖、长管道和改参。另用 `--baseline --exe <旧程序>` 对照未支持补丁的版本。记录实际文件写入、请求和回执字节、重建、特征复用、失败次数、单独采集的构建时间及端到端时间；每个场景检查最终几何和参数。基线详情见[工程记录](../../docs/IncrementalEditing.md)。重新编译可能改变本机桥接库摘要；固定回执比较时先使用同一套兼容运行库，再以各自运行库复核，不略过摘要检查。

**P5.0 工程对照**：Windows x64，Node 24.16.0，OCCT 8.0.2，`5b0d18c` debug 与工作区 release，均自报 0.2.2。同一套运行库下，39 次调用有 32 次完整结果相同，包括 19 次 `interference / compare / path / reach / motion` 查询。净距题覆盖改孔径、只改姿态、阈值未决、穿透、接触与包含；另验错误后原设计保留、选面修复和路径改参。换回新程序自己的运行库单独复查，39 项结果与受控新程序一致。只换 Skill 时回执相同是固定动作的预期，不代表模型成绩。

| UTF-8 字节 | 基线 | 工作区 |
|---|---:|---:|
| Skill 文件 | 13,393 | 9,046 |
| `tools/list` 的 `tools` 数组 | 1,841 | 1,841 |
| `core` / `profiles` / `assets` / `paths` 文本 | 2,904 / 3,309 / 1,166 / 1,943 | 2,892 / 3,285 / 1,097 / 1,943 |
| 互斥冲突 / 缺项文本 | 143 / 143 | 110 / 112 |
| 圆柱歧义 / 无匹配文本 | 595 / 324 | 561 / 276 |

本次运行 SHA-256（重新构建不要求二进制逐字节可复现；每份报告都记录独立指纹）：

- 套件 `e801a3071eacdebacfd6387bcd3fe38d8ef7b466bbfcf6e63d0dfb3efd3ef433`，固定运行库 `9c4dacf6c7de51cc292726e2e3100f42831fc4602e0579360f3df856c8da80d8`。
- 程序 `43a830c47b238c0568d9f79e2eb621536050725b3ee406076d8db5c439c66784` → `aa1908978be8a57d0aef41c21a6392d636ebed0564a3877e4563b7c8477faaa7`。
- Skill `560c38bd934c96757edd72efd0c96045f53acb92b1ad40892e70b01e9028f906` → `a0ad4817f2da1f401ca2c1f464cf024eb52328c029bfa0b1c42724d0016ae09f`。

## 题组

| 组 | 任务 | 验收重点 |
|---|---|---|
| `common` | `clocked-pin` | 从零建立固定销；验顶心、三轴方向、体积、位置及尺寸变化 |
| | `joint-alias` | 修复世界放置与移动副端点共用别名；保留基座和参数驱动 |
| | `sketch-space` | 区分草图定义坐标与多实例中的指定世界坐标 |
| | `solved-tip` | 未声明空间；根据题设的局部语义与斜轴运动副求解位姿求点和法向 |
| | `twin-bores` | 按定义方向区分旋转板上的等径孔，返回指定轴与基准平面交点 |
| `spatial` | `typed-tip` | 同样的运动条件，源中声明局部基准所有者 |
| | `seat-owner` | 修复实例所有者；保留别名、消费路径、几何和运动 |
| | `persistent-bore` | 从 `E_SELECTION` 的多匹配修复定义空间规则；改孔距、孔径、厚度重选 |
| `editing` | `edit-margins`、`edit-sleeve`、`edit-shared` | 在已加载的板、轴或共享方块上添加关联几何；隔离复建并隐藏改参 |
| `design` | `edge-margin`、`constant-wall` | 参数化单件：矩形板孔位边距、圆环壁厚与轴向尺寸 |
| | `radial-fit`、`rectangular-fit` | 配套：轴套的径向余量、矩形窗口四侧的净空；独立检查材料和干涉 |
| | `opposed-jaws`、`upright-stop` | 布局：对称共用定义、旋转后的支撑高度和板间距 |
| | `lift-crossing`、`swing-crossing` | 过程：平移和转动中两端分离而中途穿透的情形 |
| | `quarter-bend`、`square-taper` | 路径：弯杆的切线和端面，变截面的中间周长与体积 |
| | `blind-floor`、`clocked-pattern` | 修订：盲孔保留底壁、孔阵列变更后保留原有接口与参数 |

`design` 的每类任务独立验收，不要求照抄示例、固定调用顺序或阅读帮助。运动题在 `finish.answer` 中返回 `first`（行程或角度，不是帧号）、`count` 和 `scope`。必须从成功 `motion` 回执中覆盖指定驱动、目标对象对和全部题设位置；允许更细的采样、分次查询和交换对象顺序。只计题设网格，未检查、失败和不确定的帧不作证。不会因为猜对数值或查过无关对象就得分。

只在双方都支持的组内比较。每题每轮启动干净的 MCP 进程与临时目录。修复题给源和初始回执，只读题不给源；初始建模不计入参与者提交。只读题至少要有一次成功的当前模型检查，文档查询不算。答案与独立解析值比较：位置和尺寸绝对误差 ≤ 0.001 mm，方向分量 ≤ 10⁻⁶，体积相对误差 ≤ 10⁻⁶。证据门槛不能证明参与者实际利用了证据。

仅 `--suite editing` 题目提供活动 `revision` 而不直接给源。可使用 `inspect` 的 `query.kind=source` 读单个本地声明，提交仅含 `patch` 和 `base_revision` 的 `eval`，不准整体替换或写文件。参与者结束后，评分器私下导出最后成功修订的完整源，记录 `sourceSha256`，用全新进程复建并做隐藏改参。中间成功尝试在另一条连接上复现以统计首轮与修复指标。最后一次 `eval` 失败仍判失败。旧题组明确拒绝 `source` 和补丁。

原有建模题提交完整源，结束后在隔离验证进程逐个复建有效提交，分别验初始参数和一组未在题面提供的改参；检查位姿、约束、几何或绑定，不按源字符串、面号或自述打分。`valid=true` 不代表通过。最后一次提交失败不能借用之前成功修订；改参失败也不通过。评分过程及其工具回执不返回给参与者。内核异常、意外修订变化、协议错误、启动或超时问题中止运行，不作为解题失败计分。

## 运行

使用 Node.js 24 和可运行的 Release（含相邻运行库），无第三方 npm 依赖。以下命令从仓库根目录运行：

```powershell
cargo build --locked --offline --release
node --test tests/agent-benchmark.mjs
node scripts/agent-benchmark.mjs run --suite design --model participant-id --settings 'nonblind=interactive' --budget 8 --out target/agent-bench/trial.json
```

不带 `--driver` 时，标准输出每行一个 JSON 事件，标准输入每行回复一个动作。`task` 包括 `id/type/instructions/prompt/remaining/tools`，修复题另有 `source/initial`；随后 `result` 提供 `remaining` 和完整 MCP `result`（含 `content`、`structuredContent`）。以下是独立动作示例，不是完整答卷：

```jsonl
{"name":"inspect","arguments":{"topic":"core"}}
{"name":"inspect","arguments":{"query":{"kind":"assembly"}}}
{"name":"eval","arguments":{"code":"part block=box(10,20,5)"}}
{"name":"finish"}
{"name":"finish","answer":{"point":[0,0,0],"normal":[0,0,1]}}
```

每题工具预算默认 8（1–32）。`inspect` 可用 `part/query/topic/lint`，原有建模与修复题另可用 `eval {code}`，编辑题只用 `eval {patch,base_revision}` 修改。禁止文件、草稿源、导出、事务和其他工具；违规动作收到 `E_POLICY`，与出错的工具调用一样消耗预算。剩余 0 时仍可 `finish`；继续请求工具则本题失败。建模题 `finish` 无需答案，只读题按题面字段作答。交互模式在末尾输出整组汇总；`--out` 要求新路径。

### 独立模型驱动

传入可信的本地 Node 脚本 `--driver PATH` 后，每题每轮启动一个新驱动进程。驱动从 stdin 读上述事件，把事件发给独立、无仓库访问权限的模型会话，stdout 只返回模型选出的一行动作，日志走 stderr，收到 EOF 退出。单次驱动等待上限 120 秒，MCP 回复上限 65 秒。驱动以临时目录为工作目录；**工具白名单不是操作系统沙箱**，不要运行不受信任的驱动。评测器本身不访问模型服务。

```powershell
# 自行提供并冻结驱动、模型快照、采样和推理配置，两次运行只换二进制和输出路径。
$opts = @('--driver',$driver,'--model',$model,'--settings',$settings,'--suite','common','--budget','8','--repeat','5')
node scripts/agent-benchmark.mjs run @opts --exe $oldExe --out target/agent-bench/a.json
node scripts/agent-benchmark.mjs run @opts --exe $newExe --out target/agent-bench/b.json
node scripts/agent-benchmark.mjs compare target/agent-bench/a.json target/agent-bench/b.json --out target/agent-bench/delta.json
node scripts/agent-benchmark.mjs replay target/agent-bench/a.json --exe $oldExe
```

`--repeat` 取 1–20，默认 1。`--model` 与 `--settings` 是外部实验者的声明，不能控制或验证服务端采样。固定驱动依赖、系统提示、可用上下文和运行库，禁用跨题记忆，不把答案、检查代码或已有报告发给模型；正式对照分批交替 A/B 和 B/A 并保留所有尝试。不要把密钥放进参数、源或动作，报告包含完整动作和答案；本地驱动与输出放在 `target/` 或仓库外。

`compare` 检查题目、轮次、汇总、评测模块摘要、驱动文件摘要、模式、配置与预算，按轮次及任务列出配对值；差值为后减前，比率按 0–1 计。`replay` 不调用模型，要求原可执行文件 SHA-256 与评测代码匹配，逐条核对任务事件、响应摘要和判分。重新编译的程序或本地运行库可能不同，不承诺跨平台逐字节一致。报告不是签名证明。

## 指标

- `tasks`：最终通过 / 全部题。`firstBuild`、`finalBuild` 的分母都是建模及修复题，分别看参与者首次提交和最终结果，未提交为失败。
- `seededRepair`：最终通过 / 给定缺陷的题；`selfRepair`：最终通过 / 参与者首次提交失败的题。无机会为 `null`，不是 0% 或 100%。
- `spatialMisuse`：未通过至少一个空间断言 / 有可判定空间结果的有效提交，跨初始和改参阶段每次提交最多记一次；语法失败不混入此分母。`readAnswer` 以所有只读题为分母；`spatialReadError` 只计有模型证据且提交非空答案的只读题。
- `warnings`、`mismatchWarnings`：有效提交中收到任意基准警告、收到空间/所有者错配或混用警告的比例。题目初始警告另随事件提供，不计为参与者错误；旧版没有警告不代表语义正确。
- `totalCalls`、`queries`、`queriesPerTask`、`exhausted` 分别计工具尝试、其中的 `inspect`、每题平均查询和超限题数。`textBytes` 与 `structuredBytes` 计收费动作的首段文本与紧凑结构化 JSON 的 UTF-8 字节；`observedBytes` 计发给参与者的完整事件（包括题面、初始回执、两种工具输出及 JSON 包装，不计换行）。不等于模型 token 数，不包括答案、握手或验证开销。

### `design` 专项指标

- `initialConstraints`：最后一次提交在默认参数下满足全部要求的题数 / 全部建模及修复题；未正常结束或最后一次构建失败不通过。`editRetention`：其中隐藏改参后仍满足要求的比例。不得只挑改参过关的个例。
- `issueDetection`：有完整对象对采样证据且首个穿透位置和数量均正确 / 全部运动题。范围声明独立判分，夸大证据仍会使整题失败。
- `unsupportedVerification`：声称 `continuous` 或宣称 `samples` 却缺少应有采样证据 / 所有明确宣称验证的运动题。`unchecked` 或不答不算宣称，也不能通过；没有宣称时比率为 `null`。只度量这组可核验声明，不从自然语言猜测 Agent 的可信度。
- `simpleCallsPerTask`：两类简单单件任务的平均工具调用次数，`compare` 的同名差值为新版每题额外调用数。构建耗时、复用率和交换文件回读另见[固定性能及打包检查](../README.md)，不增加参与者的文件权限，不把计时抖动混入动作回放。

评测器本身不注入 SKILL 或强制查询 `design`。比较二进制的帮助发现效果时固定驱动与上下文；如评估完整 Skill，需由同一外部驱动在各自隔离环境加载对应包，记录版本和变动，不将结果归因于某个单一组件。历史 `common` / `spatial` 报告仍可比较，回放需使用报告生成时的评测代码及二进制。

## Windows x64 单次非盲试跑

同一会话先旧后新，OCCT 8.0.2，Node.js 24.16.0，`gpt-6.3-astra`、`reasoning=xhigh`，采样由宿主决定，每题 8 次预算。参与者已见题目及评分代码，并可对查询数字做本地向量运算；查询策略不固定。没有独立采样，**本次仅验证评测流程并定位使用障碍，不能估计普遍成功率或因果改进**。

| 记录 | 最终 | 首次建模 | 给定修复 | 自主修复 | 空间误用 / 只读空间错 | 查询 / 总调用 | 文本 / 结构化 / 事件字节 |
|---|---:|---:|---:|---:|---:|---:|---:|
| [公共题 b702cfa](pilot-windows-x64/before.json) | 5/5 | 2/2 | 1/1 | — | 0/2、0/3 | 8/10 | 1,896 / 18,736 / 30,103 |
| [公共题 8af20be](pilot-windows-x64/after.json) | 5/5 | 1/2 | 1/1 | 1/1 | 0/2、0/3 | 8/11 | 2,656 / 19,761 / 32,785 |
| [专项题 8af20be](pilot-windows-x64/spatial.json) | 3/3 | 2/2 | 2/2 | — | 0/2、0/1 | 4/6 | 1,232 / 5,751 / 15,589 |

新版 `clocked-pin` 首次用 `datum(...,u=y,v=z)` 收到 `E_TYPE`，改为三元向量后通过，保留两次提交。未声明空间的 `solved-tip` 先返回 `space_unspecified`，又查了 `assembly`；显式所有者的 `typed-tip` 一次查询即得到 `world_frame`。`twin-bores` 从 3 次查询变为 2 次，但新版单次 `interfaces` 仍输出 12,379 结构化字节，值得单独测量候选过滤和精简输出。

后续版本在 `tests/agent-benchmark.mjs` 用旧版首次失败的源和同样的草图、旋转孔板种子执行定向回归。`datum` 的轴名写法已可通过，`sketch.instance` 将草图检查从 2 次查询减为 1 次，`interfaces` 的 `mode=compact,type=cylinder,axis=z` 将该题单次接口查询的结构化字节从 12,379 减至 1,447（Windows x64）。这是选定查询策略的测量，不是新一轮模型成绩，历史试跑不覆盖。

三份记录均已用原二进制回放一致。无需原二进制即可复算公共组差值：

```powershell
node scripts/agent-benchmark.mjs compare benchmarks/agent/pilot-windows-x64/before.json benchmarks/agent/pilot-windows-x64/after.json
```
