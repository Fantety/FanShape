# 开发与发布

## 构建

正式构建使用 Windows x64 MSVC、Linux x64 glibc、macOS arm64 或 macOS x64 原生工具链。准备 Rust stable（含 rustfmt、Clippy）、Git、CMake 3.24+、PowerShell 7.2+。Windows 还需要 Visual Studio C++ x64、`vswhere` 和 `dumpbin`；Linux 使用 GCC、Ninja、binutils，macOS 使用 Xcode 命令行工具和 Ninja。仅打 npm 包与进行安装测试时需要 Node.js 24 及 npm。

在仓库根目录打开 `pwsh`，运行：

```powershell
$env:FANSHAPE_OCCT_DIR = Join-Path $PWD 'target/occt-source-sdk'
./scripts/build-occt.ps1
$target = ((rustc -vV) -match '^host: ') -replace '^host: ',''
cargo fetch --locked --target $target
cargo build --locked --offline
./target/debug/fanshape doctor --json
```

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

CLI 和 MCP 共用 `Session`。主进程保存源文件和修订，在同一可执行程序的隐藏子进程内运行建模。双方通过 Windows 本地命名管道或 Unix socket pair 传递长度前缀 JSON 帧，不占用 MCP 标准输出。Windows Job Object 限制私有提交内存，Linux 的 `RLIMIT_AS` 限制虚拟地址空间，macOS 每 50 ms 检测 Worker 常驻内存并在超限时退出（不是硬性分配上限）。默认 2048 MiB。用 `FANSHAPE_MEMORY_MB` 指定 128 至 65536 MiB，超出范围使用默认值。无法建立限制时返回 `E_KERNEL`。每次请求默认限时 60 秒，可用环境变量 `FANSHAPE_TIMEOUT_MS` 调整。子进程异常或超时会触发恢复，重放最后提交的源。失败请求交由调用方处理。进程隔离用于故障恢复，文件访问仍使用当前系统账户。

## 外部资产回归

