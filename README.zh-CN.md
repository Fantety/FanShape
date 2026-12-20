# InduForge

[English](README.md) | **简体中文**

InduForge 是面向 AI Agent 的无界面参数化 CAD 工具。通过 Skill、命令行或 MCP 在本地创建、检查和导出机械零件与装配体。

<p align="center">
  <a href="docs/images/fixture.png"><img src="docs/images/fixture.png" alt="定位夹具装配" width="30%"></a>
  <a href="docs/images/shell-loft.png"><img src="docs/images/shell-loft.png" alt="薄壁壳体与双通道放样" width="30%"></a>
  <a href="docs/images/machined-insert.png"><img src="docs/images/machined-insert.png" alt="带孔、槽和型腔的镶件" width="30%"></a>
</p>

## 功能

- **零件建模**：约束草图、拉伸、旋转、扫掠、放样、布尔运算、开孔、倒角、圆角。
- **装配**：零件定位、配合约束、自由度分析、干涉检查、运动采样。
- **测量与检查**：尺寸、面积、体积、几何有效性。支持只读检查外部 STEP/BREP 文件。
- **修改与导出**：修改 `.iforge` 源文件中的参数后重建模型，导出 STEP/BREP 实体、STL 网格或 PNG 预览。

## 下载

**完整 Skill** 附带命令行和 MCP。只用命令行或 MCP 时，下载**便携包**即可。两者均含运行库，无需另装 CAD 软件。

| 平台 | 完整 Skill | CLI / MCP 便携包 |
|---|---|---|
| Windows x64 | [ZIP](https://github.com/Fantety/InduForge/releases/download/v0.1.0/InduForge-0.1.0-windows-x64-skill.zip) | [ZIP](https://github.com/Fantety/InduForge/releases/download/v0.1.0/InduForge-0.1.0-windows-x64.zip) |
| Linux x64（glibc） | [TAR.GZ](https://github.com/Fantety/InduForge/releases/download/v0.1.0/InduForge-0.1.0-linux-x64-skill.tar.gz) | [TAR.GZ](https://github.com/Fantety/InduForge/releases/download/v0.1.0/InduForge-0.1.0-linux-x64.tar.gz) |
| macOS Apple Silicon | [TAR.GZ](https://github.com/Fantety/InduForge/releases/download/v0.1.0/InduForge-0.1.0-macos-arm64-skill.tar.gz) | [TAR.GZ](https://github.com/Fantety/InduForge/releases/download/v0.1.0/InduForge-0.1.0-macos-arm64.tar.gz) |
| macOS Intel | [TAR.GZ](https://github.com/Fantety/InduForge/releases/download/v0.1.0/InduForge-0.1.0-macos-x64-skill.tar.gz) | [TAR.GZ](https://github.com/Fantety/InduForge/releases/download/v0.1.0/InduForge-0.1.0-macos-x64.tar.gz) |

[发布说明 · v0.1.0](https://github.com/Fantety/InduForge/releases/tag/v0.1.0) · [SHA-256 校验清单](https://github.com/Fantety/InduForge/releases/download/v0.1.0/SHA256SUMS)

## 使用

### Skill

1. 解压 Skill 包，将整个 `induforge/` 文件夹放入 Agent 的 Skills 目录。
2. 让 Agent 加载 `induforge`，指定零件尺寸和输出格式。无需配置 MCP。

### 命令行

在便携包根目录运行。Windows PowerShell 使用 `.\induforge.exe` 替代 `./induforge`。

```sh
./induforge doctor --json
./induforge eval examples/plate.iforge --set width=160 --save plate.iforge --out plate.step --out plate.png
```

第一条命令检查运行环境。第二条将安装板宽度从 120 mm 改为 160 mm，保存源文件、STEP 模型和 PNG 预览。

### MCP

将以下配置加入 MCP 客户端，`command` 填可执行文件的绝对路径。程序位于便携包根目录或 Skill 的 `bin/` 目录，Windows 文件名为 `induforge.exe`。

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

## 文档

[建模示例](examples/) · [ForgeScript 语法](docs/ForgeScript.md) · [CLI 与 MCP](docs/Agent.md) · [构建与发布](docs/Build.md)

InduForge：[MIT](LICENSE) · OCCT 8.0.2：[LGPL 2.1 + Open CASCADE Exception](licenses/README.md)
