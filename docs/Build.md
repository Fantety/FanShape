# 开发与发布

## 构建

正式构建使用 Windows x64 MSVC、Linux x64 glibc、macOS arm64 或 macOS x64 原生工具链。准备 Rust stable（含 rustfmt、Clippy）、Git、CMake 3.24+、PowerShell 7.3+。Windows 还需要 Visual Studio C++ x64、`vswhere` 和 `dumpbin`；Linux 使用 GCC、Ninja、binutils，macOS 使用 Xcode 命令行工具和 Ninja。发布清单和基准测试使用 Node.js 24，安装测试另需 npx。

在仓库根目录打开 `pwsh`。以下命令准备依赖、构建完整 Skill，并对解压后的内容执行验收：

```powershell
$env:FANSHAPE_OCCT_DIR = Join-Path $PWD 'target/occt-source-sdk'
./scripts/build-occt.ps1
$target = ((rustc -vV) -match '^host: ') -replace '^host: ',''
cargo fetch --locked --target $target
./scripts/package.ps1
```

将 `target/dist/skills/fanshape/` 整个目录复制到 Agent 的技能目录。更新时整目录替换，避免新指南搭配旧程序。只需要调试 CLI 时，将最后一步换成 `cargo build --locked --offline`，再执行 `./target/debug/fanshape doctor --json`。

`scripts/occt-source.json` 固定上游提交和源码包 SHA-256。`scripts/occt-config.cmake` 只构建建模、交换和 XCAF 所需的共享库及传递依赖，不启动图形界面。`./scripts/build-occt.ps1 -SourceOnly` 生成对应源码归档；`-Archive <归档路径>` 可离线准备 SDK。更新版本或构建参数后重新准备 SDK。不要把不同平台或不同构建配置的 SDK 混用。

### Windows 预编译 SDK（仅本地开发）

取消 `FANSHAPE_OCCT_DIR` 后运行 `./scripts/setup-occt.ps1`，其余 Cargo 命令与上面相同。此路径可使用 Windows PowerShell 5.1；找不到 `pwsh` 时，Cargo 会回退到 `powershell.exe`。发行 CI 不使用合并 SDK。

下载清单为 `scripts/occt.json`。默认缓存位于 `target/occt`。离线准备可用 `./scripts/setup-occt.ps1 -Archive D:\cache\occt-combined-release-no-pch.zip`，会核对 ZIP 的 SHA-256 并解开嵌套包。也可设置 `$env:FANSHAPE_OCCT_DIR = 'D:\sdk\occt-combined'` 指向已核验的解压根目录，包含 `opencascade-8.0.2-vc14-64` 与 `3rdparty-vc14-64` 两个子目录。外部目录由提供者保证来源，编译时另外检查 OCCT 版本。离线构建还需要本地 Cargo 缓存。

## 分层及执行

`fanshape-lang` 将声明解析成带位置的表达式，按命名引用递归求值并缓存，当前求值栈用于发现循环。[操作注册表](../crates/fanshape-lang/src/registry.rs) 每个操作声明一次参数顺序、类型、是否必填、互斥组及结果类型，求值器与 `spec` 共用。`Feature` 表示需要管道输入并产生实体；`OneOf` 表示组内恰好指定一项。`fanshape-core` 用已求值的表达式比较各个命名零件，重建变化项。每个零件最多保留前 64 个已求值几何节点，缓存键包括输入、工具依赖、参数和进入节点时的标签绑定。[几何比较](../crates/fanshape-core/src/build/dependencies.rs)忽略调用与函数指令的行号；诊断、查询和依赖来源始终使用本次编译的表达式与引用图。候选缓存随成功修订一起替换。缓存命中按冷启动等价成本计费，避免 Worker 重放绕过预算。`fanshape-inspect` 负责设计校验，`fanshape-render` 负责 CPU 光栅化及 STL。

`fanshape-kernel` 以一个 `Kernel` trait、关联句柄类型及 `Op` 枚举定义几何边界。`fanshape-occt` 相对程序位置构造绝对路径，加载 `forge_occt.dll`、`libforge_occt.so` 或 `libforge_occt.dylib`，拥有本会话的句柄，跨会话传递会失败。`native/occt-bridge` 内部持有 OCCT 对象，负责 C++ 异常转换、原生内存回收与 B-Rep 运算。`forge_v2` 传递带版本和大小的请求、统一的 `TolerancePolicy`、结果类别、状态和警告。操作编号定义在 `native/occt-bridge/include/operations.inc`，仅在末尾追加。保留 `forge_v1` 供旧调用方使用，新程序须配套新版共享库。

