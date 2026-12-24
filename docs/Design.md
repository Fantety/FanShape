# 从设计要求到验证结果

先确定**什么变化会使这个设计失效**，再选建模顺序和检查方法。只要求一个指定尺寸的实体时，通常比对尺寸、构建状态和警告就够了。下面的方法按风险组合，不是每次都要执行的工序，也不要求额外生成报告。

CLI 用 `fanshape spec --topic design`，MCP 用 `inspect {"topic":"design"}`；这是帮助主题，不是 `query.kind`。操作细节见 [Agent 手册](Agent.md)，语法见 [ForgeScript](ForgeScript.md)。

## 从要求选择建模顺序

1. **确定目标。** 把功能要求写成可以判定的条件：检查哪个对象、在哪个坐标系和状态、和什么比较。区分不能违反的限制、可协商的偏好和自由尺寸。遇到硬约束互相冲突，列出冲突，请求取舍。
2. **找主导约束。** 既有接口决定位置时先定基准；轮廓受限时先定边界；动作决定空间时先列关键状态。还要考虑操作、安装、拆卸和制造中确实需要的空间，不必为无关场景添加几何。
3. **表达关系。** 采用毫米、度、右手 Z 向上。用 `param` 保留独立输入，用 `let`、投影或语义选面表达派生关系。区分定义、实例与世界位置，尤其要区分单边余量和总尺寸差。
4. **构建并细化。** 先用少量几何验证主导约束，再加会改变边界或接口的过渡和细节。需要造型时先看轮廓和比例，再看功能分区及过渡，最后检查局部细节是否一致。不要为展示而改变关键尺寸。
5. **验证与修订。** 对照要求找反例。改参前保留原源或检查点，沿 `dependencies` 的直接关系逐层追踪受影响对象。改参后既检查新目标，也复查应保持的关系；临时试验不要覆盖用户版本。
6. **交付。** 仅交付所需格式，指出关键结果对应的修订、对象、测量值与限制。区分检查通过、不满足和未验证。`valid=true` 只说明构建成功；缺证据时不能报告通过。

## 关键尺寸从哪里来

| 来源 | 如何使用 |
|---|---|
| 用户指定或规格图标注 | 记录适用版本、单位、公差及基准；名义值不是实测值。 |
| 实物测量或外部 CAD 提取 | 保留测量位置或文件摘要、成员与坐标空间；几何事实不是配合意图。 |
| 数学推导 | 让公式依赖原输入；精度不高于输入所能支持的程度。 |
| 比例估算、类比或设计假设 | 标明依据和不确定性；允许改参或调整。若变化会决定接口能否成立且没有可靠范围，先确认，不用更多小数位替代测量。 |

有范围时可在副本上测上下限和可能最不利的组合。若间距随姿态或尺寸非单调，仅检查端点不足以得到最小值。制造余量应来自指定材料、工艺、设备与配合要求；没有这些数据时，只能报告模型名义值。下面所有数字都是示例条件，不是通用公差。

## 按风险选证据

