# InduForge 0.1.0

InduForge 在 Windows x64 上将 UTF-8 ForgeScript 源文件重建为精确机械实体。Rust 管理参数、特征、事务和 Agent 接口，通过 C++17 C ABI 动态调用 Open CASCADE Technology 8.0.2。建模、检查和导出均可在无桌面环境离线进行，无需安装 FreeCAD、Python 或 OCCT SDK。

## 直接使用 Agent Skill

下载 `InduForge-0.1.0-windows-x64-skill.zip`，将 ZIP 中唯一的 `induforge/` 文件夹放进 Agent 的 skills 目录。**复制整个目录，不要只复制 `SKILL.md`**。本地开发可执行 `.\scripts\package.ps1 -Package Skill`，然后直接复制 `target/dist/skills/induforge`。源码仓库中的 `skills/induforge` 只是构建模板。

Skill 自带 CLI、OCCT 运行库和手册，不需要另外安装 CLI、修改 PATH 或配置 MCP。从可写的模型工作目录运行，示例中的 `$skill` 替换为实际安装路径：

```powershell
$skill = 'C:\path\to\skills\induforge'
$cli = Join-Path $skill 'bin\induforge.exe'
& $cli doctor --json
& $cli eval (Join-Path $skill 'examples\plate.iforge') --out plate.step --out plate.png --json
```

若需要重新构建，另行解压 Skill 根目录中的 `source.zip`，按[开发与发布](docs/Build.md)准备工具链和 SDK。直接建模无需解压源码。

## 从便携包开始

解压整个 ZIP，在 `induforge.exe` 所在目录打开 PowerShell。保留旁边的运行库和 `runtime` 目录。

```powershell
.\induforge.exe doctor --json
.\induforge.exe eval examples\plate.iforge --out plate.step --out plate.png
.\induforge.exe eval examples\plate.iforge --set width=160 --save plate-v2.iforge --out plate-v2.step
.\induforge.exe inspect plate-v2.iforge --json
.\induforge.exe lint plate-v2.iforge
.\induforge.exe spec --topic features
```

`doctor` 在隔离的几何进程中做精确差集，用解析公式校验体积、尺寸和实体数，再分别写出和读回 STEP、BREP。可用 `./verify.ps1` 校验包内文件和示例工作流，结果保存在独立临时目录。运行可执行程序本身无需 PowerShell。

## 编写模型

```text
param width = 120
param length = 80
param thickness = 10
param margin = 12
param hole_d = 6.5
let dx = width - 2 * margin
let dy = length - 2 * margin
part plate = box(width, length, thickness)
  | fillet(vertical, 5)
  | hole(d=hole_d, depth=through, at=grid(2, 2, dx, dy), tag=mounts)
  | chamfer(top_outer, 1)
```

单位为毫米和度，Z 轴向上。`.iforge` 保存可重建的完整设计，STEP 和 BREP 直接来自精确实体。STL 和 PNG 由独立三角化副本生成。每个 `part` 要求一个有效封闭实体，多个 `part` 可以共同导出。示例包括 [底板](examples/plate.iforge)、[法兰](examples/flange.iforge)、[支架](examples/bracket.iforge)、[阶梯轴](examples/shaft.iforge) 和 [壳体](examples/enclosure.iforge)。

## 约束草图

