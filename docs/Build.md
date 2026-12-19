# 开发与发布

## 构建

源码构建目标是 Windows x64 MSVC。准备 Rust 2024 Edition 工具链、Visual Studio C++ x64 工具、CMake 3.24 或以上、Windows PowerShell 5.1 或 PowerShell 7.2 及以上。Cargo 构建若找不到 `pwsh`，会退回 `powershell.exe` 运行 `runtime.ps1`。只有基准和压力测试脚本要求 PowerShell 7.2 及以上。`runtime.ps1` 用 `vswhere` 和 `dumpbin` 查找传递依赖。首次联网可在项目根目录运行下列命令。

```powershell
.\scripts\setup-occt.ps1
cargo fetch --locked --target x86_64-pc-windows-msvc
cargo build --locked --offline
.\target\debug\induforge.exe doctor --json
```

下载清单为 `scripts/occt.json`。默认缓存位于 `target/occt`。离线准备可用 `./scripts/setup-occt.ps1 -Archive D:\cache\occt-combined-release-no-pch.zip`，会核对 ZIP 的 SHA-256 并解开嵌套包。也可设置 `$env:INDUFORGE_OCCT_DIR = 'D:\sdk\occt-combined'` 指向已核验的解压根目录，包含 `opencascade-8.0.2-vc14-64` 与 `3rdparty-vc14-64` 两个子目录。外部目录由提供者保证来源，编译时另外检查 OCCT 版本。离线构建还需要本地 Cargo 缓存。

## 分层及执行

`induforge-lang` 将声明解析成带位置的表达式，按命名引用递归求值并缓存，当前求值栈用于发现循环。[操作注册表](../crates/induforge-lang/src/registry.rs) 每个操作声明一次参数顺序、类型、是否必填、互斥组及结果类型，求值器与 `spec` 共用。`Feature` 表示需要管道输入并产生实体；`OneOf` 表示组内恰好指定一项。`induforge-core` 用已求值的表达式比较各个命名零件，重建变化项。每个零件最多保留前 64 个已求值几何节点，缓存键包括输入、工具依赖、参数、行号和进入节点时的标签绑定。候选缓存随成功修订一起替换。缓存命中按冷启动等价成本计费，避免 Worker 重放绕过预算。`induforge-inspect` 负责设计校验，`induforge-render` 负责 CPU 光栅化及 STL。

`induforge-kernel` 以一个 `Kernel` trait、关联句柄类型及 `Op` 枚举定义几何边界。`induforge-occt` 通过绝对路径加载 `forge_occt.dll`，拥有本会话的句柄，跨会话传递会失败。`native/occt-bridge` 内部持有 OCCT 对象，负责 C++ 异常转换、原生内存回收与 B-Rep 运算。`forge_v2` 传递带版本和大小的请求、统一的 `TolerancePolicy`、结果类别、状态和警告。操作编号定义在 `native/occt-bridge/include/operations.inc`，仅在末尾追加。保留 `forge_v1` 供旧调用方使用，新程序须配套新版 DLL。

[原生桥](../native/occt-bridge/src/bridge.cpp) 保留两个 ABI 入口，V1 在边界转换操作名，V2 直接分发编号。`operations.cpp`、`inspection.cpp`、`topology.cpp`、`overlay.cpp` 和 `sections.cpp` 分别编译。Rust 的操作枚举由同一份 `operations.inc` 生成。[适配器](../crates/induforge-occt/src/bridge.rs) 把状态码转换为 `KernelErrorKind`，核心的 [diagnostic.rs](../crates/induforge-core/src/diagnostic.rs) 将其映射为业务错误码，诊断文案不参与分类。

[会话](../crates/induforge-core/src/session.rs) 将构建、检查、历史和导出分开处理。`Query` 在工具入口解析，设计与外部文件共用几何查询逻辑。`Request` 与 `Response` 是进程内部协议，不是公开工具 JSON。监督进程先核对响应类别，构建成功时还核对 `BuildReport` 中的零件、校验和重建列表，再更新重放源。会话将当前源和类型化摘要一起替换；历史和检查点只保存源快照，不保存内核句柄。只读工具输出不用于恢复模型状态。

精确测量关闭三角网格路径。渲染网格的线性偏差设为 0.05 mm。选择器数值相等使用 10⁻⁶ 的绝对容差。回归比较基础尺寸的绝对误差 0.001 mm 和面积、体积的相对误差 10⁻⁶。

对平面、圆柱面和锥面取修剪边的极值。其他曲面在边界不能证明包围盒极值时，复核外部支撑面至实体的最小距离。质量属性使用自适应积分，双曲率曲面、低体积占比或误差估计异常时，在实际修剪域上分段求积并补偿参数曲线与公共边的差异。相邻阶数的结果须收敛。`volume_error` 和 `area_error` 是数值估计，不能替代独立几何验证。

提交前检查单实体、重复引用、游离拓扑、边使用次数、壳闭合、B-Rep 有效性、自交和测量一致性。机械加工另检查入口、刀具残留、盲切底面与沉孔台肩。相互分离的切削实例最多每 32 个合并处理，重叠风险较高时按顺序计算。每个零件最多展开 4096 个几何表达式，另有 32768 个成本单位，包含原生操作、输入数量、阵列实例和拓扑规模。

