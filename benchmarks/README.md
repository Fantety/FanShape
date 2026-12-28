# 基准方法

[参考图还原评测](reconstruction/README.md)单独组织图像盲评和隐藏改参，不改变文本 Agent 评测器的权限。

评估 Agent 能否正确建模、读懂空间或自主修复时，使用[任务级评测与交互试跑记录](agent/README.md)。下文的固定几何请求测量性能与回归正确性，不计入 Agent 成功率。

在 Windows x64、PowerShell 7.3+ 下运行 `./scripts/package.ps1`，再执行 `./scripts/benchmark.ps1 -Samples 7`。脚本使用解压后的 `target/dist/skills/fanshape/bin/fanshape.exe`，报告写入 `target/bench/report.json`。`baseline-windows-x64.json` 是旧版历史记录，计时口径不同，不能直接比较。

## 大装配

先 `cargo build --locked --release --offline`，然后用 PowerShell 7.3+ 执行 `./scripts/benchmark-assembly.ps1 -Samples 7`。默认使用工作区 Release CLI；`-Cli` 可改用解压后的程序，`-Budget` 可指向显式 JSON 预算文件。输出保存在 `target/bench/assembly-*/results.json`，同目录保留模型、布局缓存和交付物。`-BuildOnly` 跳过后半段文件交付。

- `repeat-*` 覆盖单定义 100、1000、5000、10000、12000 次独立放置；`fasteners` 是万件带孔垫圈；`distinct` 有 1000 个尺寸不同的定义。`mates` 有 10000 个独立 `ground` 配合，不能代表万条互相耦合的非线性方程。`chain` 是单一连通分量，含一个固定件、100 个活动刚体及 100 条点配合；`modules` 是 100 组各 100 叶的嵌套装配。
- 每个样本都重新启动 CLI。`wall_*` 含进程启动、读文件、构建、回执和退出，不含 PowerShell 解析 JSON；`build_*` 是工作进程构建计时，两者不相加。P95 取最近秩；7 个样本时即最大值。`max_build_peak_mib` 是各次构建返回前工作进程常驻内存峰值的最大值，不含后续输出，也不是整个进程树的用量。
- 文件交付另跑一次[万件网格](../examples/large-assembly.iforge)，检查区域和全局干涉候选、BOM、布局、局部网格复用、STEP/BREP 独立摘要匹配和末页、STL 连通分量、PNG、FScene、OBJ 和外部整组导入。另检查超过百万面的垫圈 STL 和超过 32 MiB 的 16000 件 FScene 转 OBJ，建议预留至少 1 GiB 临时磁盘空间。STL 预期为多分量告警，不能把它当作单个水密实体的通过证据。
- [Windows x64 七次实测](assembly-windows-x64.json)记录本次默认预算的参考数据，已去除本机输出路径。测量期间工作区还有回归测试运行，耗时只作量级参考，不是跨机器性能门槛。规模样本不是件数上限。

## 全链路性能与质量矩阵

用 Release 版运行 [benchmark-pipeline.ps1](../scripts/benchmark-pipeline.ps1)。不传 `-Model` 不会读取外部模型。以下示例中的路径用自己的输入替换；`-Member` 是已确认可深检的 **reference 位置编号**，不是 `tree` 的产品标签或严格读回编号。

```powershell
cargo build --locked --release --offline
./scripts/benchmark-pipeline.ps1 -Samples 7 -Jobs 1,0 -Cases native
./scripts/benchmark-pipeline.ps1 -Samples 7 -Jobs 1,0 -Cases tree,cold,redraw,hot `
  -Model 'D:\cad\assembly.step' -Member 11
./scripts/benchmark-pipeline.ps1 -Samples 7 -Jobs 1,0 -Cases readback,strict `
  -ReadbackDirectory 'target/bench/assembly-<id>'
```

