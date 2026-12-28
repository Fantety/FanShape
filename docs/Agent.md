# Agent 操作参考

安装和目录结构见 [Skill 交付要求](AgentInterfaces.md)。本文记录当前源码的命令；已安装版本的可用选项以 `fanshape --help` 和各子命令帮助为准。

## 版本提醒

普通 CLI 命令会并行查询 [GitHub 最新正式发布](https://github.com/Fantety/FanShape/releases/latest)，按 SemVer 与本地 CLI 比较，不发送模型、命令参数或零件库信息。`--version`、帮助和内部 Worker 不查询。检查不下载或安装软件，不改变建模结果和退出码。

```sh
fanshape doctor --json
fanshape doctor --no-update-check --json
```

仅有新版时，第一条命令的 JSON 才含顶层 `update_available` 对象，内含 `current_version`、`latest_version`、`release_url` 和 `message`；文本模式写入 stderr。Agent 对同一任务中的同一版本只提醒一次，继续当前任务。经用户同意后按[安装与更新](AgentInterfaces.md#安装与更新)整套更新并复查版本和 `doctor`。第二条命令既不联网也不读取更新缓存。要求全程离线时，在运行任何辅助脚本前设置 `FANSHAPE_NO_UPDATE_CHECK=1`。

[用户配置目录](#本地零件库)中的 `update-check.json` 仅缓存时间戳和远端版本，成功后 6 小时内复用；请求超时（2 秒）、限流、响应无效等失败会静默跳过，30 分钟后再试。缓存不可用时不阻止正常工作。没有提醒不代表已经联网确认是最新版。

## 从任务找到功能

**无需载入模型。** 运行 `fanshape spec` 查看索引，再用 `fanshape spec --topic NAME` 查操作签名和示例。以下命令以仓库根目录为起点；离线 Skill 将 `fanshape` 换成包内 `bin/` 下的程序路径，`examples/` 换成 `assets/examples/`。在可写的项目目录中另存输出，不要修改安装目录。

| 想做什么 | 先查哪个主题 | 如何复核 |
|---|---|---|
| 创建基本实体、组合或切除材料 | `core` | 用摘要比对尺寸和体积，用 `section` 检查截面 |
| 注册零件库、跨项目检索和准备 CAD | `parts` | [本地零件库](#本地零件库)：核对来源、型号、变体、成员和摘要 |
| 锁定外部零件、升级依赖、复用刚性组、打包和缓存 | `assets` | [持久化外部模型](#持久化外部模型)：核对摘要、接口、BOM 和精确交付范围 |
| 确定主导约束、处理估算、选择验证与改参复查方式 | `design` | 依照[设计方法与完整案例](Design.md)比对关键要求、实测结果和未验证项 |
| 从照片、尺寸图或产品截图还原已有物件 | `reconstruction` | [确定还原度、双视角纠错、连接与改参复验](Design.md#从照片或尺寸图还原实物)；不是导入图片的查询 |
| 保留尺寸关系、迭代改参和恢复版本 | `parameters` | 检查源文件、`params` 和 `rebuilt`，详见[增量求解](#关联改参与增量求解)与[可选计时](#性能统计与增量复用) |
| 拉伸、旋转、带孔放样、导轨扭转或变截面扫掠 | `profiles` | 检查端面和中间截面，见[扫掠选型](#扫掠选型和复核) |
| 约束草图、椭圆、引用投影、刚性组和多区域 | `sketches` | 草稿查 `ready` 和自由度；活动设计指定 `instance` 读取[求解后的草图点](#求解后的草图点) |
| 平板减重、保留筋和安装面 | `features` | 用 [`lighten` 查询](#减重结果查询)核对窗口数量和切除体积 |
| 孔、槽、型腔、抽壳、圆角和倒角 | `features` | 用 `faces`、`edges` 和 `features` 查询实际形状 |
| 查询局部基准、求解后位置与消费关系 | `scene` | 先查 [`datums` 或 `dependencies`](#基准与直接依赖活动设计)，无需扫描场景 |
| 从零件定义的平面或圆柱轴创建基准 | `scene`、`profiles` | 用 [`interfaces` 精简查询](#从定义空间候选创建可重建接口)找候选，用 `datum_plane` 或 `datum_axis` 保存源规则 |
| 世界空间几何、锚点与配合关系 | `scene` | `scene` 返回当前修订的世界证据，不能直接用作定义空间规则 |
| 空间变换、直线、矩形或圆周阵列 | `patterns` | 复核方向、首末跨度和起始角，勿把 `grid` 跨度当作节距 |
| 按几何或特征来源选边、选面 | `selectors` | 只在当前修订查看候选与 `tags`，不要保存拓扑编号 |
| 复用实例、定位、配合和冗余分析 | `assembly` | 用 `assembly` 核对世界位姿和自由度，按实例名检查干涉 |
| 运动副、限位、多驱动采样 | `motion` | 用 `motion` 指定 `pairs`，检查离散帧及失败区间，不推断连续安全 |
| 临时运动、弯曲半径、截面方向与扫掠净距 | `paths` | 用 `reach` 测指定运动，用 `path` 查曲线与扫掠实体；[改参复验](#临时运动与路径几何) |
| 读取外部 CAD、识别机械特征、面邻接和测量 | `inspection` | 先确认零件或文件成员，再逐页读取 `features`、`adjacency` 等结果 |
| 读取混合拓扑、对齐外部成员、跨文件或与当前模型测距 | `reference` | 用参考编号和摘要锁定成员，核对[检查对象、坐标和未决结果](#跨模型空间检查) |
| 识别同轴段、孔系、对称与重复结构，设计配套件 | `structure` | 先查 `structure`，再用 `relations` 追查证据、`thickness` 复测局部壁厚 |
| 检查拓扑、自交、误差和固定姿态间隙 | `validation` | 单独运行 `lint`；`interference` 区分接触与穿透，`acceptance` 批量复查命名要求，`trial` 先试算多组参数 |
| 对比方案、观察内部、向渲染器交接 | `views` | [同视角关键帧、剖切与场景](#工程视图与场景交接)；视觉辅助不能替代测量 |
| 交付可编辑源、精确实体、网格和预览 | `export` | 查看 `exports`、`failures`，[独立回读文件](#导出与交付验证) |

`spec --topic` 查说明，`inspect SOURCE --query` 查数据。比如 `fanshape spec --topic features` 解释怎样加工孔槽，而 `fanshape inspect examples/plate.iforge --part plate --query '{"kind":"features","type":"hole"}' --json` 识别已有孔。查询示意中的 `?`、`|` 不是 JSON 语法。

## 用文件保存和恢复设计

每次 CLI 调用独立。以下示例先保存原件，再将孔径改成 10 mm，另存、检查并导出。要恢复原设计，直接重新打开 `v1.iforge`。

```powershell
fanshape eval --code 'param d=8;part p=box(80,50,10) | hole(d=d)' --save v1.iforge --out v1.step --out v1.png --no-overwrite --json
fanshape eval v1.iforge --set d=10 --save v2.iforge --no-overwrite --json
fanshape lint v2.iforge --json
fanshape export v2.iforge --out v2.step --out v2.png --part p --view iso --size 768 --no-overwrite --json
```

`inspect SOURCE --json` 提供完整摘要。用 `lint SOURCE --json` 单独深检。以下是常用几何查询；干涉和距离示例需要含 `base`、`cover` 两个可见实体的 `design.iforge`。

```powershell
fanshape inspect v2.iforge --query '{"kind":"edges"}' --part p --json
fanshape inspect v2.iforge --query '{"kind":"faces","type":"plane","normal":[0,0,1],"unique":true}' --part p --json
fanshape inspect design.iforge --query '{"kind":"interference","a":"base","b":"cover"}' --json
fanshape inspect design.iforge --query '{"kind":"distance","a":"base","b":"cover"}' --json
fanshape inspect v2.iforge --query '{"kind":"section","axis":"x","offset":3}' --part p --json
```

`query` 按 `kind` 严格校验字段，适用于活动设计、外部 CAD 和草图。未使用的字段请省略，勿传 `null`。例如 `section` 只接受 `kind`、`axis` 和 `offset`，省略时默认沿 Z 轴、偏移 0 mm；误写为 `offest` 会返回 `E_TYPE`，不会改用默认截面。校验失败不改变当前修订。

截面返回边数和总长度。最小距离使用两个命名零件。对选边问题请指定单一零件查看 `tags` 和当前边候选。

## 增量编辑与局部纠错

新建用 `eval --code` 或完整源文件，改已有数值用 `--set`，追加加工或新增本地声明用 `--patch`。一批片段可新增 `param/let/template/part`，或用 `extend` 为已有本地零件追加管道。不要与 `--set`、外部更新、缓存、打包或布局模式混用。

- `edited/added` 描述源码；`rebuilt` 是重新构建的定义，不等于形状一定不同；`parts/validation` 仅详列受影响的可见实体，`unchanged` 是其余数量。共享 `dowel` 更新 `pin_a/pin_b`，未放置定义列在 `unplaced`。装配项的 `change` 区分 `definition_rebuilt` 与 `pose_only`，`pose` 是世界标架。有效不等于已验干涉。截断看 `truncated`、`more`；详查用 `inspect SOURCE --json`、`--part`、`assembly`、`dependencies` 或 `assets`。
- `inspect` 的 `query={"kind":"source","name":"plate"}` 仅读取活动快照内一个本地 `param/let/template/part`，使用位置参数传入源文件，不可指定实例、外部件或其他筛选。`line` 从 1 起，`span` 为整份源中从 0 起的半开字节区间；`source` 每页最多 8192 UTF-8 字节，按声明内的 `offset=next_offset` 继续。若文件变化，丢弃旧页重新读取。
- 提交前失败 `state_changed=false`，按 `error`、`edit.target`、`patch_line` 和合成源的 `source_line` 修正。若命令中断，先检查目标文件和声明是否已更新，避免把加工重复追加到已编辑的源上。

CLI 每次从文件建立独立基线，不能用 stdin 或 `--code` 配合 `--patch`，不覆盖输入：

```powershell
fanshape eval examples/incremental-base.iforge --patch 'extend plate | hole(d=8)' --save next.iforge --out next.step --json
fanshape inspect next.iforge --query '{"kind":"source","name":"plate"}' --json
fanshape eval next.iforge --set width=110 --save wide.iforge --json
```

## Agent 空间场景与候选解析

运行 `fanshape inspect SOURCE --query '{"kind":"scene"}' --json`，或加 `--part` 聚焦一个可见零件/实例；外部 STEP/BREP 不支持该查询。返回 `fanshape.scene.v1`：

- `objects` 以源中的零件/实例名称索引；`definition` 指向定义，`parent=world`。当前不表示嵌套子装配。
- `frame_mapping=object_to_world`：点变换为 `origin+x*u+y*v+z*normal`，方向变换不加原点。所有 `anchors`、几何候选和 `summary.bbox` 均在世界坐标；包围盒不是惯性主轴。
- `semantic_anchors` 中 `mounting_face` 只表示平面候选，含任意倾斜平面；不因朝向 +Z 就推断安装意图。`cylindrical_axis` 使用解析轴上点，不使用可能偏离轴线的曲面质心。孔、凸台、轴颈和局部圆柱壁暂不据此强行分类；`confidence=candidate`、`intent_verified=false`。平面法向有向，圆柱轴无向；候选 `datum` 的横向 `u/v` 为算法生成，不代表加工或装配方向。
- `selector` 是可直接传给 `inspect SOURCE --query`的完整 `faces` 查询（方向为数值向量）。`resolution` 用同一面匹配器计算候选数、`unique/ambiguous` 状态，列出面积、质心、半径及环数等区别证据，不静默选第一个。
- 只有实际能区分当前候选时才返回 `refined_selector`，其 `unique=true`；改参后仍须重新解析。多个同规格孔的粗选择器通常歧义，不能以半径相同就断言同一接口。
- `source_datums.entries` 返回可复用的源 `let` 名及解析基准；检查逐项 `space` 与 `owner`，默认 `consumer_defined` 不是世界坐标，详见文末命名基准说明。
- `relationships` 展开源命名配合，包含 `id`、`kind`、`endpoints`、源行、残差、秩增量及运动副证据。聚焦时只返回直接相关配合，其另一端可能不在 `objects`；需要时查询完整场景。配合满足不代表接触或无干涉。

最小工作流：

```powershell
fanshape inspect examples/plate.iforge --query '{"kind":"scene"}' --part plate --json
fanshape inspect examples/plate.iforge --query '{"kind":"faces","type":"plane","normal":[0,0,1],"unique":false}' --part plate --json
```

第二步实际应复制第一步返回的 `selector` 或 `refined_selector`，不要把示意方向当成固定安装方向。需要约束唯一性时使用已验证的精化选择器；失败则重新查询场景并依据区别证据处理，不要退化为保存面号。

`scene` 的世界候选是只读几何证据，**不是**永久特征名称。要生成源规则，改查 `interfaces` 的定义空间候选。相对放置可使用显式命名基准 `datum_relative/datum_align`（`profiles` 主题），但不自动绑定这些候选。`face_id` 仅作当前修订证据。大场景请用 `part`、`bounds` 或分页聚焦；内核失败正常上报，不伪装为“没有候选”。

## 静态装配检查

### 只有设备名称时，先检查整体配合

开放题先确定假定尺度、输入到执行端的传递、执行端与工件的工作空间，以及载荷返回支架的路径。用同一组轴线和安装面推导相邻件；不要先耗在孤立装饰件上。分清静态概念、已验证的几何关系和未验证的运动。可复制 [台阶量规](../skills/fanshape/assets/studies/engagement.iforge) 到可写目录：

```powershell
fanshape inspect engagement.iforge --fit 0.5 --issues-only --json
fanshape eval engagement.iforge --fit 1.5 --out concept.step --out concept.png --receipt checks.json --issues-only --json
```

- `inspect --fit MM` 等价于 `--query '{"kind":"fit","gap":MM}'`（用数字代替 MM）。对选中的可见叶片构建静态邻近图，按 `--part` 或 `--selection` 限定；不经过场景锚点枚举。`gap` 是 0 到 10⁹ mm 的分组半径，不是设计间隙或通过门槛。上例第一条返回 3 组；第二条中的 `fit` 返回 2 组，因为量规与面板的最近点沿两个方向各差 1 mm，实际相距 √2 mm，座仍独立。
- `total_pairs = excluded_by_bounds + candidate_count`。扩展包围盒仅排除，候选再用精确几何计算距离和交叠；`pair_counts` 只计候选。距离不大于半径的已决对（**含穿透**）连边，`groups` 是传递连通分组。未决对不连边且 `resolved=false`；测量失败返回错误。`--issues-only` 保留穿透、未决、错误及告警对，单组省略名单；完整回执另存 `--receipt`。核对分组中的孤立对象，也要排查相连组内的穿透。分组不代表装配约束、紧固、功能可达或连续无碰撞。
- `eval --fit MM --json` 在精确构建提交后复用同一修订及选区（即使某个导出失败，保留原错误和退出码；未提交则不检查旧修订），包括 `--set` / `--patch`。诊断不阻断发布、不改变交换核验。交换回读失败时，`failures[].occurrence_hint` 可提供实际文件中的名称、路径、种类与未验证包围盒，供定位；不可用文件内顺序推断源对象身份。失败不回滚已经写出的文件；需要先审查时不传输出路径。`--fit` 不适用于布局缓存。使用验收或多工况检查声明硬门槛。

轴向旋转和装配位姿中，输入明确为笛卡尔轴和 90° 的整数倍时，使用精确的坐标置换与符号变换，避免三角换算误差在共面处制造微小间隙。非正交方向、接近但不等于直角的输入和真实微间隙不做吸附。接触判定与未决容差不变。

### 多张预览共用一次精确构建

```powershell
fanshape eval model.iforge --out model.step --out iso.png --out right.png --view iso,right --fit 0.5 --issues-only --json
fanshape export model.iforge --out front.png --out cut.png --preview '@front.json' --preview '@cut.json' --issues-only --json
```

精确模式的 `eval` 和 `export` 可按 PNG 输出顺序传入逗号分隔的视图名，或重复传入 `--preview`（内联对象或 `@文件`）。两项各自支持单个共享值或每个 PNG 各一个，不合并配置文件。自定义 `direction` 时省略 `--view` 或将对应位置写为 `quad`。共用 `--size`，非 PNG 不占视图位置；单个路径写入失败仍占原位置，不挤占后续视角。数量和相机参数冲突会在构建前拒绝。总输出仍限 16 个。布局和外部 CAD 预览只支持单一显示配置。

### 约束与位姿

先用 `fanshape spec --topic assembly` 查[装配语法](ForgeScript.md#实例与静态配合)。以下命令载入[夹具](../examples/fixture.iforge)，抬起单根定位销，检查位姿与间隙：

```powershell
fanshape eval examples/fixture.iforge --json
fanshape eval examples/fixture.iforge --set lift=3 --save fixture-v2.iforge --json
fanshape inspect fixture-v2.iforge --query '{"kind":"assembly"}' --part pin_b --json
fanshape inspect fixture-v2.iforge --query '{"kind":"interference","a":"base","b":"pin_b"}' --json
```

- 有实例时，`part` 过滤器和距离/干涉的 `a,b` 均使用实例名。摘要、几何事实、边标签、截面和导出均对应世界坐标。未指定 `part` 时导出所有实例，每个一次，定义不重复导出。只读外部文件不提供 `assembly` 配合查询。
- `eval` 的 `rebuilt` 和 `reused_features` 按**定义**计，`parts` 和 `validation` 按**实例**计。`assembly` 列出 `definitions`、实例数 `instances`、几何或位姿变化的 `changed_instances` 和自由度摘要。CLI 每次从文件重建，不能用 `rebuilt` 判断相对上一个文件有哪些变化。销肩抬高 3 mm 后，销杆仍在孔内，最小间隙为 0.2 mm。
- `query={"kind":"assembly"}` 返回 `instances`（定义名、显式固定标志 `grounded`、世界位姿 `pose`、8 位 sRGB 三元组 `color_rgb`）、`components`、`mates`。局部点 `(x,y,z)` 在世界坐标为 `origin + x*u + y*v + z*normal`；变换方向时不加 `origin`。指定 `part` 时只列该实例及直接相关配合，自由度按其**整个连通分量**计。计算用 `--json`。
- PNG 和 STEP 对可见实例自动分色。PNG 表面另有明暗着色。单独导出同名实例沿用全景颜色。不要用颜色代替名称或推断零件定义。
- `dof` 是当前线性化的剩余自由度，包含 `drift_dof`（每个无固定件的分量 6）。两销各留一个轴向自转，夹具 `dof=2,drift_dof=0`。先消除不需要的整体漂移，再检查相对运动。`mates` 提供源行、方程数、独立秩增量 `rank_gain` 和最大绝对残差 `residual_mm`、`residual_rad`。先计入固定件，再按声明顺序计算。`redundant` 表示局部秩增量为零；部分重合时增量小于方程数但非零。奇异位姿下的秩不证明全局冗余或唯一性。
- `E_ASSEMBLY_CONFLICT` 表示检测到刚体不变量矛盾或固定件之间的冲突。`E_ASSEMBLY_CONVERGENCE` 仅表示未在迭代预算内满足残差；调整初值、方向、`flip` 或分步加约束。两者均不提交，检查 `error.assembly.object_path`、`error.assembly.mates`（至多 8 条相关配合，非最小冲突集）和行号。上次有效设计可直接继续改参。

## 一次性工程验收

用 `acceptance` 在同一已求解的世界姿态下批量复查。以下两项是**抬起后**的要求：`pin_a` 仍与基座接触，`pin_b` 与基座的最小净距至少 0.1 mm。对 `examples/fixture.iforge` 原姿态执行时第二项违反，改参后应两项通过。

```powershell
fanshape eval examples/fixture.iforge --set lift=6 --save lifted.iforge --no-overwrite --json
fanshape inspect lifted.iforge --query '{"kind":"acceptance","checks":[{"id":"seat","type":"contact","a":"base","b":"pin_a"},{"id":"lifted_gap","type":"clearance","a":"base","b":"pin_b","minimum":0.1}]}' --json
```

- `checks` 和可选 `keepouts` 合计包含 1–128 个不同 `id`（非空、最多 128 字节、无控制字符），最多 64 对不同的无序对象对。`a,b` 为不同的可见单实体名或装配叶路径，不传 `part`、`selection`、`lint` 或外部 `file`。反向对象对复用一次测量，`evidence.closest` 仍按各项 `a,b` 顺序排列。
- `clearance` 必须指定 `minimum`（0–10⁹ mm）。分离距离在阈值的 `length_tolerance` 带内为未决；0 允许接触或分离，不允许穿透。`contact` 不传 `minimum`，只接受明确接触，不能证明接触位于指定安装面。`measured` 是距离而非穿透深度；分离但间隙不足时给 `shortfall`。
- 按 `results[].id` 读取 `status` 和 `evidence`。有任何违反则总状态 `violation`，否则有未决为 `unresolved`，只有全部明确满足才是 `pass`。`passed`、`violations`、`unresolved` 各自计数，`unchecked` 是未决中缺对象或测量不完整的子集。请求非法返回输入错误；要求不满足不是调用错误。
- 结果只对应本次输入和 `revision`，不改设计、历史或输出，也不写入源。改参、移位或换回旧版后应重新执行。不能替代运动采样、指定面定位或已导出文件的检查。

### 接触链、工作空间和发布条件

`acceptance`、`trial`、`study` 的 `checks` 均可写 `{"id":"drive","type":"contact_chain","parts":["shaft","hub","wheel"]}`。按顺序展开相邻 `contact`，即 `drive:1`、`drive:2`。不推断用途或首尾相接，不把滑动配合当作必须接触。展开后检查 ID、需求数和无序对象对预算。几何接触不证明指定面啮合、夹紧力或转矩传递。

静态 `acceptance` 可单用或并用 `keepouts`，在世界坐标临时构造精确实体，检查缺席的工件、接口、操作工具或维护通道所需空间。例如：

```json
{"kind":"acceptance","keepouts":[{"id":"work","center":[0,0,70],"shape":{"cylinder":{"axis":"x","radius":20,"height":130}},"minimum":1},{"id":"service","center":[40,0,120],"shape":{"box":[40,60,18]},"minimum":0.5}]}
```

- `center` 是世界中心，`box` 是 XYZ 全尺寸，圆柱沿 `x/y/z` 轴，`height` 为总长。尺寸和最小净距单位 mm。只覆盖应当留空的区域，避开有意接触部分。0 允许接触但不允许穿透。量规只与**全部可见实体**逐一对照，包括被预览隐藏或不在导出选区内的零件；量规彼此不比较，不进入设计源、装配、导出和预览。不自动跟随参数或装配移动，不能代替连续运动验证。
- 每个量规是一项要求，最多 8 个。用扩展包围盒安全排除远处零件，其余按实体距离和公共体积判断。`keepout_pairs` 是候选对数，与 `distinct_pairs` 合计最多 64。`results[].evidence` 保留 `excluded_by_bounds`、违反、未决、未查和 `pairs` 证据；同时有违反和未决时该行按违反计，仍须检查行内未决数。`--issues-only` 仅省略已通过的证据。
- 精确 `eval --checks '@验收文件.json' --json` 复用 `kind=acceptance` 原格式，在同一次 `--set` 或 `--patch` 构建提交后、输出前测量，结果位于 `acceptance`，不选取旧模型。默认只诊断；显式 `--require-pass` 时不通过则 `delivery_blocked:true`、`gate_passed:false`、退出 6，不写任何 `--out`、`--save`、`--cache` 或 `--bundle`，保留原文件，可写新 `--receipt`。从原始输入连同修改重试。工具错误仍按错误码处理，通过后各文件独立核验与发布。`--fit` 只是另一个诊断，不作为门槛。验收已拒绝发布时，附加扫描报错保留在 `fit.error`，不覆盖退出码 6。

复制[带传动单元](../skills/fanshape/assets/studies/belt-drive.iforge)及[配套检查](../skills/fanshape/assets/studies/belt-interfaces.json)、[整机](../skills/fanshape/assets/studies/belt-closed.json)与[拆罩](../skills/fanshape/assets/studies/belt-open.json)配置到可写目录运行：

```powershell
fanshape eval belt-drive.iforge --checks '@belt-interfaces.json' --require-pass --fit 0.5 --out drive.step --out closed.png --out open.png --preview '@belt-closed.json' --preview '@belt-open.json' --receipt drive.json --issues-only --json
```

默认 44 件、48 项通过。用新路径加 `--set belt_gap=0.2`，仍是一个近邻组，两个带轮接触都违反；改为 `--set slot_w=7` 时底座和脚垫挡住直径 8 mm 的装配量规。两者均应拒绝输出。示例未验证带预紧力、承载与寿命。

### 批量参数试算

用 `trial` 对同一份已能构建的设计试算多组参数。每组从原始参数与锁定依赖独立重建精确实体，再复用同一份 `checks`。不保存候选、不替换当前设计，不改动源或输出文件。下例故意在两种姿态之间插入一个无效直径，验证后续方案不继承它。

文件工作流在夹具所在目录执行：

```powershell
fanshape inspect fixture.iforge --query '{"kind":"trial","candidates":[{"id":"rest","set":{"lift":0}},{"id":"bad","set":{"diameter":0}},{"id":"lifted","set":{"lift":6}}],"checks":[{"id":"seat","type":"contact","a":"base","b":"pin_a"},{"id":"lifted_gap","type":"clearance","a":"base","b":"pin_b","minimum":0.1}]}' --json
```

- `candidates` 为 1–16 项，`id` 规则与要求名相同，`set` 是非空的数值参数表。只接受这两个字段。共享的 `checks` 遵守上述单次限制，另有整批上限：候选数 × 要求数 ≤ 512，候选数 × 不同无序对象对数 ≤ 256。按完整计划预检，不因预期某些构建失败而放宽。
- `counts` 统计候选，不是要求。`candidates` 按请求顺序返回 `id`、`set`、`status`。本例为 `rest` 违反、`bad` 构建失败、`lifted` 通过。`build_failed` 给出 `error`，所有要求均未检查，无 `results`；未知参数或普通建模失败不影响其余候选。工作进程故障或回执不一致会中止整次调用，不推断候选结果。
- 成功构建的 `valid:true` 不等于验收通过。读取每项的 `results`、`unchecked`、可能的 `warnings` 和 `datum_warnings`；仅 `status:pass` 表示全部命名要求通过。`geometry.solids` 是可见实体数；`changed_summaries` 是相对基线摘要不同的数量，`samples` 最多列出其中 8 项的尺寸、体积与质心。摘要相同不证明形状或接口相同。
- 选定后核对原文件未变，再用 `--set`、`--save` 另存并重新验收。若源或依赖已更新，重新试算，不沿用旧结论。

## 多工况功能验收

`acceptance`、`trial`、`study` 的 `checks` 还接受 `distance_range`（实体最小间距上下界，穿透违反，分离值落入边界容差带未决），以及带 `range` 的局部标架测量 `point_distance`、`axis_offset`、`projected_displacement`、`axis_angle`、`signed_angle`。`axis_offset` 是 B 的局部点 `pb` 到 A 的局部轴 `pa,da` 的横向距离；配合轴角及轴向插入量验收。标架需要装配实例或刚性组叶路径，不能用未装配定义代替。上下限含端点，单位毫米或度。无干涉不保证连接，标记点也不能代替真实接口。

复制[伸缩组件](../skills/fanshape/assets/studies/telescoping.iforge)和[正负工况](../skills/fanshape/assets/studies/telescoping-study.json)，执行 `fanshape inspect telescoping.iforge --query '@telescoping-study.json' --json`。前两项通过，脱开和改变杆长各违反一次工况。`cases` 为 1..16 个带非空 `set` 的独立冷构建。`rigid` 对比基准与工况下可见叶的局部构造、基准绑定或锁定外部身份，允许整体位姿改变，不是形状等价判定。`interference:true` 对 2..128 个可见实体排除包围盒严格分离对，逐一检测其余至多 256 对，允许接触；超限未决。`measurements` 仅作无范围观测，缺值不能报告通过。`rigid` 与观测各最多 64 项；每工况至少一个实际要求，最多 128 项，要求加观测合计最多 512，`checks` 沿用 trial 对数预算。`compiled_source_sha256` 仅标识编译使用的源文本，不替代外部依赖锁。`complete` 表示证据有无缺失而非通过。只以完整回执生成数据表，不将离散通过外推为连续无碰撞。

`assembly.coverage` 反映全部顶层实例的固定、独立固定、运动副和分量数，不受当前分页影响。`motion.coverage` 区分驱动所在分量及成功样本中相对保存姿态确实移动的实例，最多列举 32 个移动名称。公共基座可连接不同驱动，不等于其下所有零件联动。

## 只读运动采样

先查 `fanshape spec --topic motion` 取得[运动副语法](ForgeScript.md#运动副与限位)。`assembly` 的 `mates.名称.joint.coordinates` 提供 `value`、`unit`、`target`、`limit`；选择**运动副名称**和坐标名作为驱动，使用**实例名称**指定要检查的零件对。示例：

```powershell
fanshape eval examples/indexing-lever.iforge --json
fanshape inspect examples/indexing-lever.iforge --query '{"kind":"motion","steps":9,"duration":2,"drives":[{"joint":"hinge","coordinate":"angle","from":0,"to":120}],"instances":["arm"],"pairs":[["arm","stop"]]}' --json
fanshape eval examples/linear-stage.iforge --json
fanshape inspect examples/linear-stage.iforge --query '{"kind":"motion","steps":4,"duration":3,"drives":[{"joint":"slide","coordinate":"travel","from":20,"rate":5}],"pairs":[["slider","stop"]]}' --json
```

摆臂在 2 秒内从 0° 转至 120°，首个检出穿透的采样点是第 5 帧（从 0 计，1.25 s，75°）。直线滑台以 5 mm/s 前进，30 mm 时接触，35 mm 时穿透。可缩小范围复查，也可用 CLI 单次运行：

```powershell
fanshape inspect examples/linear-stage.iforge --query '{"kind":"motion","steps":6,"duration":1,"drives":[{"joint":"slide","coordinate":"travel","from":29,"to":31}],"pairs":[["slider","stop"]]}' --json
```

- `steps` 是含首尾的等时间距采样数（2–128），`duration` 是正秒数。`drives` 为 1–16 个不重复的 `(joint,coordinate)`，每个从 `from` 到 `to` 线性插值，或用 `rate`（mm/s 或 °/s）代替 `to`，允许反向。所有驱动共用时间轴，只临时替代对应坐标目标，不取消限位、固定或其他配合。未驱动的坐标继续按设计求解。
- `instances` 可选，默认返回全部实例的世界位姿，显式给出时须非空且不重复。仅过滤位姿，不影响求解与干涉对。`pairs` 可选，须为不同实例组成的不重复无序对。返回位姿按字节预算检查，实例对检查总数（`steps × 对数`）最多 128 次。勿和 `part`、`file`、`lint` 合用。只在活动装配可用；不改变源文件或已导出结果。
- `frames` 每帧给出 `index,time,values`（值按 `drives` 顺序），成功时返回 `poses`、全装配 `dof` 及 `interference`。只解算驱动涉及的连通分量，沿用本次查询上一成功帧的初值，首帧从当前设计开始。`color_rgb` 按实例列一次。欠约束位姿只是可行样本，不能据此认定轨迹唯一。
- `counts` 按帧汇总 `state`。未指定检查对是 `unchecked`，不是无干涉；多对时按 `penetrating`、`uncertain`、`contact`、`separated` 的优先级汇总，逐对结果保留距离、公共体积或错误。`failed` 表示越限、冲突或求解失败，此帧只提供错误，不发布虚构位姿或间隙。`failed_ranges` 为连续失败的闭区间索引。`first_issue` 指首个穿透、不确定或失败帧，接触单独计数。即使为 `null` 也**不能证明连续运动无碰撞**。若要保存某帧，请用对应设计参数重新 `eval`、核对位姿后再导出。

### 机构测量与比例联动

先固定真实机架，用局部铰点、定长连接和运动副建立约束，再装入细节件。所有零件分别 `ground` 只会得到静态快照，不能用其零自由度宣称机构闭合。把独立输入保存在 `param`，用 `let` 表达派生量。可变尺寸构件参见[实体模板](ForgeScript.md#实体模板与显式数值表)。

将[模型](../skills/fanshape/assets/studies/paired-linkage.iforge)、[位姿查询](../skills/fanshape/assets/studies/linkage-pose.json)和[运动查询](../skills/fanshape/assets/studies/linkage-motion.json)复制到同一可写目录，从该目录执行：

```powershell
fanshape eval paired-linkage.iforge --set lift_R=30 --set lift_L=-30 --set slide_mm=35 --save offset.iforge --no-overwrite --json
fanshape inspect offset.iforge --query '@linkage-pose.json' --issues-only --json
fanshape inspect paired-linkage.iforge --query '@linkage-motion.json' --issues-only --json
```

`assembly`（不指定 `part`、`offset`、`limit`）和 `motion` 可加 `measurements` 数组。每项包含非空唯一 `id`（最多 128 字节，不含控制字符）、`type`、实例或刚性子装配叶片路径 `a,b`。点和方向均为**各自局部**三元组，按求解后的世界位姿变换；`pa,pb` 默认为原点，点坐标绝对值不超过 10⁹ mm，方向须可归一化。与 `instances` 回传筛选无关。每次至多 64 项、总计 2048 个测量样本。

| `type` | 局部输入 | 结果 |
|---|---|---|
| `point_distance` | 可选 `pa,pb` | 两点距离，mm |
| `projected_displacement` | 可选 `pa,pb`，必填 `da` | B 点减 A 点，沿 A 的 `da` 有符号投影，mm；不是相对首帧的差值 |
| `axis_angle` | 仅 `da,db` | 两有向轴夹角，0–180°，无旋向和累计圈数 |
| `signed_angle` | `da,db` 及 A 局部 `normal` | 两轴沿法向投影到平面，从 A 转到 B，按右手规则有符号，−180° 至 180°。投影退化标为 `unresolved`，跨越 ±180° 不自动展开 |

可选 `range:[min,max]` 用原始值按闭区间判定，公差须包含在上下界内。静态或成功帧的 `measurements` 记录数值；`measurement_counts` 分别累计 `pass`、无区间的 `measured`、`violation`、`unchecked`。每项 `measurement_summary` 给出有效样本的极值、次数、违反及未检查数。存在违反优先标为 `violation`；否则缺样标为 `unresolved`。求解失败不复用前帧数值。`first_measurement_issue` 标出运动中首个测量问题或求解失败，它与求解和干涉的 `first_issue` 分开。范围检查是报告而非附加约束，不改变 CLI 退出码。

`motion.couplings` 允许从直接驱动派生线性目标，例如 `{"source_joint":"guide","source_coordinate":"travel","joint":"indicator","coordinate":"angle","ratio":3,"offset":0}`。目标 = 源 × 非零比例 + 偏置（默认 0），比例的单位是目标单位/源单位，可反向，支持 `to` 或 `rate`。目标保留其限位；不能串联、成环或重复指定。直接驱动与派生驱动合计最多 16 项，回执 `drives` 按此顺序展开。只读采样不会重算任意源公式；正式姿态应以同一输入参数驱动源文件中的各个坐标，修改比例后同步修改查询。

样例的左右升降为 +30/−30 mm，右侧定长约 157.013 mm。原始模型的 9 帧采样只验证两对实体的 18 次分离、27 个有范围的测量样本和 18 个无范围的观测值。它不模拟齿轮接触、弹性或载荷，不代表整个装配无干涉。另查装配、拆卸、啮合全程和实际接口。

## 面查询和静态干涉

`faces` 返回 `count` 和 `faces`。每个面包含当前选择范围内的 `id`、曲面类型 `kind`、面积 `area`、面质心 `centroid`、方向 `axis`、半径 `radius` 和边界环数 `wires`。编号只在本次模型和选择范围内有效；改参后按几何属性重新查询。过滤字段可组合使用：

- `type` 可选 `plane`、`cylinder`、`cone`、`sphere`、`torus`、`other`。`radius` 匹配圆柱或球的半径、圆环面的大半径；不适用时输出为 0。
- `normal` 仅匹配平面外法线，区分正负；`axis` 无向匹配平面法线或圆柱、圆锥、圆环面的轴线方向。两者互斥，传 `x`、`y`、`z` 或三维非零向量。没有相应方向时结果的 `axis` 为零向量。
- `x/y/z` 过滤面质心，不是圆心或轴线位置。长度使用 10⁻⁶ mm 绝对容差下限。`area` 按 10⁻⁶ 相对容差及 10⁻¹⁰ mm² 绝对容差比较，`wires` 精确匹配环数。`unique=true` 要求恰好一个匹配，零个或多个均报 `E_SELECTION`。

`interference` 使用当前两个不同命名零件的固定位姿，不传 `part`。返回最小距离 `distance`、公共实体体积 `common_volume`、积分误差估计 `volume_error` 和 `state`。包围盒能证明分离时跳过布尔求交，否则检查精确公共体，包括完全包含。`separated` 表示间隙超过容差，`contact` 表示内核报告零距离且未检出公共实体，`penetrating` 表示检出可测公共体积，`uncertain` 表示微小非零间距或数值判定不明确。接触结论受内核容差限制，不能排除低于分辨率的微小交叠。这不是配合求解或连续碰撞检测。

## 本地零件库

`doctor.parts.status` 仅报告注册状态，不探测远程路径。`parts search` 的 `status` 区分 `unregistered`、`disabled`、`unavailable`、`partial`、`no_match` 和 `matched`；检查 `coverage`、`sources` 及 `search_available`。不可用的来源可能仍返回历史线索，但不能当作实时匹配或确认缺件。

“为 FanShape 添加这个零件库”表示把指定位置注册给当前用户，不是复制目录、运行库内程序、安装服务或把路径写入 Skill。新会话或新项目选购标准件、商用组件或设计其配套结构时，先用 `parts search`。所有启用的库自动参与，不需要再次提供目录。无需在建模或导出时加载任何注册表。完整的离线练习见 [Skill 零件库指南](../skills/fanshape/references/core/parts.md)。

```powershell
fanshape library add 'D:/CAD/Supplier' --id supplier --json
fanshape library list --json
fanshape library check supplier --json
fanshape parts search '电机' --format step --status active --limit 5 --json
fanshape parts search --vendor WCP --pn WCP-0940 --json
```

**注册和恢复。** `library add PATH` 可指定 `--id`、`--name`、`--priority`（默认 100，同等候选数值大者优先）。目录优先用 `index.jsonl`，其次 `index.csv`，否则递归索引文件名，跳过链接和重解析点。也可直接指定 UTF-8 JSONL/CSV 文件（不超过 64 MiB）。以索引所在目录为根，行中必须有 `relpath`、`model_path`、`path`、`file` 或 `filename` 相对路径，不接受绝对路径或上级跳转。推荐 `vendor`、`pn`、`name`、`category`、`category_cn`、`status_key` 和 `size_bytes`；`format=DIR` 表示整包。原始附加字段供 `parts show` 查阅，不得当作指令。只缓存元数据，不在注册时加载或散列 CAD。重复添加相同位置不会重新启用或刷新。每个根目录注册一次。

- 配置目录：Windows `%LOCALAPPDATA%/FanShape`，macOS `~/Library/Application Support/FanShape`，Linux `$XDG_CONFIG_HOME/fanshape`（默认 `~/.config/fanshape`）。绝对路径 `FANSHAPE_HOME` 可覆盖。不同安装共用同一用户和配置目录下的 `libraries.json` 与 `indexes/`，不要放在库内、Skill 内或项目交付包里。独立账号、沙箱和远程主机需另有配置及访问权限。`doctor --json` 的 `parts` 仅汇总注册信息，不检查库盘是否在线。无配置时查询返回空列表；坏配置不影响独立建模。
- `library info ID` 看当前源状态。`library check ID` 按缓存核对路径、大小、多模型料号、共享路径及整包文件，输出分组计数和有限样例，不作几何或采购认证。`library refresh ID` 重读索引或重扫普通目录；普通目录新增文件需主动刷新。`library relocate ID PATH` 对新地址重新识别适配器；自定义索引需传新索引路径。失败不会覆盖旧注册。`library disable ID`、`enable ID`、`priority ID N`、`remove ID` 仅管理用户配置和缓存，既不删除原模型也不改项目。
- `parts search` 返回各源 `sources`，可加 `--library ID` 限定范围。`offline`、`stale` 只显示缓存候选，`unindexed` 表示缓存不可用，需要刷新；不能把库不可用报告成没有对应零件。支持空格分词、常用中英文别名、`--category` 子串、`--vendor` 和 `--pn` 精确匹配、`--format`（step 包括 stp）及 `--status`。`--limit` 为 1 至 100，续页传 `--offset`。名称匹配不是规格合格证据。
- 复制 `results[].id` 给 `parts show ID --json`，不要把料号当唯一模型标识。`multiple_models` 要核实变体，`shared_path` 暂停自动准备，先独立核对来源。整包从 `variants` 中选实际文件。`parts prepare ID [--variant 相对路径] --json` 只处理 STEP/STP/BREP；`.iforge` 先检查来源和依赖再按项目使用，STL 和 SolidWorks 文件只索引。`selection_required` 时根据 `members` 确认具体出现，或要求刚性整组，重试加 `--member N` 或 `--assembly`，并传 `--sha256` 锁定刚才的 `asset.sha256`。只复用顶层 `forge_script`，不能用单成员通过冒充整组可用。核实接口、配合和干涉后，在有权分发时用 `--bundle` 打包实际依赖。库移动后用下面的显式更新流程，不能用相似结果静默替换。

## 持久化外部模型

临时 `inspect` 只回答这次查询；要让接口、投影和配合随模型重建，才在 `.iforge` 写入 [external 声明](ForgeScript.md#锁定外部定义)。以下是可直接执行的 PowerShell 示例。在新目录名下创建缓存和项目包，避免覆盖已有交付物。

```powershell
fanshape inspect examples/paired-units.iforge --query '{"kind":"assets"}' --json
fanshape eval examples/paired-units.iforge --profile --cache unit-cache --out all.step --out all.fscene --json
fanshape inspect examples/paired-units.iforge --query '{"kind":"bom","hierarchical":true}' --json
fanshape export examples/paired-units.iforge --selection left_unit --selection right_unit/post --out subset.step --json
fanshape eval examples/paired-units.iforge --mode layout --cache unit-cache --set pitch=60 --out layout.png --json
fanshape export examples/paired-units.iforge --bundle delivered --json
fanshape inspect all.step --against delivered/main.iforge --json
```

**从供应商文件开始。** 用 `fanshape inspect item.step --query '{"kind":"reference","member":1}' --json`。只有 `verified` 返回可复制的 `members[].forge_script`。改成合适的定义名和相对路径，保留成员号和摘要；`unchecked` 必须深检，`reference_only` 和 `unavailable` 不可装配。文件可含未选中的坏成员，留意 `aggregate_verified`。对于 `.iforge`，锁定的是整个源文件字节，包含换行；选择 `part="名称"` 或 `assembly=true`。每个子项目独立求解。

**定义空间与世界空间。** `eval` 接受源文件或 `--code`，内联源码和标准输入可带 `--base-dir`。在 `inspect SOURCE --query` 传 `{"kind":"interfaces","definition":"unit","child":"post"}` 找基准，或 `{"kind":"definition","name":"unit","child":"post","detail":{"kind":"features"}}` 查局部几何。单体省略 `child`，不必先摆放。`detail` 也支持 faces、edges、adjacency、structure、relations、thickness、section。`datum_child`、`datum_plane/axis` 与局部 `fa/fb` 让配合跟随接口；`project_edge` 可驱动本地草图。世界检查改用真实叶路径，如 `part="left_unit/post"`。分别检查 `assembly`、`interference`、`motion`，约束收敛不代表净距合格，离散采样不证明连续无碰撞。

**检查和升级。** 以下命令假定 `source.iforge` 中有名为 `pin` 的 CAD 定义。路径相对声明目录；最后一行的摘要必须从实际报告取得，不能照抄占位符。

```powershell
fanshape inspect source.iforge --query '{"kind":"assets"}' --json
fanshape eval source.iforge --asset-updates '{"pin":{"path":"new/old.step"}}' --save moved.iforge --json
fanshape inspect moved.iforge --query '{"kind":"asset_diff","name":"pin","path":"new/rev2.step","member":3}' --json
fanshape eval moved.iforge --asset-updates '{"pin":{"path":"new/rev2.step","sha256":"<64 hex>","member":3}}' --out updated.iforge --json
```

- `assets` 可检查 `broken.iforge`，不需要活动模型或成功求解。按声明路径列出能解析的直接和间接依赖。`status` 是几何验证状态，`file_status=pinned/changed/unavailable` 是磁盘现状，二者独立；检查 `actual_sha256`、`locked_bytes` 和 `users`，`users_known=false` 表示依赖图未能编译。缺失或被替换的子项目没有可用锁定快照时不会擅自沿新版递归。
- `asset_diff` 试构建顶层候选，不修改修订。核对 `candidate_sha256`、`candidate_bytes`、`before/after`、`changes`、`buildable` 或 `diagnostic`；`old_available=false` 时没有可靠的旧几何差异。特征摘要不是完整的拓扑等价证明。成员换序时先查新版 `reference`，核对路径、名称、质心、体积、接口匹配和配合；不要自动接受同一序号。跨项目可传 `part` 试选其他定义。
- `asset_updates` 只改指定声明的字面量。仅移位时不换摘要；刷新 CAD 单件必须显式给新摘要和成员号，同路径的声明需一并更新。修改嵌套项目应从内到外另存并逐层更新摘要。CLI 对应 `eval source.iforge --asset-updates '{"pin":{"path":"new/old.step"}}' --save moved.iforge`。重建失败不修改原件；重开文件时重新查验磁盘依赖。

**交付和数量。** `assembly` 默认展开刚性组的 `groups`、`leaves` 和 `relationships`，`expanded=false` 只看父级刚体和求解。`bom` 按定义身份统计叶片，`hierarchical=true` 按父路径分组。查看 `quantity`、`paths`、`source`、`volume` 和 `total_volume`；同位实例也逐件计数。`part` 选单件或整组，`selection` 数组可混选组和叶，二者互斥，重叠路径只导出一次。活动摘要、`scene`、`bom` 也支持多选。CLI 可重复 `--selection`，包括 `inspect ... --against ...`。独立回读用 `inspect subset.step --against source.iforge --selection left_unit --selection right_unit/post --json`。PNG 的 `preview.explode`（毫米）、`offsets`、`hide`、`ghost` 不改变正式位姿。`.iforge` 始终另存全部源码并重算相对路径，不复制依赖，不能覆盖当前输入或依赖。离线交付用 `export source.iforge --bundle delivered`，从快照递归生成 `main.iforge`、`assets/`、`projects/` 和 `manifest.json`，子项目路径改写后自底向上重算摘要。目录必须不存在，临时目录重建成功后才交付。加载时检查源码、CAD、累计快照及展开引用的字节预算，子项目深度最多 16 层。

**性能复核。** `eval` 指定 `--profile --json` 时，`profile.asset_io` 是本次读取原始依赖的文件数、字节、读取与摘要时间；`profile.assets` 记录本次转换目录数、验证成员数、共享定义数及耗时。区分新增工作与 `pinned_files` 仍保有的快照数。

**轻量重开。** 正式 `eval` 指定 `cache` 为新目录，一次精确预处理保存版本化索引、各定义叶的独立 BREP、包围盒、接口、特征及两档网格。再用同一源码、缓存和 `--mode layout` 求布局，可调整只影响位姿的参数，按需加载 PNG 所选叶的预览网格。`profile.source_bytes_hashed` 是校验读取量，`cad_transfers=0` 表示不执行原始 CAD 转换。文件缺失可离线查看，见 `unavailable_sources`；摘要冲突、定义变化、索引或所需网格损坏时重新精确构建新缓存。结果永远 `verified=false`，不提交，不替换既有正式修订。后续 `inspect/export` 仍针对旧正式修订；要投影、测距、干涉或交换导出，必须去掉 `mode=layout`，用同一参数重新精确构建并通过验证。缓存和近似包络都不是设计源。

## 大型装配浏览与预览

首次查看 STEP/STP 只读产品目录，不要先导入整个装配。下例可用仓库样例在空目录下生成输入（从仓库根目录执行）。`--cad-cache` 指向项目专用、可信、可写的目录；不传则不跨进程保存模型数据。它不是 `eval --cache` 创建的只读布局快照，也不允许脱离源文件使用。

```powershell
fanshape export examples/plate.iforge --out sample.step --no-overwrite --json
fanshape inspect sample.step --query '{"kind":"tree"}' --cad-cache cad-cache --profile --json
fanshape preview sample.step --cad-cache cad-cache --view iso --size 1024 --out iso.png --no-overwrite --profile --json
fanshape inspect sample.step --cad-cache cad-cache --query '{"kind":"batch","queries":[{"kind":"tree"},{"kind":"reference","member":1,"detail":{"kind":"features"}}]}' --profile --json
fanshape inspect sample.step --query '{"kind":"reference","limit":4}' --member-timeout-ms 30000 --cad-cache cad-cache --profile --json
fanshape preview sample.step --show-partial --out diagnostic.png --cad-cache cad-cache --json
fanshape preview sample.step --selection member_1 --cad-cache cad-cache --view front --out front.png --redraw --profile --json
```

- `tree` 的 `nodes[].path` 由根产品和逐层使用关系的 STEP 源标签组成，不是转换后的子项序号。把返回的整条路径传给 `{"kind":"node","path":[…],"reference":{"member":1,"verify":true}}`，或用 `/` 拼接为 `preview --node`。可按需转换；映射不可靠时尝试从全量转换绑定结果恢复。节点 `member` 只在该节点内有效，不能直接写成全局外部引用。后续调用传 `--sha256` 锁定文件摘要。
- `batch` 支持同一文件的 1–64 个 `tree`、`node` 和 `reference` 请求。按输入顺序逐项检查 `results` 的 `error` 与成员 `status`；同一路径共享目录及已验证对象。`reference` 的首次未缓存访问需要转换完整文件，即使只取一件。BREP 可用 `reference` 和 `preview`，没有 STEP 源产品树。
- `preview` 使用 `member_N` 名称，可重复 `--selection`，或经 `--preview` 传入相机、显隐、剖切、颜色、辅助显示和标记。`total` 是当前目录总数，`selected` 是筛选后的数量，`meshed` 只统计完整网格。逐项查看 `failures`；没有可绘制对象时报错。即使 `complete=true` 也必须单独核对 `quality.met_target`，而且预览始终 `verified=false`，不能代替精确几何、干涉或交付检查。
- 大型 STEP 的外部预览和全局 `reference` 可按文件大小、内存预算及 `--jobs` 使用 2–3 个独立读取进程。主进程完整读取，按快照建立 Part 21 索引；仅当几何表示的依赖闭包明确、各产品拓扑可分离时，工作进程才读取原文记录子集。分区成本考虑拓扑、裁剪、参数曲线和样条数据，不以名字、外形或尺寸判断几何身份。每个分区使用标准 STEP 转换参数；主读取器核对交接文件的字节数、SHA-256 和标签，处理根和父级变换。索引不支持或标签不匹配时退回各进程完整解析；分区转换仍失败时再串行读取一次。`step_index_ms/step_index_hits` 统计索引准备与命中，`step_subset_joins/step_subset_fallbacks` 区分子集成功与回退，`step_parsed_entities` 累加成功返回统计的读取器实体数（不是去重数），`step_partition_imbalance` 是最慢分区转换时间与平均值之比。`--jobs 1` 强制串行；分区目录与工程导入、独立回读隔离。剖析时看 `step_readers`、`partition_products`、`step_parallel_joins`、`step_serial_fallbacks`、`root_transfer_ms`、`step_join_ms`。用 `primary_partition_ms`、`longest_child_partition_ms` 区分主分区与最长子任务开销（都含解析，后者还含写入交接文件）。子进程 CPU 与峰值另列，不能把各进程的独立峰值当成同一时刻的内存。
- 默认精确检查不设单件期限。`--member-timeout-ms N` 只用于 `reference`、带验证的 `node` 或包含这两者的 `batch`。正整数毫秒，不得超过总超时。每个待验证成员在独立进程中读取精确副本、验证并执行 `detail`；计时从提交子进程请求开始，不含目录加载或排队。超时返回 `status=indeterminate`、`error.code=E_CHECK_TIMEOUT`，没有通过凭据，继续其余成员。全局超时、资源限制照常生效。不要把超时当成几何无效或有效；移除单件期限后复核。`self_intersection_ms` 等分项在失败时也记录；并行任务累计时间不等于墙钟时间。
- 默认沿用 0.05 mm 目标和三轮常规加密。仅对精细外部预览中没有网格或未达标的独立定义，再尝试最多两次。`quality.attempts` 是常规轮次上限，`quality.recovery_attempts` 是所选定义的额外尝试次数之和；实际执行与复用看 `profile.phases.recovery_passes/recovery_hits`。`recovered` 是从无完整网格恢复的实例数，`improved` 是原有网格被更低采样偏差替换的实例数。看 `quality.unmet_members` 核对仍超标或无法估计的完整实例；采样偏差不是认证上界。
- `mesh_diagnostics[].final_mesh` 报告实际结果：`source` 为 `ordinary`、`ordinary_local`、`recovery` 或 `none`，`estimated_mm` 沿用原采样口径。`evidence=null` 表示没有可归属的面级证据；不能拿未选中的 `recovery` 替代。`evidence.rebuilt` 仅列已接受的局部细化面，面序号仅对当前定义有效。`analysis` 中 `before_mm` 是原始面估计，`uv_interpolation_mm`、`worst_uv` 是参数插值偏差和位置，`spatial_sample_mm` 是曲面采样点到该三角形的单向空间距离，`node_residual_mm` 是顶点和对应 UV 曲面点的最大残差。未知值不是零。`classification` 描述发现的问题，`fallback` 给出不采用局部改动的原因。它们不证明源几何已修复。
- 局部细化只拆分同面两个三角形反向共享的内部边，保持裁剪环及共边，最多两轮；涉及超过 35% 面、边界不可信或证据不足时保留原来的整件策略。`mesh_local_attempts`、`mesh_faces_rebuilt`、`mesh_faces_reused`、`mesh_local_fallbacks`、`mesh_quality_rejections`、`mesh_error_analysis_ms` 统计本次实际执行的候选工作，含最终未采用的尝试；`mesh_faces_short_circuited` 统计已确认缺面后跳过的无效轮次工作量。命中缓存时不重新计算这些指标。
- 默认隐藏缺面件。仅诊断时加 `--show-partial`，用洋红显示已生成的残面，不允许与 `--quick` 合用。`selected = meshed + partial + undrawable`，残面仍在 `failures`，不承诺完整或达标。`mesh_diagnostics` 按定义给出恢复候选的 `selected`、面数、缺面/超标面号、曲面类型、环数、UV、退化数、法线回退和采样偏差，`edge_samples` 记录为改善参数空间偏差、通过各相邻面和原始边容差复核后插入的离散共边采样点数，`periodic_bands` 表示复用相邻网格边界的完整圆锥/圆柱带。`errors` 列出恢复失败或预算不足的原因；两轮均失败时 `recovery=null`，不缓存这类失败。候选未采用时这些面不是最终网格证据。诊断面号仅限这次定义遍历，不是建模选择器。任何显示数据都不能修改或修复源 B-Rep。
- 仅在用户明确需要粗览时使用 `--quick` 的单轮 0.5 mm 独立缓存。`--redraw` 跳过最终图片的读写，不跳过网格复用。`occluded_blocks` 是光栅化时保守剔除的投影块访问次数，不是删减的三角形数。`inspect/eval/export` 可复用兼容的精确几何或显示块，但工程计算仍执行验证；交付回读重新读取实际交付物。校验和用于发现损坏，不防恶意篡改。缓存包含模型数据，不要提交或随 Skill 发布。

## 外部 CAD 只读检查

```powershell
fanshape inspect supplier.step --json
fanshape inspect supplier.step --member 1 --sha256 $digest --query '{"kind":"faces","type":"cylinder"}' --json
```

```powershell
fanshape inspect supplier.step --json
fanshape inspect supplier.step --query '{"kind":"faces","type":"plane","normal":"z"}' --member 1 --json
```

- `inspect` 的位置参数 接受 `.step`、`.stp`、`.brep`，仅处理独立文件。**默认严格模式**要求至少一个实体，文件受快照字节预算约束，先检查整体拓扑，不会在失败时自动降级。`eval` 的文件输入仍只接受 `.iforge`。
- Worker 将输入拷贝到临时目录，读取与计算 SHA-256 相同的字节。`asset` 包含 `format`、`bytes`、`sha256`、`solids` 和结果单位 `units`（毫米；BREP 坐标按毫米解释）。`members` 列出实体编号、`summary` 及单实体深度 `validation`。不保留 STEP 装配树，不自动修复几何，不推断原始特征历史。
- 不带查询的 `inspect 文件` 先检查整组拓扑，再按严格实体编号深检。仅本次读取中共享拓扑且方向相同的刚体复用定义深检，逐件保留世界位姿、精确包围盒与验证结果；独立实体仍在世界坐标中测量。这个编号不是 `reference` 的装配出现次序，不能互换。`--profile` 中的 `deep_checks` 和 `validation_reuses` 可区分实际执行与复用。
- 可用 `member` 按当前文件的实体顺序从 1 开始指定一个实体。附带 `faces`、`edges`、`section`、`features`、`adjacency`、`structure`、`relations` 或 `thickness` 查询时，多实体必须指定 `member`；不与 `part` 或 `lint` 合用。
- 离线复查时保留原文件，传入第一次返回的 `asset.sha256`（`--sha256`）。不符时报 `E_ASSET_CHANGED`，文件缺失或无法读取时报 `E_ASSET`。检查不会永久存储原件，也不会把文件加入设计依赖。不要将导出目标设为需保留的原件路径。

### 分页参考读取

当文件较大、含独立壳体，或需要保留重复出现的同一实体时，显式用 `query.kind=reference`。先看目录，再验证关心的少数成员。以下以[安装板](../examples/plate.iforge)为例，可先用 `fanshape eval examples/plate.iforge --out plate.step --out plate.brep` 生成两个独立文件。

```powershell
fanshape inspect plate.step --query '{"kind":"reference","limit":8,"verify":false}' --json
fanshape inspect plate.brep --query '{"kind":"reference"}' --json
```

- `total` 统计已转换的成员，不是有效实体数。`asset.roots`、`asset.transferred` 是根对象数与成功转换数；即使相等也不证明原文件所有数据均已转换。`aggregate_verified` 始终为 `false`，不会自动修复、解析外部链接或创建活动零件。
- `offset` 从 0 开始，`limit` 默认 8。逐页带上同一文件的 `asset.sha256` 和返回的 `next_offset`，直至后者为 `null`。默认逐个深检，每页最多 16 个；`verify:false` 只读目录和包围盒，每页最多 64 个。成员和层级节点受资源预算及索引表示范围约束，层级深度最多 32；单成员分析前最多遍历 50000 个子形状节点、32 层。读取仍受工作进程内存和时间限制；无法解析的整个文件不能保证局部恢复。
- `members[].member` 是从 1 开始的**参考出现序号**，保留同位重复项，不等于严格模式的实体号。`path` 为转换后层级的子项序号数组，根自身是成员时为空；`name` 为可匹配的 STEP 产品名，缺失或有歧义时为 `null`。`location` 为累计的 3×4 矩阵 `[R|t]`，`bbox` 与测量已在文件坐标内，**不要重复应用位姿**。
- `verified` 表示这个实体已深检，查看 `summary`、`validation`；`unchecked` 未深检；`reference_only` 如独立壳体、面，只提供参考；`unavailable` 表示读取、验证失败或超预算，查看该行 `error`。不能将后两者当作可用实体。单查用 `query.member`，不与分页或顶层 `member` 混用。`detail` 可嵌入上面八种单体查询之一，只有通过验证才会返回 `members[0].detail`。

### 跨模型空间检查

**例：检查两份交换件间的间隙。** 两个文件中的板厚均为 10 mm，初始中心重合。要求净距至少 1.5 mm。把下面的 `<step-sha256>`、`<brep-sha256>` 分别替换为上一步的完整摘要。先复查 STEP 圆孔，再将第二件临时沿 Z 平移 12 mm；把偏移改成 11 mm 后复查。纯文件对比不必 `eval`。

```powershell
fanshape inspect plate.step --query '{"kind":"reference","member":1,"detail":{"kind":"faces","type":"cylinder","radius":3.25}}' --sha256 '<step-sha256>' --json
fanshape inspect --query '{"kind":"compare","clearance":1.5,"objects":[{"id":"lower","file":"plate.step","sha256":"<step-sha256>","member":1},{"id":"upper","file":"plate.brep","sha256":"<brep-sha256>","member":1,"to":{"origin":[0,0,12]}}]}' --json
fanshape inspect --query '{"kind":"compare","clearance":1.5,"objects":[{"id":"lower","file":"plate.step","sha256":"<step-sha256>","member":1},{"id":"upper","file":"plate.brep","sha256":"<brep-sha256>","member":1,"to":{"origin":[0,0,11]}}]}' --json
```

预期查到 4 个半径 3.25 mm 的圆柱面；两个位姿都是 `separated`，但净距从 2 mm 变为 1 mm，`meets_clearance` 从 `true` 变成 `false`。无干涉并不保证有足够间隙。

- CLI 纯文件对比用 `fanshape inspect --query '<上述 query 对象>' --json`。要与活动模型比较，把一个对象换成 `{"id":"lower","part":"plate"}`，CLI 传入 `examples/plate.iforge` 作为位置参数。装配中 `part` 必须是已求解的实例名。不要传顶层 `file`、`part`、`lint` 或 `member`。
- `objects` 需要 2–16 个不同 `id`。外部对象必须同时给出 `file`、`sha256` 和**参考** `member`，本次请求重新核验摘要和单体，不采信上次的状态。每批最多 4 个文件、共 256 MiB。同一路径共用一份临时快照；ID、文件或实体不可用则整批拒绝，不以缺项的结果代替。`pairs` 省略时检查全部无序对，或用 `[["lower","upper"]]` 显式指定 1–64 对，不得重复或自配对。
- 不传 `to` 表示使用已有世界或文件坐标。指定 `to` 时可同时传 `from`，以 `to × inverse(from)` 变换整个对象。两者均为 `{"origin":[x,y,z]}` 加可选的正交向量 `u`、`v`（同时给出或同时省略，默认 X、Y）；`from` 默认原点和标准轴。例：`"from":{"origin":[20,0,0]},"to":{"origin":[30,0,0],"u":[0,1,0],"v":[-1,0,0]}` 将原基准移到目标并绕 Z 转 90°。输入及映射后原点在 ±10⁹ mm 内。只做刚体对齐，不翻法线、不缩放、不求解装配。
- `clearance` 默认 0，范围 0–10⁹ mm。`objects[].bbox` 为变换后的轴对齐包围盒，`keepout_bbox` 在每侧扩展指定净距，只供避让规划。`pairs[].closest` 按 `a,b` 顺序提供一组世界坐标见证点，不保证唯一，也不是穿透深度。检查 `state`、`distance`、`common_volume`、`volume_error` 及 `meets_clearance`。穿透不通过，接触仅满足零净距。测量失败（`unchecked`，见 `error`）、`uncertain` 或分离距离在正阈值的长度容差内，结论为 `null`，计入 `unresolved`。`unresolved=0` 不代表全部通过。结果只针对选中的对象对和固定位姿，不证明沿途可达。

若最近点和距离复核通过，但公共体积计算失败，`compare`、`reach` 和 `path` 的对应对象对仍保留 `distance`、`closest`，并给出 `distance_only:true`、`state:"unchecked"` 和具体错误。距离计入已测最小值，但 `meets_clearance:null`，尤其不能把零距离直接解释为接触而非穿透。

## 函数造型与拟合检查

命令行用 `spec --topic profiles`。先看[函数曲线与曲面](ForgeScript.md#函数曲线与曲面)的选择规则。以 `examples/function-spring.iforge` 为例，执行 `eval`，再用 `--set` 把 `pitch` 改为 7。检查 `validation.coil.fits` 和 `validation.post.fits`；查询 `{"kind":"path","name":"route","samples":5,"min_radius":5}` 验证路径和弧长。函数轨迹的 `segments[].type=spline`，`frames[].curvature` 是局部曲率，`min_radius` 为已采样最小半径。`radius_evidence=sampled_spline_curvature` 时，已见违规记入 `failed_segments`，未证明合格记入 `unresolved_segments`，不能当作通过。用 `thickness=0` 等无效值演练时，CLI 不覆盖输入。交付前分别回读 STEP/BREP。

## 临时运动与路径几何

先区分问题：固定位置用 `compare`，需要运动副和限位求解用 `motion`，已知刚体怎么移动用 `reach`，检查设计曲线或扫掠件本身用 `path`。后两种都只读，不创建配合，不提交临时位姿，也不影响源或导出。帮助：`fanshape spec --topic paths`。

### 从初检到改参复验

[示例](../examples/clearance-route.iforge)有三个独立实体，没有装配约束。要求转弯半径至少 12 mm，轨迹构件与固定物间距至少 1 mm，移动体沿世界 Y 前进 24 mm 时与固定物保持 0.5 mm。`bend` 同时驱动三点圆弧与末端直线，`lift` 控制固定物高度。先测原件，再改参另存后复查：

```powershell
fanshape eval examples/clearance-route.iforge --json
fanshape inspect examples/clearance-route.iforge --query '{"kind":"path","name":"route","samples":2}' --json
fanshape inspect examples/clearance-route.iforge --query '{"kind":"path","samples":3,"min_radius":12,"neighbors":["stop"],"clearance":1}' --part track --json
fanshape inspect examples/clearance-route.iforge --query '{"kind":"reach","objects":[{"id":"a","part":"traveler"},{"id":"b","part":"stop"}],"moving":["a"],"trajectory":{"type":"translate","delta":[0,24,0],"steps":7},"clearance":0.5}' --json
fanshape eval examples/clearance-route.iforge --set bend=14 --set lift=8 --save clearance-route-v2.iforge --json
fanshape inspect clearance-route-v2.iforge --query '{"kind":"path","samples":3,"min_radius":12,"neighbors":["stop"],"clearance":1}' --part track --json
fanshape inspect clearance-route-v2.iforge --query '{"kind":"reach","objects":[{"id":"a","part":"traveler"},{"id":"b","part":"stop"}],"moving":["a"],"trajectory":{"type":"translate","delta":[0,24,0],"steps":7},"clearance":0.5}' --json
```

初始中心线长 `20 + 5π` mm。实体间距 2 mm 合格，但第 1 段半径只有 10 mm。移动体起点和终点各有 9 mm 间距，第 3 帧（平移 12 mm）穿透。改参后应复核**两项**：弯曲半径变为 14 mm、实体间距 6 mm，移动体对固定物的 7 帧中最小实测间距 2 mm。未选中的对象对、帧间运动和工艺适用性仍未验证。

### `reach`：指定运动而不是求解运动

- `objects`、初始 `from`/`to` 对齐、文件摘要、预算和净距判据同[跨模型空间检查](#跨模型空间检查)。`moving` 是非空且不重复的对象 ID 列表；其余对象是障碍，至少一个。每帧检查全部移动体与障碍的组合，不检查组内，不传 `pairs`。装配以当前世界位姿起步，临时变换**不执行配合或限位**。`objects` 的包围盒是初始状态，不是全程包络。
- `trajectory` 选一种。`translate` 的 `delta` 是总位移（mm）；`{"type":"rotate","origin":[5,0,0],"axis":[0,0,1],"angle":90,"steps":9}` 绕经过指定点的世界轴按右手规则转动（非零，±1440° 以内）。两者均匀采样，含首尾。`{"type":"poses","poses":[{"origin":[0,0,0]},{"origin":[0,0,5],"u":[0,1,0],"v":[-1,0,0]}]}` 按顺序逐帧检查，不插值、不补初始帧。所有移动体共用世界变换，每帧直接作用于已对齐的初始实体，不累积。2–128 帧，帧数 × 移动体数 × 障碍数 ≤ 128。
- `first_issue` 给出首个失败或未决的帧号、变换和对象对，不是精确碰撞时刻。`min_measured_clearance` 为有测量结果的最小非负距离，无数据时为 `null`；`minimum` 给出对应帧和对象对，零距离应结合公共体积判断。`failed`、`unresolved` 按帧内对象对计数，`unchecked` 为其中放置或测量失败的未决项。`failed_ranges`、`unresolved_ranges` 是从 0 起的连续采样编号闭区间，两者可重叠。复查 `frames[].pairs`，按需要在问题附近加密采样。`continuous_verified:false` 始终成立。

### `path`：曲线、标架和实体证据

- 二选一：`query.name` 指向当前设计的 `let ... = path(...)`，只给源坐标中心线、默认输运标架和 `centerline_bbox`；顶层 `part` 指向单个 `sweep` 零件或已解算实例，返回世界坐标和实际 `solid_bbox`。支持单个 `at` 或 `z0` 以及后续 `move`、`rotate`、`align`。多副本、镜像、布尔或其他后处理不猜测对应路径，请查命名路径并另用 `compare` 检查成品。中心线遵循扫掠的相切与闭合要求。
- `segments` 从 0 编号，含起终点、累计弧长区间 `s`、长度、半径和曲率大小（1/mm）。直线曲率为 0、半径为 `null`；全直线的 `min_radius` 也为 `null`。传入正的 `min_radius` 才判断是否符合要求，检查 `failed_segments` 和阈值容差内的 `unresolved_segments`。长度和半径来自解析直线和圆弧，不是采样折线。
- `frames` 默认按弧长等分取 9 点，`samples` 可设 2–128，另补主路径、导轨分段点及变截面站位。`t` 为弧长占比，`frame.normal` 为切向，`u,v` 是局部截面 X、Y。`twist_deg` 是按弧长分配的指定扭转，`roll_deg` 为包含导轨影响、相对平行输运的有符号角（±180° 折返，不能直接相减求多圈转角）。这些是设计标架，**不是**扫掠完成后逐截面的实测结果。
- 只有实体查询可选 `neighbors`（至多 15 个不重复的其他活动零件或实例）及 `clearance`（默认 0 mm）。`pairs` 为固定位姿下的精确实体距离、最近点和干涉，结合 `failed_pairs`、`unresolved_pairs` 判断；不是包围盒或中心线距离。`clearance` 不能单独传。

```powershell
fanshape inspect examples/guided-rotor.iforge --part vane_b --query '{"kind":"path","samples":5,"min_radius":18}' --json
fanshape inspect examples/travel-window.iforge --query '{"kind":"reach","objects":[{"id":"s","part":"slider"},{"id":"g","part":"gate"}],"moving":["s"],"trajectory":{"type":"translate","delta":[60,0,0],"steps":7},"clearance":1}' --json
```

## 结构理解与配套设计

先用 `structure`，再按需要追查 `relations` 或 `thickness`。三个查询均只读一个活动零件、装配实例（世界坐标）或外部文件成员。它们不读取建模历史，也不将文件变为设计依赖。以下用 `--json` 读取未舍入值。面号、特征和关系 ID 只能在同一修订与零件，或相同 `sha256` 与 `member` 内使用。

```powershell
fanshape spec --topic structure
fanshape inspect supplier.step --query '{"kind":"structure"}' --json
fanshape inspect supplier.step --query '{"kind":"relations","type":"hole_system","id":"hole_system/1","detail":true}' --json
fanshape inspect design.iforge --query '{"kind":"relations","type":"coaxial","unique":true}' --part shaft --json
fanshape inspect design.iforge --query '{"kind":"structure","mode":"full"}' --part flange --json
fanshape inspect design.iforge --query '{"kind":"thickness","samples":96}' --part casing --json
```

- `structure` 默认 `mode=compact`：返回 `datums`、`coaxial`、`hole_systems`、`hole_count`、`symmetries`、`repetitions`、`candidates`、`limitations`。不执行整件布尔复核和壁厚采样。`mode=full` 再复核至多 32 个不同变换并自动取样 64 次。查看 `partial` 和 `limitations`，未检查不等于不存在。每类候选比较预算 200 万次，基础分析越限为 `E_BUDGET`。面、边上限同下节。
- `relations` 返回 `relations` 数组。`type`、`id` 可选，先过滤、再检查 `unique`、最后按 `offset` 和 `limit` 分页（默认 0、32；每页 1–128）。跟随 `next_offset` 直至 `null`。`detail=true` 展开 `evidence`，包括下述成员映射、来源面或边及容差。完整模式若达到整件复核预算，可按未检查项的 `id` 加 `mode=full` 单独复核。整件布尔差确认的关系需 `mode=full`；指定 `type=thickness` 时即使省略模式也会执行采样。
- `verified` 仅表示在所述范围内几何成立。`candidate` 是用途建议，例如配合段、定位轴肩或安装孔，仍须确认功能、余量、公差及规格。`uncertain` 表示无法可靠判定；`unchecked` 表示未复核。不要将诊断中的未确认项转成设计参数。无匹配不表示已穷举所有几何表达。

| 关系类型 | 如何使用 |
|---|---|
| `coaxial` | `origin + axis × t` 给出轴上世界点。内外段各有轴向 `range`、直径、有效长度和两端支撑面；`shoulders` 给出位置、高度和法向；`transitions` 是完整同轴锥段。`members` 为参与圆柱壁面号。复合孔的同轴段沿用同一物理孔的 `hole` 与 `termination`。阵列内可由孔规格和布局完整重建的孔轴，摘要用规格族 `coaxial_refs` 引用，计入 `coaxial_count` 但不重复展开。用 `relations` 查完整轴段或逐孔对应。只有通过共享环形台肩连接的外段才报 `stepped_shaft`。不要把分离区间之间的总跨度当作可用长度。见[空心轴](../examples/hollow-spindle.iforge)。 |
| `hole_system` | 按实际开口平面和入内轴向分组。简单通孔可从反面归组，物理孔只计一次。`families` 按直径、深度、孔型与沉头参数区分。`patterns` 给完整排列，`independent_centers` 保留剩余实测世界点。歧义不补孔。`members` 给每孔的 `center`、局部 `uv` 与端面。`datum` 引用 `datums` 中的右手系，优先选轴面交点、对称开口中心、布局中心，最后才用支撑面面积质心；这些不是原设计基准。`evidence` 给最近邻孔距、点到直线边界的垂足和距离，以及子阵列成员（规格和阵列下标从 0 开始）。见[混合安装座](../examples/mixed-mount.iforge)。 |
| `symmetry` | `mirror` 为平面反射，`central` 为三维点反演，`rotational` 为绕轴转动，不能将后两者混用。`scope=feature_group` 只证明列出的成员存在一一映射。`solid_check` 独立报告整件是否成立：`verified`、`rejected`（有残余材料）、`uncertain` 或 `unchecked`。整件离散复核比较两个方向的精确布尔差；全由完整同轴回转面及相应端面组成时，可直接分析证明 `continuous_rotation`，不猜有限阶数。见[偏置定位孔法兰](../examples/keyed-flange.iforge)。 |
| `repetition` | 两个成员为 `pair`，多个可为 `array` 或 `discrete`。`base` 描述基元，`origin` 为其锚点。`orientation=fixed` 的完整阵列可按锚点平移；其他情形以 `transforms` 的 3×4 行矩阵 `[R \| t]` 直接作用于基元世界坐标。镜像不是刚体复制。`patch` 指由单个支撑面封闭内环隔离的未命名局部面组（边界最多 64 边，面组最多 64 面），其 `boundary_edges` 可经面邻接追查。见[凸台及加强结构](../examples/repeated-bosses.iforge)和[多槽镶板](../examples/repeated-seats.iforge)。 |
| `thickness` | 一条关系是一个测点，`members` 为起点面和出口面；失败时只保留起点面及原因。`thickness_summary` 汇总默认采样范围。 |

**按布局重建。** 直线用 `origin + i × pitch × direction`；矩形用 `origin + i × pitch[0] × u + j × pitch[1] × v`。注意 ForgeScript `grid` 的参数是两端**总跨度**，不是相邻孔距。圆周用 `center + pcd/2 × (cos(θ) × start_direction + sin(θ) × (axis × start_direction))`，θ 为 `i × step_deg`。不能假设首孔沿世界 X 轴。所有坐标以毫米表示，角度以度表示。先转换到目标工作面，再加明确的配合间隙。例如衬套内径为实测轴径加两倍径向间隙。用独立 `.iforge` 保存设计，逐孔核对位置、尺寸、使用范围，再在共同坐标系内复核距离及公共体积。裸路径不能直接作为装配的零件名；需要持久关联时使用 `external`。

**复测局部壁厚。** 自动模式 `samples=1..256`，可用 `face` 限定；读取 `samples` 数组中的有效 `face` 和 `point` 后，发送 `{"kind":"thickness","face":12,"point":[20,10,12]}`（替换成实际值，不能同时指定 `samples`）。有效点须在裁剪面内部，质心可能在孔洞内。沿内法向 `direction` 对精确实体求交并分类，只量到首个真实出口 `exit_point`，不累计空气间隙后的材料。相切、边界或奇异法向无法排除歧义时不返回厚度。查 `measured_faces`、`unmeasured_faces`、`valid` 和 `failed`；`min_sample`、`max_sample` 给出可直接复测的样本，`min_sampled/max_sampled` 仅代表有效样本，不是全局最薄或最厚值，也不构成强度证明。见[变厚壳体](../examples/variable-casing.iforge)。

## 减重结果查询

在可写目录另存改参后的[交叉筋板](../examples/lighten-plate.iforge)，再用独立进程复查：

```powershell
fanshape eval examples/lighten-plate.iforge --set rib=8 --save wider.iforge --no-overwrite --json
fanshape inspect wider.iforge --part plate --query '{"kind":"lighten"}' --json
```

`count` 是该零件执行的减重操作数，不是窗口数。`lighten` 数组按建模顺序与 `eval`、`lint` 的 `validation.<零件>.lighten` 对应。每项包含可选 `tag`、工作面 `face`、刀具半径 `tool_r`、名义切深 `depth`（mm）、是否贯穿 `through`、型腔数 `pocket_count`、本步前后体积 `volume_before`、`volume_after` 与切除体积 `removed_volume`（mm³）。`reduction_percent` 为本步切除体积占本步输入体积的百分比，不能直接相加。示例把筋宽从 6 改到 8 mm 后仍应有 4 个窗口，切除比例从约 55.23% 降到 51.52%。

此查询读取 `.iforge` 重建记录，不从 STEP/BREP 反推设计历史。后续加工可能改变窗口；检查最终几何时另用 `faces`、`section` 和 `thickness`。见[平板减重](ForgeScript.md#平板减重)。

## 机械特征和面邻接

在一个实体内查找**当前几何事实**。多零件设计需传 `part`，多实体文件需传 `member`。CLI 用位置参数、`--part` 或 `--member` 与 `--query`。第一次查询可直接带 `features`，不必先加载设计。若返回多成员歧义，再不带 `query` 读摘要。

```powershell
fanshape inspect supplier.step --query '{"kind":"features"}' --json
fanshape inspect supplier.step --query '{"kind":"features","type":"cylinder","detail":true,"limit":8}' --member 1 --json
fanshape inspect design.iforge --query '{"kind":"features","type":"pattern","unique":true}' --part plate --json
fanshape inspect design.iforge --query '{"kind":"adjacency","face":3}' --part plate --json
fanshape inspect insert.step --query '{"kind":"features","type":"hole","subtype":"counterbore"}' --json
fanshape inspect insert.step --query '{"kind":"features","type":"slot","subtype":"obround","unique":true,"detail":true}' --json
```

`offset` 从 0 开始，`limit` 默认 32、范围 1–128。读 `count`（此页）、`total`（过滤后总量）、`next_offset`（末页为 `null`）。`features` 返回的 `counts` 是整个实体各类别的数量，不受筛选和分页影响。`subtype` 必须和 `type` 一起给出，匹配下表中该类结果的 `kind`；组合错误返回 `E_TYPE`。`unique` 在筛选后、分页前检查，失败返回 `E_SELECTION`、`error.selection` 中的对象路径、匹配数、至多 8 个候选和 `error.suggestion`。文本只作摘要，使用 `--json` 中的未舍入值。检查范围上限为 16384 面、32768 边，孔组比较最多 200 万次；超出报 `E_BUDGET`。

| `features` 的 `type` | 可用于建模的结果 |
|---|---|
| `plane` | 面 `face`、面积、环数以及 `datum`。`faces` 中的平面也有 `datum`。取面积质心为 `origin`，外法向为 `normal`，与法向最不平行的世界轴投影为 `u`，`v=normal×u`。可用 `datum(origin,u,v)`；质心可能在孔洞中，不等于有效加工点。 |
| `cylinder` | 可验证为同一圆柱的相邻拆分面合并，`faces` 保留全部编号。返回 `side=inner/outer`、半径、`axis_point`、无向轴代表 `axis`、轴向范围 `axial_range` 和两端轴上点 `centers`。裁剪曲面为参数范围，不保证整圈或平端。 |
| `hole` | 直孔 `kind=through/blind`、`diameter`、`start/end`、单位 `axis`、`depth` 及端面编号。盲孔从开口指向完整平底；通孔按规范化轴排序，两端不表示原始进刀顺序。 |
| `hole`（复合孔） | `counterbore` 沉孔、`countersink` 锪孔，各只计一个孔。`termination=through/blind` 表示贯穿/平底。`start` 为大口中心，`axis` 指向小孔，`end` 为出口或底面中心。`diameter` 是小径，`depth` 为总深度，`recess_diameter/recess_depth` 为大径和沉头深度，`straight_depth` 为直段长度。锪孔 `angle_deg` 为包含角；`transition_center` 为直段起点，`transition_face` 为台肩或锥面。 |
| `slot` | `obround` 长圆槽的 `length` 含两端半圆，`centers` 是入口处两个端圆心；`rectangular` 包括正方形，不据长宽比推测用途。闭合槽按长边给出 `direction`。两端敞开的等高矩形沟槽有 `open_ends=2`、`entry_faces`；此时 `length` 沿沟槽，`width` 为相对壁距。`termination` 只描述沿深度方向的贯穿或封底。 |
| `pocket` | 非矩形的直线多边形 `polygonal`，或含相切内圆弧及直线的 `profile`，均要求完整平底。`start` 是底面面积质心在入口平面的投影，`datum` 给出此处坐标系，质心不保证在轮廓内部。 |
| `step` | `linear` 为两端共平面封边的直角台阶，`length` 是棱长，`height`、`run` 是 L 形两腿。无指定加工方向时以较短腿为高度，`axis` 从低面指向高面；`run_direction` 给另一方向。`shoulder` 为两个完整外圆柱之间的同心环形轴肩，`axis` 指向小径侧，`center` 是轴肩中心；`large_diameter/small_diameter` 为两侧直径，`large_length/small_length` 为相邻轴段长度，`height` 为半径差。 |
| `boss` | 圆柱凸台的 `diameter`、`height`、从支撑面到顶面的 `start/end` 与 `axis`，以及 `support_face`、`top_face`。 |
| `pattern` | 至少三个同径、同向、同深、同开口平面的孔。`hole_kind` 指明孔型；复合孔另要求沉头参数及终端一致，不与直孔混组。`members` 对应孔 `id`，`centers` 与成员顺序一致。`linear` 返回起点、方向与间距，`rectangular` 返回原点、双轴、数量和间距，`circular` 返回中心、分布圆直径 `pcd`、`step_deg` 与首孔径向 `start_direction`。正方形四孔同时标注 `also_circular`。不从同组中猜测子阵列。 |

`detail=true` 增加 `evidence`，包括相关面、边界、判定理由或阵列最大位置误差。未证实完整圆柱壁、两端圆环和支撑关系时不报独立孔或凸台。完整复合孔或槽、型腔的圆柱段在 `type=cylinder` 中分别标记 `classification=counterbore/countersink/slot/pocket`。相交、截断、偏心、多级、双端沉头等未确认的圆柱壁可查 `classification=uncertain` 和 `evidence.uncertain_reason`。锪孔需要单个完整圆锥面和连续直段；纯锥口不算锪孔。无匹配不代表不存在其他曲面表达的同类结构。

**槽和型腔。** `start/end` 为沿 `axis` 相隔 `depth` 的入口和末端参考点，`area` 为截面面积，`volume` 为对应棱柱体积，不是加工历史中的实际去料量。闭合入口要求 3–64 条直线或圆弧边，每边有一块完整直壁和对应的平移末端边，全部落到同一完整终端环；复杂过渡、穿壁、带岛或穿孔底面不作确定分类。贯穿结构只报验证完毕的槽，按规范化轴返回一次。`detail=true` 的 `evidence.contour` 按入口行走顺序给出世界坐标 `start/end`、入口与末端边号 `edge/end_edge`，圆弧另给 `center/radius/sweep_deg`（绕切入轴的正扫角）。

**从槽尺寸设计导向销。** 将[加工镶板](../examples/machined-insert.iforge)导出到 `insert.step`，使用上面的 `slot/obround` 查询。若要求径向间隙 0.2 mm，则销径为 `width - 2×0.2 = 7.6 mm`，沿槽两极限位置取 `centers`，而不是把 `length` 当行程。将销轴与 `axis` 对齐，分别检查两端间隙；两点检查不证明整个运动区间无碰撞。

`adjacency` 省略 `face` 按面分页；指定时只取该面和直接邻居。每行的 `loops` 按环给出 `outer` 和有向边序列，负号表示从边的 `end` 走向 `start`。`neighbors` 按邻面列出共享边，顶层 `edges` 给出本页涉及的边、端点、长度、圆心、半径、关联面和接缝/退化标记。`relation` 为 `convex`、`concave`、`tangent` 或 `unknown`，按边参数的 1/4、1/2、3/4 处有向切线和两面法向判断，不保证任意曲面整条边的连续性。接缝和退化边不产生邻居。编号仅限同一修订与零件或同一文件摘要与成员。

**读取椭圆边。** 对[耳板](../examples/elliptic-lug.iforge)导出的 STEP 或 BREP 使用 `{"file":"lug.step","query":{"kind":"adjacency"}}`。在 `edges` 找 `kind=ellipse`，读取世界坐标 `center`、`axis`、`major_direction` 和半轴 `major_radius`、`minor_radius`。按 `u=major_direction`、`v=axis×u` 构造右手基。`start_param_deg` 与 `sweep_param_deg` 是递增的偏近点角区间，负向环边反向遍历；弧长另读 `length`。本例顶边为 28×18 mm 半轴、180° 弧。普通 `kind=edges` 也返回这些尺寸（边类型为 `Ellipse`）；要读裁剪端点或环方向，用 `adjacency`。仅报告解析椭圆，不把样条猜成椭圆。

**按测量值创建配套零件。** 对 [法兰](../examples/flange.iforge) 的 STEP 查询 `type=pattern`，可读到 `count=6`、`diameter=8`、`pcd=76`。核对中心、方向和相位后，按[配套板](../examples/mating-plate.iforge)编写独立参数化设计。对于任意转角或倾斜面，先用 `dot(center-origin,u)` 和 `dot(center-origin,v)` 转到安装面局部坐标，再指定孔位；不要直接沿用世界 XY。生成后复查孔中心、直径和深度。重建时无需外部原件。

## 等厚壳与多孔截面

- 设计外壳时先确定控制内尺寸还是外尺寸。给定外形时用 `| shell(t,open=top)`，给定内部净空可用 `| shell(t,side=outward)`。需要两个端口时用 `open=[top,bottom]`。倾斜开口先查 `kind=faces`，然后写入有向 `faces(normal=(...),area=...)`，不要固化面编号。每个开口默认要求唯一；`unique=false` 表示全部匹配。见 `fanshape spec --topic features`、`fanshape spec --topic selectors`。
- 复核[托盘](../examples/shell-tray.iforge)时，可在源文件末尾加 `part device=box(66,40,20,z0=wall+2)`，查询 `{"kind":"interference","a":"tray","b":"device"}`；预期最小间隙 2 mm、共同体积 0。改变 `wall` 后再次核对。这不是运动过程的碰撞证明。
- 多孔放样可用 `inspect` 的草图查询读取 `regions[].holes`。如果不同截面给孔使用了不同的名称，在每个 `section` 上按相同通道次序列出 `holes=[...]`，每孔取一条边界曲线 ID。`E_SELECTION` 先查漏选、重选和混用隐式/显式匹配；孔道相交则检查对应次序、截面位置和过渡方式，不要靠交换拓扑编号修复。

```powershell
fanshape eval examples/twin-reducer.iforge --out adapter.step --json
fanshape inspect adapter.step --query '{"kind":"faces","type":"plane","axis":"z","wires":3}' --json
```

此例应有两个端面，各含一个外环和两个孔环。端面环数不能单独证明孔道对应；建模时还检查孔道之间及与外侧壁的间隙。变径孔不属于 `features` 的标准直孔，不要以直孔数量代替开口检查。见 `fanshape spec --topic profiles`。

## 扫掠选型和复核

只知道若干世界基准截面用 `loft`；中心线必须经过指定路线时用 `sweep`。先读 `fanshape spec --topic profiles`。变截面按归一化**弧长**放置 `station`，不要把站点位置写成世界高度。`guide` 控制局部 X，不能再给 `xdir`；`twist` 在导轨方向上叠加。完整语义见[造型手册](ForgeScript.md#导轨扭转与变截面)。

```powershell
fanshape eval examples/tapered-elbow.iforge --set bend=36 --set outlet=6 --save tapered-elbow-v2.iforge --out tube.step --json
fanshape inspect tube.step --query '{"kind":"faces","type":"plane","wires":2}' --json
```

[变径弯管](../examples/tapered-elbow.iforge)应有两个环形端面，质心为 `(0,0,0)`、`(36,0,36)`，外法向分别是 −X、+Z。净体积可按 `π² × 36/2 × 1.5 × (9+6−1.5)` mm³ 核对。形状出错时先检查弯曲半径是否覆盖内弯侧的整个截面，再查环起点、边序和孔道对应。对扭转件，用 `adjacency` 的中间边界端点或 `section` 截面复核，不能仅看端面和体积。闭合扫掠显式回到起点，并检查首尾切向和剩余转角。

[六叶转子](../examples/guided-rotor.iforge)中 `pitch` 驱动同一个叶片定义的总扭角。按 `vane_a` 等实例名检查或导出；改参后通过 `assembly` 确认位姿及分色，不要把零件定义重复加入场景。

## 关联改参与增量求解

`eval SOURCE --set name=value` 读取完整设计并替换指定的参数表达式。需要联动的公式应写在 `let` 中。每次调用都独立构建，只有 `--patch` 会在读入基线后返回本次修改的增量摘要。用 `inspect SOURCE --json` 复核完整设计。

运行[盖板示例](../examples/projected-cover.iforge)。第一步同时建模和预览，第二步改变上游孔距与中心孔直径，最后检查下游草图：

```powershell
fanshape eval examples/projected-cover.iforge --out cover.png --out cover.step --view iso --json
fanshape eval examples/projected-cover.iforge --set pitch=48 --set outlet=14 --save projected-cover-v2.iforge --json
fanshape inspect projected-cover-v2.iforge --query '{"kind":"sketch","name":"profile"}' --json
```

检查 `points.b.xy` 为 `[24,0]`、`curves.flow.radius` 为 7 mm。`projected=true` 标记只读点和构造曲线，与只读距离字段 `references` 不同。`E_SELECTION` 先查 `error.selection` 和源零件的边，再按标签、类型或位置细化选择。见[投影语法](ForgeScript.md#只读投影与增量求解)。

`eval` 的 `sketch_solve.<定义名>` 汇总这次构建中实际访问的草图及其上游：`solved_components`、`reused_components` 和 `iterations`。若复用了整个定义或特征，没有访问草图，则不列该条。只改 `gap` 时局部坐标不变，但盖板仍需重新放置并验证。草稿查询使用独立临时求解，不更新已提交缓存；新进程或重放不保证命中次数相同。修改后需要重新导出文件。

**斜投影复核。** 对[斜环孔板](../examples/elliptic-aperture.iforge)依次调用：

```powershell
fanshape eval examples/elliptic-aperture.iforge --json
fanshape eval examples/elliptic-aperture.iforge --set tilt=60 --set bore=24 --save elliptic-aperture-v2.iforge --out plate.step --part plate --json
fanshape inspect elliptic-aperture-v2.iforge --query '{"kind":"sketch","name":"outline"}' --json
```

`curves.ref` 是只读椭圆，`curves.window` 是实际开孔轮廓；两者的长、短半轴应为 12 与 6 mm。倾角为零时 `ref` 是圆，尺寸关系 `equal_axes` 仍生效。侧向压扁不是有效椭圆；退化时调整基准面，若选择不唯一则先细化选边条件。

**由 STEP 设计配套装配。** 用[斜环孔板](../examples/elliptic-aperture.iforge)的默认参数单独导出 `plate`。查询 `adjacency`，取上端面外环与内环的解析椭圆、四个圆孔中心和直径。从文件读到的尺寸独立写入[衬套夹具](../examples/elliptic-fixture.iforge)，不引用外部文件。`fit=0.2` 分别从两个半轴扣减 0.2 mm，并非处处等法向间隙。装配中 `base` 与 `liner` 及四根销的肩部接触，销各保留一个自转自由度。`set` 修改 `lift=12` 可查看分解状态，不重建几何定义；`query.kind=assembly` 复核位姿与颜色，`interference` 逐对检查当前静态位姿。

## 只读草图查询

在 `inspect` 后指定 `.iforge` 文件。独立草稿也使用文件，不在 `--query` 中传 `code` 或 `file`。只读检查不会改动源。

CLI 使用位置参数提供文件。PowerShell 7.3 及以上可直接传递 JSON 字符串。

```powershell
fanshape inspect examples/sketch-bracket.iforge --query '{"kind":"sketch","name":"outline"}' --json
fanshape inspect examples/sketch-sector.iforge --query '{"kind":"sketch","name":"outline"}' --json
```

- `ready` 表示可直接使用该草图或选区。`closed` 表示轮廓闭合且通过边界分类；多个材料区域时可为 `true` 而 `ready=false`。检查 `regions` 中的 `outer`、`depth`、`holes`，用 `let r=region(s,id)` 指定外边界，再用 `name=r` 检查该选区。`chains` 列出各链的曲线名和闭合情况，`profile_error` 指出轮廓问题。
- `status` 取值为 `fully_constrained`、`underconstrained`、`conflict`、`singular` 或 `not_converged`。`dof` 由当前雅可比矩阵的数值秩 `rank` 估计。奇异检测通过扰动比较秩，无法证明解的全局唯一性。未收敛时仅报告本次尝试的结果。
- `points` 包含局部 `xy`、定义坐标 `definition`（`world` 为弃用的同值别名） 和两个坐标是否可移动的 `free`。`movable` 汇总仍可变的点、圆半径和椭圆短半轴。`curves` 包含曲线类型和半径，`references` 列出只读距离。
- `curves` 中的 `ellipse` 和 `elliptic_arc` 给出 `center`、`axis_point`、`major_radius`、`minor_radius`、`angle_deg`。椭圆弧另有 `start`、`end`、`clockwise`、`start_param_deg` 和 `sweep_param_deg`，见[偏近点角](ForgeScript.md#椭圆与椭圆弧)。
- `curves` 中的圆弧另有 `length`（mm）、`sweep_deg`（正扫角）和 `clockwise`。用 `arc_length(id,value)` 沿指定方向驱动。已知半径时弧长须小于整周长；整圆改用 `scircle`。未收敛的结果仅供诊断。
- 使用 `rigid([arm,bore])` 时，`rigid_groups` 列出成员、源行、首个标量方程索引和方程数。用 `id` 对照 `equations[].constraint`。自由组通常需再固定一点和一个方向。尺寸冲突时检查[组内初始形状](ForgeScript.md#弧长与刚性组)，不要反复添加相同尺寸。精确坐标和完整方程读 `--json`。
- `equations` 的行号从 1 开始，标量方程索引从 0 开始。`dependent` 列出当前局部线性相关的方程，`redundant` 仅在收敛且未判奇异时标记局部冗余，`conflict` 列出发现的第一组矛盾所涉及的方程，可能包含辅助方程。`max_residual_mm` 和 `max_residual_rad` 分别报告两种单位的最大绝对残差。
- 成功分析未完成的草图也会返回检查结果。请读取 `ready` 和 `diagnostic`。语法错误、未知图元、无法计算导数的初值和超限输入会直接产生 `error`。正式建模失败时检查 `E_SKETCH_DOF`、`E_SKETCH_CONFLICT`、`E_SKETCH_SINGULAR`、`E_SKETCH_CONVERGENCE`、`E_SKETCH_OPEN`、`E_SKETCH_REGION`、`E_SKETCH_DEGENERATE` 和 `E_SKETCH`，必要时携带失败的完整源文本重做只读查询。

## 工程视图与场景交接

`eval` 或 `export` 的 `--out` 包含 PNG 时可用 `--preview '<JSON 对象>'`。仅改变 PNG 派生网格的显示，既不更改实体或约束，也不改变同次导出的 STEP、STL、`.fscene` 或源文件。无需自定义时沿用原 `view` 和自动取景。

- `direction` 从场景指向观察者（例如 `[0,-1,0]` 为正视），使用单幅正投影，省略命名视图。可选 `up` 不能平行，默认取世界 Z，近竖直视向改用 Y。`center` 和 `span` 必须成对给出，分别为世界中心点和图幅全宽（mm，10⁻⁶–10⁹）。固定两者、方向和像素尺寸可避免比较时各自缩放；超出画面的内容会被裁去。
- 先应用 `part`，再按当前可见名指定 `hide` 或 `isolate` 数组，两者互斥。`colors` 为对象名到 `[R,G,B]`（0–255）的映射，表面仍有明暗。`ghost` 数组指定半透明对象，每个像素只叠加最近且未被遮挡的半透明表面，权重 40%，不模拟光学透射。`offsets` 按对象给出世界平移量（mm），只用于分离图。
- `clip` 保留 `单位化法向 · 显示点 ≤ offset` 一侧，默认全局裁切且不封口。用 `clip.objects` 仅裁切指定对象，`clip.cap:true` 时可设 `fill` RGB 和 `hatch:true`。显示网格上的闭合截线按奇偶规则保留孔、空腔和多环；轮廓开放、有歧义或超预算时拒绝该图，调整平面或取消封口。用 `section` 查询精确截面。`markers` 最多 64 个世界点，显示为红色十字，可填入同修订最近点或异常位置；遮挡时仍显示，不自动跟随分离偏移。颜色、标记和裁切不是碰撞或尺寸证据。默认未知对象报错；`ignore_unknown:true` 可明确忽略并在网格质量报告中告警。不允许空画面；按 `E_EXPORT` 核对其他目标。
- `colors`、`offsets`、`ghost`、`hide`、`isolate`、`clip.objects` 使用相同选择器：实际叶实例、刚性组路径、解算后的 `place_array` 根或定义（可写 `def:NAME`）。单实例覆盖组或阵列，组或阵列覆盖定义，最后才用默认样式。独立 CAD 预览用 `member_N` 或有目录定义时的 `def:definition_N`。`labels:false` 关闭视图字样，`background` 是 RGB。用 `--preview '@view.json'` 复用配置；参见[只剖底板、保留定位销的配置](../skills/fanshape/assets/studies/fixture-cutaway.json)。展示不改变材料、工程位姿、精确测量或其他导出。

以下按实际参数生成两个关键帧，并另做分离剖视图；检查 `pin_b` 的求解高度只变了 6 mm，不能把分离示意的额外 14 mm 计入。`motion`/`reach` 查询不会提交姿态，需用实际可编辑参数重建要输出的关键帧。

```powershell
fanshape eval examples/fixture.iforge --out pose-a.png --size 512 --preview '{"direction":[1,-2,1.2],"center":[0,0,3],"span":106}' --json
fanshape eval examples/fixture.iforge --set lift=6 --save fixture-lift6.iforge --out pose-b.png --size 512 --preview '{"direction":[1,-2,1.2],"center":[0,0,3],"span":106}' --json
fanshape export fixture-lift6.iforge --out cutaway.png --out handoff.fscene --size 512 --preview '{"direction":[1,-2,1.2],"center":[0,0,3],"span":106,"ghost":["base"],"colors":{"pin_b":[228,110,30]},"offsets":{"pin_b":[0,0,14]},"clip":{"normal":[0,-1,0],"offset":2},"markers":[[24,0,20]]}' --json
fanshape inspect fixture-lift6.iforge --query '{"kind":"assembly"}' --json
```

**外部渲染接口**：`.fscene` 是 UTF-8 JSON，平面场景为 `schema=fanshape.render_scene.v1`，含子级路径时为 `fanshape.render_scene.v2`（`groups_to_world` 记录组位姿，`parent` 给出叶片的父路径），右手系、Z 向上，单位 mm。`objects[]` 按可见名排列，每项含 `name`、`definition`、`color_rgb`、`object_to_world`、精确实体摘要 `summary`，以及独立三角化的 `triangles`（每个三角形为三个 XYZ 点，逐对象写出）。顶点已经在世界坐标系，**不要再次应用位姿**。`relationships` 只保留端点均在导出范围的已声明装配关系，不推断接触。`mesh_tolerance_mm` 是离散化设置，不是实测误差上限。只用于下游表达，不可作为设计源、导入实体或交付合格证明。

`objects[].normals` 是可选的世界空间单位法线，`normals[i][j]` 对应 `triangles[i][j]` 的角点。不要把同一位置不同面的法线平均，也不要再次变换。旧场景没有该字段时用三角面法线。`fanshape obj scene.fscene NEW_DIR --json` 逐对象转换，完成后才发布新目录中的 `scene.obj` 和 `scene.mtl`。随附 `Convert-SceneToObj.ps1` 调用该命令，支持两种场景，存在法线时写 `vn` 和带法线索引的面。PNG 在三角形内部插值并归一化法线；STL 始终写由实际三角形绕向计算的面法线。平滑着色不会圆化锐边，也不会修正源曲面的切向不连续。扫掠的 `smooth=true` 控制截面过渡，不保证路径各段相切。

**曲面离散质量**：正式 PNG、STL、`.fscene` 在独立副本上按定义三角化，重复实例复用局部网格并按世界位姿输出。以 0.05 mm 为目标，按采样偏差决定是否细化，最多三轮，保留已测偏差最小的有效候选。细化前先为所有选中的不同定义保留初始网格。`mesh_quality.unique_meshes` 统计局部网格数量，`triangles` 统计实际输出的三角形数量。驻留网格受内存预算约束，二进制 STL 的三角形计数须可用 32 位无符号整数表示。没有有效网格或违反硬上限时该目标失败；未达标、无法估算、细化失败或使用平面法线回退时检查警告。网格不会回写精确实体或源文件。

`eval` / `export` 的 `--json` 响应按成功的网格输出提供 `mesh_quality[]`，无需 `--profile`。核对 `path`、`target_mm`、`estimated_mm`（所选对象最大采样估值，任一未知则为 `null`）、`met_target`、`triangles`、`attempts`（对象中最多尝试次数）、`fallback_corners` 和 `warnings`。估值不是连续曲面的严格误差上界，也不含函数拟合和 STL 坐标量化误差。布局 PNG 仅使用缓存的 0.5 mm 预览网格和法线，`attempts=0`；缺少法线字段的老缓存可读但着色退回平面，新增法线文件校验失败须重建缓存。精细缓存的警告见 `cache.warnings`。

```sh
fanshape export examples/function-spring.iforge --out spring.png --out spring.stl --out spring.fscene --view iso --size 768 --no-overwrite --json
```

## 导出与交付验证

`eval` 和 `export` 默认逐个核验暂存的 STEP/STP/BREP，重新读取文件并和本次精确设计及实际选区比较。仅摘要对照通过才原子发布；检查 `exchange_checks[]` 的 `path`、`published`、`verified`、`checks` 和失败原因。失败、未决或超预算均不覆盖原文件，按 `E_EXPORT` 和退出码 5 处理；其余成功文件、已提交编辑不回滚。`--skip-verify` 仅用于定位故障，状态 `skipped` 的文件不能正式交付。摘要不能证明完整形状或功能；对独立重建、换版、关键材料差与接口仍使用下述 `--against`。

`exports` 说明写入成功，不代表文件合格。用只读 `inspect` 检查**已写出的文件**，不改动源或输出文件。CLI 示例：

写文件时优先给 `eval`、`export` 传 `--no-overwrite`。保护每个 `--save` 或 `--out` 目标，含布局预览；省略时为兼容旧工作流仍允许替换非输入文件。精确构建按文件独立发布，已有目标会失败，其他目标仍可成功；检查 `exports`、`failures`、`delivery_failures` 和 `state_changed`，不要将整批当作原子操作。缓存和项目包使用不同的新目录，文件目标不得重复或与这些目录嵌套。`--set` 可多次传入不同名称；重复名称（包括同值）和同一 JSON 对象内的重复键在执行前被拒绝。

```powershell
fanshape inspect body.stl --query '{"kind":"export"}' --json
fanshape inspect scene.step --against scene.iforge --json
fanshape inspect pin.brep --against scene.iforge --part pin_b --json
```

`--against` 先构建指定源再对照，隐含 `kind=export` 与 `compare`。默认对照全部可见对象，加 `--part pin_b` 只对照指定对象。不带 `--against` 时只查文件本身。可用 `--sha256` 固定文件版本。`query.format` 可省略，或与扩展名相符（`stl`、`step`/`stp`、`brep`）。单文件快照受字节预算约束。检查 `asset.sha256`、`asset.bytes` 和 `schema=fanshape.export_check.v1`。

`verification_scope` 是实际到达的判定层级（`file` 文件、`mesh` 网格、`geometry` 实体、`summary` 摘要、`enhanced` 增强对照），不代表成功。`checks.geometry_valid` 与 `checks.summary_match` 分别保留旧别名 `exact_geometry`、`source_match`。即使摘要通过，`shape_match` 与 `design_intent` 仍为 `null`。检查 `unchecked`：孔位、槽位、内腔和装配接口都可能在摘要不变时移动。按交付要求另查关键位置，不要宣称形状完全一致。

不同 CLI 调用不共享导出记录，`provenance.status` 为 `unknown`。用 `--sha256` 固定要检查的文件字节，并显式指定 `--against` 对照的设计版本。

- **二进制 STL**（按内存预算检查，假定 mm）：核对记录数与文件长度、坐标有限性、零面积、存储法向及绕向。按实际 float32 端点匹配共享边，只归一正负零，不焊接、不按距离合并。报告单次边、多用边、方向冲突和按边连通的分量；仅对单个闭合且边方向一致的分量检查有符号体积。拼缝、空腔和多件装配都可能产生告警，可分别导出单个对象定位。不能用 `compare`，不检查自交或顶点邻域，不证明 B-Rep 有错或制造合格。
- **STEP/BREP**：检查读入、根转换和逐实体深检，STEP 还检查导出结束标记。`compare` 按几何摘要一对一配对，不依赖名称或顺序。实体数须一致；尺寸、世界包围盒与质心各分量绝对差 ≤ 0.001 mm，体积相对差 ≤ 10⁻⁶。检查 `comparison.pairs`、`unmatched` 和 `extra_members`。这些是交换回归阈值，不是配合公差；相符不证明形状、特征树或下游兼容性完全一致。
- **结果**：读取 `verified` 和 `status`，不能只看 CLI 退出码。`verified` 只涵盖实际执行的检查；`warning` 需复核，`failed` 表示检查失败（含源不匹配），`unchecked` 表示分析预算等限制导致检查未完成，后三者均不算通过。查看 `reason`、`checks`（`null` 为未查）及 `limitations`。请求错误、指定 SHA-256 不符、文件不可访问或超过快照上限等返回工具 `error`。不自动修复，不反写源或实体。

先核验，再改孔径、复测旧文件，最后另存复验。旧 STEP 仍可读，但应 `source_match=false`；只有重新导出的文件匹配新修订。这里采用新文件名，避免覆盖输入或历史结果。

```powershell
fanshape eval examples/plate.iforge --out delivery.step --out delivery.stl --profile --json
fanshape inspect delivery.stl --query '{"kind":"export"}' --json
fanshape inspect delivery.step --against examples/plate.iforge --query '{"kind":"export"}' --json
fanshape eval examples/plate.iforge --set hole_d=7 --save resized.iforge --profile --json
fanshape inspect delivery.step --against resized.iforge --query '{"kind":"export"}' --json
fanshape export resized.iforge --out delivery-v2.iforge --out delivery-v2.brep --profile --json
fanshape inspect delivery-v2.brep --against resized.iforge --query '{"kind":"export"}' --part plate --json
```

### 按需对照材料与接口

仅对照 STEP/STP/BREP 与设计时支持。在 `query` 中选择 `material:true`、`interfaces` 或两者；不指定时仍只做摘要对照，不额外求交或取面。CLI 的 `--against` 负责填入 `compare`，不要在 `--query` 重复指定。对照使用同一世界坐标系，不自动对齐或修改任何一侧。

```powershell
fanshape inspect old.step --against changed.iforge --query '{"kind":"export","material":true,"interfaces":[{"id":"right","part":"p","face":{"type":"cylinder","radius":3,"x":24},"tolerance":0.01}]}' --json
```

用以下命令复验：先导出孔距 32 mm 的板，再将孔距改为 48 mm。两版摘要相符，但旧件右孔偏差 8 mm，双向材料差各约 452.39 mm³；新件应通过。首次检查的 `checks.summary_match=true` 不会覆盖 `checks.evidence_match=false`。

```powershell
fanshape eval --code 'param pitch=32;part p=box(80,50,8)|hole(d=6,at=(-pitch/2,0))|hole(d=6,at=(pitch/2,0))' --save old.iforge --out old.step --no-overwrite --json
fanshape eval old.iforge --set pitch=48 --save changed.iforge --out changed.brep --no-overwrite --json
fanshape inspect old.step --against changed.iforge --query '{"kind":"export","material":true,"interfaces":[{"id":"right","part":"p","face":{"type":"cylinder","radius":3,"x":24},"tolerance":0.01}]}' --json
fanshape inspect changed.brep --against changed.iforge --query '{"kind":"export","material":true,"interfaces":[{"id":"right","part":"p","face":{"type":"cylinder","radius":3,"x":24},"tolerance":0.01}]}' --json
```

- **材料差**：对每条摘要候选边执行精确实体求交。`evidence.candidates[].material` 记录公共体积 `common_volume`、积分误差 `common_error`，以及 `source_only` 与 `readback_only` 两个方向的 `difference`（本侧体积减公共体积，mm³）。`error` 合计本侧和求交的积分误差估计及 `numerical_floor`（10⁻¹⁰ mm³ + 10⁻¹⁰ × 本侧与公共体积中较大者）；`range` 取非负区间。每侧的 `threshold` 为 10⁻¹⁰ mm³ + 10⁻⁶ × 本侧体积。区间上界不超过阈值才通过，下界超出则违反；跨阈值、公共量不合理或求交失败为未决。重合曲面可能意外返回空交集，此时还须独立测得间距 > 10⁻⁶ mm 才能据此判为不同，否则未决。误差估计不覆盖布尔容差或制造误差，不能用小体积差替代孔位、薄壁和配合面复核。
- **命名接口**：1–64 项，`id` 唯一、非空白、无控制字符且不超过 128 字节。`part` 是所选范围中的可见零件或实例。先用 `faces` 查世界坐标，`face` 必须给出 `type:plane|cylinder`，可按 `normal` 或 `axis`、`area`、`wires`、圆柱 `radius` 和面质心 `x/y/z` 筛选。只在源上应用选择器，始终要求命中唯一面，不依赖临时面号。`tolerance` 必填，单位 mm，至少 10⁻⁶，限制两侧面质心距离、圆柱半径差以及轴段对应端点距离的最大值。轴段来自解析轴线和轴向区间，不能用局部柱面的质心替代。还要求同类、同环数、面积差 ≤ 10⁻¹⁰ mm² + 10⁻⁶ × 源面面积、方向相符（约 10⁻⁶ rad，平面外法向有向，柱轴无向）且柱面材料侧相同。查看 `interfaces.items` 中的 `source`、`nearest`、`max_length_delta` 与 `candidate_count`。没有符合签名的面为违反，源面不唯一、回读多解或测量不完整为未决。分面或合面可使签名失配；通过不代表裁剪边界相同。
- **装配归属**：`comparison.pairs` 仍只是摘要的一种配对。增强检查对所有摘要候选重新筛选，任一明确违反即排除该边。即使保留未决边仍无完整一一配对则 `failed`；存在多个可能配对或唯一配对仍需未决边则 `unchecked`。仅在唯一完整配对的所有请求均通过时，`verified` 和 `checks.evidence_match` 才为 `true`，读取 `evidence.pairs`。只查接口时，未指定接口的零件仍只按摘要参与。候选超过 64 对、接口对照超过 256 次或面扫描量超过 1,048,576 时不执行增强检查，返回 `unchecked`；可缩小导出范围并用同一选择复查。若摘要已失败，保留 `failed`，不再加强检查。`null` 表示未查或未决，`shape_match` 和 `design_intent` 不作推断。

## 性能统计与增量复用

仅排查耗时或做配对基准时启用：`fanshape eval examples/projected-cover.iforge --profile --json`、`fanshape export examples/plate.iforge --out plate.stl --profile --json`。`inspect`、`preview` 也支持 `--profile --json`。计时只随本次调用返回。独立调用不共享进程内状态，只有显式指定同一 `--cad-cache` 才能复用项目块。用 `--jobs 1` 进行串行对照；默认按 CPU 和内存预算限制并发，`profile.jobs` 是上限，不是平均利用率。

- `profile.wall_ms` 是 CLI 计时，`phases` 分列启动、文件快照、转换、验证、网格、渲染等已执行的阶段，以及命中和执行次数。`worker_peak_rss_bytes` 是工作进程峰值常驻内存；`worker_average_cores` 由工作进程 CPU 时间与耗时之比得到。多线程累计值及包含关系不能与总耗时相加。并行定义的验证耗时按批次均摊，不能当作各定义独立实测。见[基准方法](../benchmarks/README.md#全链路性能与质量矩阵)。

- `profile.build_ms` 为工作进程内本次构建耗时，不含启动、通信和导出。`compile_ms`、`geometry_ms`、`sketch_solve_ms`、`assembly_solve_ms`、`placement_ms`、`validation_ms` 分列编译、几何、草图求解、装配求解、放置和最终深检；几何不重复计草图求解，但含特征内部检查。总耗时另含依赖处理等开销。
- `profile.definitions` 按定义而非实例报告 `elapsed_ms` 和 `reason`：新增 `new_definition`、基准绑定变化 `bindings_changed`、求值后表达式变化 `expression_changed`、整件复用 `unchanged`。比较重建定义的 `reused_features/feature_count`，整件复用和仅位姿改变不计入重建复用率。
- `features.rows` 记录本次调用的 `op`、`line`、`subtree`、`reused`。缓存命中一棵子树只记一次调用。`inclusive_ms` 含子调用，`self_ms` 扣除子特征但仍可含求解，勿把两者相加。全次构建最多 256 行，查看各定义 `features.omitted` 和总 `omitted_feature_calls`，截断不影响统计总数或验证。
- `profile.outputs` 按目标给出 `written`、`elapsed_ms`、`triangulation_ms` 及剩余 `export_ms`（含通信、渲染、编码和落盘，不是纯 I/O）。无需三角化的成功目标该项为 0，失败目标的分项为 `null`。`E_EXPORT` 时仍须核对提交状态和每个目标。

## CLI

PowerShell 建议把 JSON 保存为 UTF-8 文件，写成 `--query '@checks.json'`、`--preview '@view.json'`、`--asset-updates '@updates.json'`。按命令工作目录解析，支持带空格及中文路径，保留内联形式。文本输入允许开头的 UTF-8 BOM；摘要仍覆盖原始字节。语法错误和重复键会被拒绝。

### 完整留证和批量交付

只查相关注册签名：`fanshape spec --op box,cyl,cut,place_array`，可重复传 `--op`。需要参数含义时再按 `topic` 阅读。两种模式均可加 `--json`：前者返回有序 `operations`（`name`、`signature`）和 `legend`，后者返回 `topic` 和 `text`。未知操作仍整批报错。

参照 [Skill 内可执行的双垫块示例](../skills/fanshape/SKILL.md)，在可写目录保存 `model.iforge` 和 `study.json` 后运行：

```powershell
fanshape inspect model.iforge --query '@study.json' --steps . --receipt evidence.json --table motion.csv --issues-only --json
```

- `eval/export/lint/inspect --json --receipt 新文件.json` 保存终端精简前的完整回执，包括运行中构建错误和部分发布失败。不能与 `--summary` 同用。CLI 选项或 JSON 输入解析失败时没有构建回执。`--table 新文件.csv` 仅用于 `study`，按原顺序每工况一行，`case,status` 后接 `set.` 输入、`measured.` 观测及 `check.` 显式检查读数（精度与 JSON 一致，单位见回执）。构建失败或未决读数留空，不补零。启用刚性或全对扫描时追加 `solids`；刚性追加 `rigid.required`（与 JSON `rigid_requested` 相同）、`rigid.passed`，缺少决策时通过数为空。扫描追加 `scan.complete/pairs/excluded/candidates/separated/min_candidate_mm`（各列均以 `scan.` 开头），未完整扫描不报告分离数及最小值。最小值仅限实际检查的候选对，没有候选时留空；它不是全体实体间的最小间隙。`complete` 表示完成，不代表无违反，须检查 `status` 及交付回执。可能被表格程序当公式的工况名在 CSV 加前导单引号，JSON 保留原文。两种文件在同目录暂存后以禁止覆盖方式发布；预检拒绝已存在的文件。运行中写入失败退出 5，查 `evidence_failures`，不撤销独立成功文件。
- `inspect --require-pass --json` 只适用 `acceptance/trial/study/export` 和 `--against`。负面、未决、未查或不完整报告保留证据、`gate_passed:false` 并退出 6。已有工具错误仍按原错误码处理。不加此标志、也不加 `--steps` 时沿用原报告语义。
- `study` 的 `"rigid":["*"]` 展开为基线全部可见实体，不与单件名混用，不提高原预算。`--steps 已有目录` 仅适用于 `study`，隐含 `--require-pass`。每个工况从同一基线冷构建一次，测量和临时 STEP 来自同一工况；独立回读实际暂存文件、对照工况摘要，发布前复核哈希与实体数。目标为 `<id>.step`，只接受 ASCII 字母、数字、下划线、连字符，忽略大小写不得重名，不得使用设备名。任何目标已存在时预检拒绝。违反要求、未决、未构建的工况不发布（`withheld`）；其余工况独立成功。汇总同时检查 `published` 与 `verified`。这不是材料差、接口验收或连续运动证明。
- 同时使用 `--receipt` 和 `--issues-only`，终端略过没有告警或待查接触的通过行；`completed_scans` 只汇总已完成干涉扫描的实体对数、包围盒排除数和候选实测数。`check_count/passed` 计工况要求，`exchange_count/exchange_passed` 另计交换文件，完整证据查回执。

`eval`、`export`、`lint`、`inspect` 支持 `--issues-only --json`（不与 `--summary` 同用）：保留核验状态、警告、错误、违反及未决，省去成功要求和几何大表，`omitted` 记录数量。`reach/compare` 只省略明确达到间隙要求的对象对；保留未决帧及 `continuous_verified:false`。`check_count/passed` 在验收或试算时计要求，在运动检查时计对象对，在交付核验时计请求的检查阶段，在多文件导出时计精确交换目标（已验证并发布才计通过）。未知查询不会猜测性过滤。要获得通过证据，去掉此选项。输出精简不减少计算，也不改变退出码。

- `scene` 省略对象、语义锚点和基准大表；显式要求 `interference:true` 时以 `interference.pair_counts` 统计分页前实际检查的候选对。`scene` 和 `motion` 仅将 `separated` 计作通过，保留接触、穿透、不确定、错误、未检查与求解失败。`closest_separated` 给出实际测得分离的候选对中距离最小的一对，运动还标出采样索引；没有此字段不是零间隙，也不能把候选对最小值当作全局下界。运动省略位姿和正常帧，测量统计与干涉对计数分开；检查 `measurement_summary`、`first_measurement_issue` 和剩余自由度。
- `assembly` 和 `scene.assembly` 保留冗余、奇异、未约束分量；`reported_instances`、`grounded_instances` 只计本次报告的顶层刚体。至少两个且全部固定时出现 `all_reported_grounded:true`，分页时不能外推至整机。同一对象中完全相同的建模告警来源可合并为 `count`，不同特征不合并。

`fanshape --help` 列出命令，`fanshape inspect --help` 等子命令帮助说明参数。`doctor --json` 检查内核和交换格式。`eval` 支持 `.iforge`、`--code` 或标准输入，可重复传 `--set` 和 `--out`。`--save` 生成可供下次调用的完整 `.iforge`，也计入输出数量。外部 CAD 可独立 `inspect`，或由 `.iforge` 的 `external` 引用；不能把 CAD 文件本身作为可编辑设计源。

```powershell
'part p = cyl(10, 12)' | fanshape eval - --json
fanshape inspect examples\plate.iforge --query '{"kind":"section","axis":"z","offset":0}' --json
fanshape export examples\flange.iforge --out flange.stp --out flange.png --view top --size 512 --json
```

每次 CLI 调用独立。退出码 0 表示成功，2 表示输入、解析、类型或依赖错误，3 表示建模或几何检查失败，4 表示内核或通信故障，5 表示至少一项导出或证据写入失败，6 表示显式验收门槛未达到。单次请求最多 16 个输出，预览分辨率 128 至 2048，默认 1024。

## 装配规模与资源预算

无需开启大装配模式。用 `place_array` 表达重复放置，用 `--selection` 选择阵列根、刚性组或叶路径。以下命令以仓库根目录为工作目录：

```powershell
fanshape eval examples/large-assembly.iforge --summary --profile --json
fanshape inspect examples/large-assembly.iforge --selection tiles --query '{"kind":"bom","limit":32}' --json
fanshape inspect examples/large-assembly.iforge --query '{"kind":"scene","bounds":[[-496,-496,-2],[-494,-494,2]],"interference":true,"limit":4}' --json
```

- `eval --summary --json` 在成功的精确构建中返回 `part_count`，省略 `parts`、`validation`、`rebuilt`、`reused_features` 和 `assembly.changed_instances`。布局模式加 `--summary` 只统计可见对象数量，不返回 `objects` 和 `assembly` 大表。验证、交付和故障恢复不减项。要检查每件的告警请去掉 `--summary`。`--profile` 增加 `occurrences`、`unique_geometry`、`definitions_built`、`placed_occurrences`、`reused_assembly_components`（复用求解的受约束分量数）、`worker_build_peak_rss_bytes`（构建完成时的进程峰值，不含后续导出，无法读取时为 null）与 `budget`。
- `scene`、`assembly`、`bom` 和 STEP/BREP `export` 查询可指定从 0 开始的 `offset`、正整数 `limit`；只传 `offset` 时每页 32 项，两者均省略则维持完整结果。用 `total` 和 `next_offset` 翻页，到 `null` 为止。`assembly` 按顶层刚体分页，`bom` 先分页叶片再汇总，`quantity` 是本页数量。`export` 先对全体完成核验再分页 `members` 和 `comparison.pairs`；分页不降低证据要求。
- `layout` 使用显式 `preview.center` 和 `preview.span` 时，若粗网格估计偏差超过一像素且缓存细网格偏差更小，则按定义加载细网格。`profile.fine_meshes_loaded` 给出数量；自动取景保留粗网格。布局预览始终不是精确验证。
- `scene.bounds` 为世界空间 `[最小点,最大点]`，筛选包围盒相交的对象；`interference:true` 在分页前对整个筛选集合做包围盒树筛选，再用精确实体检查候选对。`interference.pairs` 不包含包围盒明确分离的对；`candidate_count` 不是穿透对数。没有要求检查时不能推断无碰撞。
- 默认每个建模工作进程 16384 MiB，每个请求 1800000 ms。`fanshape doctor --budget policy.json --json` 查看实际配置。文件示例 `{"memory_mb":8192,"timeout_ms":600000}`，可只写一个字段。按字段取 `--budget` 文件、环境变量 `FANSHAPE_MEMORY_MB` / `FANSHAPE_TIMEOUT_MS`、默认值，优先级从高到低。`memory_mb` 取 128–65536。预算不是可用物理内存保证，几何复杂度、密集干涉和交换格式也会影响规模。
- 内存预算的 1/64 用于单份源码字节预检，1/16 用于词法单元存储，1/4 用于单个 CAD 文件，1/2 用于累计依赖快照。装配展开、运动位姿、稀疏秩、网格等另做分阶段检查，并非分别预分配这几块内存。`E_BUDGET` 若含 `error.usage`，读取 `stage`、`resource`、`required_bytes` 和 `budget_bytes`，缩小任务或提高对应预算。进程超时、系统内存限制或通信异常仍可能返回 `E_KERNEL`。单零件造型、递归深度、抽样与加强核验等独立安全约束仍然生效。

## 出错后

命令失败时读取 `--json` 结果。`error` 包含 `code`、`reason`、`suggestion` 以及可用时的 `line` 和 `feature`。`revision` 和 `state_changed` 位于 JSON 根级。`E_SELECTION` 先读 `error.selection`，按实际对象检查零件、实例、外部成员、边面或关节候选。`E_BOOLEAN_FAILED` 检查相交关系和预期体积变化。`E_FILLET_FAILED` 或 `E_CHAMFER_FAILED` 优先缩小尺寸或收紧选边。`E_KERNEL` 后从最后保存的有效设计重新检查。

- `E_TYPE` 若有 `error.argument`，先读 `operation`、`parameter`、`expected`、`actual` 和 `example`。示例只解释参数形式，不代选方向或尺寸。遇到 `expected exactly one of`，看 `reason` 中的参数组和实传数量：缺少时补一个，冲突时仅保留符合意图的一个。其他情况核对调用范围和字段，未知主题回到 `core`。运动采样的 `E_BUDGET` 应检查步数、驱动数、总位姿和总配对检查次数，不要修改机械特征。
- 交付失败不一定要重做编辑。`state_changed=true` 仅表示本次构建已提交，不保证源已落盘。`exports` 列成功文件，`failures` 逐文件列错；`eval` 的缓存和打包目录失败分别见 `delivery_failures.cache`、`delivery_failures.bundle`（各含 `path` 和 `error`）。多个目标同时失败时，不要只看顶层错误码。
- 从成功保存的 `.iforge` 重试失败的目标。没有保存成功时，在原件上重放原始输入和修改，不要在已修改的版本上重复应用补丁。缓存和目录包使用新目录。
- 每次编辑后重新导出并回读，不以路径相同推断文件对应当前源。

## 判断几何结果

命令行文本可能舍入或省略细节。测量、建模和自动化判断请读 `--json`。查截面得到的是交线边数和总长度（mm），不是截面积。固定姿态的 `distance=0` 本身不足以区分接触和穿透。抽样壁厚不是全局下界，候选用途也不是工程配合要求。

`eval` 和摘要形式的 `inspect` 返回按零件命名的 `validation`。每项包含 `feature_count`、`self_intersection_checked`、`measurement` 和 `warnings`。`measurement.volume_error` 的单位为 mm³，`area_error` 的单位为 mm²。`refinement_order=0` 表示采用内核的自适应积分，大于零表示额外复核的收敛阶数。报告里的误差是积分误差估计，不能覆盖建模意图或制造误差。`reused_features` 记录变化零件中复用的特征数量。深度 `lint` 重新验证已提交实体，并比较缓存摘要。

- `E_TOPOLOGY` 请检查重复实体、非流形、孤立拓扑或自交。
- `E_MEASUREMENT` 表示无法可靠确认极值或质量属性。检查薄壁、近重合几何和尺度，勿直接使用失败候选。
- `E_FEATURE_FAILED` 请检查局部工作面、入口余量及切削后的底面或台肩。需要开口时用 `cut`。
- `E_BUDGET` 请减少展开后的实例数或特征复杂度。`E_KERNEL` 也可能由 Worker 资源耗尽引起。

原生布尔运算有警告时，只有通过额外验证的结果才允许继续。请查看零件 `warnings`，对于关键设计可用 `distance` 或 `section` 复核功能尺寸。

## 用命名基准替代手算世界位姿

查询 `profiles` 主题获取 `datum`、`datum_relative(base,offset?,axis?,angle?)` 和 `datum_align(local,target)` 的最小签名。命名基准保存在 `.iforge`，可作为 `place`、草图、截面 `frame` 或运动副 `fa/fb` 的输入。局部偏置和转轴属于 base，而不是世界或旋转后的子轴；完整对齐默认三轴同向，不会猜测面对面安装意图。

`datum`、草图和截面的 `u/v` 可用轴名或三元向量。`datum((30,32,10),u=y,v=z,space=world)` 表示局部 +X 朝世界 +Y、局部 +Z 朝世界 +X。裸 `x/y/z` 在方向参数中是轴名，不是同名参数；旧脚本若在上述方向或 `sweep.xdir` 使用同名 `let` 向量，仍读取该向量。原点和偏移仍需三元坐标。

`scene.source_datums.entries` 的键就是可复用的源 `let` 名，包含 `frame/operation/source_line`；未标注的 `space=consumer_defined` 表示空间由消费位置决定，不能把任意源基准当作世界位姿。`part` 聚焦仍包含所有源基准。世界位姿继续读取 `objects[name].frame`。`datum_align` 不建立动态关系，未固定实例仍可能被装配求解移动；需要动态关系时显式建立运动副。参见 [ForgeScript 基准说明](ForgeScript.md#命名基准局部偏置与接口对齐) 与 [示例](../examples/relative_datums.iforge)。

### 求解后的草图点

读取 `points.*.definition`（定义坐标），不要将旧 `world` 别名当作已求解实例坐标。以 [relative_datums.iforge](../examples/relative_datums.iforge) 为例，在 `inspect` 中直接指定消费该草图或选区的实例：

```powershell
fanshape inspect examples/relative_datums.iforge --query '{"kind":"sketch","name":"pin_base","instance":"mounted"}' --json
```

默认参数下，`points.center.definition` 为 `[0,0,0]`，`points.center.solved_world` 为 `[30,24,10]`。`projection.status=solved_pose_times_local` 时，`points.*.solved_world` 是求解后的实例位姿乘以草图定义坐标。这是**源草图点**，不追踪后续移动、阵列、镜像或切削后的拓扑点。仅被另一个草图投影引用，不代表它属于后者所在的定义。`owner_mismatch` 时不输出 `solved_world`，未知实例或草图报 `E_DEPENDENCY`。此查询不与 `--part` 混用。CLI 指定 `instance` 会先求解位置参数中的 `.iforge`；省略时仍可只检查未完成的草稿。

## 基准与直接依赖（活动设计）

```powershell
fanshape inspect examples/relative_datums.iforge --query '{"kind":"datums","name":"pin_tip","instance":"mounted"}' --json
fanshape inspect examples/relative_datums.iforge --query '{"kind":"dependencies","name":"pin_tip","direction":"both"}' --json
```

同一示例的 `entries.pin_tip.frame.origin` 为 `[0,0,8]`，`world_frame.origin` 为 `[30,32,10]`。沿世界 +Y 查询 `mounted` 的唯一平面可独立核对端面质心。`dependencies` 可确认 `pin_tip` 依赖 `pin_length`、由 `pin` 所有，且被 `placement` 消费。

`datums` 的 `name`、`instance` 都可省略。读取 `entries[name]` 中的 `frame`、`space`、`owner`、`mapping_from`、`source_line`、`declaration_line`、`alias_of`。仅对匹配的零件或实例局部基准执行 `world_frame = 求解后实例位姿 × frame`；世界基准直接返回原值，不绑定或所有者不匹配时不猜测位置，检查 `projection.status`。只读，不写回求解器。适用于多实例、非轴对齐或已被运动副移动的实例，不扫描场景拓扑。

`dependencies` 要求声明名，`direction=upstream|downstream|both`（默认 both）。`depends_on`、`alias_of`、`owned_by` 从声明指向输入；`consumed_by` 指向消费位置，`projects_through` 指向适用实例。所有者和投影不是几何依赖。两个查询使用 `offset` 和 `limit`（默认 32，1–128），分别分页名称、直接边，基准条目各预览最多 32 条关联。都不用外层 `part`。

`eval`、增量编辑和检查结果的 `datum_warnings` 不改变 `valid` 或数值。`W_DATUM_SPACE_MISMATCH` 和 `W_DATUM_OWNER_MISMATCH` 标出错配位置，`W_DATUM_MIXED_USAGE` 指示未标注的共享输入被用于不同空间，`W_DATUM_SPACE_UNSPECIFIED` 汇总未标注消费，`W_DATUM_SEED_ONLY` 提醒未固定的对齐位姿不是动态约束。依据实际设计意图自行修订；不要机械地将所有基准标成世界空间。

## 从定义空间候选创建可重建接口

先按接口类型筛选，减少无关输出。例如只找 [bound_interfaces.iforge](../examples/bound_interfaces.iforge) 中沿 Z 的圆柱接口：

```powershell
fanshape inspect examples/bound_interfaces.iforge --query '{"kind":"interfaces","definition":"housing","type":"cylinder","axis":"z","mode":"compact"}' --json
```

`type=plane|cylinder`（也接受返回的 `mounting_face|cylindrical_axis`），`normal` 有向、`axis` 无向且二者互斥，方向为轴名或数字三元组。`radius/area/wires` 和质心 `x/y/z` 按 `faces` 的相同容差匹配，**质心不等于轴上点**。先过滤再分页，读 `total/count/next_offset`。`mode=compact` 保留定义空间、基准、几何摘要、宽规则匹配数和可执行表达式，不重复列出候选、面号或选择器。省略 `mode` 或用 `full` 查看完整证据。过滤或分页不能让宽规则变成唯一匹配。

完整检查示例：

```powershell
fanshape inspect examples/bound_interfaces.iforge --query '{"kind":"interfaces","definition":"housing","offset":0,"limit":32}' --json
fanshape inspect examples/bound_interfaces.iforge --query '{"kind":"datums","name":"mounting","instance":"installed"}' --json
fanshape inspect examples/bound_interfaces.iforge --query '{"kind":"dependencies","name":"mounting","direction":"both"}' --json
```

1. `interfaces` 只接受活动设计的定义名，不用外层 `part`。只知道实例名时，先查 `assembly` 的 `instances[实例名].definition`，无需扫描场景几何。按 `offset/limit` 分页（默认 32，1–128），读取 `space=part`、`owner` 和 `resolution`。这里的 `selector` 和 `refined_selector` 自带 `space/owner`，直接传给世界空间 `faces` 查询会被拒绝。也不要把 `scene` 的世界选择器复制成定义空间表达式。
2. 核对几何与设计意图，再把 `entries[].forge_script` 用作 `let` 的右侧。宽条件不唯一时，程序只在精化后验证唯一才给出脚本；仍不唯一请调整设计或规则。数值条件是当前尺寸，如孔径随参数变化，改用 `radius=bore_d/2` 等参数表达式。`datum_plane` 取平面质心和外法向，`datum_axis` 取解析轴上点；角向重要时显式提供 `u`。程序不判断安装功能、配合性质或旋向意图。
3. 重建后核对 `binding.selector/evidence/basis`、`world_frame` 与 `datum_warnings`。用 `dependencies` 区分读取几何的依赖与单纯所有权。`E_SELECTION` 时检查候选差异并修订源，不能按序号重绑；`E_DEPENDENCY` 时检查循环路径。只读查询不改变修订。绑定不是拓扑追踪，面号只在当前修订内作证据。

**绑定失败如何修复。** `error.selection.object_path` 指向定义，组叶还包含 `child` 路径。`candidate_count=0` 时先核对局部坐标、平面外法向、圆柱轴与半径（不是直径）；多匹配时按几何差异补充筛选条件，例如 `area`、`radius` 或质心坐标。错误最多展示 8 个候选。`inspect` 只能查已提交的设计，首次构建失败时应先单独构建来源，不要把旧修订的结果当成失败候选。

同一次构建内，普通定义与外部组叶的 `datum_plane` / `datum_axis` 共用 **1,048,576 次面访问**上限。按每次选择扫描的来源面数累计，命中拓扑缓存也计数；复用同一 `let` 绑定，不要反复书写相同选择。`datum_child` 读取命名接口，不扫描面。草图草稿与只读布局各有独立的同等上限，超出返回 `E_BUDGET`。

场景和接口候选的 `resolution.count` 是未精化规则在整个对象上的匹配数。完整模式的 `candidates` 最多预览 16 项，超出标记 `candidates_truncated`。事务最多列出 256 条基准告警，超出时另附 `W_DATUM_WARNINGS_TRUNCATED` 和省略数量。

## 精确子集、特征定位和功能验收

`fanshape parts subset assembly.step --sha256 HASH --members '@members.json' --out module.iforge --json` 直接读取本地 STEP/STP/BREP，不需要登记。`members.json` 示例 `[1,3]`，编号仅取全局 `reference` 的 occurrence（1 起，非 `node` 局部编号或仅实体索引）。先用 `tree/node` 缩小范围，`--cad-cache` 配合 `batch` 浏览，再指定成员深检。子集生成不信任浏览缓存，使用原始摘要和既有位姿，每个所选项都须通过；只写新文件，保留原始依赖。`members` 和 `excluded_ranges`（闭区间）只覆盖成功转换的目录，`subset_verified` 不能当作 `aggregate_verified`。经用户允许部分覆盖后才可交付；父项目使用回执 `forge_script`，打包用 `--bundle`。见[可执行混合装配示例](../skills/fanshape/references/core/parts.md#local-rigid-subset)。

告警按 `validation.<实例>.warning_sources` 定位定义、操作、源行、从 1 开始的后序特征号（含工具）和内核文本，旧 `warnings` 仍可用。布尔失败附可得的操作数包围盒，不把相切等猜测当作证据。`path.endpoints.start/end` 提供截面方向，实体查询的 `whole_solid_projection` 是整个实体在端点标架、法线、以端点为原点的世界轴上的投影，不是端面测量。倾斜截面越过中心线的世界轴边界并不意味着扫掠错误。

先约定原件和可替代范围、内外操作面、支承定位和紧固顺序、行程、啮合、退路、维护工具、公差和制造状态。缺少真实配合件或关键尺寸标为未验证，不以自绘件冒充指定原件。见[完整啮合与拆卸研究](../skills/fanshape/references/core/quality.md#functional-acceptance-studies)；静态终点与过程分测，离散采样不能证明连续无干涉。

### 增强材料差的保守证据

`material:true` 的原始公共体遇到定向告警时，可从两个独立副本扣除退化边邻域（最多 32 处，边长 0.04 mm 的不相交立方体），再严格求交。`conservative_subset` 用原件体积减去子集公共体积，扣除部分也计入差额；只有原来的双向体积界限都满足才确认，不能据此判原件不匹配。保留 `primary_error` 和子集证据；`subset_attempts`、`subset_confirmed` 按候选边计。未决仍未决，不修改文件、精度或几何。

### 受限 Windows 终端中的启动诊断

对使用只写工作区策略的终端，先按安装包 `manifest.json` 取得受信任的 `$cli`，直接执行 `& $cli --version` 与 `& $cli doctor --no-update-check --json`，核对版本、`ok` 和 `isolated`。如终端在捕获输出时报 `pipe\LOCAL\dotnet_...` 拒绝访问，不要用变量接收原生命令输出、管道或重定向；直接使用 `--receipt 新文件.json --issues-only --json` 留证，文件输入走 `@`、输出走 `--out` 和 `--save`。这与 CLI 自身返回 `E_KERNEL` 不同。Windows 几何进程通信使用预连接匿名管道，不更改 ACL，不关闭隔离或内存限制。直接探测仍失败时停止并保留错误。
