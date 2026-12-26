# 基准方法

[参考图还原评测](reconstruction/README.md)单独组织图像盲评和隐藏改参，不改变文本 Agent 评测器的权限。

评估 Agent 能否正确建模、读懂空间或自主修复时，使用[任务级评测与交互试跑记录](agent/README.md)。下文的固定几何请求测量性能与回归正确性，不计入 Agent 成功率。

在 Windows x64 开发机运行 `./scripts/package.ps1`，然后执行 `./scripts/benchmark.ps1 -Samples 7`。默认使用本地 Release 构建。报告写入 `target/bench/report.json`，原始文本样本在 `target/bench/messages.json`。`baseline-windows-x64.json` 保留旧版对照记录。

若要测量 Token，可在基准前运行 `npm.cmd install --prefix target/bench --ignore-scripts --no-audit --no-fund gpt-tokenizer@3.4.0`。脚本用本地 `o200k_base` 编码器计数，无需将数据上传。缺少开发机 Node.js 或编码器时该项为 `null`，仍记录 UTF-8 字节数。Node.js 和编码器均不进入运行包。

- 双零件场景使用 `examples/plate.iforge` 与 `examples/enclosure.iforge` 的完整源文件，测试独立命名零件的复用。两者位于同一原点，不做装配或干涉判定。
- `cliNewProcess` 包含启动 CLI、启动子进程、建模、回传 JSON 和进程结束。保留操作系统文件缓存。`firstEval` 是 MCP 握手后第一次建模，包含 Worker 启动。
- `fullBuild` 在会话重置后计时。`edit` 仅修改底板宽度并检查返回零件集。`warmEdit` 连续 32 次交替修改宽度。每轮另用负宽度检查一次自动回滚。
- `stepExport` 包含文件落盘。`pngQuadInline` 包含独立三角化、1024 像素四视图、写盘、Base64 内联与响应读取。`booleanModel`、`filletModel`、`arrayModel` 包含完整单零件请求，分别测一次圆柱差集、四边圆角和 12 个孔的矩形阵列。
- `feature_reuse` 将固定改参各轮的 `reused_features` 除以同批重建定义的 `validation.feature_count` 总和，按 `edit`、`coverEdit`、`coverMove`、`apertureEdit`、`sweepEdit` 分开记录。整件未重建不计入分母，空分母为 `null`。与对应的 `ms` 一起读，这不是逐特征计时。包内 `verify.ps1` 另报实际 STEP/BREP 文件回读数与预期数，实体数或体积超差直接失败。
- `profileBuild`、`profileEdit` 在原工作集采样之后单独计时：同一会话重置后用 35 个分离圆柱切削同一毛坯，改半径并核对解析体积和复用数。`worker.cold.*`、`worker.edit.*` 为对应构建、几何、深检和 `cut` 自身时间；`worker.stl.triangulation` 来自交付样本。比较优化前后时用相同 Release 配置、硬件、输入和校验，预热后交替运行，报告样本数和中位数，不将单个场景推广为整体加速。
- `exportCheckStl`、`exportCheckExact` 分别独立读取实际导出的底板 STL 与 STEP（对照当前源）。`delivery_verified` 记录每种格式的通过数和分母，非通过即中止本固定样本。打包验收另对全部示例按格式统计 `verified/实际导出数`，STL `warning` 单列、不算通过，失败和未完成阻止打包；不扩大 Agent 题组的文件权限。
- 除 `worker.*` 为内部计时，`ms` 是从写请求至读完单行响应的本机耗时。按最近秩法给出中位数和 P95，小样本 P95 接近最大值。`working_set_bytes` 为 Windows 进程工作集，含共享页，主进程和几何进程各自记录峰值。
- `requests` 包含协议握手和工具清单，不含无响应通知。只统计预期的失败改参，出现其他错误时脚本直接失败。`tools` 统计紧凑序列化的四工具数组，回复统计 `content[0].text`。完整 JSON-RPC 消息还包含高精度结构化数据和可能的内联图像。SDK 字节数排除嵌套 ZIP。
- 在 `arrayModel` 上分别测量首次 `featuresCold`、同修订重复 `featuresWarm` 和单孔壁面 `adjacency`。再独立导出 STEP，用一次 `externalFeatures` 只读调用识别矩形孔组并校验数量、修订。前三者不读文件，最后一项包含读取、校验及识别。`structured_utf8_bytes` 为首次采样的 `structuredContent` 紧凑重序列化大小，不包含 MCP 外层。对比文本大小、Token、耗时和工作集时须使用相同模型与过滤器。
- 同一 STEP 再测 `referencePage`（单项目录，`verify:false`）和 `comparePinned`（按摘要重读并深检，临时沿 Z 移动 12 mm，与活动原件比较）。校验两次修订不变、实测间隙 2 mm，虽分离但不满足 3 mm 要求。两项均含文件读取，不计导出；只在固定动作脚本中访问文件，不开放 Agent 评测权限。
- `pathFrames` 复查变截面改参后的弧长 `18π`、9 个设计标架和低于要求的弯曲半径。`reachPairs` 在独立零件场景平移 24 mm，核对 7 帧中的第 3 帧发生穿透（从 0 开始）、修订不变且不输出连续证明。两项只计查询，不计建模。