| 需要判断 | 最小有用检查 | 不能据此推断 |
|---|---|---|
| 外形、孔位或局部截面 | `parts`、`validation`；必要时 `faces`、`section`、`thickness` 或深度 `lint` | 包围盒不能证明孔位，局部壁厚不是全局下界 |
| 修改后仍符合接口 | 用代表性改参重建，检查尺寸、`binding` 与下游对象；`set` 增量回执不全时再查 `inspect {}` | 未重建不等于已删除，面号不跨修订 |
| 对象对的相对位置 | `assembly` 核对求解位姿与自由度，`interference` 分辨接触、穿透或不确定；比较 `distance` 和所需间隙 | 配合成功不代表无穿透，分离也可能间隙不足 |
| 运动及操作过程 | 对已建模的运动副指定 `motion.pairs`，复查中间帧、失败范围和极值附近 | 没选对象对就是未检查；离散帧不是连续证明。没有路径模型时明确未验证 |
| 外部参考 | 同一摘要、编号体系和成员下复测；核对单位、方向和局限。用 `reference` 逐项深检，`compare` [跨模型检查](Agent.md#跨模型空间检查)对齐后的间隙 | 外部对象只读。成员有效不代表文件完整；包围盒不是实体间隙，未决项不能算通过 |
| 造型、制造及交付 | 按需看多视图和截面，核对适用工艺条件；核对 `exports`、`failures`、`stale`，必要时重开源与回读 STEP/BREP | PNG 不能证明尺寸；实体有效不保证 STL 网格、制造质量或物理性能 |

`.iforge` 是可编辑源。交换文件回读时按几何事实而非成员顺序或面号比较。STL 需要单独的网格检查；本版的外部 CAD `inspect` 不读 STL。导出失败时先核对已提交修订，只重试失败目标，见[出错后](Agent.md#出错后)。

## 完整案例：改动后复查原要求

以下每行是一次 MCP `tools/call` 的参数，在同一会话按顺序执行。以包根目录为工作目录；其他位置请将 `file` 换成绝对路径。每个案例第一条 `eval` 都会替换当前设计，使用独立的演练会话。只读查询不会提交新修订。

### 接口跟随变化，但间距和孔径余量不变

[关联板件](../examples/projected-cover.iforge)要求中心开口同径，两个安装孔随下板孔距变化，上板安装孔**直径**大 0.3，板间隔 8。孔位来自同一草图布局，中心开口投影自实体圆边；孔距和开口直径是独立输入。先查实际圆柱面和板间距，再将孔距 44 改为 48、开口直径 12 改为 14，复查同样的条件。

```jsonl
{"name":"eval","arguments":{"file":"examples/projected-cover.iforge"}}
{"name":"inspect","arguments":{"part":"cover","query":{"kind":"faces","type":"cylinder","axis":"z"}}}
{"name":"inspect","arguments":{"query":{"kind":"interference","a":"flange","b":"cover"}}}
{"name":"eval","arguments":{"set":{"pitch":48,"outlet":14}}}
{"name":"inspect","arguments":{"part":"cover","query":{"kind":"faces","type":"cylinder","axis":"z"}}}
{"name":"inspect","arguments":{"query":{"kind":"interference","a":"flange","b":"cover"}}}
```

按位置、半径分辨圆柱面，不按返回序号选孔。上板两孔的 X 从 ±22 变为 ±24，半径保持 3.15；中心孔半径从 6 变为 7。两次均应为 `separated`、间距 8。这里的 0.3 是直径差，不是单边间隙，也未证明实物可装配。

### 起点和终点通过，中途仍可能失败

[通行窗口](../examples/travel-window.iforge)中，滑块沿 X 从 −30 到 30，越过横梁下方时要求名义间隙至少 2。横梁底面高度 `opening` 是独立的外部限制，不能为了让校验通过就默认改成 `height+2`。先测原方案，再把滑块增高至 13。假设随后获准将横梁抬至 15，复查同一对象对和行程。

```jsonl
{"name":"eval","arguments":{"file":"examples/travel-window.iforge"}}
{"name":"inspect","arguments":{"query":{"kind":"motion","steps":7,"duration":1,"drives":[{"joint":"slide","coordinate":"travel","from":-30,"to":30}],"instances":["slider"],"pairs":[["slider","gate"]]}}}
{"name":"eval","arguments":{"set":{"height":13}}}
{"name":"inspect","arguments":{"query":{"kind":"motion","steps":7,"duration":1,"drives":[{"joint":"slide","coordinate":"travel","from":-30,"to":30}],"instances":["slider"],"pairs":[["slider","gate"]]}}}
{"name":"eval","arguments":{"set":{"opening":15}}}
{"name":"inspect","arguments":{"query":{"kind":"motion","steps":7,"duration":1,"drives":[{"joint":"slide","coordinate":"travel","from":-30,"to":30}],"instances":["slider"],"pairs":[["slider","gate"]]}}}
```

原方案与调整后方案的七个采样点均分离，最小已测间距为 2。仅增高滑块时，两端仍分离，但第 3 帧（从 0 计，行程 0）穿透。若不允许抬梁，应报告冲突，而不是擅改限制。这里只验证了选定对象对和采样位置，未验证其他对象对、工艺误差或连续运动。