- `-Jobs 1,0` 分别测试单线程与自动并发。脚本中的 `0` 表示省略 CLI 的 `--jobs`；实际并发上限以每次回执为准。单独传 `-Jobs 0` 可只跑自动组。计时期间避免同时编译或跑其他负载。`native` 含旋转阵列、重复件、密集遮挡的不同定义、批量切除、曲面与结构分析。`readback` 和 `strict` 需要 `all.step` 和 `all.brep`。前者是独立交付检查，不以设计缓存替代；后者执行不带查询的整组严格 `inspect`，核对每个实体的编号、深检凭据、串并行完整结果，统计 `deep_checks` 和 `validation_reuses`。两组都不使用浏览分区。
- `strict` 保留整组门槛，`--jobs 1` 仍复用已验证的共享定义。大组可在 OCCT 内部并行校验，校验结束后并发计算面积、体积。看 `phases.measurement_ms` 判断整组测量开销，`deep_check_ms` 衡量成员深检；`brep_validation_ms`、`integration_ms` 会累计并发任务时间，不能与墙钟直接相加。
- 每个样本启动新进程，保留 OS 文件缓存。`tree` 单独测空目录与已建结构索引；`cold` 每轮使用全新的项目缓存，计入转换、缓存发布、网格、渲染和写图。外部模型的精确几何和网格只在本地保存；注意磁盘空间：约 124 MiB 的实测输入含异常曲面恢复数据每轮约 1.92 GB，两个模式各七轮约需 27 GB，实际随几何复杂度变化。
- 对已知“可以网格化但深检失败”的真实件，另传 `-Cases isolation -Model <路径> -Member <合格编号> -DisplayOnlyMember <不合格编号> -WarmCache <目录>`。该组在同一批查询中要求合格件保持 `verified`、不合格件得到 `E_INVALID_SOLID`，再强制重绘这两个实例，要求均可显示且没有工程通过标记。不要猜测编号，不要用 `tree` 标签替代。
- `redraw` 预热后使用 `--redraw` 强制重画，分别测试四视图和选件，不允许命中最终 PNG。`hot` 的两项绘图必须命中最终图片，**不能视为切换视角耗时**；另测精确成员特征查询。可以用 `-WarmCache DIR` 指向已有可信缓存。各组预热不计样本。
- `target/bench/pipeline-*/` 下逐次追加 `.jsonl`，每个场景完成后汇总 `report.json`。正式比较至少 7 次，报告中位数和最近秩 P95（7 次时为最大值）。`wall_ms` 是端到端耗时；`build_ms` 是构建阶段；`peak_bytes` 为工作进程峰值常驻内存；`cache_bytes` 是该场景最后使用的单个目录体积。`phases` 包括执行次数及缓存命中数等，未执行的阶段可能无字段。`mesh_task_ms` 累加各线程时间，`mesh_queue_ms` 和 `mesh_pipeline_ms` 是实际耗时，不要把包含关系或并行阶段相加。
- 脚本比较不同轮次和并发模式的 PNG 字节摘要、网格质量及失败成员。`-ReferencePngDirectory DIR` 可额外对比目录中已有的同场景 `<case>.png`。预览默认精细目标 0.05 mm，不启用 `--quick`。`complete` 只表示当前选择与源根的覆盖，`quality.met_target` 是采样误差达标情况，`verified` 是工程验证状态，三者不能互相替代。预览允许报告缺件，不能据此签收工程交付。不要将私有输入、缓存、生成的图片或原始报告提交到 Git。

## 文件工作流与计时

- 每次调用都启动新的 CLI，保留操作系统文件缓存。成功建模后用 `--save` 交替保存两个源文件，检查和改参读取上一次成功保存的源。失败不切换文件。`cliNewProcess` 单独计时，不保存源。
- `ms` 记录各操作的中位数和 P95，包含启动、源文件读取或传入、建模、请求的输出及进程退出，不含解析 JSON。`worker.*` 是 `--profile` 返回的内部计时，不与端到端耗时相加。`structured_utf8_bytes` 取同名操作首次 JSON 回执的 UTF-8 字节数。
- `requests` 只统计经过 [CLI 调用脚本](../scripts/benchmark-cli.ps1)的操作；`expected_rejections` 是预期拒绝的非法改参。其他错误立即中止。用同一硬件、运行库、输入和负载做版本对照。
- 双零件场景使用底板和机壳，覆盖完整构建、修改宽度、非法改参、STEP 和四视图 PNG 导出。批量切除另记构建、几何、验证与切除用时。`exportCheckStl`、`exportCheckExact` 独立读取导出的底板网格和精确实体，后者对照保存的源文件。
- 孔板用 `featuresCold`、`featuresRepeat` 和 `adjacency` 检验识别及邻接；导出 STEP 后再复核矩形孔组、只读参考目录与锁定摘要的距离比较。重复调用不是缓存命中测量。
- 其他回归覆盖草图诊断、投影盖板和椭圆改参、抽壳、带孔放样、变截面扫掠、路径标架、机械特征、装配位姿及运动采样。按解析体积、指定位置和碰撞帧复核，采样不表示连续验证。

## 识别回归

计时结束后，`scripts/measure-recognition.ps1` 通过本地 CLI 运行固定的合成样本。每个样本一次 `eval` 同时导出 STEP、BREP，再分别对保存的源和两个文件各调用一次 `inspect`。`recognition.requests` 包含在 `requests` 中。不同格式是同一模型的交换验证，不是独立的供应商盲测。