- `sketchDraft` 在活动零件不变时只读检查 `examples/sketch-sector.iforge`，校验刚性组、弧长、自由度和修订。随后构建扇形板，`sectorEdit` 同时将起始角改为 −35°、弧长改为 104 mm，核对体积 `(半径 × 弧长 / 2 − 孔面积) × 厚度`。这两项分别记录精简文本和完整结构化数据的大小。
- `coverBuild` 构建投影盖板与法兰，`coverEdit` 把孔距改为 48、中心孔径改为 14 mm，验证部分分量复用。`coverMove` 只调整平行基准间距，要求所有分量命中、仅盖板重建且体积不变。`cover_components` 记录最后一轮各阶段的分量数和迭代次数。三项时间均包含实体构建与验证，不能直接当作求解器加速比。
- `apertureBuild` 构建斜环和孔板，`apertureEdit` 同时改变倾角、孔径和厚度，核对解析净体积和分量复用；`apertureInspect` 只读复核投影标记、修订和孔的 12、6 mm 半轴。三项均记录文本、结构化字节数与时间，不含导出。
- `shellModel` 和 `loftPassages` 各测一次含校验的完整建模请求（不含导出）。前者以两层圆角矩形柱的体积差校验 `shell-tray`，后者以外锥台减去两条锥形孔道的体积校验 `twin-reducer`。两项都记录 MCP 文本及结构化字节数。

- `sweepBuild` 构建 [变径弯管](../examples/tapered-elbow.iforge)，`sweepEdit` 同时修改弯曲半径与出口半径。两次均按圆弧长度 × 平均环形面积核对净体积；计时含孔道、壁面、开口、积分、自交检查，不含导出。
- `compoundSlot` 读取 `examples/machined-insert.iforge` 导出的 STEP，用一次 `slot/obround` 唯一查询提取带轮廓证据的长圆槽，同时校验全实体孔及孔组数量、槽长和活动修订。计时不含导出。
- `assemblyBuild` 从 `examples/fixture.iforge` 建立两定义、三实例的静态装配。`assemblyEdit` 只抬起 `pin_b` 3 mm，断言 `rebuilt` 为空且只有一个实例变化。`assemblyInspect` 一次调用复核位姿、漂移和只读修订号。三项均记录时间、文本和结构化字节数。
- `motionPoses` 和 `motionPairs` 在同一分度摆臂修订上分别一次采样 9 帧（0° 到 120°，2 秒），只返回摆臂位姿。前者不检查干涉，后者逐帧检查摆臂与挡块的精确距离和公共体积。校验首个穿透采样点、状态计数、角度和修订。两项均记录时间、文本 Token 和结构化字节数，不含初次建模。

测量结果用于同机、同模型的版本对比。改变硬件、后端版本、负载或设计后需重新测量。

## 识别回归

计时和内存采样结束后，`scripts/measure-recognition.ps1` 通过同一个 MCP 进程运行固定的合成样本。每个样本一次 `eval` 同时导出 STEP、BREP，再分别对活动零件和两个文件各调用一次 `inspect`。`recognition.requests` 包含在 `requests` 中。不同格式是同一模型的交换验证，不是独立的供应商盲测。

- `accuracy`：普通通孔及盲孔、沉孔、锪孔、凸台、三种孔组、两种槽、两种型腔及两种台阶的数量及有无不确定圆柱均符合标注的「模型 × 格式」比例。脚本遇到不匹配会在写出报告后失败。
- `by_label`：逐实体、逐类别按数量匹配，取标注和结果数量的较小值为 TP，超出为 FP，漏掉为 FN；分别统计精确率 `TP/(TP+FP)` 与召回率 `TP/(TP+FN)`。分母为零时返回 `null`。方向、尺寸、位置与逐孔对应另由 Rust 几何测试复核。
- `cylinders`：在标准组和歧义组分别统计 `uncertain` 占合并后圆柱壁的比例。交叉孔、截断、偏心、多级、两端沉头及破壁槽等反例应保留不确定证据；已验证复合孔、槽或型腔的圆柱段不算不确定。纯锥口无直壁，不应检出锪孔。

