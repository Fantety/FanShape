# FanShape 0.3 增量编辑：让 Agent 逐步修改同一份设计源

**0.3.0 实现了增量源码编辑与按变化对象返回的回执。** Agent 仍写 ForgeScript。`eval --patch` 只描述本次怎么改，成功后留下的是一份普通、完整、可继续改参的 `.iforge`。无需重放编辑日志，不新增一套 JSON 建模操作，也不把场景实体当作设计源。

这是[第五期路线图](Roadmap.md#第五期少量规则与可验证的修改提案)的实施记录。用法、几何失败及修复示例见[增量编辑与局部纠错](Agent.md#增量编辑与局部纠错)。

## 为什么要同时改输入和回执

从 1 件增加到 20 件，每轮都用完整源时要重复提交 210 个零件声明。补丁方式先建首件，随后每轮只写新增声明，CLI 从上一轮保存的文件读取基线。第 20 轮的回执只包含新增件的详细验证。

| 20 轮累计 | 动作字节 | 回执字节 | 回执中的重建定义数 |
|---|---:|---:|---:|
| 完整源 | 8,255 | 72,620 | 210 |
| 首件 + 19 次补丁 | 1,474 | 8,895 | 20 |

**复现口径**：Windows x64、OCCT 8.0.2、Node 24.16.0。先运行 `cargo build --locked --offline --release`，再运行 [`node scripts/agent-incremental.mjs`](../scripts/agent-incremental.mjs)，查看 `cases.growth`。动作按评测器的 `{name,arguments}`、回执按 CLI 结果对象紧凑序列化后计算 UTF-8 字节。两项合计减少 87.2%，不含命令行、文件读写、单独计时和最终核对查询。每轮都启动新进程；补丁回执只统计应用片段时的重建，**不含读取基线时的完整构建**。不能据此推导总计算量、耗时、Token 或模型成功率。

## 交付顺序

| 顺序 | 工作与落点 | 完成条件 |
|---|---|---|
| E0 · 固定基线 | 将试跑固化为独立回放，加入中途编辑、共享定义、失败重试和磁盘局部编辑对照。 | 固定程序、运行库、Skill 及用例版本，逐轮记录输入、回执、修订与重建数。旧题组和权限不变。 |
| E1 · 纯源码编辑 | 在 [fanshape-lang](../crates/fanshape-lang/src/parser.rs) 复用词法、表达式和声明解析，生成有序编辑及位置映射。不依赖 CLI 和内核。 | 从旧源与片段得到普通新源；未编辑区逐字节不变；错误能定位到本次操作和目标。 |
| E2 · 会话事务 | 接入 [Session::eval](../crates/fanshape-core/src/session/eval.rs)，沿用[候选构建](../crates/fanshape-core/src/build/candidate.rs)、[完整回执](../crates/fanshape-core/src/session/backend.rs)和[历史](../crates/fanshape-core/src/session/history.rs)。 | 成功仅提交一次；过期、解析、几何、验收和 Worker 故障均不污染原设计。 |
| E3 · 增量回执与纠错 | 从已核验的完整报告生成补丁专用摘要，接入 [文本回执](../crates/fanshape-core/src/session/text.rs)与[定向查询](../crates/fanshape-core/src/session/inspect.rs)。 | 能分辨改了哪段源、重建了什么、哪些实例受影响、哪些结论未验证。旧调用不丢字段。 |
| E4 · 复用 | 单行操作接在原表达式之后；几何键与当前源码位置分离。 | 20 件中首件同行和跨行追加均只重建 1 件，冷热结果一致，后续错误指向当前行。 |
| E5 · 接口 | [CLI](../crates/fanshape-cli/src/main.rs) 提供 `spec --topic`、`eval --patch` 和 `inspect --query`，按[Skill 交付要求](AgentInterfaces.md)提供说明与验收。 | 完整源与补丁有各自的语法入口。 |
| E6 · 交付 | [打包验收](../tests/verify.ps1)执行手册用例、改参、另存和交换文件回读。 | 工程门槛与独立模型配对试验分开，后者决定是否优先推荐。 |

## 首版交互契约

在可写目录中依次执行以下 PowerShell 命令，每次显式指定输入和输出文件。

```powershell
fanshape eval --code 'param w=80
part plate=box(w,50,8)' --save base.iforge --no-overwrite
fanshape eval base.iforge --patch 'extend plate | hole(d=10,tag=bore)' --save drilled.iforge --no-overwrite
fanshape eval drilled.iforge --patch 'extend plate | chamfer(top_outer,1)
part cover=box(w,50,3) | move(0,0,20)' --save covered.iforge --no-overwrite
fanshape eval covered.iforge --set w=100 --save result.iforge --out result.step --no-overwrite
```

预期导出的完整源如下。两件宽度从 80 变为 100 mm，重开导出的文件后仍可联动改参。

```text
param w=100
part plate=box(w,50,8) | hole(d=10,tag=bore) | chamfer(top_outer,1)
part cover=box(w,50,3) | move(0,0,20)
```

| 意图 | 入口及边界 |
|---|---|
| 新建或整体替换 | `--code` 和源文件互斥且表示完整设计，不根据内容猜测追加。均可配合 `--set`。 |
| 修改已有数值参数 | 优先用 `--set`，另存新文件。 |
| 新增声明 | `--patch` 可新增 `param`、`let`、`part`，沿用前向引用、类型和依赖规则。重名报错，不隐式覆盖。 |
| 给现有实体追加操作 | `extend 名称` 后接一个或多个已有管道调用，目标须为基线中的本地 `part`。布尔、变换、加工、抽壳等沿用注册表。修改共享定义会影响所有引用，不接受实例、外部定义或拓扑编号作目标。 |
| 改中间步骤、改装配结构或换外部件 | 首版继续编辑完整源后重新加载文件，换版用 `--asset-updates`。不把撤销后续有效修改当作局部修复手段。 |

- **前提**：`--patch` 需要指定基线 `.iforge` 文件，不与 `--code`、`--set`、`--asset-updates` 或布局模式混用。用 `--save` 保存修改后的完整设计。CLI 不保留跨调用状态，回执中的修订号不是文件版本。
- **批处理**：一批按源顺序解析，新增声明按书写顺序追加。同一旧目标只允许一条 `extend`，连续操作写成一条管道。全部改动以相同旧源定位，合成后按完整源统一求值；不逐句提交。`extend` 仅在补丁入口识别，不成为 `.iforge` 声明或新的全局保留字。

## 三个容易做错的地方

### 1. 片段很短，不代表影响范围很小

- **按解析位置编辑**。复用 [`set` 的范围替换](../crates/fanshape-lang/src/lib.rs)，补齐按原文顺序的声明范围，不从按名排序的映射重印文件，不按行或正则找末尾。管道插在目标表达式末尾、分号和行尾注释之前；新增声明与末尾注释可靠分隔。保留无关空白、中文注释、字符串、CRLF/LF 和括号。片段和合成源均受输入、词法和深度预算限制，合成后仍受 1 MiB 源上限和原建模预算约束。
- **几何与位置分开复用**。[结构比较](../crates/fanshape-core/src/build/dependencies.rs)只比较几何语义，诊断位置随当前编译结果更新。对 20 件中的 `p0` 同行或跨行追加操作，装入基线后的补丁步骤均只重建 `p0`。直接从完整源新建则重建全部 20 件。
- **防止未编辑文本被重新解释**。实测 `part stock=box(10*pi,10,5)` 后加 `param pi=2` 会把原宽度从约 31.416 改为 20 mm。补丁应按名称绑定规则检查旧引用是否被新增声明截获，不只屏蔽 `pi`，也不误伤标签、草图局部 ID 等字面量。允许有意修改上游定义引发正常下游重算，拒绝无关旧引用悄悄改指向。
- **区分定义和可见实体**。实测在两件普通零件后只加首个 `instance`，可见对象会变成这一个实例。首版不在补丁中新增 `instance/mate`；已有装配可扩展本地定义，新增未放置定义要明确提示“尚不可见”。后续支持装配编辑时，切换模式必须单独确认或使用完整源。

### 2. 执行片段不等于先改模型再撤销

1. 会话先核对修订与参数组合，再在内存生成候选完整源和位置映射。沿用原 `origin/base`、锁定依赖快照及适用的内部检查与测量绑定。补丁不得新增或改写 `external`，也不得因磁盘文件已变而暗中刷新依赖。不能随普通源交付的内部绑定仍受原限制，不得静默丢弃。
2. Worker 仍接收完整构建输入，不接收补丁日志。沿用现有依赖调度、特征复用、精确 B-Rep 验证和候选验收。错误保留原错误码与候选源位置，另标片段位置或受影响的下游声明；定位不到具体操作时不伪造行号。
3. 提交前失败不会修改基线文件，整批成功后才写出。Worker 恢复重放最后成功的完整输入，不重复追加管道。
4. 核对 `exports`、`failures` 和磁盘上的文件。若完整源已保存但其他格式失败，用 `fanshape export result.iforge --out result.step` 重试失败路径，不要再次追加补丁。遵守[原路径保护及依赖重定位](../crates/fanshape-core/src/session/export.rs)；跨设备交付用目录包。

### 3. 少返回内容，不等于少做检查

`set` 和 `patch` 通过 [BuildReport::project_changes](../crates/fanshape-core/src/session/delta.rs) 共用变更事实，仅补丁返回紧凑结果，**不裁剪内部提交凭证**。旧 `code/file/set` 的默认结构维持兼容；若实测老入口也需要精简，再提供显式选择。

- 明确基线和新修订、增加或编辑的声明、参数变化、重建定义、受影响的可见零件或实例。分开报告仅位姿变化与定义重建；重建不等于形状必然变化，体积相同也不等于没变。
- 未变项给计数，变化项给尺寸、体积或位姿等必要证据。不要每轮复制整份 `validation`、`assembly`、`assets`。截断时标明总数、范围和取回方式。保留警告、未决、导出失败与 `stale`。正常改参不重复输出“检查通过”，不默认新增全场景两两检查，更不能把未检查写成无干涉。
- 完整几何摘要与验证用 `fanshape inspect result.iforge --json`，可加 `--part`。按名查可编辑声明用 `fanshape inspect result.iforge --query '{"kind":"source","name":"plate"}' --json`，注意结果的截断标识。请求超时先确认保存结果再决定是否重试。

## 发布验收

| 必测场景 | 判定方式 |
|---|---|
| 新增、扩展、再改参 | 上例和[投影盖板](../examples/projected-cover.iforge)各做一次隐藏改参。对照手写完整源、会话热建、导出后冷建，核对依赖、选择结果、尺寸与体积，不按临时面号比对。 |
| 共享定义与位姿 | [定位夹具](../examples/fixture.iforge)追加 `extend dowel \| hole(d=2)`：只重建 `dowel`，`pin_a`、`pin_b` 同变，`base` 不变。再用 `--set lift=3`，仅 `pin_b` 的位姿改变。这两步已用等价完整源和改参实测。 |
| 路径与运动 | [路径净距](../examples/clearance-route.iforge)对障碍件追加变换，再改弯曲半径。复测扫掠实体间隙和移动件中途干涉，在同一采样范围对照冷建，不能用 `valid=true` 或两个端点代替。 |
| 源保护与拒绝 | 多行管道、同一行多个声明、尾注释、换行风格、符号遮蔽、重复目标、循环、选面歧义、超预算。第二条操作失败时第一条也不得留下。 |
| 历史与外部依赖 | [锁定子项目](../examples/paired-units.iforge)在原文件被替换或移走后编辑本地声明，核对快照、回滚、撤销、重置、Worker 重启、旧修订重发与部分导出失败。用隔离进程验证，不给参与者新增文件权限。 |

**先判正确，再判收益。** 沿用[现有误差与发布约束](Roadmap.md#持续约束)。任一静默误改、漏检、未决当通过、错误后状态漂移、旧脚本或打包回归都阻断发布。同步核对 [EBNF](../grammar/ForgeScript.ebnf) 的独立补丁入口、注册表与[共享主题](../crates/fanshape-lang/src/registry/topics.rs)、ForgeScript 和 Agent 手册、Skill、示例、CLI 测试。运行 `cargo test --workspace --locked --offline`、打包与 `tests/verify.ps1`，实际执行包内示例和查询。

**成本对照**：固定任务分别跑完整 `code`、局部编辑文件再 `file`、`patch`；纯数字变化另与 `set` 比。记录文件编辑本身、请求、完整回执、额外读取、失败重试、构建与端到端耗时。对比第 20 轮只增加一件时的验证详情，不能忽略重新加载保存文件的开销。

**真实 Agent 试验**：原题组禁止 `source` 和补丁；独立的 `editing` 题组允许定向读取声明和在上次保存的文件上提交片段。评分端在作答结束后提取已提交的完整源，另启进程复建并做隐藏改参。最后一次提交失败不能用旧成功抵消。见[评测器](../benchmarks/agent/README.md)和[配对方法](AgentModeling.md#6-怎样决定能否发布)。未做独立模型试验，不宣称 Agent 成功率提升。

## 首版之后

1. **优先解决中途修错**：若回放显示大量操作仍需整源替换，先支持显式、同名同类型的声明替换，验证下游引用和未编辑区；再按需求覆盖装配新增、按稳定命名定位步骤。删除、重排、抑制另验影响范围，不引入第二棵可写特征树。
2. **P5.1A 持久验收独立推进**：复用[候选验收原型](ArchitectureReview.md#p51a-实施记录)，先试命名实例对净距。只有能识别删除、降低要求或换目标，并在改参、补丁、换版与恢复时重验，才公开源内检查。违反和未决都不提交。后续壁厚、包络、运动等按各自证据范围扩展，不先开放任意 `assert`。P5.1B 的测量驱动仍单独评审。
3. **按失败数据再优化**：仅当语法错误占比高、目标推理端可用时，从正式语法派生完整源和片段两个受限解码入口，做解析一致性测试。GBNF 不能替代依赖、几何或工程验收。缓存改造也须先有分阶段耗时证据。
