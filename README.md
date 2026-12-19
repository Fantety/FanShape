# InduForge

**面向 AI Agent 的无界面参数化机械建模工具。**

让 Agent 通过文本描述构建精确机械实体，在同一套工作流中完成参数迭代、几何检查和工程文件交付。不依赖桌面 CAD 界面，不用三角网格替代精确实体。

<p align="center">
  <a href="docs/images/fixture.png"><img src="docs/images/fixture.png" alt="InduForge" width="30%"></a>
  <a href="docs/images/shell-loft.png"><img src="docs/images/shell-loft.png" alt="InduForge" width="30%"></a>
  <a href="docs/images/machined-insert.png"><img src="docs/images/machined-insert.png" alt="InduForge" width="30%"></a>
</p>

## 开始使用

从下表或 [GitHub Releases](https://github.com/Fantety/InduForge/releases/latest) 选择适合你系统的安装包。**只需下载一个包**。两种包都自带原生程序和 OCCT 运行库，无需安装 CAD 软件或编译工具。

- **让 Agent 直接建模**：选完整 Skill，按下方步骤安装。已安装 Skill 的用户也可以直接使用其中的 CLI 和 MCP 服务。
- **使用命令行或接入 MCP 客户端**：选便携包，完整解压后即可使用，参见[本地 MCP 配置](#本地-mcp-配置)。

| 系统 | 完整 Skill · v0.1.0 | CLI / MCP 便携包 · v0.1.0 |
|---|---|---|
| Windows x64 | [下载 Skill（ZIP）](https://github.com/Fantety/InduForge/releases/download/v0.1.0/InduForge-0.1.0-windows-x64-skill.zip) | [下载便携包（ZIP）](https://github.com/Fantety/InduForge/releases/download/v0.1.0/InduForge-0.1.0-windows-x64.zip) |
| Linux x64（glibc） | [下载 Skill（TAR.GZ）](https://github.com/Fantety/InduForge/releases/download/v0.1.0/InduForge-0.1.0-linux-x64-skill.tar.gz) | [下载便携包（TAR.GZ）](https://github.com/Fantety/InduForge/releases/download/v0.1.0/InduForge-0.1.0-linux-x64.tar.gz) |
| macOS Apple Silicon | [下载 Skill（TAR.GZ）](https://github.com/Fantety/InduForge/releases/download/v0.1.0/InduForge-0.1.0-macos-arm64-skill.tar.gz) | [下载便携包（TAR.GZ）](https://github.com/Fantety/InduForge/releases/download/v0.1.0/InduForge-0.1.0-macos-arm64.tar.gz) |
| macOS Intel | [下载 Skill（TAR.GZ）](https://github.com/Fantety/InduForge/releases/download/v0.1.0/InduForge-0.1.0-macos-x64-skill.tar.gz) | [下载便携包（TAR.GZ）](https://github.com/Fantety/InduForge/releases/download/v0.1.0/InduForge-0.1.0-macos-x64.tar.gz) |

下载后请用同一版本的校验清单核对文件（[v0.1.0 的 SHA256SUMS](https://github.com/Fantety/InduForge/releases/download/v0.1.0/SHA256SUMS)）。Linux 以 Ubuntu 22.04 为构建基线，不支持 musl。macOS 包采用 ad-hoc 签名，未经 Apple 公证，首次运行时系统可能显示安全提示。

### 1. 安装完整 Skill

1. 完整解压上表中的 Skill 包，得到 `induforge/` 文件夹。
2. 将整个文件夹放入所用 Agent 的 skills 目录，保留 `SKILL.md`、`bin/`、`docs/` 和其他附带文件。**不要只复制 `SKILL.md`。**
3. 让 Agent 加载 `induforge` Skill。如果它没有自动识别，就把已安装的 `SKILL.md` 绝对路径告诉它，让它先读取该文件并完成环境自检。

Skill 自带手册和示例，不需要配置 PATH 或接入 MCP。请把模型和导出文件保存在可写的工作目录中，不要放在 Skill 安装目录里。

> 仓库中的 `skills/induforge` 只是构建模板，不包含完整运行程序。从源码开始时，可让 Agent 按[构建与打包文档](docs/Build.md)生成 Skill，完整目录位于 `target/dist/skills/induforge`。

### 2. 直接向 Agent 描述需求

安装后，把这样的需求发给 Agent，不需要自己编写 ForgeScript 或执行建模命令：

```text
使用 InduForge，在 D:\models\mounting-plate 中设计一块安装板：
- 长宽为 120 × 80 mm，厚度 10 mm；
- 四角各有一个直径 6.5 mm 的通孔，孔中心距相邻两边均为 12 mm；
- 四条竖边做 5 mm 圆角，顶面外边缘做 1 mm 倒角。

检查整体尺寸和孔位，保存可继续修改的 .iforge 源文件，
导出 STEP 和 PNG 预览，并告诉我生成文件的位置。
```

Agent 负责将需求转成参数化设计、调用内核建模、检查几何结果并导出文件。描述其他零件或装配时，同样说明关键尺寸、位置关系、需要保留的设计约束，以及希望得到的输出即可；不确定的设计条件可以先让 Agent 与你确认。

### 3. 查看结果并继续修改

后续直接提出变化，不需要重新描述整个设计：

```text
把安装板的 120 mm 那一边改为 160 mm，孔中心距边仍保持 12 mm，
其余尺寸不变。重新检查并生成预览，另存为新版本，不要覆盖上一版。
```

交付文件中，`.iforge` 保留参数和设计关系，后续修改继续使用它；STEP/BREP 用于精确几何交换，STL 用于三角网格交付，PNG 用于预览。不同会话继续设计时，把已有 `.iforge` 的路径交给 Agent。

### 本地 MCP 配置

如果希望 Agent 使用持续的建模会话、检查点和回滚，可以接入 MCP。完整 Skill 不要求配置 MCP，两种方式按需选择。

在便携包根目录或 Skill 的 `bin/` 目录中找到 `induforge`（Windows 为 `induforge.exe`），保留旁边的 `runtime/` 和其他运行库。可先在该目录运行 `./induforge doctor --json` 自检，Windows PowerShell 使用 `.\induforge.exe doctor --json`。

参考包内的 `mcp-config.example.json`，把 `command` 改为可执行文件的**绝对路径**，例如 Windows 下的 `C:/Tools/InduForge/induforge.exe`。将以下配置加入支持 `mcpServers` 的客户端：

```json
{
  "mcpServers": {
    "induforge": {
      "command": "/absolute/path/to/induforge",
      "args": ["mcp"]
    }
  }
}
```

连接后仍然直接向 Agent 描述建模需求，它会调用建模、检查、事务和导出工具。首次使用时可让 Agent 先读取 [Skill 指南](skills/induforge/SKILL.md)；其中包含建模规则和检查流程，接口细节见 [Agent 参考](docs/Agent.md)。MCP 服务拥有本地文件访问权限，仅向受信任的客户端开放。

## 能做什么

### 参数化零件设计

以尺寸和依赖关系组织模型，将实体、轮廓和加工特征组合为可重建的设计。参数变化后重建受影响的零件，适合尺寸变体、规格调整和反复迭代，而不是只生成一次性的几何结果。

支持基础实体、布尔运算、拉伸、旋转成形、扫掠、放样、等厚抽壳、圆角和倒角，以及孔、沉孔、锪孔、长圆槽、型腔和位置阵列等机械特征。

### 约束草图与复杂轮廓

通过几何约束和尺寸约束驱动点、线、圆与圆弧，支持弧长、刚性组、多闭环、嵌套孔和显式选区。草图不仅是轮廓输入，也保留了尺寸变化时应当维持的几何关系。

[配套盖板](examples/projected-cover.iforge)通过只读投影跟随上游草图的孔距和法兰的实际孔径。连续改参时，未变化的约束分量可以复用已有解。

### 装配与运动采样

将零件定义与实例分离，同一零件可以在装配中复用。通过固定、同轴、平面、角度和偏距等配合求解实例位姿，并提供自由度和静态干涉查询，支持定位、间距和配合关系的检查。

用转动、移动、圆柱、球面或平面运动副描述机构。按角度、位移和时间[只读采样](docs/Agent.md#只读运动采样)，检查指定实例对的接触、穿透和越限帧。示例：[分度摆臂](examples/indexing-lever.iforge)、[直线滑台](examples/linear-stage.iforge)。

PNG 预览和 STEP 导出自动为不同零件分色。[定位夹具](examples/fixture.iforge)中的两根销共享同一定义，但各自有独立颜色，切换视角或单独导出时仍能对应。

### 几何测量与特征识别

查询精确尺寸、面积、体积、拓扑和面邻接关系，也能只读检查已有 STEP/BREP。可识别孔与孔组、槽、型腔及台阶等机械特征，为配套零件设计和尺寸复核提供依据。

识别结果来自当前实体的几何事实，不依赖原 CAD 软件的特征历史。

### 可交付的工程结果

输出精确 STEP/BREP，用于工程交换；输出 STL 和 PNG，用于三角网格交付与预览。设计源文件独立保留，后续修改仍可从参数和设计关系出发，而不是从导出结果逆向恢复。

这些能力面向安装板、支架、轴类件、壳体、夹具、配套零件及带通道的过渡件等机械建模任务。

## 围绕 Agent 设计

**文本是设计源，而不是操作记录。** ForgeScript 将设计保存为可阅读、可版本管理、可重建的 `.iforge` 文件，保留参数、零件定义与装配关系。它是模型的权威来源，导出文件不能替代设计源。

**建模之后能够验证。** 除几何预览外，Agent 还能获取结构化测量、约束状态和诊断信息。提交前检查几何有效性、拓扑、自交与测量一致性，避免只凭图片判断建模是否成功。

**迭代具有状态和恢复能力。** 成功的设计形成修订，几何失败保留上一次有效模型。连续会话支持检查点、回滚、撤销和重置，建模状态与文件导出结果分别报告。

**不依赖图形桌面。** 提供 Agent Skill、CLI 与 MCP 接入，共用同一套建模语义。完整运行包包含所需运行库，建模不需要另行安装 FreeCAD、Python 或 OCCT SDK，也无需联网。

## 技术基础

InduForge 使用 **Rust + Open CASCADE Technology（OCCT）8.0.2**。

Rust 层负责语言解析、参数依赖、约束求解、构建缓存、会话事务、诊断和 Agent 接口；OCCT 通过 C ABI 桥接提供精确 B-Rep 运算。核心建模逻辑通过独立内核接口访问几何后端，不直接依赖 OCCT 类型。几何运算在隔离的 Worker 进程中执行。

精确测量基于 B-Rep，预览与 STL 来自独立三角化结果。项目统一采用毫米、度、右手坐标系和 Z 轴向上约定。

构建、验证和发布步骤见[开发与发布](docs/Build.md)。

## 当前边界

InduForge 聚焦精确机械零件、参数化迭代、装配运动学和工程交换，不是通用桌面 CAD 的完整替代品。

- 运动采样不计算受力，也不能证明连续运动无碰撞；配合成功不等于没有干涉，欠约束装配的位姿也不保证唯一。
- 支持外部 STEP/BREP 的只读检查，不提供通用外部模型编辑、FCStd 或 GUI。
- 不提供永久拓扑命名；语义选择器在重建时重新求值，临时拓扑编号不能跨修订复用。
- 加工工作面、扫掠路径和放样截面仍有适用条件，具体范围见语言手册。
- 几何检查不能代替制造可行性、机械强度和实际装配安全的独立评估。

InduForge 自有代码采用 [MIT 许可证](LICENSE)。本项目动态链接 Open CASCADE Technology 8.0.2（LGPL 2.1 + Open CASCADE Exception）。第三方许可和对应源码获取方式见 [licenses](licenses/README.md)。