## 结构关系与局部测厚

每轮重新构建一块 12 孔板，依次测 `structureCold`（该实体首次结构查询，含拓扑及特征提取）、`structureWarm`（同一修订重复轻量查询）和 `structureFull`（复用上述几何事实，首次执行整件对称复核和 64 次壁厚采样）。计时不含建模，不是进程冷启动。`ms`、文本字节数与可选 Token、结构化字节数沿用上文口径；进程峰值是整轮基准的工作集，不是单次查询的内存增量。

`scripts/measure-structure.ps1` 在计时后独立统计 `structure.synthetic`。`Get-StructureLabels` 中 10 条标注分别检查活动设计、STEP 和 BREP，共 30 次读取，包含同一模型的不同标注和应当不存在的反例，不代表 30 个独立样本。每条标注只对指定类型和筛选条件下的一个预期关系或其缺失计分，不对未标注关系推算精度。`by_type` 记录精确率、召回率、不确定比例、成员匹配率及最大残差（mm）；无分母时为 `null`。成员按几何量在 0.001 mm 内一一匹配，不跨读次比较 ID。对称检查局部成员双射、阶数和整件判定；壁厚按批次及每个有效测点分别核对。

独立来源另用 `./scripts/benchmark.ps1 -Samples 7 -StructureCorpus .\labels.json`。没有提供时 `structure.independent` 为 `null`。文件是 UTF-8 JSON 数组，每项指定 `name`、`file`、`type`，可加 `member`、`sha256`。请在本地使用有权读取的独立样本，并按实际世界坐标标注，例如：

```json
[
  {"name":"fixture-A","file":"D:/cad/fixture-A.step","member":1,"type":"hole_system","points":[[-15,0,6],[15,0,6]]},
  {"name":"fixture-A","file":"D:/cad/fixture-A.step","member":1,"type":"coaxial","kind":"stepped_shaft","absent":true}
]
```

`points` 每行分别为孔系的 `[x,y,直径]`、同轴外段的 `[起点轴向值,终点轴向值,直径]`，或重复结构的世界锚点 `[x,y,z]`（可用 `feature` 筛选类别）。局部旋转对称用 `kind=rotational`、`order`、`members` 和 `solid`。`thickness` 的 `size=[长,宽,高]` 解析标注**仅适用于轴对齐实心长方体**；其他壁厚模型应使用指定测点的几何测试，不套用此公式。

## 连续重建与故障恢复

先运行 `cargo build --release --offline --locked`，再运行 `.\scripts\soak.ps1 -Rounds 500`。脚本单独启动 MCP，每轮改变孔径、尝试一次非法改参、重新检查实体，并与解析体积及固定零件比较。每 10 轮采样主进程和 Worker 的私有内存，在中点定向停止测试自身的 Worker 一次，验证下一请求失败且最后一次提交得到恢复。输出为 JSON，内存单位为字节。比较同一 Worker 内的样本趋势，跨重启分别统计。该脚本不依赖发布压缩包。

## 外部资产基准

Windows x64、PowerShell 7.2+：Release 构建后运行 `./scripts/benchmark-assets.ps1 -Samples 3`，读取 `target/bench/assets.json`。每轮分别放置 1、10、100 个同一 STEP 成员的新实例。记录新 Worker 的冷启动、同源热重载、仅改位姿、缓存预处理、BOM、候选试构建、正式刷新、主动终止本次测试的唯一 Worker 后首次失败与重放。另开独立进程测量无网格布局及单共享网格预览。重放必须恢复刷新后的尺寸；重复转换或重复深检、布局提交修订都会使测试失败。

`elapsed_ms` 计入完整 MCP 往返，不含响应解析；恢复行的 `recovery_total_ms` 合计故障和重查两次往返（监督进程可能在返回错误前已经重放）；`snapshot_ms` 包含源文件读取、摘要和临时快照写入，`source_io` 分列磁盘输入次数、字节、读取与摘要计算时间，`load` 记录转换和深检计时及次数；`worker_peak_bytes` 是测量点所在进程自启动以来的峰值，不是该调用单独的内存分配。比较精确与布局内存请用各自首次 `cold`、`layout` 行。`calls` 和 `structured_utf8_bytes` 只描述固定回放，不代表自主 Agent 的任务成功率。新进程不清除操作系统文件缓存。