[原生桥](../native/occt-bridge/src/bridge.cpp) 保留两个 ABI 入口，V1 在边界转换操作名，V2 直接分发编号。`operations.cpp`、`inspection.cpp`、`topology.cpp`、`overlay.cpp` 和 `sections.cpp` 分别编译。Rust 的操作枚举由同一份 `operations.inc` 生成。[适配器](../crates/fanshape-occt/src/bridge.rs) 把状态码转换为 `KernelErrorKind`，核心的 [diagnostic.rs](../crates/fanshape-core/src/diagnostic.rs) 将其映射为业务错误码，诊断文案不参与分类。

[会话](../crates/fanshape-core/src/session.rs) 将构建、检查、历史和导出分开处理。[查询目录](../crates/fanshape-core/src/query/catalog.rs)统一种类、作用域和错误提示，字段约束仍由 `Query` 在入口解析。设计与外部文件共用几何查询逻辑。`Request` 与 `Response` 是进程内部协议，不是公开工具 JSON。正式构建、历史恢复、试算与 Worker 重放共用[不可变构建输入](../crates/fanshape-core/src/session/build.rs)：源文本、锁定依赖路径和内部规则。执行模式、计时及额外证据只属于本次请求。打包只做隔离冷建复验，资产差异试算才另取接口和特征。监督进程和会话用相同判据核对回执类别、零件、校验、重建列表、资产身份和请求的证据。只有成功提交才能替换重放输入，清空设计会清除它。会话将当前源和类型化摘要一起替换；历史和检查点保存源、基准目录和按摘要共享的临时依赖快照引用，不保存内核句柄。主进程核对字节并按修订持有快照，隔离 Worker 只接收路径；候选试构建与布局请求不更新恢复源。最后一个引用释放时清理字节。只读工具输出不用于恢复模型状态。

[候选场景](../crates/fanshape-core/src/build/world.rs)求解装配，把原生定义和外部叶放入同一张世界坐标实体表。先在候选表上执行验收并核对所需位姿，再一次性替换引擎状态。查询、干涉和导出读取已提交的表。[变更回执](../crates/fanshape-core/src/session/delta.rs)从两份完整报告提取事实，再按 `set` 或 `patch` 投影；截断不影响内部证据。非装配 `set` 为兼容旧调用仍返回全部验证。

会话发布修订后才执行[交付](../crates/fanshape-core/src/session/export.rs)。缓存、打包与各输出文件独立记录结果；交付失败不回滚设计，不重做已提交的编辑。文件与整个设计之间没有跨目标原子性保证。

精确测量关闭三角网格路径。渲染网格的线性偏差设为 0.05 mm。选择器数值相等使用 10⁻⁶ 的绝对容差。回归比较基础尺寸的绝对误差 0.001 mm 和面积、体积的相对误差 10⁻⁶。

对平面、圆柱面和锥面取修剪边的极值。其他曲面在边界不能证明包围盒极值时，复核外部支撑面至实体的最小距离。质量属性使用自适应积分，双曲率曲面、低体积占比或误差估计异常时，在实际修剪域上分段求积并补偿参数曲线与公共边的差异。相邻阶数的结果须收敛。`volume_error` 和 `area_error` 是数值估计，不能替代独立几何验证。

提交前检查单实体、重复引用、游离拓扑、边使用次数、壳闭合、B-Rep 有效性、自交和测量一致性。机械加工另检查入口、刀具残留、盲切底面与沉孔台肩。相互分离的切削实例最多每 32 个合并处理，重叠风险较高时按顺序计算。每个零件最多展开 4096 个几何表达式，另有 32768 个成本单位，包含原生操作、输入数量、阵列实例和拓扑规模。