可以先检查草图的自由度、冲突和轮廓，再用尺寸驱动零件。详见[草图语法](docs/ForgeScript.md#约束草图)、[支架](examples/sketch-bracket.iforge)和[圆弧长圆槽](examples/sketch-slot.iforge)。

[扇形板](examples/sketch-sector.iforge)用 `rigid([arm,bore])` 保持孔与起始边的相对位置，用 `arc_length(rim,travel)` 改变外缘弧长。将 `travel` 从 48 改为 104 mm，圆弧从小弧变成大弧。

```powershell
.\induforge.exe spec --topic sketches
.\induforge.exe eval examples\sketch-bracket.iforge --set height=55 --out bracket.step
.\induforge.exe eval examples\sketch-sector.iforge --set travel=104 --out sector.step
```

## 静态装配

[定位夹具](examples/fixture.iforge)用两个零件定义生成三个实例。`ground` 固定底板，同轴和贴合配合定位两根销。`lift` 只抬起其中一根，`tilt` 改变整个夹具的姿态。可用[装配查询](docs/Agent.md#静态装配检查)查看位姿、整体漂移、自由度和冗余配合。下例使用 PowerShell 7.3+：

```powershell
.\induforge.exe spec --topic assembly
.\induforge.exe eval examples\fixture.iforge --set lift=3 --save raised.iforge --out raised.step
.\induforge.exe inspect raised.iforge --query '{"kind":"assembly"}' --json
.\induforge.exe inspect raised.iforge --query '{"kind":"interference","a":"base","b":"pin_b"}' --json
```

只有声明 `instance` 才启用装配模式。此时按实例名查询和导出，定义不重复输出。配合不代替干涉检查，也不进行运动仿真。

## 抽壳、扫掠、放样与检查

用 `box(80,50,26) | shell(2)` 创建顶面开口的等厚壳。见[圆角托盘](examples/shell-tray.iforge)和[双通道变径件](examples/twin-reducer.iforge)：`section(...,holes=[a,b])` 按局部曲线 ID 显式对应不同截面的孔。

使用[带孔弯管](examples/elbow.iforge)和[锥台](examples/reducer.iforge)试验开放路径、命名基准和截面过渡。`inspect` 可直接只读检查 STEP/BREP，也可对设计执行[面筛选和静态干涉检查](docs/Agent.md#面查询和静态干涉)。

```powershell
.\induforge.exe eval examples\elbow.iforge --set bend=16 --out elbow.step
.\induforge.exe inspect elbow.step --json
.\induforge.exe lint examples\reducer.iforge
.\induforge.exe eval examples\shell-tray.iforge --set wall=3 --out tray.step
.\induforge.exe eval examples\twin-reducer.iforge --set height=48 --out adapter.step
```

## 从现有 CAD 读取建模尺寸

Agent 可以直接读取用户指定的 STEP/BREP，或在当前设计中查询一个 `part`。先查 `features` 获取机械尺寸，只有在需要复核边界时才查 `adjacency`。例如在 PowerShell 7.3+ 中：

```powershell
.\induforge.exe spec --topic inspection
.\induforge.exe inspect examples\flange.iforge --query '{"kind":"features","type":"pattern"}' --json
.\induforge.exe inspect examples\machined-insert.iforge --query '{"kind":"features","type":"slot","subtype":"obround","unique":true}' --json
```

法兰示例会识别 6 个直径 8 mm 的通孔，分布圆直径 76 mm，角间距 60°。见[按测量值创建配套零件](docs/Agent.md#机械特征和面邻接)和[安装板示例](examples/mating-plate.iforge)。读取不会导入、改写原件或创建文件依赖；编号不能跨修订复用。

[加工镶板](examples/machined-insert.iforge)示例只取唯一的长圆槽：总长 32、宽 8、端圆心距 24 mm。省略过滤条件可同时读取沉孔、锪孔、孔组、矩形槽及平底型腔。直线台阶与轴肩用 `type=step`。这些是当前实体的几何事实，不是原 CAD 特征历史。

## 接入 Agent

如需连续会话，把 [MCP 配置示例](mcp-config.example.json) 中的 `command` 改成实际可执行文件的绝对路径（Skill 内为 `bin/induforge.exe`，便携包内为 `induforge.exe`）。进程以 `induforge.exe mcp` 启动，每个 stdio 连接持有独立的修订历史。相对文件名按进程工作目录解析，建议 Agent 使用绝对路径。四个工具共用 CLI 的建模语义。

| 工具 | 常用参数 | 结果 |
|---|---|---|
| `eval` | `code` 或 `file`，可附加 `set`、`out`、`view`、`size` | 校验设计，成功后提交。仅传 `set` 可修改当前参数 |
| `inspect` | `part`、`lint`、`query`、外部 `file` 或单独 `topic` | 精确测量、拓扑候选、深度检查或语法说明 |
| `tx` | `action`、`tag` | 检查点、回滚、撤销、重置 |
| `export` | `paths`、`part`、`view`、`size` | 保存文件。成功的 PNG 同时作为内联图片返回 |

`structuredContent` 保留完整测量精度，文本摘要供快速审阅。几何失败会保留上次有效模型。导出失败独立报告，请检查 `state_changed`、`failures` 和 `stale`。显式指定的输出会替换同名文件，当前加载的源路径受保护。MCP 进程使用调用方的本地文件权限，请限制为受信任的工作目录和客户端。

- [ForgeScript 手册](docs/ForgeScript.md) 和 [形式语法](grammar/ForgeScript.ebnf)
- [Agent 调用与错误处理](docs/Agent.md) 和 [英文 Skill](skills/induforge/SKILL.md)
- [开发、测试与打包](docs/Build.md) 和 [第三方材料](licenses/README.md)

## 适用范围

首版覆盖机械零件的精确实体、参数化迭代和工程交换。机械加工工作面限于六个轴向平面。约束草图拉伸可指定任意正交坐标系，支持多闭环、嵌套孔及显式选区。固定截面扫掠需要开放相切路径，放样要求各截面孔数相同、孔环一一对应。等厚抽壳支持多开口及向内、向外偏置。语义选面和选边会在重建时重新求值，特征标签只追踪仍可识别的后继边。当前没有永久拓扑命名、运动副与驱动、FCStd、GUI 或通用外部模型编辑。提交前检查几何有效性、拓扑、自交和测量一致性。`inspect` 的 `validation` 提供各零件的积分误差估计和内核警告。孔、槽和型腔加工要求封闭入口，数值深度要求完整底面，开口加工使用 `cut`。制造可行性和机械强度需要另行评估。
