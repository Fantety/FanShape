# Agent 操作参考

## 从任务找到功能

**无需载入模型。** CLI 运行 `fanshape spec`，MCP 用 `inspect` 单独传 `{"topic":"core"}`。两者共用主题名称和操作签名，按入口分别提供命令与协议调用说明。确定任务后，运行 `fanshape spec --topic 名称` 或把 MCP 的 `topic` 换成下表中的英文名称。内置说明末尾的操作签名来自当前版本的注册表；`?` 表示可省略或属于互斥选项，`|` 表示对已有实体继续加工。签名前的 `requires exactly one of` 表示必须且只能给出其中一个参数。例如 `cyl(2,8)` 已传入半径，不要再加 `d`；用直径则写 `cyl(d=4,h=8)`。

| 想做什么 | 先查哪个主题 | 如何复核 |
|---|---|---|
| 创建基本实体、组合或切除材料 | `core` | 用摘要比对尺寸和体积，用 `section` 检查截面 |
| 锁定外部零件、升级依赖、复用刚性组、打包和缓存 | `assets` | [持久化外部模型](#持久化外部模型)：核对摘要、接口、BOM 和精确交付范围 |
| 确定主导约束、处理估算、选择验证与改参复查方式 | `design` | 依照[设计方法与完整案例](Design.md)比对关键要求、实测结果和未验证项 |
| 从照片、尺寸图或产品截图还原已有物件 | `reconstruction` | [确定还原度、双视角纠错、连接与改参复验](Design.md#从照片或尺寸图还原实物)；不是导入图片的查询 |
| 保留尺寸关系、迭代改参和恢复版本 | `parameters` | 检查 `changed`、`rebuilt` 和修订号，详见[增量求解](#关联改参与增量求解)与[可选计时](#性能统计与增量复用) |
| 拉伸、旋转、带孔放样、导轨扭转或变截面扫掠 | `profiles` | 检查端面和中间截面，见[扫掠选型](#扫掠选型和复核) |
| 约束草图、椭圆、引用投影、刚性组和多区域 | `sketches` | 草稿查 `ready` 和自由度；活动设计指定 `instance` 读取[求解后的草图点](#求解后的草图点) |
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
| 交付可编辑源、精确实体、网格和预览 | `export` | 查看 `exports`、`failures`、`stale`，[独立回读文件](#导出与交付验证) |

`topic` 查说明，`query.kind` 查数据。例如 `{"topic":"features"}` 解释怎样加工孔槽，`{"part":"plate","query":{"kind":"features","type":"hole"}}` 则识别已有孔。查询字段示意中的 `?`、`|` 不是 JSON 语法。CLI 只把 `query` 内的对象传给 `--query`，其余选项如 `--part`、`--member` 单独传入。

## 连续会话

在便携包根目录运行 `./fanshape mcp`（Windows PowerShell 使用 `.\fanshape.exe mcp`）。配置客户端时，将 `command` 设为该程序的绝对路径，`args` 设为 `["mcp"]`。

服务通过标准输入输出交换每行一条的 JSON-RPC 2.0 消息。客户端先 `initialize`，再发送 `notifications/initialized`。支持协商 `2025-11-25` 和若干早期协议版本。下面每行是一次 `tools/call` 的 `params`，按顺序发送给同一个进程。输出目录需要预先存在。

```jsonl
{"name":"eval","arguments":{"code":"param d=8\npart p=box(80,50,10) | hole(d=d)","out":["v1.iforge","v1.step","v1.png"]}}
{"name":"tx","arguments":{"action":"checkpoint","tag":"v1"}}
{"name":"eval","arguments":{"set":{"d":10}}}
{"name":"inspect","arguments":{"part":"p","query":{"kind":"section","axis":"z","offset":0}}}
{"name":"inspect","arguments":{"lint":true}}
{"name":"export","arguments":{"paths":["v2.iforge","v2.step","v2.png"],"part":"p","view":"iso","size":768}}
{"name":"tx","arguments":{"action":"rollback","tag":"v1"}}
```

`eval` 的 `code` 和 `file` 互斥，每次表示完整设计。`set` 可以与二者之一合用，也能单独修改当前设计。`part` 只限定几何导出和预览，`.iforge` 始终保存全部源文件。当前加载的源文件路径不接受覆盖。`export` 每个目标单独用同目录临时文件替换。版本变化后，原有导出会在 `stale` 里提示，直至对应路径重新生成或会话重置。

`eval` 和 `export` 可带 `base_revision`，`patch` 仍然必填。它是**当前修订的前置条件**，不是从历史中选一个版本。首次提交可指定 0；过期返回 `E_REVISION`，不提交、不写文件。不要给两个不同请求复用同一旧修订，也不要在失败后盲目递增。若编辑已提交但写文件失败，用返回的 `revision` 单独重试，例如 `{"name":"export","arguments":{"base_revision":2,"paths":["recovered.step"],"no_overwrite":true}}`。没有前置条件的同值 `set` 仍是新编辑。

`inspect` 传 `{}` 可获得当前完整摘要，包含参数、尺寸、包围盒、体积、面积、质心和拓扑数量。`lint=true` 重新验证几何并对照缓存，不能与 `query` 同用。除下述草图查询外，`query` 还支持以下形式。

```jsonl
{"part":"p","query":{"kind":"edges"}}
{"part":"p","query":{"kind":"faces","type":"plane","normal":[0,0,1],"unique":true}}
{"query":{"kind":"interference","a":"base","b":"cover"}}
{"query":{"kind":"distance","a":"base","b":"cover"}}
{"part":"p","query":{"kind":"section","axis":"x","offset":3}}
```

`query` 按 `kind` 严格校验字段，适用于活动设计、外部 CAD 和草图。未使用的字段请省略，勿传 `null`。例如 `section` 只接受 `kind`、`axis` 和 `offset`，省略时默认沿 Z 轴、偏移 0 mm；误写为 `offest` 会返回 `E_TYPE`，不会改用默认截面。校验失败不改变当前修订。`tx` 仅在 `checkpoint` 和 `rollback` 时传入 `tag`。

截面返回边数和总长度。最小距离使用两个命名零件。对选边问题请指定单一零件查看 `tags` 和当前边候选。`tx` 支持 `checkpoint`、`rollback`、`undo` 和 `reset`。成功回滚和撤销各自增加修订号，重置清除设计、检查点、撤销历史和导出跟踪。退出进程会丢失会话，请及时导出设计源。

## 增量编辑与局部纠错

新建或整体替换用 `eval.code/file`；改已有数值用 `set`；追加加工或新增本地声明用 `patch`；保留试验起点用 `tx checkpoint`。以下从**新连接**开始，演示关联修改、过期请求、几何失败与纠正。示例的第 4、6 次调用故意失败。实际使用请读回 `revision`，不要推算它。所有示例文件路径相对于包根目录。

<!-- incremental-checks -->
```jsonl
{"name":"eval","arguments":{"file":"examples/incremental-base.iforge"}}
{"name":"tx","arguments":{"action":"checkpoint","tag":"raw"}}
{"name":"eval","arguments":{"base_revision":1,"patch":"param bore=8\nextend plate | hole(d=bore,tag=mount)"}}
{"name":"eval","arguments":{"base_revision":1,"patch":"extend plate | chamfer(top_outer,1)"}}
{"name":"inspect","arguments":{"query":{"kind":"source","name":"plate"}}}
{"name":"eval","arguments":{"base_revision":2,"patch":"part unwanted=cyl(2,3)\nextend plate | hole(d=999)"}}
{"name":"eval","arguments":{"base_revision":2,"patch":"extend plate | chamfer(top_outer,1)\nlet lid_t=depth/10\npart lid=box(width,depth,lid_t) | move(0,0,20)"}}
{"name":"eval","arguments":{"set":{"width":100}}}
{"name":"export","arguments":{"paths":["edited.iforge","edited.step","edited.brep"]}}
{"name":"tx","arguments":{"action":"undo"}}
{"name":"tx","arguments":{"action":"rollback","tag":"raw"}}
{"name":"inspect","arguments":{"query":{"kind":"source","name":"plate"}}}
{"name":"eval","arguments":{"file":"examples/fixture.iforge"}}
{"name":"eval","arguments":{"base_revision":7,"patch":"extend dowel | hole(d=2)"}}
{"name":"eval","arguments":{"set":{"lift":3}}}
```

- `patch` 和整数 `base_revision` 同传。须已有精确设计，不与 `code/file/set/base_dir/asset_updates/cache/bundle` 或 `mode=layout` 混用；可带 `out`、几何输出选项和 `profile`。继承基线目录和锁定依赖。允许的语法见[补丁入口](ForgeScript.md#独立补丁入口)。一批仅一个修订和撤销位置，恢复用完整源快照。
- `edited/added` 描述源码；`rebuilt` 是重新构建的定义，不等于形状一定不同；`parts/validation` 仅详列受影响的可见实体，`unchanged` 是其余数量。共享 `dowel` 更新 `pin_a/pin_b`，未放置定义列在 `unplaced`。装配项的 `change` 区分 `definition_rebuilt` 与 `pose_only`，`pose` 是世界标架。最后一次 `set` 只移动 `pin_b`，旧式回执仍看 `assembly.changed_instances`。有效不等于已验干涉。截断看 `truncated`、`more`；详查用 `inspect {}`、`part`、`assembly`、`dependencies` 或 `assets`。
- `inspect` 的 `query={"kind":"source","name":"plate"}` 仅读取活动快照内一个本地 `param/let/part`，不可指定文件、实例、外部件或其他筛选。`line` 从 1 起，`span` 为整份源中从 0 起的半开字节区间；`source` 每页最多 8192 UTF-8 字节，按声明内的 `offset=next_offset` 继续。若修订变化，丢弃旧页重新读取。
- `E_REVISION` 或响应丢失时先查声明和当前修订，不自动合并或重复执行。提交前失败 `state_changed=false`，按 `error`、`edit.target`、`patch_line` 和合成源的 `source_line` 修正；无唯一位置时参考 `edit.candidates`。若 `state_changed=true` 且有 `failures`，设计已经提交，只对失败路径重试 `export`。交付先保存完整 `.iforge`，再回读精确几何。

CLI 每次从文件建立独立基线，不能用 stdin 或 `--code` 配合 `--patch`，不覆盖输入：

```powershell
fanshape eval examples/incremental-base.iforge --patch 'extend plate | hole(d=8)' --save next.iforge --out next.step --json
fanshape inspect next.iforge --query '{"kind":"source","name":"plate"}' --json
fanshape eval next.iforge --set width=110 --save wide.iforge --json
```

## Agent 空间场景与候选解析

活动设计可调用 `{"query":{"kind":"scene"}}`，或加 `part` 聚焦一个可见零件/实例；外部 STEP/BREP 不支持该查询。返回 `fanshape.scene.v1`：

- `objects` 以源中的零件/实例名称索引；`definition` 指向定义，`parent=world`。当前不表示嵌套子装配。
- `frame_mapping=object_to_world`：点变换为 `origin+x*u+y*v+z*normal`，方向变换不加原点。所有 `anchors`、几何候选和 `summary.bbox` 均在世界坐标；包围盒不是惯性主轴。
- `semantic_anchors` 中 `mounting_face` 只表示平面候选，含任意倾斜平面；不因朝向 +Z 就推断安装意图。`cylindrical_axis` 使用解析轴上点，不使用可能偏离轴线的曲面质心。孔、凸台、轴颈和局部圆柱壁暂不据此强行分类；`confidence=candidate`、`intent_verified=false`。平面法向有向，圆柱轴无向；候选 `datum` 的横向 `u/v` 为算法生成，不代表加工或装配方向。
- `selector` 是可直接作为 `inspect.query` 使用的完整 `faces` 查询（方向为数值向量）。`resolution` 用同一面匹配器计算候选数、`unique/ambiguous` 状态，列出面积、质心、半径及环数等区别证据，不静默选第一个。
- 只有实际能区分当前候选时才返回 `refined_selector`，其 `unique=true`；改参后仍须重新解析。多个同规格孔的粗选择器通常歧义，不能以半径相同就断言同一接口。
- `source_datums.entries` 返回可复用的源 `let` 名及解析基准；检查逐项 `space` 与 `owner`，默认 `consumer_defined` 不是世界坐标，详见文末命名基准说明。
- `relationships` 展开源命名配合，包含 `id`、`kind`、`endpoints`、源行、残差、秩增量及运动副证据。聚焦时只返回直接相关配合，其另一端可能不在 `objects`；需要时查询完整场景。配合满足不代表接触或无干涉。

最小工作流：

```jsonl
{"query":{"kind":"scene"},"part":"plate"}
{"part":"plate","query":{"kind":"faces","type":"plane","normal":[0,0,1],"unique":false}}
```

第二步实际应复制第一步返回的 `selector` 或 `refined_selector`，不要把示意方向当成固定安装方向。需要约束唯一性时使用已验证的精化选择器；失败则重新查询场景并依据区别证据处理，不要退化为保存面号。

`scene` 的世界候选是只读几何证据，**不是**永久特征名称。要生成源规则，改查 `interfaces` 的定义空间候选。相对放置可使用显式命名基准 `datum_relative/datum_align`（`profiles` 主题），但不自动绑定这些候选。`face_id` 仅作当前修订证据。场景查询上限为选中对象合计 1024 个面，超过返回 `E_BUDGET`，请用 `part` 聚焦或改用分页几何查询；内核失败正常上报，不伪装为“没有候选”。

## 静态装配检查

先用 `inspect` 的 `topic=assembly` 查[装配语法](ForgeScript.md#实例与静态配合)。以下请求演示在同一会话中载入[夹具](../examples/fixture.iforge)，抬起单根定位销，检查位姿与间隙：

```jsonl
{"name":"eval","arguments":{"file":"examples/fixture.iforge"}}
{"name":"eval","arguments":{"set":{"lift":3}}}
{"name":"inspect","arguments":{"part":"pin_b","query":{"kind":"assembly"}}}
{"name":"inspect","arguments":{"query":{"kind":"interference","a":"base","b":"pin_b"}}}
```

- 有实例时，`part` 过滤器和距离/干涉的 `a,b` 均使用实例名。摘要、几何事实、边标签、截面和导出均对应世界坐标。未指定 `part` 时导出所有实例，每个一次，定义不重复导出。只读外部文件不提供 `assembly` 配合查询。
- `eval` 的 `rebuilt` 和 `reused_features` 按**定义**计，`parts` 和 `validation` 按**实例**计。`assembly` 列出 `definitions`、实例数 `instances`、几何或位姿变化的 `changed_instances` 和自由度摘要。仅 `set` 的差量响应只列出变化实例的尺寸、体积、质心及校验。这里 `rebuilt=[]`，`changed_instances=["pin_b"]`。销肩抬高 3 mm 后，销杆仍在孔内，最小间隙为 0.2 mm。
- `query={"kind":"assembly"}` 返回 `instances`（定义名、显式固定标志 `grounded`、世界位姿 `pose`、8 位 sRGB 三元组 `color_rgb`）、`components`、`mates`。局部点 `(x,y,z)` 在世界坐标为 `origin + x*u + y*v + z*normal`；变换方向时不加 `origin`。指定 `part` 时只列该实例及直接相关配合，自由度按其**整个连通分量**计。文本最多预览 8 个实例，计算用 `structuredContent`。
- PNG 和 STEP 对可见实例自动分色。MCP 的实例行附 `#RRGGBB`，与 `color_rgb` 对应；PNG 表面另有明暗着色。单独导出同名实例沿用全景颜色。不要用颜色代替名称或推断零件定义。
- `dof` 是当前线性化的剩余自由度，包含 `drift_dof`（每个无固定件的分量 6）。两销各留一个轴向自转，夹具 `dof=2,drift_dof=0`。先消除不需要的整体漂移，再检查相对运动。`mates` 提供源行、方程数、独立秩增量 `rank_gain` 和最大绝对残差 `residual_mm`、`residual_rad`。先计入固定件，再按声明顺序计算。`redundant` 表示局部秩增量为零；部分重合时增量小于方程数但非零。奇异位姿下的秩不证明全局冗余或唯一性。
- `E_ASSEMBLY_CONFLICT` 表示检测到刚体不变量矛盾或固定件之间的冲突。`E_ASSEMBLY_CONVERGENCE` 仅表示未在迭代预算内满足残差；调整初值、方向、`flip` 或分步加约束。两者均不提交，检查 `error.assembly.object_path`、`error.assembly.mates`（至多 8 条相关配合，非最小冲突集）和行号。上次有效设计可直接继续改参。

## 一次性工程验收

用 `acceptance` 在同一已求解的世界姿态下批量复查。以下两项是**抬起后**的要求：`pin_a` 仍与基座接触，`pin_b` 与基座的最小净距至少 0.1 mm。对 `examples/fixture.iforge` 原姿态执行时第二项违反，改参后应两项通过。

```powershell
fanshape eval examples/fixture.iforge --set lift=6 --save lifted.iforge --no-overwrite --json
fanshape inspect lifted.iforge --query '{"kind":"acceptance","checks":[{"id":"seat","type":"contact","a":"base","b":"pin_a"},{"id":"lifted_gap","type":"clearance","a":"base","b":"pin_b","minimum":0.1}]}' --json
```

独立协议会话用 `eval` 载入夹具后，分别在改参前后发送相同的 `inspect`。实际改参使用当前返回的修订号。

```jsonl
{"name":"inspect","arguments":{"query":{"kind":"acceptance","checks":[{"id":"seat","type":"contact","a":"base","b":"pin_a"},{"id":"lifted_gap","type":"clearance","a":"base","b":"pin_b","minimum":0.1}]}}}
```

- `checks` 包含 1–128 个不同 `id`（非空、最多 128 字节、无控制字符），最多 64 对不同的无序对象对。`a,b` 为不同的可见单实体名或装配叶路径，不传 `part`、`selection`、`lint` 或外部 `file`。反向对象对复用一次测量，`evidence.closest` 仍按各项 `a,b` 顺序排列。
- `clearance` 必须指定 `minimum`（0–10⁹ mm）。分离距离在阈值的 `length_tolerance` 带内为未决；0 允许接触或分离，不允许穿透。`contact` 不传 `minimum`，只接受明确接触，不能证明接触位于指定安装面。`measured` 是距离而非穿透深度；分离但间隙不足时给 `shortfall`。
- 按 `results[].id` 读取 `status` 和 `evidence`。有任何违反则总状态 `violation`，否则有未决为 `unresolved`，只有全部明确满足才是 `pass`。`passed`、`violations`、`unresolved` 各自计数，`unchecked` 是未决中缺对象或测量不完整的子集。请求非法返回工具错误；要求不满足不是调用错误。
- 结果只对应本次输入和 `revision`，不改设计、历史或输出，也不写入源。改参、移位、回滚后应重新执行。不能替代运动采样、指定面定位或已导出文件的检查。

### 批量参数试算

用 `trial` 对同一份已能构建的设计试算多组参数。每组从原始参数与锁定依赖独立重建精确实体，再复用同一份 `checks`。不保存候选、不替换当前设计，不改变历史、检查点或输出记录。下例故意在两种姿态之间插入一个无效直径，验证后续方案不继承它。

文件工作流在夹具所在目录执行：

```powershell
fanshape inspect fixture.iforge --query '{"kind":"trial","candidates":[{"id":"rest","set":{"lift":0}},{"id":"bad","set":{"diameter":0}},{"id":"lifted","set":{"lift":6}}],"checks":[{"id":"seat","type":"contact","a":"base","b":"pin_a"},{"id":"lifted_gap","type":"clearance","a":"base","b":"pin_b","minimum":0.1}]}' --json
```

协议工作流先用 `eval` 载入原始夹具，再发送：

```jsonl
{"name":"inspect","arguments":{"query":{"kind":"trial","candidates":[{"id":"rest","set":{"lift":0}},{"id":"bad","set":{"diameter":0}},{"id":"lifted","set":{"lift":6}}],"checks":[{"id":"seat","type":"contact","a":"base","b":"pin_a"},{"id":"lifted_gap","type":"clearance","a":"base","b":"pin_b","minimum":0.1}]}}}
```

- `candidates` 为 1–16 项，`id` 规则与要求名相同，`set` 是非空的数值参数表。只接受这两个字段。共享的 `checks` 遵守上述单次限制，另有整批上限：候选数 × 要求数 ≤ 512，候选数 × 不同无序对象对数 ≤ 256。按完整计划预检，不因预期某些构建失败而放宽。
- `counts` 统计候选，不是要求。`candidates` 按请求顺序返回 `id`、`set`、`status`。本例为 `rest` 违反、`bad` 构建失败、`lifted` 通过。`build_failed` 给出 `error`，所有要求均未检查，无 `results`；未知参数或普通建模失败不影响其余候选。工作进程故障或回执不一致会中止整次调用，不推断候选结果。
- 成功构建的 `valid:true` 不等于验收通过。读取每项的 `results`、`unchecked`、可能的 `warnings` 和 `datum_warnings`；仅 `status:pass` 表示全部命名要求通过。`geometry.solids` 是可见实体数；`changed_summaries` 是相对基线摘要不同的数量，`samples` 最多列出其中 8 项的尺寸、体积与质心。摘要相同不证明形状或接口相同。
- 选定后再显式改参，随后重新验收。文件方式核对原文件未变后用上文 `--set`、`--save` 另存；协议方式将该项的 `set` 和试算返回的 `base_revision` 一起交给 `eval`。收到 `E_REVISION` 时先检查新设计并重新试算，不要直接换成新修订号重试。

## 只读运动采样

先查 `topic=motion` 取得[运动副语法](ForgeScript.md#运动副与限位)。`assembly` 的 `mates.名称.joint.coordinates` 提供 `value`、`unit`、`target`、`limit`；选择**运动副名称**和坐标名作为驱动，使用**实例名称**指定要检查的零件对。示例：

```jsonl
{"name":"eval","arguments":{"file":"examples/indexing-lever.iforge"}}
{"name":"inspect","arguments":{"query":{"kind":"motion","steps":9,"duration":2,"drives":[{"joint":"hinge","coordinate":"angle","from":0,"to":120}],"instances":["arm"],"pairs":[["arm","stop"]]}}}
{"name":"eval","arguments":{"file":"examples/linear-stage.iforge"}}
{"name":"inspect","arguments":{"query":{"kind":"motion","steps":4,"duration":3,"drives":[{"joint":"slide","coordinate":"travel","from":20,"rate":5}],"pairs":[["slider","stop"]]}}}
```

摆臂在 2 秒内从 0° 转至 120°，首个检出穿透的采样点是第 5 帧（从 0 计，1.25 s，75°）。直线滑台以 5 mm/s 前进，30 mm 时接触，35 mm 时穿透。可缩小范围复查，也可用 CLI 单次运行：

```powershell
fanshape inspect examples/linear-stage.iforge --query '{"kind":"motion","steps":6,"duration":1,"drives":[{"joint":"slide","coordinate":"travel","from":29,"to":31}],"pairs":[["slider","stop"]]}' --json
```

- `steps` 是含首尾的等时间距采样数（2–128），`duration` 是正秒数。`drives` 为 1–16 个不重复的 `(joint,coordinate)`，每个从 `from` 到 `to` 线性插值，或用 `rate`（mm/s 或 °/s）代替 `to`，允许反向。所有驱动共用时间轴，只临时替代对应坐标目标，不取消限位、固定或其他配合。未驱动的坐标继续按设计求解。
- `instances` 可选，默认返回全部实例的世界位姿，显式给出时须非空且不重复。仅过滤位姿，不影响求解与干涉对。`pairs` 可选，须为不同实例组成的不重复无序对。每次至多返回 1024 个位姿、检查 128 次实例对，即 `steps × 数量` 的上限。勿和 `part`、`file`、`lint`、`topic` 合用。只在活动装配可用；不改变参数、检查点、撤销历史、导出状态或修订。
- `frames` 每帧给出 `index,time,values`（值按 `drives` 顺序），成功时返回 `poses`、全装配 `dof` 及 `interference`。只解算驱动涉及的连通分量，沿用本次查询上一成功帧的初值，首帧从当前设计开始。`color_rgb` 按实例列一次。欠约束位姿只是可行样本，不能据此认定轨迹唯一。
- `counts` 按帧汇总 `state`。未指定检查对是 `unchecked`，不是无干涉；多对时按 `penetrating`、`uncertain`、`contact`、`separated` 的优先级汇总，逐对结果保留距离、公共体积或错误。`failed` 表示越限、冲突或求解失败，此帧只提供错误，不发布虚构位姿或间隙。`failed_ranges` 为连续失败的闭区间索引。`first_issue` 指首个穿透、不确定或失败帧，接触单独计数。即使为 `null` 也**不能证明连续运动无碰撞**。若要保存某帧，请用对应设计参数重新 `eval`、核对位姿后再导出。

## 面查询和静态干涉

`faces` 返回 `count` 和 `faces`。每个面包含当前选择范围内的 `id`、曲面类型 `kind`、面积 `area`、面质心 `centroid`、方向 `axis`、半径 `radius` 和边界环数 `wires`。编号只在本次模型和选择范围内有效；改参后按几何属性重新查询。过滤字段可组合使用：

- `type` 可选 `plane`、`cylinder`、`cone`、`sphere`、`torus`、`other`。`radius` 匹配圆柱或球的半径、圆环面的大半径；不适用时输出为 0。
- `normal` 仅匹配平面外法线，区分正负；`axis` 无向匹配平面法线或圆柱、圆锥、圆环面的轴线方向。两者互斥，传 `x`、`y`、`z` 或三维非零向量。没有相应方向时结果的 `axis` 为零向量。
- `x/y/z` 过滤面质心，不是圆心或轴线位置。长度使用 10⁻⁶ mm 绝对容差下限。`area` 按 10⁻⁶ 相对容差及 10⁻¹⁰ mm² 绝对容差比较，`wires` 精确匹配环数。`unique=true` 要求恰好一个匹配，零个或多个均报 `E_SELECTION`。

`interference` 使用当前两个不同命名零件的固定位姿，不传 `part`。返回最小距离 `distance`、公共实体体积 `common_volume`、积分误差估计 `volume_error` 和 `state`。包围盒能证明分离时跳过布尔求交，否则检查精确公共体，包括完全包含。`separated` 表示间隙超过容差，`contact` 表示内核报告零距离且未检出公共实体，`penetrating` 表示检出可测公共体积，`uncertain` 表示微小非零间距或数值判定不明确。接触结论受内核容差限制，不能排除低于分辨率的微小交叠。这不是配合求解或连续碰撞检测。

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

**从供应商文件开始。** 用 `inspect {"file":"item.step","query":{"kind":"reference","member":1}}`。只有 `verified` 返回可复制的 `members[].forge_script`。改成合适的定义名和相对路径，保留成员号和摘要；`unchecked` 必须深检，`reference_only` 和 `unavailable` 不可装配。文件可含未选中的坏成员，留意 `aggregate_verified`。对于 `.iforge`，锁定的是整个源文件字节，包含换行；选择 `part="名称"` 或 `assembly=true`。每个子项目独立求解。

**定义空间与世界空间。** `eval` 接受 `file` 或 `code`；后者可带 `base_dir`（CLI `--base-dir` 也适用于标准输入）。在 `inspect.query` 传 `{"kind":"interfaces","definition":"unit","child":"post"}` 找基准，或 `{"kind":"definition","name":"unit","child":"post","detail":{"kind":"features"}}` 查局部几何。单体省略 `child`，不必先摆放。`detail` 也支持 faces、edges、adjacency、structure、relations、thickness、section。`datum_child`、`datum_plane/axis` 与局部 `fa/fb` 让配合跟随接口；`project_edge` 可驱动本地草图。世界检查改用真实叶路径，如 `part="left_unit/post"`。分别检查 `assembly`、`interference`、`motion`，约束收敛不代表净距合格，离散采样不证明连续无碰撞。

**检查和升级。** 下面每行是一次 MCP 调用，假定活动源码有名为 `pin` 的 CAD 定义。路径相对声明目录；最后一行的摘要必须从实际报告取得，不能照抄占位符。

```jsonl
{"name":"inspect","arguments":{"query":{"kind":"assets"}}}
{"name":"eval","arguments":{"asset_updates":{"pin":{"path":"new/old.step"}}}}
{"name":"inspect","arguments":{"query":{"kind":"asset_diff","name":"pin","path":"new/rev2.step","member":3}}}
{"name":"eval","arguments":{"asset_updates":{"pin":{"path":"new/rev2.step","sha256":"<64 hex>","member":3}},"out":["updated.iforge"]}}
```

- `assets` 可单独传顶层 `file="broken.iforge"`，不需要活动模型或成功求解。按声明路径列出能解析的直接和间接依赖。`status` 是几何验证状态，`file_status=pinned/changed/unavailable` 是磁盘现状，二者独立；检查 `actual_sha256`、`locked_bytes` 和 `users`，`users_known=false` 表示依赖图未能编译。缺失或被替换的子项目没有可用锁定快照时不会擅自沿新版递归。
- `asset_diff` 试构建顶层候选，不修改修订。核对 `candidate_sha256`、`candidate_bytes`、`before/after`、`changes`、`buildable` 或 `diagnostic`；`old_available=false` 时没有可靠的旧几何差异。特征摘要不是完整的拓扑等价证明。成员换序时先查新版 `reference`，核对路径、名称、质心、体积、接口匹配和配合；不要自动接受同一序号。跨项目可传 `part` 试选其他定义。
- `asset_updates` 只改指定声明的字面量。仅移位时不换摘要；刷新 CAD 单件必须显式给新摘要和成员号，同路径的声明需一并更新。修改嵌套项目应从内到外另存并逐层更新摘要。CLI 对应 `eval source.iforge --asset-updates '{"pin":{"path":"new/old.step"}}' --save moved.iforge`。重建失败保留旧修订。历史、检查点和 Worker 恢复使用会话快照，不依赖仍存在的原件；重开文件重新查验磁盘。

**交付和数量。** `assembly` 默认展开刚性组的 `groups`、`leaves` 和 `relationships`，`expanded=false` 只看父级刚体和求解。`bom` 按定义身份统计叶片，`hierarchical=true` 按父路径分组。查看 `quantity`、`paths`、`source`、`volume` 和 `total_volume`；同位实例也逐件计数。`part` 选单件或整组，`selection` 数组可混选组和叶，二者互斥，重叠路径只导出一次。活动摘要、`scene`、`bom` 也支持多选。CLI 可重复 `--selection`，包括 `inspect ... --against ...`。独立回读用 `query={"kind":"export","compare":{"selection":["left_unit","right_unit/post"]}}`。PNG 的 `preview.explode`（毫米）、`offsets`、`hide`、`ghost` 不改变正式位姿。`.iforge` 始终另存全部源码并重算相对路径，不复制依赖，不能覆盖当前输入或依赖。离线交付用 `export {"bundle":"delivered"}`，从快照递归生成 `main.iforge`、`assets/`、`projects/` 和 `manifest.json`，子项目路径改写后自底向上重算摘要。目录必须不存在，临时目录重建成功后才交付。加载预算：每份源码 1 MiB、CAD 128 MiB、16 层、512 条引用、累计快照 512 MiB、混合场景最多 256 叶。

**性能复核。** `eval` 指定 `profile=true` 时，`profile.asset_io` 是本次读取原始依赖的文件数、字节、读取与摘要时间；`profile.assets` 记录本次转换目录数、验证成员数、共享定义数及耗时。区分新增工作与 `pinned_files` 仍保有的快照数。

**轻量重开。** 正式 `eval` 指定 `cache` 为新目录，一次精确预处理保存版本化索引、各定义叶的独立 BREP、包围盒、接口、特征及两档网格。再用同一源码、缓存和 `mode="layout"` 求布局，可调整只影响位姿的参数，按需加载 PNG 所选叶的预览网格。`profile.source_bytes_hashed` 是校验读取量，`cad_transfers=0` 表示不执行原始 CAD 转换。文件缺失可离线查看，见 `unavailable_sources`；摘要冲突、定义变化、索引或所需网格损坏时重新精确构建新缓存。结果永远 `verified=false`，不提交，不替换既有正式修订。后续 `inspect/export` 仍针对旧正式修订；要投影、测距、干涉或交换导出，必须去掉 `mode=layout`，用同一参数重新精确构建并通过验证。缓存和近似包络都不是设计源。

## 外部 CAD 只读检查

```powershell
fanshape inspect supplier.step --json
fanshape inspect supplier.step --member 1 --sha256 $digest --query '{"kind":"faces","type":"cylinder"}' --json
```

```jsonl
{"name":"inspect","arguments":{"file":"supplier.step"}}
{"name":"inspect","arguments":{"file":"supplier.step","member":1,"query":{"kind":"faces","type":"plane","normal":"z"}}}
```

- `inspect` 顶层 `file` 接受 `.step`、`.stp`、`.brep`，仅处理独立文件。**默认严格模式**限制为 64 MiB、1 至 256 个实体，先检查整体拓扑，不会在失败时自动降级。该参数与草图的 `query.file` 不同。`eval file` 仍只接受 `.iforge`。无需活动设计，不提交、不改变检查点或撤销栈。
- Worker 将输入拷贝到临时目录，读取与计算 SHA-256 相同的字节。`asset` 包含 `format`、`bytes`、`sha256`、`solids` 和结果单位 `units`（毫米；BREP 坐标按毫米解释）。`members` 列出实体编号、`summary` 及单实体深度 `validation`。不保留 STEP 装配树，不自动修复几何，不推断原始特征历史。
- 可用 `member` 按当前文件的实体顺序从 1 开始指定一个实体。附带 `faces`、`edges`、`section`、`features`、`adjacency`、`structure`、`relations` 或 `thickness` 查询时，多实体必须指定 `member`；不与 `part`、`topic` 或 `lint` 合用。
- 离线复查时保留原文件，传入第一次返回的 `asset.sha256`（CLI 用 `--sha256`，MCP 用顶层 `sha256`）。不符时报 `E_ASSET_CHANGED`，文件缺失或无法读取时报 `E_ASSET`。检查不会永久存储原件，也不会把文件加入设计依赖。不要将导出目标设为需保留的原件路径。

### 分页参考读取

当文件较大、含独立壳体，或需要保留重复出现的同一实体时，显式用 `query.kind=reference`。先看目录，再验证关心的少数成员。以下以[安装板](../examples/plate.iforge)为例，可先用 `fanshape eval examples/plate.iforge --out plate.step --out plate.brep` 生成两个独立文件。

```powershell
fanshape inspect plate.step --query '{"kind":"reference","limit":8,"verify":false}' --json
fanshape inspect plate.brep --query '{"kind":"reference"}' --json
```

- `total` 统计已转换的成员，不是有效实体数。`asset.roots`、`asset.transferred` 是根对象数与成功转换数；即使相等也不证明原文件所有数据均已转换。`aggregate_verified` 始终为 `false`，不会自动修复、解析外部链接或创建活动零件。
- `offset` 从 0 开始，`limit` 默认 8。逐页带上同一文件的 `asset.sha256` 和返回的 `next_offset`，直至后者为 `null`。默认逐个深检，每页最多 16 个；`verify:false` 只读目录和包围盒，每页最多 64 个。每文件最多 128 MiB、4096 个成员、16384 个层级节点，深度最多 32；单成员分析前最多遍历 50000 个子形状节点、32 层。读取仍受工作进程内存和时间限制；无法解析的整个文件不能保证局部恢复。
- `members[].member` 是从 1 开始的**参考出现序号**，保留同位重复项，不等于严格模式的实体号。`path` 为转换后层级的子项序号数组，根自身是成员时为空；`name` 为可匹配的 STEP 产品名，缺失或有歧义时为 `null`。`location` 为累计的 3×4 矩阵 `[R|t]`，`bbox` 与测量已在文件坐标内，**不要重复应用位姿**。
- `verified` 表示这个实体已深检，查看 `summary`、`validation`；`unchecked` 未深检；`reference_only` 如独立壳体、面，只提供参考；`unavailable` 表示读取、验证失败或超预算，查看该行 `error`。不能将后两者当作可用实体。单查用 `query.member`，不与分页或顶层 `member` 混用。`detail` 可嵌入上面八种单体查询之一，只有通过验证才会返回 `members[0].detail`。

### 跨模型空间检查

**例：检查两份交换件间的间隙。** 两个文件中的板厚均为 10 mm，初始中心重合。要求净距至少 1.5 mm。把下面的 `<step-sha256>`、`<brep-sha256>` 分别替换为上一步的完整摘要。先复查 STEP 圆孔，再将第二件临时沿 Z 平移 12 mm；把偏移改成 11 mm 后复查。以下是 MCP `tools/call` 的参数，纯文件对比不必 `eval`。

<!-- reference-checks -->
```jsonl
{"name":"inspect","arguments":{"file":"plate.step","sha256":"<step-sha256>","query":{"kind":"reference","member":1,"detail":{"kind":"faces","type":"cylinder","radius":3.25}}}}
{"name":"inspect","arguments":{"query":{"kind":"compare","clearance":1.5,"objects":[{"id":"lower","file":"plate.step","sha256":"<step-sha256>","member":1},{"id":"upper","file":"plate.brep","sha256":"<brep-sha256>","member":1,"to":{"origin":[0,0,12]}}]}}}
{"name":"inspect","arguments":{"query":{"kind":"compare","clearance":1.5,"objects":[{"id":"lower","file":"plate.step","sha256":"<step-sha256>","member":1},{"id":"upper","file":"plate.brep","sha256":"<brep-sha256>","member":1,"to":{"origin":[0,0,11]}}]}}}
```

预期查到 4 个半径 3.25 mm 的圆柱面；两个位姿都是 `separated`，但净距从 2 mm 变为 1 mm，`meets_clearance` 从 `true` 变成 `false`。无干涉并不保证有足够间隙。

- CLI 纯文件对比用 `fanshape inspect --query '<上述 query 对象>' --json`。要与活动模型比较，把一个对象换成 `{"id":"lower","part":"plate"}`，CLI 传入 `examples/plate.iforge` 作为位置参数，MCP 则先加载设计。装配中 `part` 必须是已求解的实例名。不要传顶层 `file`、`part`、`lint` 或 `member`。
- `objects` 需要 2–16 个不同 `id`。外部对象必须同时给出 `file`、`sha256` 和**参考** `member`，本次请求重新核验摘要和单体，不采信上次的状态。每批最多 4 个文件、共 256 MiB。同一路径共用一份临时快照；ID、文件或实体不可用则整批拒绝，不以缺项的结果代替。`pairs` 省略时检查全部无序对，或用 `[["lower","upper"]]` 显式指定 1–64 对，不得重复或自配对。
- 不传 `to` 表示使用已有世界或文件坐标。指定 `to` 时可同时传 `from`，以 `to × inverse(from)` 变换整个对象。两者均为 `{"origin":[x,y,z]}` 加可选的正交向量 `u`、`v`（同时给出或同时省略，默认 X、Y）；`from` 默认原点和标准轴。例：`"from":{"origin":[20,0,0]},"to":{"origin":[30,0,0],"u":[0,1,0],"v":[-1,0,0]}` 将原基准移到目标并绕 Z 转 90°。输入及映射后原点在 ±10⁹ mm 内。只做刚体对齐，不翻法线、不缩放、不求解装配。
- `clearance` 默认 0，范围 0–10⁹ mm。`objects[].bbox` 为变换后的轴对齐包围盒，`keepout_bbox` 在每侧扩展指定净距，只供避让规划。`pairs[].closest` 按 `a,b` 顺序提供一组世界坐标见证点，不保证唯一，也不是穿透深度。检查 `state`、`distance`、`common_volume`、`volume_error` 及 `meets_clearance`。穿透不通过，接触仅满足零净距。测量失败（`unchecked`，见 `error`）、`uncertain` 或分离距离在正阈值的长度容差内，结论为 `null`，计入 `unresolved`。`unresolved=0` 不代表全部通过。结果只针对选中的对象对和固定位姿，不证明沿途可达。

若最近点和距离复核通过，但公共体积计算失败，`compare`、`reach` 和 `path` 的对应对象对仍保留 `distance`、`closest`，并给出 `distance_only:true`、`state:"unchecked"` 和具体错误。距离计入已测最小值，但 `meets_clearance:null`，尤其不能把零距离直接解释为接触而非穿透。

## 函数造型与拟合检查

命令行用 `spec --topic profiles`，协议使用 `inspect` 的 `{"topic":"profiles"}`。先看[函数曲线与曲面](ForgeScript.md#函数曲线与曲面)的选择规则。以 `examples/function-spring.iforge` 为例，执行 `eval`，再用 `set` 把 `pitch` 改为 7。检查 `validation.coil.fits` 和 `validation.post.fits`；查询 `{"kind":"path","name":"route","samples":5,"min_radius":5}` 验证路径和弧长。函数轨迹的 `segments[].type=spline`，`frames[].curvature` 是局部曲率，`min_radius` 为已采样最小半径。`radius_evidence=sampled_spline_curvature` 时，已见违规记入 `failed_segments`，未证明合格记入 `unresolved_segments`，不能当作通过。用 `thickness=0` 等无效值演练时，CLI 不覆盖输入，协议保留原修订。交付前分别回读 STEP/BREP。

## 临时运动与路径几何

先区分问题：固定位置用 `compare`，需要运动副和限位求解用 `motion`，已知刚体怎么移动用 `reach`，检查设计曲线或扫掠件本身用 `path`。后两种都只读，不创建配合，不提交临时位姿，也不影响撤销、修订或导出。帮助：`fanshape spec --topic paths` 或 `inspect {"topic":"paths"}`。

### 从初检到改参复验

[示例](../examples/clearance-route.iforge)有三个独立实体，没有装配约束。要求转弯半径至少 12 mm，轨迹构件与固定物间距至少 1 mm，移动体沿世界 Y 前进 24 mm 时与固定物保持 0.5 mm。`bend` 同时驱动三点圆弧与末端直线，`lift` 控制固定物高度。以下是同一 MCP 会话的 `tools/call` 参数：

<!-- path-checks -->
```jsonl
{"name":"eval","arguments":{"file":"examples/clearance-route.iforge"}}
{"name":"inspect","arguments":{"query":{"kind":"path","name":"route","samples":2}}}
{"name":"inspect","arguments":{"part":"track","query":{"kind":"path","samples":3,"min_radius":12,"neighbors":["stop"],"clearance":1}}}
{"name":"inspect","arguments":{"query":{"kind":"reach","objects":[{"id":"a","part":"traveler"},{"id":"b","part":"stop"}],"moving":["a"],"trajectory":{"type":"translate","delta":[0,24,0],"steps":7},"clearance":0.5}}}
{"name":"eval","arguments":{"set":{"bend":14,"lift":8}}}
{"name":"inspect","arguments":{"part":"track","query":{"kind":"path","samples":3,"min_radius":12,"neighbors":["stop"],"clearance":1}}}
{"name":"inspect","arguments":{"query":{"kind":"reach","objects":[{"id":"a","part":"traveler"},{"id":"b","part":"stop"}],"moving":["a"],"trajectory":{"type":"translate","delta":[0,24,0],"steps":7},"clearance":0.5}}}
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

先用 `structure`，再按需要追查 `relations` 或 `thickness`。三个查询均只读一个活动零件、装配实例（世界坐标）或外部文件成员。它们不读取建模历史，也不将文件变为设计依赖。下例为独立的 MCP 调用；CLI 将 `query` 内的 JSON 对象传给 `--query`，用 `--json` 读取未舍入值。面号、特征和关系 ID 只能在同一修订与零件，或相同 `sha256` 与 `member` 内使用。

```jsonl
{"name":"inspect","arguments":{"topic":"structure"}}
{"name":"inspect","arguments":{"file":"supplier.step","query":{"kind":"structure"}}}
{"name":"inspect","arguments":{"file":"supplier.step","query":{"kind":"relations","type":"hole_system","id":"hole_system/1","detail":true}}}
{"name":"inspect","arguments":{"part":"shaft","query":{"kind":"relations","type":"coaxial","unique":true}}}
{"name":"inspect","arguments":{"part":"flange","query":{"kind":"structure","mode":"full"}}}
{"name":"inspect","arguments":{"part":"casing","query":{"kind":"thickness","samples":96}}}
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

## 机械特征和面邻接

在一个实体内查找**当前几何事实**。多零件设计需传 `part`，多实体文件需传 `member`。CLI 用位置参数、`--part` 或 `--member` 与 `--query`，下例是 MCP `tools/call` 的 `params`。第一次查询可直接带 `features`，不必先加载设计。若返回多成员歧义，再不带 `query` 读摘要。

```jsonl
{"name":"inspect","arguments":{"file":"supplier.step","query":{"kind":"features"}}}
{"name":"inspect","arguments":{"file":"supplier.step","member":1,"query":{"kind":"features","type":"cylinder","detail":true,"limit":8}}}
{"name":"inspect","arguments":{"part":"plate","query":{"kind":"features","type":"pattern","unique":true}}}
{"name":"inspect","arguments":{"part":"plate","query":{"kind":"adjacency","face":3}}}
{"name":"inspect","arguments":{"file":"insert.step","query":{"kind":"features","type":"hole","subtype":"counterbore"}}}
{"name":"inspect","arguments":{"file":"insert.step","query":{"kind":"features","type":"slot","subtype":"obround","unique":true,"detail":true}}}
```

`offset` 从 0 开始，`limit` 默认 32、范围 1–128。读 `count`（此页）、`total`（过滤后总量）、`next_offset`（末页为 `null`）。`features` 返回的 `counts` 是整个实体各类别的数量，不受筛选和分页影响。`subtype` 必须和 `type` 一起给出，匹配下表中该类结果的 `kind`；组合错误返回 `E_TYPE`。`unique` 在筛选后、分页前检查，失败返回 `E_SELECTION`、`error.selection` 中的对象路径、匹配数、至多 8 个候选和 `error.suggestion`。文本只作摘要，使用 `structuredContent` 或 `--json` 中的未舍入值。检查范围上限为 16384 面、32768 边，孔组比较最多 200 万次；超出报 `E_BUDGET`。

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

- 设计外壳时先确定控制内尺寸还是外尺寸。给定外形时用 `| shell(t,open=top)`，给定内部净空可用 `| shell(t,side=outward)`。需要两个端口时用 `open=[top,bottom]`。倾斜开口先查 `kind=faces`，然后写入有向 `faces(normal=(...),area=...)`，不要固化面编号。每个开口默认要求唯一；`unique=false` 表示全部匹配。见 `topic=features`、`topic=selectors`。
- 复核[托盘](../examples/shell-tray.iforge)时，可在源文件末尾加 `part device=box(66,40,20,z0=wall+2)`，查询 `{"kind":"interference","a":"tray","b":"device"}`；预期最小间隙 2 mm、共同体积 0。改变 `wall` 后再次核对。这不是运动过程的碰撞证明。
- 多孔放样可用 `inspect` 的草图查询读取 `regions[].holes`。如果不同截面给孔使用了不同的名称，在每个 `section` 上按相同通道次序列出 `holes=[...]`，每孔取一条边界曲线 ID。`E_SELECTION` 先查漏选、重选和混用隐式/显式匹配；孔道相交则检查对应次序、截面位置和过渡方式，不要靠交换拓扑编号修复。

```jsonl
{"name":"eval","arguments":{"file":"examples/twin-reducer.iforge","out":["adapter.step"]}}
{"name":"inspect","arguments":{"file":"adapter.step","query":{"kind":"faces","type":"plane","axis":"z","wires":3}}}
```

此例应有两个端面，各含一个外环和两个孔环。端面环数不能单独证明孔道对应；建模时还检查孔道之间及与外侧壁的间隙。变径孔不属于 `features` 的标准直孔，不要以直孔数量代替开口检查。见 `topic=profiles`。

## 扫掠选型和复核

只知道若干世界基准截面用 `loft`；中心线必须经过指定路线时用 `sweep`。先读 `topic=profiles`。变截面按归一化**弧长**放置 `station`，不要把站点位置写成世界高度。`guide` 控制局部 X，不能再给 `xdir`；`twist` 在导轨方向上叠加。完整语义见[造型手册](ForgeScript.md#导轨扭转与变截面)。

```jsonl
{"name":"eval","arguments":{"file":"examples/tapered-elbow.iforge","set":{"bend":36,"outlet":6},"out":["tube.step"]}}
{"name":"inspect","arguments":{"file":"tube.step","query":{"kind":"faces","type":"plane","wires":2}}}
```

[变径弯管](../examples/tapered-elbow.iforge)应有两个环形端面，质心为 `(0,0,0)`、`(36,0,36)`，外法向分别是 −X、+Z。净体积可按 `π² × 36/2 × 1.5 × (9+6−1.5)` mm³ 核对。形状出错时先检查弯曲半径是否覆盖内弯侧的整个截面，再查环起点、边序和孔道对应。对扭转件，用 `adjacency` 的中间边界端点或 `section` 截面复核，不能仅看端面和体积。闭合扫掠显式回到起点，并检查首尾切向和剩余转角。

[六叶转子](../examples/guided-rotor.iforge)中 `pitch` 驱动同一个叶片定义的总扭角。按 `vane_a` 等实例名检查或导出；改参后通过 `assembly` 确认位姿及分色，不要把零件定义重复加入场景。

## 关联改参与增量求解

带 `code` 或 `file` 的 `eval` 返回完整构建结果（`full build`），即便同时带 `set` 也是如此。仅用 `set` 修改当前设计时，返回增量结果（`delta`）：`changed` 记录参数前后值，`parts` 只列重建零件或变化实例。未列出不代表被删除，未改变数值时增量可以为空。装配中 `rebuilt` 使用定义名，`assembly.changed_instances` 使用实例名；仅改变位姿时前者可以为空。要获取完整结果，用 `inspect` 传 `{}`。`set` 会将选中的整个参数表达式替换成数值，派生公式应放在 `let` 中。

在同一个 MCP 会话中运行[盖板示例](../examples/projected-cover.iforge)。第一步同时建模和预览，第二步改变上游孔距与中心孔直径，最后检查下游草图：

```json
{"file":"examples/projected-cover.iforge","out":["cover.png","cover.step"],"view":"iso"}
{"set":{"pitch":48,"outlet":14}}
{"query":{"kind":"sketch","name":"profile"}}
```

前两条发给 `eval`，第三条发给 `inspect`。检查 `points.b.xy` 为 `[24,0]`、`curves.flow.radius` 为 7 mm。`projected=true` 标记只读点和构造曲线，与只读距离字段 `references` 不同。`E_SELECTION` 先查 `error.selection` 和源零件的边，再按标签、类型或位置细化选择。见[投影语法](ForgeScript.md#只读投影与增量求解)。

`eval` 的 `sketch_solve.<定义名>` 汇总这次构建中实际访问的草图及其上游：`solved_components`、`reused_components` 和 `iterations`。若复用了整个定义或特征，没有访问草图，则不列该条。只改 `gap` 时局部坐标不变，可以复用所有分量，但盖板仍需重新放置并验证。草稿查询使用独立临时求解，不更新已提交缓存；新进程或重放不保证命中次数相同。修改后需要重新导出文件。

**斜投影复核。** 对[斜环孔板](../examples/elliptic-aperture.iforge)依次调用：

```jsonl
{"name":"eval","arguments":{"file":"examples/elliptic-aperture.iforge"}}
{"name":"eval","arguments":{"set":{"tilt":60,"bore":24},"part":"plate","out":["plate.step"]}}
{"name":"inspect","arguments":{"query":{"kind":"sketch","name":"outline"}}}
```

`curves.ref` 是只读椭圆，`curves.window` 是实际开孔轮廓；两者的长、短半轴应为 12 与 6 mm。倾角为零时 `ref` 是圆，尺寸关系 `equal_axes` 仍生效。侧向压扁不是有效椭圆；退化时调整基准面，若选择不唯一则先细化选边条件。

**由 STEP 设计配套装配。** 用[斜环孔板](../examples/elliptic-aperture.iforge)的默认参数单独导出 `plate`。查询 `adjacency`，取上端面外环与内环的解析椭圆、四个圆孔中心和直径。从文件读到的尺寸独立写入[衬套夹具](../examples/elliptic-fixture.iforge)，不引用外部文件。`fit=0.2` 分别从两个半轴扣减 0.2 mm，并非处处等法向间隙。装配中 `base` 与 `liner` 及四根销的肩部接触，销各保留一个自转自由度。`set` 修改 `lift=12` 可查看分解状态，不重建几何定义；`query.kind=assembly` 复核位姿与颜色，`interference` 逐对检查当前静态位姿。

## 只读草图查询

以下请求依次检查一份独立草稿和当前修订中名为 `outline` 的草图。`query` 内的 `code` 和 `file` 互斥，省略两者时读取已提交的源。查询可在第一次 `eval` 前执行，不改变当前设计、检查点、撤销历史和导出状态。请单独使用，省略 `part`、`lint` 和 `topic`。

```jsonl
{"name":"inspect","arguments":{"query":{"kind":"sketch","name":"s","code":"let s=sketch([pt(a,0,0),pt(b,6,1)],[segment(ab,a,b)],[fix(a,0,0),horizontal(a,b)])"}}}
{"name":"inspect","arguments":{"query":{"kind":"sketch","name":"outline"}}}
```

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
- 使用 `rigid([arm,bore])` 时，`rigid_groups` 列出成员、源行、首个标量方程索引和方程数。用 `id` 对照 `equations[].constraint`。自由组通常需再固定一点和一个方向。尺寸冲突时检查[组内初始形状](ForgeScript.md#弧长与刚性组)，不要反复添加相同尺寸。MCP 文本只列状态、自由度、诊断及前四条圆弧、椭圆或椭圆弧的尺寸，精确坐标和完整方程读 `structuredContent`。
- `equations` 的行号从 1 开始，标量方程索引从 0 开始。`dependent` 列出当前局部线性相关的方程，`redundant` 仅在收敛且未判奇异时标记局部冗余，`conflict` 列出发现的第一组矛盾所涉及的方程，可能包含辅助方程。`max_residual_mm` 和 `max_residual_rad` 分别报告两种单位的最大绝对残差。
- 成功分析未完成的草图也会返回检查结果。请读取 `ready` 和 `diagnostic`。语法错误、未知图元、无法计算导数的初值和超限输入会直接产生 `error`。正式建模失败时检查 `E_SKETCH_DOF`、`E_SKETCH_CONFLICT`、`E_SKETCH_SINGULAR`、`E_SKETCH_CONVERGENCE`、`E_SKETCH_OPEN`、`E_SKETCH_REGION`、`E_SKETCH_DEGENERATE` 和 `E_SKETCH`，必要时携带失败的完整源文本重做只读查询。

## 工程视图与场景交接

`eval.out` 或 `export.paths` 包含 PNG 时可传 `preview`，CLI 用 `--preview '<JSON 对象>'`。仅改变 PNG 派生网格的显示，既不更改实体或约束，也不改变同次导出的 STEP、STL、`.fscene` 或源文件。无需自定义时沿用原 `view` 和自动取景。

- `direction` 从场景指向观察者（例如 `[0,-1,0]` 为正视），使用单幅正投影，省略命名视图。可选 `up` 不能平行，默认取世界 Z，近竖直视向改用 Y。`center` 和 `span` 必须成对给出，分别为世界中心点和图幅全宽（mm，10⁻⁶–10⁹）。固定两者、方向和像素尺寸可避免比较时各自缩放；超出画面的内容会被裁去。
- 先应用 `part`，再按当前可见名指定 `hide` 或 `isolate` 数组，两者互斥。`colors` 为对象名到 `[R,G,B]`（0–255）的映射，表面仍有明暗。`ghost` 数组指定半透明对象，每个像素只叠加最近且未被遮挡的半透明表面，权重 40%，不模拟光学透射。`offsets` 按对象给出世界平移量（mm），只用于分离图。
- `clip` 保留 `单位化法向 · 显示点 ≤ offset` 一侧，不封口。用 `section` 查询精确截面。`markers` 最多 64 个世界点，显示为红色十字，可填入同修订最近点或异常位置；遮挡时仍显示，不自动跟随分离偏移。颜色、标记和裁切不是碰撞或尺寸证据。引用未知对象或画面为空会导致该 PNG 输出失败，按 `E_EXPORT` 核对其他目标。

以下在同一 MCP 会话按实际参数生成两个关键帧，并另做分离剖视图；检查 `pin_b` 的求解高度只变了 6 mm，不能把分离示意的额外 14 mm 计入。`motion`/`reach` 查询不会提交姿态，需用实际可编辑参数重建要输出的关键帧。

<!-- view-checks -->
```jsonl
{"name":"eval","arguments":{"file":"examples/fixture.iforge","out":["pose-a.png"],"size":512,"preview":{"direction":[1,-2,1.2],"center":[0,0,3],"span":106}}}
{"name":"eval","arguments":{"set":{"lift":6},"out":["pose-b.png"],"size":512,"preview":{"direction":[1,-2,1.2],"center":[0,0,3],"span":106}}}
{"name":"export","arguments":{"paths":["cutaway.png","handoff.fscene"],"size":512,"preview":{"direction":[1,-2,1.2],"center":[0,0,3],"span":106,"ghost":["base"],"colors":{"pin_b":[228,110,30]},"offsets":{"pin_b":[0,0,14]},"clip":{"normal":[0,-1,0],"offset":2},"markers":[[24,0,20]]}}}
{"name":"inspect","arguments":{"query":{"kind":"assembly"}}}
```

**外部渲染接口**：`.fscene` 是 UTF-8 JSON，平面场景为 `schema=fanshape.render_scene.v1`，含子级路径时为 `fanshape.render_scene.v2`（`groups_to_world` 记录组位姿，`parent` 给出叶片的父路径），右手系、Z 向上，单位 mm。`objects[]` 按可见名排列，每项含 `name`、`definition`、`color_rgb`、`object_to_world`、精确实体摘要 `summary`，以及独立三角化的 `triangles`（每个三角形为三个 XYZ 点，合计最多 1,000,000 个）。顶点已经在世界坐标系，**不要再次应用位姿**。`relationships` 只保留端点均在导出范围的已声明装配关系，不推断接触。`mesh_tolerance_mm` 是离散化设置，不是实测误差上限。只用于下游表达，不可作为设计源、导入实体或交付合格证明。

## 导出与交付验证

`exports` 说明写入成功，不代表文件合格。用只读 `inspect` 检查**已写出的文件**，不改修订、撤销历史、源或导出跟踪。CLI 示例：

写文件时优先给 `eval`、`export` 传 `--no-overwrite`（协议 `no_overwrite:true`）。保护每个 `--save`、`--out` 或 `paths` 目标，含布局预览；省略时为兼容旧工作流仍允许替换非输入文件。精确构建按文件独立发布，已有目标会失败，其他目标仍可成功；检查 `exports`、`failures`、`delivery_failures` 和 `state_changed`，不要将整批当作原子操作。缓存和项目包使用不同的新目录，文件目标不得重复或与这些目录嵌套。`--set` 可多次传入不同名称；重复名称（包括同值）和同一 JSON 对象内的重复键在执行前被拒绝。

```powershell
fanshape inspect body.stl --query '{"kind":"export"}' --json
fanshape inspect scene.step --against scene.iforge --json
fanshape inspect pin.brep --against scene.iforge --part pin_b --json
```

`--against` 先构建指定源再对照，隐含 `kind=export` 与 `compare`。MCP 用 `compare:{}` 对照当前全部可见零件或实例，`compare:{"part":"pin_b"}` 仅对照指定对象。省略 `compare` 时只查文件本身。可传顶层 `sha256` 固定文件版本；`query.format` 可省略，或与扩展名相符（`stl`、`step`/`stp`、`brep`）。单文件快照上限 64 MiB。检查 `asset.sha256`、`asset.bytes` 和 `schema=fanshape.export_check.v1`。

`verification_scope` 是实际到达的判定层级（`file` 文件、`mesh` 网格、`geometry` 实体、`summary` 摘要、`enhanced` 增强对照），不代表成功。`checks.geometry_valid` 与 `checks.summary_match` 分别保留旧别名 `exact_geometry`、`source_match`。即使摘要通过，`shape_match` 与 `design_intent` 仍为 `null`。检查 `unchecked`：孔位、槽位、内腔和装配接口都可能在摘要不变时移动。按交付要求另查关键位置，不要宣称形状完全一致。

`provenance.status` 只反映本会话最后写到该路径的字节。回读快照与写入时的 SHA-256 相同才报告 `current_revision` 或 `stale_revision` 及 `last_export_revision`；内容变化（`digest_match:false`）、新进程、重置或缺证据时为 `unknown`。`stale` 仍是会话路径提示，不是几何判据。STL 的 `mesh_class` 只描述已查边拓扑：`single_closed_component`、`multiple_components`、`edge_defects` 或 `unchecked`，不替代 `status`。

- **二进制 STL**（最多 1,000,000 个三角形，假定 mm）：核对记录数与文件长度、坐标有限性、零面积、存储法向及绕向。按实际 float32 端点匹配共享边，只归一正负零，不焊接、不按距离合并。报告单次边、多用边、方向冲突和按边连通的分量；仅对单个闭合且边方向一致的分量检查有符号体积。拼缝、空腔和多件装配都可能产生告警，可分别导出单个对象定位。不能用 `compare`，不检查自交或顶点邻域，不证明 B-Rep 有错或制造合格。
- **STEP/BREP**（最多 256 个出现项）：检查读入、根转换和逐实体深检，STEP 还检查导出结束标记。`compare` 按几何摘要一对一配对，不依赖名称或顺序。实体数须一致；尺寸、世界包围盒与质心各分量绝对差 ≤ 0.001 mm，体积相对差 ≤ 10⁻⁶。检查 `comparison.pairs`、`unmatched` 和 `extra_members`。这些是交换回归阈值，不是配合公差；相符不证明形状、特征树或下游兼容性完全一致。
- **结果**：读取 `verified` 和 `status`，不能只看 CLI 退出码或 MCP `isError`。`verified` 只涵盖实际执行的检查；`warning` 需复核，`failed` 表示检查失败（含源不匹配），`unchecked` 表示分析预算等限制导致检查未完成，后三者均不算通过。查看 `reason`、`checks`（`null` 为未查）及 `limitations`。请求错误、指定 SHA-256 不符、文件不可访问或超过快照上限等返回工具 `error`。不自动修复，不反写源或实体。

同一 MCP 会话中，先核验，再改孔径、复测旧文件，最后另存复验。旧 STEP 仍可读，但应 `source_match=false`；只有重新导出的文件匹配新修订。这里采用新文件名，避免覆盖输入或历史结果。

<!-- delivery-checks -->
```jsonl
{"name":"eval","arguments":{"file":"examples/plate.iforge","profile":true,"out":["delivery.step","delivery.stl"]}}
{"name":"inspect","arguments":{"file":"delivery.stl","query":{"kind":"export"}}}
{"name":"inspect","arguments":{"file":"delivery.step","query":{"kind":"export","compare":{}}}}
{"name":"eval","arguments":{"set":{"hole_d":7},"profile":true}}
{"name":"inspect","arguments":{"file":"delivery.step","query":{"kind":"export","compare":{}}}}
{"name":"export","arguments":{"paths":["delivery-v2.iforge","delivery-v2.brep"],"profile":true}}
{"name":"inspect","arguments":{"file":"delivery-v2.brep","query":{"kind":"export","compare":{"part":"plate"}}}}
```

### 按需对照材料与接口

仅对照 STEP/STP/BREP 与设计时支持。在 `query` 中选择 `material:true`、`interfaces` 或两者；不指定时仍只做摘要对照，不额外求交或取面。CLI 的 `--against` 负责填入 `compare`，不要在 `--query` 重复指定。对照使用同一世界坐标系，不自动对齐或修改任何一侧。

```powershell
fanshape inspect old.step --against changed.iforge --query '{"kind":"export","material":true,"interfaces":[{"id":"right","part":"p","face":{"type":"cylinder","radius":3,"x":24},"tolerance":0.01}]}' --json
```

MCP 可在新会话中直接复验：先导出孔距 32 mm 的板，再将孔距改为 48 mm。两版摘要相符，但旧件右孔偏差 8 mm，双向材料差各约 452.39 mm³；新件应通过。首次检查的 `checks.summary_match=true` 不会覆盖 `checks.evidence_match=false`。

<!-- exchange-evidence -->
```jsonl
{"name":"eval","arguments":{"code":"param pitch=32;part p=box(80,50,8)|hole(d=6,at=(-pitch/2,0))|hole(d=6,at=(pitch/2,0))","out":["old.step"],"no_overwrite":true}}
{"name":"eval","arguments":{"base_revision":1,"set":{"pitch":48},"out":["changed.brep"],"no_overwrite":true}}
{"name":"inspect","arguments":{"file":"old.step","query":{"kind":"export","compare":{},"material":true,"interfaces":[{"id":"right","part":"p","face":{"type":"cylinder","radius":3,"x":24},"tolerance":0.01}]}}}
{"name":"inspect","arguments":{"file":"changed.brep","query":{"kind":"export","compare":{},"material":true,"interfaces":[{"id":"right","part":"p","face":{"type":"cylinder","radius":3,"x":24},"tolerance":0.01}]}}}
```

- **材料差**：对每条摘要候选边执行精确实体求交。`evidence.candidates[].material` 记录公共体积 `common_volume`、积分误差 `common_error`，以及 `source_only` 与 `readback_only` 两个方向的 `difference`（本侧体积减公共体积，mm³）。`error` 合计本侧和求交的积分误差估计及 `numerical_floor`（10⁻¹⁰ mm³ + 10⁻¹⁰ × 本侧与公共体积中较大者）；`range` 取非负区间。每侧的 `threshold` 为 10⁻¹⁰ mm³ + 10⁻⁶ × 本侧体积。区间上界不超过阈值才通过，下界超出则违反；跨阈值、公共量不合理或求交失败为未决。重合曲面可能意外返回空交集，此时还须独立测得间距 > 10⁻⁶ mm 才能据此判为不同，否则未决。误差估计不覆盖布尔容差或制造误差，不能用小体积差替代孔位、薄壁和配合面复核。
- **命名接口**：1–64 项，`id` 唯一、非空白、无控制字符且不超过 128 字节。`part` 是所选范围中的可见零件或实例。先用 `faces` 查世界坐标，`face` 必须给出 `type:plane|cylinder`，可按 `normal` 或 `axis`、`area`、`wires`、圆柱 `radius` 和面质心 `x/y/z` 筛选。只在源上应用选择器，始终要求命中唯一面，不依赖临时面号。`tolerance` 必填，单位 mm，至少 10⁻⁶，限制两侧面质心距离、圆柱半径差以及轴段对应端点距离的最大值。轴段来自解析轴线和轴向区间，不能用局部柱面的质心替代。还要求同类、同环数、面积差 ≤ 10⁻¹⁰ mm² + 10⁻⁶ × 源面面积、方向相符（约 10⁻⁶ rad，平面外法向有向，柱轴无向）且柱面材料侧相同。查看 `interfaces.items` 中的 `source`、`nearest`、`max_length_delta` 与 `candidate_count`。没有符合签名的面为违反，源面不唯一、回读多解或测量不完整为未决。分面或合面可使签名失配；通过不代表裁剪边界相同。
- **装配归属**：`comparison.pairs` 仍只是摘要的一种配对。增强检查对所有摘要候选重新筛选，任一明确违反即排除该边。即使保留未决边仍无完整一一配对则 `failed`；存在多个可能配对或唯一配对仍需未决边则 `unchecked`。仅在唯一完整配对的所有请求均通过时，`verified` 和 `checks.evidence_match` 才为 `true`，读取 `evidence.pairs`。只查接口时，未指定接口的零件仍只按摘要参与。候选超过 64 对、接口对照超过 256 次或面扫描量超过 1,048,576 时不执行增强检查，返回 `unchecked`；可缩小导出范围并用同一选择复查。若摘要已失败，保留 `failed`，不再加强检查。`null` 表示未查或未决，`shape_match` 和 `design_intent` 不作推断。

## 性能统计与增量复用

仅排查耗时或做配对基准时启用：MCP `eval`、`export` 设置 `profile:true`，或 CLI `fanshape eval examples/projected-cover.iforge --profile --json`、`fanshape export examples/plate.iforge --out plate.stl --profile --json`。默认不计时；统计只随本次回复返回，不影响缓存键、修订、回滚和重放。使用上面的连续请求观察同一会话改参；CLI 每次都是新会话。

- `profile.build_ms` 为工作进程内本次构建耗时，不含启动、通信和导出。`compile_ms`、`geometry_ms`、`sketch_solve_ms`、`assembly_solve_ms`、`placement_ms`、`validation_ms` 分列编译、几何、草图求解、装配求解、放置和最终深检；几何不重复计草图求解，但含特征内部检查。总耗时另含依赖处理等开销。
- `profile.definitions` 按定义而非实例报告 `elapsed_ms` 和 `reason`：新增 `new_definition`、基准绑定变化 `bindings_changed`、求值后表达式变化 `expression_changed`、整件复用 `unchanged`。比较重建定义的 `reused_features/feature_count`，整件复用和仅位姿改变不计入重建复用率。
- `features.rows` 记录本次调用的 `op`、`line`、`subtree`、`reused`。缓存命中一棵子树只记一次调用。`inclusive_ms` 含子调用，`self_ms` 扣除子特征但仍可含求解，勿把两者相加。全次构建最多 256 行，查看各定义 `features.omitted` 和总 `omitted_feature_calls`，截断不影响统计总数或验证。
- `profile.outputs` 按目标给出 `written`、`elapsed_ms`、`triangulation_ms` 及剩余 `export_ms`（含通信、渲染、编码和落盘，不是纯 I/O）。无需三角化的成功目标该项为 0，失败目标的分项为 `null`。MCP 单独 `export` 不重建。`E_EXPORT` 时仍须核对提交状态和每个目标。

## CLI

`fanshape --help` 列出命令，`fanshape inspect --help` 等子命令帮助说明参数。`doctor --json` 检查内核和交换格式。`eval` 支持 `.iforge`、`--code` 或标准输入，可重复传 `--set` 和 `--out`。`--save` 生成可供下次调用的完整 `.iforge`，也计入输出数量。外部 CAD 可独立 `inspect`，或由 `.iforge` 的 `external` 引用；不能把 CAD 文件本身作为可编辑设计源。

```powershell
'part p = cyl(10, 12)' | .\fanshape.exe eval - --json
.\fanshape.exe inspect examples\plate.iforge --query '{"kind":"section","axis":"z","offset":0}' --json
.\fanshape.exe export examples\flange.iforge --out flange.stp --out flange.png --view top --size 512 --json
```

每次 CLI 调用独立。退出码 0 表示成功，2 表示输入、解析、类型或依赖错误，3 表示建模或几何检查失败，4 表示内核或通信故障，5 表示至少一项导出失败。单次请求最多 16 个输出，预览分辨率 128 至 2048，默认 1024。源文件上限 1 MiB、32768 个词法单元。会话最多保留 32 次撤销和 64 个命名检查点。

## 出错后

MCP 以 `isError` 标识工具失败。`structuredContent.error` 包含 `code`、`reason`、`suggestion` 以及可用时的 `line` 和 `feature`。`revision` 和 `state_changed` 位于 `structuredContent` 根级。`E_SELECTION` 先读 `error.selection`，按实际对象检查零件、实例、外部成员、边面或关节候选。`E_BOOLEAN_FAILED` 检查相交关系和预期体积变化。`E_FILLET_FAILED` 或 `E_CHAMFER_FAILED` 优先缩小尺寸或收紧选边。`E_KERNEL` 后先 `inspect` 确认最后有效模型。

- `E_TYPE` 若有 `error.argument`，先读 `operation`、`parameter`、`expected`、`actual` 和 `example`。示例只解释参数形式，不代选方向或尺寸。遇到 `expected exactly one of`，看 `reason` 中的参数组和实传数量：缺少时补一个，冲突时仅保留符合意图的一个。其他情况核对调用范围和字段，未知主题回到 `core`。运动采样的 `E_BUDGET` 应检查步数、驱动数、总位姿和总配对检查次数，不要修改机械特征。
- 交付失败不一定要重做编辑。`state_changed=true` 表示新模型已提交。`exports` 列成功文件，`failures` 逐文件列错；`eval` 的缓存和打包目录失败分别见 `delivery_failures.cache`、`delivery_failures.bundle`（各含 `path` 和 `error`）。多个目标同时失败时，不要只看顶层错误码。
- MCP 中用同一会话的 `export` 重试失败文件或打包，不增加修订。独立 `export` 先打包，打包失败则不会尝试附带的文件；逐文件失败时即使 `state_changed=false` 也可能已写出其他文件。缓存只能从正确设计另做精确 `eval`，会产生新修订。CLI 重新打开已保存的新 `.iforge`，若未保存则重用原输入及全部改动。缓存和打包均须指定不存在的新目录。
- `stale` 仅跟踪会话内不属于当前修订的导出，回滚不会还原磁盘文件。`reset` 清除跟踪、历史、检查点及当前模型，不删除磁盘文件。

## 判断几何结果

MCP 的 `content` 文本是便于决策的摘要，可能舍入、只列前几项或给出下一步查询。测量、建模和自动化判断请读 `structuredContent` 或 CLI `--json`。查截面得到的是交线边数和总长度（mm），不是截面积。固定姿态的 `distance=0` 本身不足以区分接触和穿透。抽样壁厚不是全局下界，候选用途也不是工程配合要求。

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

读取 `points.*.definition`（定义坐标），不要将旧 `world` 别名当作已求解实例坐标。以 [relative_datums.iforge](../examples/relative_datums.iforge) 为例，先用 `eval` 载入，再向 `inspect` 指定消费该草图或选区的实例：

```json
{"query":{"kind":"sketch","name":"pin_base","instance":"mounted"}}
```

默认参数下，`points.center.definition` 为 `[0,0,0]`，`points.center.solved_world` 为 `[30,24,10]`。`projection.status=solved_pose_times_local` 时，`points.*.solved_world` 是求解后的实例位姿乘以草图定义坐标。这是**源草图点**，不追踪后续移动、阵列、镜像或切削后的拓扑点。仅被另一个草图投影引用，不代表它属于后者所在的定义。`owner_mismatch` 时不输出 `solved_world`，未知实例或草图报 `E_DEPENDENCY`。不可同时传入 `part`、草稿 `query.code/file`。CLI 指定 `instance` 会先求解位置参数中的 `.iforge`；省略时仍可只检查未完成的草稿。

## 基准与直接依赖（活动设计）

```jsonl
{"query":{"kind":"datums","name":"pin_tip","instance":"mounted"}}
{"query":{"kind":"dependencies","name":"pin_tip","direction":"both"}}
```

同一示例的 `entries.pin_tip.frame.origin` 为 `[0,0,8]`，`world_frame.origin` 为 `[30,32,10]`。沿世界 +Y 查询 `mounted` 的唯一平面可独立核对端面质心。`dependencies` 可确认 `pin_tip` 依赖 `pin_length`、由 `pin` 所有，且被 `placement` 消费。

`datums` 的 `name`、`instance` 都可省略。读取 `entries[name]` 中的 `frame`、`space`、`owner`、`mapping_from`、`source_line`、`declaration_line`、`alias_of`。仅对匹配的零件或实例局部基准执行 `world_frame = 求解后实例位姿 × frame`；世界基准直接返回原值，不绑定或所有者不匹配时不猜测位置，检查 `projection.status`。只读，不写回求解器。适用于多实例、非轴对齐或已被运动副移动的实例，不扫描场景拓扑。

`dependencies` 要求声明名，`direction=upstream|downstream|both`（默认 both）。`depends_on`、`alias_of`、`owned_by` 从声明指向输入；`consumed_by` 指向消费位置，`projects_through` 指向适用实例。所有者和投影不是几何依赖。两个查询使用 `offset` 和 `limit`（默认 32，1–128），分别分页名称、直接边，基准条目各预览最多 32 条关联。都不用外层 `part`。

`eval`、增量编辑和检查结果的 `datum_warnings` 不改变 `valid` 或数值。`W_DATUM_SPACE_MISMATCH` 和 `W_DATUM_OWNER_MISMATCH` 标出错配位置，`W_DATUM_MIXED_USAGE` 指示未标注的共享输入被用于不同空间，`W_DATUM_SPACE_UNSPECIFIED` 汇总未标注消费，`W_DATUM_SEED_ONLY` 提醒未固定的对齐位姿不是动态约束。依据实际设计意图自行修订；不要机械地将所有基准标成世界空间。

## 从定义空间候选创建可重建接口

先按接口类型筛选，减少无关输出。例如只找 [bound_interfaces.iforge](../examples/bound_interfaces.iforge) 中沿 Z 的圆柱接口：

```json
{"query":{"kind":"interfaces","definition":"housing","type":"cylinder","axis":"z","mode":"compact"}}
```

`type=plane|cylinder`（也接受返回的 `mounting_face|cylindrical_axis`），`normal` 有向、`axis` 无向且二者互斥，方向为轴名或数字三元组。`radius/area/wires` 和质心 `x/y/z` 按 `faces` 的相同容差匹配，**质心不等于轴上点**。先过滤再分页，读 `total/count/next_offset`。`mode=compact` 保留定义空间、基准、几何摘要、宽规则匹配数和可执行表达式，不重复列出候选、面号或选择器。省略 `mode` 或用 `full` 查看完整证据。过滤或分页不能让宽规则变成唯一匹配。

完整检查示例：

```jsonl
{"query":{"kind":"interfaces","definition":"housing","offset":0,"limit":32}}
{"query":{"kind":"datums","name":"mounting","instance":"installed"}}
{"query":{"kind":"dependencies","name":"mounting","direction":"both"}}
```

1. `interfaces` 只接受活动设计的定义名，不用外层 `part`。只知道实例名时，先查 `assembly` 的 `instances[实例名].definition`，无需扫描场景几何。按 `offset/limit` 分页（默认 32，1–128），读取 `space=part`、`owner` 和 `resolution`。这里的 `selector` 和 `refined_selector` 自带 `space/owner`，直接传给世界空间 `faces` 查询会被拒绝。也不要把 `scene` 的世界选择器复制成定义空间表达式。
2. 核对几何与设计意图，再把 `entries[].forge_script` 用作 `let` 的右侧。宽条件不唯一时，程序只在精化后验证唯一才给出脚本；仍不唯一请调整设计或规则。数值条件是当前尺寸，如孔径随参数变化，改用 `radius=bore_d/2` 等参数表达式。`datum_plane` 取平面质心和外法向，`datum_axis` 取解析轴上点；角向重要时显式提供 `u`。程序不判断安装功能、配合性质或旋向意图。
3. 重建后核对 `binding.selector/evidence/basis`、`world_frame` 与 `datum_warnings`。用 `dependencies` 区分读取几何的依赖与单纯所有权。`E_SELECTION` 时检查候选差异并修订源，不能按序号重绑；`E_DEPENDENCY` 时检查循环路径。只读查询不改变修订。绑定不是拓扑追踪，面号只在当前修订内作证据。

**绑定失败如何修复。** `error.selection.object_path` 指向定义，组叶还包含 `child` 路径。`candidate_count=0` 时先核对局部坐标、平面外法向、圆柱轴与半径（不是直径）；多匹配时按几何差异补充筛选条件，例如 `area`、`radius` 或质心坐标。错误最多展示 8 个候选。`inspect` 只能查已提交的设计，首次构建失败时应先单独构建来源，不要把旧修订的结果当成失败候选。

同一次构建内，普通定义与外部组叶的 `datum_plane` / `datum_axis` 共用 **1,048,576 次面访问**上限。按每次选择扫描的来源面数累计，命中拓扑缓存也计数；复用同一 `let` 绑定，不要反复书写相同选择。`datum_child` 读取命名接口，不扫描面。草图草稿与只读布局各有独立的同等上限，超出返回 `E_BUDGET`。

场景和接口候选的 `resolution.count` 是未精化规则在整个对象上的匹配数。完整模式的 `candidates` 最多预览 16 项，超出标记 `candidates_truncated`。事务最多列出 256 条基准告警，超出时另附 `W_DATUM_WARNINGS_TRUNCATED` 和省略数量。