- `accuracy`：普通通孔及盲孔、沉孔、锪孔、凸台、三种孔组、两种槽、两种型腔及两种台阶的数量及有无不确定圆柱均符合标注的「模型 × 格式」比例。脚本遇到不匹配会在写出报告后失败。
- `by_label`：逐实体、逐类别按数量匹配，取标注和结果数量的较小值为 TP，超出为 FP，漏掉为 FN；分别统计精确率 `TP/(TP+FP)` 与召回率 `TP/(TP+FN)`。分母为零时返回 `null`。方向、尺寸、位置与逐孔对应另由 Rust 几何测试复核。
- `cylinders`：在标准组和歧义组分别统计 `uncertain` 占合并后圆柱壁的比例。交叉孔、截断、偏心、多级、两端沉头及破壁槽等反例应保留不确定证据；已验证复合孔、槽或型腔的圆柱段不算不确定。纯锥口无直壁，不应检出锪孔。

## 结构关系与局部测厚

每轮构建一块 12 孔板并保存，分别执行 `structureCold`、`structureRepeat` 两次轻量查询和 `structureFull` 完整检查，确认轻量查询未测厚、完整检查测厚有效。三次调用都要从文件重新建模。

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

打包后执行 `./scripts/soak.ps1 -Rounds 500`。每轮改变孔径、尝试一次非法改参、重新读取并检查实体，核对保存源的摘要、解析体积及固定零件。真实 Worker 故障与恢复另由 Rust 集成测试覆盖。

## 外部资产基准

打包后执行 `./scripts/benchmark-assets.ps1 -Samples 3`，读取 `target/bench/assets.json`。每轮分别放置 1、10、100 个同一 STEP 成员的实例。测量首次构建、改位姿、缓存预处理、BOM、候选试构建、正式刷新和重开验证；另测无网格布局和单共享网格预览。校验重复实例只转换一次、刷新后的尺寸及布局能力边界。

`elapsed_ms` 计入完整 CLI 调用，不含响应解析；`snapshot_ms` 包含源文件读取、摘要和临时快照写入，`source_io` 分列磁盘输入次数、字节、读取及摘要计算时间，`load` 记录转换和深检计时及次数。仅对应操作返回的字段有值。

### STEP 分区、曲面恢复与单件深检隔离

```powershell
# 使用当前文件的全局 reference 成员编号，不能用节点内的局部编号。
$env:FANSHAPE_MEMORY_MB=8192
./scripts/benchmark-pipeline.ps1 -Model $file -Jobs 1,0 -Samples 7 -Cases cold,redraw,hot,partial,deep,limited -CheckMembers $members -MemberTimeoutMs 1000
```

`deep` 逐项比较串行与并发的摘要、状态及失败码。`limited` 单独记录超时，超时不是通过凭据。`partial` 强制重绘诊断图。冷启动每轮使用全新目录，分区浏览不预热串行和工程缓存。对比实际执行次数和质量回执，不将最终图片命中与重绘混合统计。主进程与最大子进程的 RSS 是分开的峰值，并非同一时刻的进程树内存；如需总量，另行采样整个进程树。源文件、派生几何、缓存和原始报告只保留在本地。

脚本单列 `step_index_ms`、`step_parsed_entities`、`step_partition_imbalance`、子集命中/回退、`mesh_faces_short_circuited`、局部尝试、改动面、复用面、拒绝和误差分析耗时的中位数与 P95。未执行的阶段可缺失。`parse_ms` 与 `child_parse_ms` 是主进程与子进程累计时间，不要将它们相加作为总延迟。图像命中和重绘要核对相同的最终网格回执；脚本还校验 `final_mesh` 的来源以及 `rebuilt` 的独立测量证据。旧版本没有这些字段时仅用于建立对照。比较不同版本的异常场景时，不要更新黄金图来消除差异，应单独审查固定相机与自动取景的变化。

### 检查局部网格对画面的影响（开发验收）

在同一台机器上，用两个 Release 和各自空的缓存目录分别运行一次默认四视图和一次固定相机 `preview`。每次都保留默认精细策略、相同尺寸和完整可见性，不用 `--show-partial` 或 `--quick`。固定相机通过 `--preview $camera` 指定同一组 `direction`、`center`、`span` 和可选的 `up`。将四视图 `--json` 回执保存为 UTF-8。示例中的文件路径均为调用者自选的本地测试输出。

```powershell
python scripts/check-preview.py --caches old-cache new-cache --receipts old.json new.json `
  --quad old.png new.png --fixed old-fixed.png new-fixed.png --camera $camera
```

开发脚本需要 NumPy 和 Pillow；不属于 Skill 或 CLI 运行依赖。它按定义验证缓存校验和、装配索引、精确几何和普通网格，核对最终三角形总数、改变面的有向边界、其他面的坐标与逐角法线。比较解码后的 RGB 像素，仅允许变化三角形的投影包围矩形及一像素轮廓邻域内存在差异。没有几何变化时必须逐像素相同。这是保守的差分检查，不证明矩形内每一处变化都正确。新增恢复件、取景变化、多个缓存代次或候选身份不明确时应另行复核，不能直接更新基准图。