每次 CLI 调用创建独立的 `Session`。主进程保存源文件和修订，在同一可执行程序的隐藏子进程内运行建模。双方通过 Windows 两条匿名管道（只继承预连接句柄，子进程输入收请求、私有错误句柄发回执、标准输出丢弃以隔离原生进度信息）或 Unix socket pair 传递带序号和长度的 JSON 分块（每块至多 256 KiB，空块结束，单条消息累计不超过进程内存预算的一半），不占用 CLI 标准输出。Windows Job Object 限制私有提交内存，Linux 的 `RLIMIT_AS` 限制虚拟地址空间，macOS 每 50 ms 检测 Worker 常驻内存并在超限时退出（不是硬性分配上限）。默认 16384 MiB。用 `FANSHAPE_MEMORY_MB` 指定 128 至 65536 MiB，超出范围使用默认值。无法建立限制时返回 `E_KERNEL`。每次请求默认限时 30 分钟，可用环境变量 `FANSHAPE_TIMEOUT_MS` 调整。全局选项 `--budget policy.json` 可按字段覆盖环境，详见[资源预算](Agent.md#装配规模与资源预算)。子进程异常或超时会触发恢复，重放最后提交的源。失败请求交由调用方处理。进程隔离用于故障恢复，文件访问仍使用当前系统账户。

用 PowerShell 7.3+ 运行 `./scripts/benchmark-assembly.ps1 -Samples 7`，默认使用本机 Release CLI，可传 `-Cli`、`-Budget`。每个样本都创建新进程，在 `target/bench` 的独立目录记录构建及端到端耗时中位数、P95、工作进程构建阶段峰值常驻内存和定义复用数。覆盖 100 至 12000 次重复放置、万件带孔紧固件、千个不同定义、万条配合、百活动刚体和 100×100 刚性模块。默认再做一次万件空间查询、BOM、布局缓存、五种输出、OBJ、交换文件回读及整组导入；只测构建用 `-BuildOnly`。样本规模不是新的产品上限。

## 外部资产回归

`cargo test --offline -p fanshape-cli --test workflow assets::` 使用实际 CLI 与引擎会话、OCCT、临时文件和隔离进程测试升级、失败恢复、跨项目迁移、刚性层级、运动、只读投影、BOM 和轻量布局。另跑 `reference::` 的混合拓扑样例。`tests/verify.ps1` 对解压后的 Skill 包执行目录迁移、独立 STEP 回读和布局预览。锁定示例的换行由 `.gitattributes` 固定；更改 `examples/locating-unit.iforge` 后须显式重算父文件摘要。见[外部资产基准](../benchmarks/README.md#外部资产基准)。

## 回归与打包

```powershell
cargo fmt --all -- --check
cargo clippy --locked --offline --workspace --all-targets -- -D warnings
cargo test --locked --offline --workspace
.\scripts\package.ps1
$env:FANSHAPE_NO_UPDATE_CHECK = '1'  # 避免版本查询和提醒干扰基准计时与输出字节数
.\scripts\benchmark.ps1 -Samples 7
.\scripts\soak.ps1 -Rounds 500
```

`crates/fanshape-occt/tests/geometry.rs` 验证解析体积、面积、尺寸、精确交换与三角化隔离。`crates/fanshape-core/tests/designs.rs` 覆盖工作面、剖切、阵列、机械特征、异常几何和缓存。`crates/fanshape-core/tests/inspection.rs` 复核邻接、拆分壁、孔组与反例，以及从 STEP 轴段尺寸生成支座。`crates/fanshape-cli/tests/workflow.rs` 启动真实进程，复核 CLI 与引擎会话查询、配套板设计和文件恢复，并定向结束测试自身的 Worker 验证故障恢复。识别统计与成本基准见源码仓库 `benchmarks/README.md`。

### 发布产物

`./scripts/package.ps1` 只构建离线 Skill 与配套源码包。脚本执行工作区回归、Release 编译、`doctor` 及独立解压验收。开发中用 `./scripts/package.ps1 -CheckOnly` 完成相同检查而不替换 `target/dist` 中的历史压缩包和安装目录。基准与压力测试是可选的 Windows 开发工具，不是安装依赖。

- `target/dist/FanShape-<版本>-<平台>-skill.zip`（Windows）或 `.tar.gz`（Unix，保留可执行权限），另有同名 `.sha256`；`target/dist/skills/fanshape` 可直接复制。
- `FanShape-<版本>-source.zip` 是独立的项目源码快照，包含构建所需文件、文档和图标。`OCCT-8.0.2-source.tar.gz` 是单独的上游归档，两者均不嵌入 Skill。
- `manifest.json` 列出 `kind`、相对入口 `cli`、`platform`、`libraries` 和文件哈希。Skill 的 CLI 位于 `bin/`。其旁 `runtime/libraries.txt` 列出 `runtime/bin/` 的共享库。Windows 自带 CRT，Linux 使用 `$ORIGIN`，macOS 使用 `@loader_path`，调整后逐个本地签名；没有 Developer ID 公证。
- [Skill 交付要求](AgentInterfaces.md)：`tests/verify.ps1 -Package <解压后的 fanshape 目录>` 验收实际包，验收脚本不进入产品。Linux 需 glibc，不支持 musl。
- Skill 的 `agents/`、`references/`、`assets/`、`scripts/` 来自 `skills/fanshape/`。源码包不含仓库生成的 `bin/`，可指定本地 CLI。仓库中的少量示例副本与 `examples/` 按字节核对；离线版还会补齐其他示例、语法和当前平台运行库。编辑示例时保持两处一致。更新 0.4.x 兼容范围时同步修改入口、版本检查和安装说明。
- 运行 `./tests/skill.ps1` 检查仓库技能目录；`./tests/skill.ps1 -Directory target/dist/skills/fanshape -Bundled` 检查发行目录的路径、资源闭合和文件工作流。两者均为离线项目检查，不代替官方 `skills-ref validate <目录>`。
- 实际运行时清除 SDK 和动态库环境变量，检查 `doctor --json`、全部样例和导出回读、连续文件编辑、失败保护、装配和批量交付。结果写入 `target/acceptance/skill/`。

### 安装和发布测试

- `node tests/skill-install.mjs` 在三个干净项目中分别安装纯源码版、带当前平台运行库的仓库版和完整离线版，检查资源、程序解析、增量编辑与 STEP 回读。安装器通过 npx 获取；日常使用 Skill 不需要 Node.js。
- `node tests/release.mjs` 用四平台模拟归档离线检查发布清单和仓库运行库布局，拒绝缺件、校验失败、版本不符或残留文件。需要 `tar`，Unix 另需 `zip` 和 `unzip`。`node --test tests/agent-benchmark.mjs tests/reconstruction.mjs` 用真实 CLI 跑固定评分样例。

### 仓库 Skill 同步

推送到 `master` 或手动运行 **Build and sync Skill binaries**（`skill-bin.yml`）会调用 `ci.yml` 的四平台构建。仅默认分支上的 `sync` 任务有写权限。它复用本次运行的 `native-*` 产物，用 `node scripts/release.mjs skill-bin <版本>` 核对摘要，提取程序、运行库和许可证，在 `skills/fanshape/bin/` 下按平台生成独立目录：

- `windows-x64/fanshape.exe`
- `linux-x64/fanshape`（glibc）
- `macos-arm64/fanshape`（Apple Silicon）
- `macos-x64/fanshape`（Intel）

每个平台的 `manifest.json` 以所在目录为基准。四端全部通过后一次提交，删除不再需要的文件。分支已前进或文件未变化时跳过。聚合平台应抓取同步完成的提交并保留 Unix 执行位。PR、手动运行 **Native CI** 和标签发布不会写回。仓库规则须允许 `github-actions[bot]` 用 `GITHUB_TOKEN` 推送默认分支；若被拒绝，调整规则后在默认分支重跑。不要手动提交本地构建产物。

### GitHub Actions 发布

1. 更新根目录 Cargo.toml 和 Cargo.lock 中的版本，维护中英文下载链接与发布说明。标签必须为对应的 `vX.Y.Z`。
2. 标签推送后，四个原生构建任务分别验收 Skill。`scripts/release.mjs stage` 只选择本平台的 Skill 包；Linux 任务还提供 FanShape 源码包和与动态库匹配的原版 OCCT 源码。构建配置随 FanShape 源码分发。
3. `collect` 复核每个平台的文件清单和摘要，核对 OCCT 源码摘要，生成总清单 SHA256SUMS。发布任务先上传草稿，核对远端资产和 SHA-256 后才公开。
4. 标签构建已成功但尚未公开时，从默认分支手动运行 release.yml，指定原标签构建的 `source_run`。工作流先检查原始运行、提交和四端结果，再取回该次构建的文件，不用本地目录补件。