`cargo test --offline -p fanshape-cli --test workflow assets::` 使用实际 CLI/MCP、OCCT、临时文件和隔离进程测试升级、失败恢复、跨项目迁移、刚性层级、运动、只读投影、BOM 和轻量布局。另跑 `reference::` 的混合拓扑样例。`tests/verify.ps1` 对解压后的两个发行包执行目录迁移、独立 STEP 回读和布局预览。锁定示例的换行由 `.gitattributes` 固定；更改 `examples/locating-unit.iforge` 后须显式重算父文件摘要。见[外部资产基准](../benchmarks/README.md#外部资产基准)。

## 回归与打包

```powershell
cargo fmt --all -- --check
cargo clippy --locked --offline --workspace --all-targets -- -D warnings
cargo test --locked --offline --workspace
.\scripts\package.ps1
.\scripts\benchmark.ps1 -Samples 7
.\scripts\soak.ps1 -Rounds 500
```

`crates/fanshape-occt/tests/geometry.rs` 验证解析体积、面积、尺寸、精确交换与三角化隔离。`crates/fanshape-core/tests/designs.rs` 覆盖工作面、剖切、阵列、机械特征、异常几何和缓存。`crates/fanshape-core/tests/inspection.rs` 复核邻接、拆分壁、孔组与反例，以及从 STEP 轴段尺寸生成支座。`crates/fanshape-cli/tests/workflow.rs` 启动真实进程，复核 CLI/MCP 查询、配套板设计和工具清单大小，并定向结束测试自身的 Worker 验证故障恢复。识别统计与成本基准见源码仓库 `benchmarks/README.md`。

### 发布产物

`./scripts/package.ps1` 默认 `-Package All`，也支持 `Skill` 或 `Portable`。脚本执行工作区回归、Release 编译、`doctor` 及独立解压验收。开发中用 `./scripts/package.ps1 -CheckOnly` 完成相同检查而不替换 `target/dist` 中的历史压缩包和安装目录。基准与压力测试是可选的 Windows 开发工具，不是安装依赖。

- `target/dist/FanShape-<版本>-<平台>[-skill].zip`（Windows）或 `.tar.gz`（Unix，保留可执行权限），另有同名 `.sha256`；`target/dist/skills/fanshape` 可直接复制。
- `FanShape-<版本>-source.zip` 是独立的项目源码快照，仅包含重建和使用所需文件。`OCCT-8.0.2-source.tar.gz` 是单独的上游归档，两者均不嵌入 Skill。
- `manifest.json` 列出 `kind`、相对入口 `cli`、`platform`、`libraries` 和文件哈希。便携版 CLI 在根目录，Skill 位于 `bin/`。其旁 `runtime/libraries.txt` 列出 `runtime/bin/` 的共享库。Windows 自带 CRT，Linux 使用 `$ORIGIN`，macOS 使用 `@loader_path`，调整后逐个本地签名；没有 Developer ID 公证。
- [独立性要求](AgentInterfaces.md)：打包分别解压到暂存目录，用仓库里的 `tests/verify.ps1 -Package <解压根目录>` 验收，不把验收脚本放入产品。验收通过的便携版同步保留为 `target/dist/portable`；只有它提供 npm 服务端的原生运行文件。完整包只需要系统基础运行库，Linux 不支持 musl。
- Skill 的 `agents/`、`references/`、`assets/`、`scripts/` 来自 `skills/fanshape/`，可在不打包的情况下指定本地 CLI。仓库中的少量示例副本与 `examples/` 按字节核对；离线版还会补齐其他示例、语法和平台运行库。编辑示例时保持两处一致。更新 0.3.x 兼容范围时同步修改入口、版本检查和安装说明。
- 运行 `./tests/skill.ps1` 检查仓库技能目录；`./tests/skill.ps1 -Directory target/dist/skills/fanshape -Bundled` 检查发行目录的路径、资源闭合和协议隔离。两者均为离线项目检查，不代替官方 `skills-ref validate <目录>`。
- 实际运行检查：清除 SDK 和动态库环境变量，分别执行 `doctor --json`、全部样例和导出回读。Skill 额外用纯 CLI 做连续文件编辑、故障恢复、装配和批量交付；便携包单独验证标准输入输出协议、工具发现、修订保护、回滚与交付。验收结果写入 `target/acceptance/` 下独立目录。

### npm 与安装测试

`./scripts/package.ps1 -Package Portable` 通过后即可运行 `node scripts/npm.mjs` 和 `node tests/npm-smoke.mjs`。平台依赖直接携带 `bin/` 和 `licenses/`。测试通过临时项目、空 npm 缓存和本地 `.tgz` 验证离线安装、独立 MCP 启动、交互、退出及 STEP 导出，无需任何 Skill 目录。`-Package Skill` 通过后另运行 `node tests/skill-install.mjs`，使用固定版本的 Skills CLI（可能联网），分别安装仓库目录和完整发行目录，验证资源、版本、程序诊断与建模。仅 Linux 发布构建先运行 `./scripts/build-occt.ps1 -SourceOnly` 并使用 `node scripts/npm.mjs --source`，生成公共入口、对应源码和 Linux 平台包。其他平台只汇总各自的原生依赖。

`node tests/release.mjs` 使用临时文件与内存中的模拟 registry 离线检查四端产物汇总、缺失或损坏的包、版本冲突、发布顺序及中断后重试。它不运行 `npm publish`，也不需要令牌。

### GitHub Actions 发布

1. PR、推送 `master` 和手动运行 **Native CI** 都会并行构建四个平台，不发布。可下载 `native-<平台>` 的 Actions artifact 验收。SDK 缓存键包含目标、编译器、OCCT 固定信息和 CMake 配置。
2. 仅发布 GitHub 安装包时，将仓库 Actions 变量 `SKIP_NPM` 设为 `true`，无需 npm 凭据。若启用 npm，首发之前在 GitHub Actions Secrets 中配置短期、允许创建公开包和自动发布的 npm granular token `NPM_TOKEN`。勿写入仓库。确认 npm 包名可用、第三方材料和分发权限；即使 GitHub 仓库私有，npm 产物也将公开。
3. 在工作区根 `Cargo.toml` 更新版本，同步 `Cargo.lock` 和中英文 README 下载链接。CLI、MCP、Skill 清单和 npm 包共用工作区版本。合入并验证后推送对应 `vX.Y.Z` 标签，例如 `git tag v0.2.2`、`git push origin v0.2.2`。建议通过仓库规则限制版本标签的创建与修改。只有匹配 Cargo 版本的标签能发布。
4. `release.yml` 等待四端 CI 通过，汇总并校验所有文件。先上传 GitHub Release 草稿，比对远端资产与本地 SHA-256，完全一致才公开。之后若启用 npm，按顺序发布 `fanshape-occt-source`、四个平台包（见 `npm/platforms.json`）和 `fanshape-mcp`，由四台新 Runner 验证 `npx -y fanshape-mcp@<版本>`。npm 失败不会撤回 GitHub Release。npm 不支持跨包原子发布；发布中断时优先在原运行中选择 **Re-run failed jobs**，复用相同产物。已存在的版本必须与本地 SHA-512 integrity 一致，冲突时停止，不能覆盖或盲目重打标签。
5. 首发成功后分别在六个 npm 包的 Trusted Publisher 中选择 GitHub Actions，设置组织或用户 `Fantety`、仓库 `FanShape`、工作流 `release.yml`、允许直接 publish，不指定 Environment。移除 GitHub Secret 并在 npm 撤销临时令牌。之后由发布任务使用 OIDC，只有公开仓库启用 provenance。详见 [npm 可信发布](https://docs.npmjs.com/trusted-publishers/)。

**仅补发 GitHub Release**：如果原标签已通过全部构建但未公开安装包，在默认分支执行 `gh workflow run release.yml --ref master -f source_run=<原发布运行数字 ID>`。只接受本仓库已结束的 `release.yml` 标签推送，核对原任务、标签 SHA、默认分支历史和 Cargo 版本，使用未过期的四份原始 `native-*` artifact，不重编、不改标签、不发布 npm。已有同名资产若校验不一致会停止。

**发布后暂时查不到版本**：`npm publish` 成功返回后，[npm 发布前扫描](https://github.blog/changelog/2026-07-28-npm-publish-time-malware-scanning-and-dual-use-metadata/) 可能仍未完成。脚本对每个已上传的包最多等待 20 分钟，只重试读取，不重试上传。重跑时如果目标版本暂时返回 404，但 npm 的 `latest` 仍是首发占位版本 `0.0.0-stage` 或已指向目标版本，也会等待。只有目标版本的 `dist.integrity` 与原始 `.tgz` 的 SHA-512 一致才继续。

若超时，请用 `npm view <包名>@<版本> dist.integrity --registry=https://registry.npmjs.org/` 对照原构建日志；若仍只有占位版本，检查 npm 的处理状态和通知。确认原包可见且校验一致后，在原运行中选择 **Re-run failed jobs**，不要重建或移动标签。[重跑使用原标签提交](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/re-run-workflows-and-jobs)，不会应用之后修改的发布脚本。

通过 `npm pack fanshape-occt-source@<版本>` 可获取与平台包对应的 OCCT 源码和编译配置。FanShape 采用 MIT，OCCT 为 LGPL 2.1 加 Open CASCADE Exception；可替换 ABI 兼容的库，校验只在验收时进行。参见[第三方声明](../licenses/README.md)。
