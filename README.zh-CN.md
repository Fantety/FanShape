# FanShape

[English](README.md) | **简体中文**

FanShape 是面向 AI Agent 的无界面参数化 CAD 工具。通过 Skill、命令行或 MCP 在本地创建、检查和导出机械零件与装配体。

<p align="center">
  <a href="docs/images/enclosure-assembled.png"><img src="docs/images/enclosure-assembled.png" alt="装好上盖的电子设备外壳" width="49%"></a>
  <a href="docs/images/enclosure-interior.png"><img src="docs/images/enclosure-interior.png" alt="开盖后的电路板、散热片和连接器" width="49%"></a>
</p>

## 功能

- **零件建模**：约束草图、拉伸、旋转、扫掠、放样、布尔运算、开孔、倒角、圆角。
- **[函数造型](docs/ForgeScript.md#函数曲线与曲面)**：用 `let` 定义数学方程，直接传给 `profile`、`path` 或 `surface`。示例：[弹簧与异形支座](examples/function-spring.iforge)、[双周期环](examples/function-ring.iforge)、[曲面加厚](examples/function-saddle.iforge)。
- **装配**：零件定位、配合约束、自由度分析、干涉检查、运动采样。
- **[持久化外部模型](docs/Agent.md#持久化外部模型)**：锁定 STEP/BREP 成员或刚性子项目，按基准配合、比较版本、统计 BOM、迁移项目。试运行 `fanshape eval examples/paired-units.iforge --bundle delivered --json`。
- **测量与检查**：尺寸、面积、体积、几何有效性。支持对活动零件和外部 STEP/BREP 文件[只读分析](docs/Agent.md#结构理解与配套设计)，提取同轴段、孔系、对称与重复结构，复测局部壁厚。
- **[跨模型检查](docs/Agent.md#跨模型空间检查)**：分页读取含独立壳体的 STEP/BREP，临时对齐已验证成员、零件或实例，批量检查干涉与所需净距，不导入外部对象。见 `fanshape spec --topic reference`。
- **[路径分析](docs/Agent.md#临时运动与路径几何)**：无需运动副，按平移、转动或指定姿态采样检查净距；分析路径弯曲半径、截面标架和扫掠件邻近间隙。见 `fanshape spec --topic paths`。
- **[交付验证](docs/Agent.md#导出与交付验证)**：检查已写出的二进制 STL，或用 `inspect file.step --against design.iforge --json` 对照 STEP/BREP 与源设计的摘要。摘要相符不能证明局部形状和接口位置一致。可按需增加 `material` 双向材料差与 `interfaces` 命名接口实测。
- **[参考图还原](docs/Design.md#从照片或尺寸图还原实物)**：用 `fanshape spec --topic reconstruction` 或 `inspect {"topic":"reconstruction"}` 指导具备读图能力的 Agent 对照视图、验证连接和试改参数；不是自动图转模型。
- **[工程视图](docs/Agent.md#工程视图与场景交接)**：固定比例对照关键帧、剖切和隔离对象，以 `.fscene` 交接带颜色的世界坐标网格。见 `fanshape spec --topic views`。
- **修改与导出**：修改 `.iforge` 源文件中的参数后重建模型，导出 STEP/BREP 实体、STL 网格或 PNG 预览。

**0.3.1 新增**：参考图还原指南，帮助 Agent 用互补视角找出遗漏、检查零件是否接在正确位置，并在改参后复核配合关系。[发布说明](docs/releases/v0.3.1.md)。

**开发中，尚未包含在下方下载包中**：单姿态净距和接触的[命名批量验收](docs/Agent.md#一次性工程验收)、[不提交修订的批量参数试算](docs/Agent.md#批量参数试算)、明确的交付验证范围及可选的 `--no-overwrite` 文件保护。

## 下载

按平台下载 **v0.3.1**，或查看[全部版本](https://github.com/Fantety/FanShape/releases)。

两种工作流独立，任选其一。**离线 Skill** 自带本地 CLI，以设计文件为中心工作；**便携包** 提供独立命令行和 MCP 服务端。两者均含运行库，无需互装。见[接入与验收要求](docs/AgentInterfaces.md)。

| 平台 | 完整 Skill | CLI / MCP 便携包 |
|---|---|---|
| Windows x64 | [ZIP](https://github.com/Fantety/FanShape/releases/download/v0.3.1/FanShape-0.3.1-windows-x64-skill.zip) | [ZIP](https://github.com/Fantety/FanShape/releases/download/v0.3.1/FanShape-0.3.1-windows-x64.zip) |
| Linux x64（glibc） | [TAR.GZ](https://github.com/Fantety/FanShape/releases/download/v0.3.1/FanShape-0.3.1-linux-x64-skill.tar.gz) | [TAR.GZ](https://github.com/Fantety/FanShape/releases/download/v0.3.1/FanShape-0.3.1-linux-x64.tar.gz) |
| macOS Apple Silicon | [TAR.GZ](https://github.com/Fantety/FanShape/releases/download/v0.3.1/FanShape-0.3.1-macos-arm64-skill.tar.gz) | [TAR.GZ](https://github.com/Fantety/FanShape/releases/download/v0.3.1/FanShape-0.3.1-macos-arm64.tar.gz) |
| macOS Intel | [TAR.GZ](https://github.com/Fantety/FanShape/releases/download/v0.3.1/FanShape-0.3.1-macos-x64-skill.tar.gz) | [TAR.GZ](https://github.com/Fantety/FanShape/releases/download/v0.3.1/FanShape-0.3.1-macos-x64.tar.gz) |

[发布说明 · v0.3.1](https://github.com/Fantety/FanShape/releases/tag/v0.3.1) · [SHA-256 校验清单](https://github.com/Fantety/FanShape/releases/download/v0.3.1/SHA256SUMS)

## 使用

### Skill

1. 解压 Skill 包，将整个 `fanshape/` 文件夹放入 Agent 的 Skills 目录。
2. 让 Agent 加载 `fanshape`，指定零件尺寸和输出格式。每次编辑读取明确的输入文件并另存新版本。更新时请整体替换该目录，不要只替换 `SKILL.md`，以免说明、示例和可执行文件版本不一致。

从仓库安装时，复制 [Skill 入口](skills/fanshape/SKILL.md) 所在的整个 `skills/fanshape/` 目录。源码版不含二进制，需要指定可信的 FanShape 0.3.x 程序绝对路径（`FANSHAPE_CLI`）及其配套运行库。先检查 `--version` 和 `doctor --json`。

### 命令行

在便携包根目录运行。Windows PowerShell 使用 `.\fanshape.exe` 替代 `./fanshape`。

```sh
./fanshape doctor --json
./fanshape spec
./fanshape eval examples/plate.iforge --set width=160 --save plate.iforge --out plate.step --out plate.png
```

`doctor` 检查运行环境，`spec` 列出功能主题。`eval` 将安装板宽度从 120 mm 改为 160 mm，保存源文件、STEP 模型和 PNG 预览。

### MCP

将以下配置加入 MCP 客户端，`command` 填可执行文件的绝对路径。程序位于便携包根目录，Windows 文件名为 `fanshape.exe`。

```json
{
  "mcpServers": {
    "fanshape": {
      "command": "/absolute/path/to/fanshape",
      "args": ["mcp"]
    }
  }
}
```

## 文档

[建模示例](examples/) · [设计与验证](docs/Design.md) · [ForgeScript 语法](docs/ForgeScript.md) · [CLI 与 MCP](docs/Agent.md) · [构建与发布](docs/Build.md)

FanShape：[MIT](LICENSE) · OCCT 8.0.2：[LGPL 2.1 + Open CASCADE Exception](licenses/README.md)