CLI 和 MCP 共用 `Session`。主进程保存源文件和修订，在同一可执行程序的隐藏子进程内运行建模。双方通过已连接的本地 Windows 命名管道传递长度前缀 JSON 帧。几何进程通过 Windows Job Object 限制私有提交内存，默认 2048 MiB。用 `INDUFORGE_MEMORY_MB` 指定 128 至 65536 MiB，超出范围使用默认值。无法建立限制时返回 `E_KERNEL`。每次请求默认限时 60 秒，可用环境变量 `INDUFORGE_TIMEOUT_MS` 调整。子进程异常或超时会触发恢复，重放最后提交的源。失败请求交由调用方处理。进程隔离用于故障恢复，文件访问仍使用当前 Windows 账户。

## 回归与打包

```powershell
cargo fmt --all -- --check
cargo clippy --locked --offline --workspace --all-targets -- -D warnings
cargo test --locked --offline --workspace
.\scripts\package.ps1
.\scripts\benchmark.ps1 -Samples 7
.\scripts\soak.ps1 -Rounds 500
```

`crates/induforge-occt/tests/geometry.rs` 验证解析体积、面积、尺寸、精确交换与三角化隔离。`crates/induforge-core/tests/designs.rs` 覆盖工作面、剖切、阵列、机械特征、异常几何和缓存。`crates/induforge-core/tests/inspection.rs` 复核邻接、拆分壁、孔组与反例，以及从 STEP 轴段尺寸生成支座。`crates/induforge-cli/tests/workflow.rs` 启动真实进程，复核 CLI/MCP 查询、配套板设计和工具清单大小，并定向结束测试自身的 Worker 验证故障恢复。识别统计与成本基准见源码仓库 `benchmarks/README.md`。

### 发布产物

在源码根目录运行 `.\scripts\package.ps1`，默认 `-Package All`。只需要某一种发行布局时，使用 `-Package Skill` 或 `-Package Portable`。脚本从 Cargo 读取版本，离线运行工作区测试、一次 Release 编译和 `doctor`，然后在 `target/dist` 的新临时目录里组包。不会向源码模板或用户的 skills 目录写入二进制文件。

| `target/dist/` 下的产物（以 0.1.0 为例） | 生成选项 | 用途 |
|---|---|---|
| `InduForge-0.1.0-windows-x64.zip` | All / Portable | 便携 CLI，保留版本目录和根目录 `induforge.exe` |
| `InduForge-0.1.0-windows-x64-skill.zip` | All / Skill | 单一顶层 `induforge/`，解压即可安装 |
| `skills/induforge/` | All / Skill | 已解压验收的完整 Skill，可直接复制；下次构建会替换此目录 |
| `InduForge-0.1.0-source.zip` | All / Skill | 与 Skill 内 `source.zip` 相同的项目源码快照 |

每个 ZIP 另有同名 `.zip.sha256`。两个二进制包共用 `runtime/dlls.txt` 指定的依赖、Rust 依赖许可证、示例、手册和验收脚本。`manifest.json` 记录包类型 `kind`、相对入口 `cli`、构建版本、DLL 列表、文件大小及 SHA-256。启动前需要的 CRT 与可执行文件放在一起，原生桥按可执行文件位置加载私有运行库，不能把 EXE 单独移走。

```text
induforge/
├─ SKILL.md
├─ bin/
│  ├─ induforge.exe
│  ├─ VCRUNTIME140.dll
│  └─ runtime/  (dlls.txt、bin/forge_occt.dll 和传递依赖)
├─ docs/  examples/  grammar/  licenses/
├─ README.md  mcp-config.example.json
├─ manifest.json  verify.ps1
└─ source.zip
```

`source.zip` 按源码目录和文件类型收集当前工作区的 Cargo 清单与锁文件、Rust 和 C++ 源码、构建脚本、测试、基准、Skill 模板及使用材料，不包含 Git 历史、`target/`、SDK、Cargo 缓存或发布二进制。需要重建时将其解压到单独的工作目录，按本文开头的步骤准备依赖。源码中的 `scripts/package-lib.ps1` 负责文件选择，新增源码类型或资源目录时应同步检查该清单。

每种二进制布局都从自己的 ZIP 解压，在缩减 PATH、清除 SDK 环境变量后运行 `verify.ps1`。验收覆盖包结构与哈希、CLI 版本与 `spec`、隔离 Worker、全部示例的检查与导出、参数回读及 MCP 事务。模型分别保存在 `target/acceptance/portable` 和 `target/acceptance/skill`。Skill 还会解开内附源码并离线检查 Cargo 工作区；从 Git 仓库打包且 Git 可用时，额外检查项目目录内已跟踪的文件是否遗漏。所选包全部验收通过后才发布。

## 独立 Windows 离线验收

准备没有开发工具、CAD 和 Python 的全新 Windows x64 主机，断开网络，仅复制 ZIP 和校验文件。用系统 PowerShell 在包含这两个文件的目录执行以下命令。

```powershell
$zip = 'InduForge-0.1.0-windows-x64.zip'
$expected = ((Get-Content -Encoding UTF8 "$zip.sha256" -Raw) -split '\s+')[0]
if ((Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash -ne $expected) { throw 'SHA-256 mismatch' }
Expand-Archive -LiteralPath $zip -DestinationPath .\check
.\check\InduForge-0.1.0-windows-x64\verify.ps1
```

验收 Skill 时将 `$zip` 改成 `InduForge-0.1.0-windows-x64-skill.zip`，最后一步改为 `.\check\induforge\verify.ps1`。请使用新的解压目录，避免旧版 DLL 混入。记录系统版本、程序返回码和所有 `PASS` 输出。开发机解压测试仍可访问系统文件和已安装的系统运行库，干净主机验收需要单独记录。
