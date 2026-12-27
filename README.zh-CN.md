<h1 align="center">
  <img src="assets/fanshape.svg" width="96" height="96" alt=""><br>
  FanShape
</h1>

<p align="center">
  <strong>面向 AI Agent 的本地参数化 CAD Skill</strong><br>
  设计零件与装配，检查配合与运动，导出 STEP、BREP、STL 或 PNG。<br>
  保留可编辑的 <code>.iforge</code> 源文件，随时改参重建。
</p>

<p align="center">
  <a href="README.md">English</a> · <a href="#下载">下载</a> · <a href="#skill-指南">Skill 指南</a> · <a href="examples/">建模示例</a>
</p>

<p align="center">
  <a href="docs/images/enclosure-assembled.png"><img src="docs/images/enclosure-assembled.png" width="48%" alt="电子设备机壳的上盖与接口开孔"></a>
  <a href="docs/images/enclosure-interior.png"><img src="docs/images/enclosure-interior.png" width="48%" alt="机壳内部的电路板、散热片与连接器"></a>
</p>

## 下载

**v0.4.0 离线 Skill** 自带命令行程序、运行库和示例，无需安装其他 CAD 软件。见[更新说明](docs/releases/v0.4.0.md)。下方直链在 v0.4.0 发布后生效，发布前可下载[已发布的正式版](https://github.com/Fantety/FanShape/releases/latest)。

[Windows x64 (ZIP)](https://github.com/Fantety/FanShape/releases/download/v0.4.0/FanShape-0.4.0-windows-x64-skill.zip) · [Linux x64 (glibc, tar.gz)](https://github.com/Fantety/FanShape/releases/download/v0.4.0/FanShape-0.4.0-linux-x64-skill.tar.gz) · [macOS Apple Silicon (tar.gz)](https://github.com/Fantety/FanShape/releases/download/v0.4.0/FanShape-0.4.0-macos-arm64-skill.tar.gz) · [macOS Intel (tar.gz)](https://github.com/Fantety/FanShape/releases/download/v0.4.0/FanShape-0.4.0-macos-x64-skill.tar.gz)

[SHA-256 校验清单](https://github.com/Fantety/FanShape/releases/download/v0.4.0/SHA256SUMS) · [全部版本](https://github.com/Fantety/FanShape/releases)

v0.4.0 的 CLI 会检查 GitHub 正式版并提醒 Agent，不会自动安装。断网不影响建模；如需完全禁用检查，设置 `FANSHAPE_NO_UPDATE_CHECK=1`。详见[版本提醒](docs/Agent.md#版本提醒)。

## 第一个模型

解压后，将整个 `fanshape/` 文件夹复制到 Agent 的技能目录。打开一个可写的项目目录，告诉 Agent：

> 用 FanShape 把示例安装板的宽度从 120 mm 改为 160 mm。四个孔的中心到相邻两边都保持 12 mm。另存 `.iforge` 源文件，导出 STEP 和 PNG，再从 STEP 文件实测孔距。

[安装板](examples/plate.iforge)的成品尺寸应为 **160 × 80 × 10 mm**，横向孔距 **136 mm**，纵向孔距 **56 mm**。

<details>
<summary>用随附的 CLI 复现</summary>

在只含解压目录 `fanshape/` 的新文件夹中运行（Bash 或 PowerShell 7.3+）。

```sh
./fanshape/bin/fanshape doctor --json
./fanshape/bin/fanshape eval fanshape/assets/examples/plate.iforge --set width=160 --save wide.iforge --out wide.step --out wide.png
./fanshape/bin/fanshape inspect wide.step --query '{"kind":"features","type":"pattern"}' --json
```

查看 `features[0].pitch`。两个数依次对应孔阵列的 `u`、`v` 方向，不一定按 X、Y 排列。

</details>

## Skill 指南

**大型装配**：用 `inspect --query '{"kind":"tree"}'` 浏览 STEP 结构，用 `preview` 直接出图。显式指定 `--cad-cache` 可复用几何和网格。请核对缺件、网格误差并另做工程验证。见[大型装配浏览与预览](docs/Agent.md#大型装配浏览与预览)。

**本地零件库**：告诉 Agent“为 FanShape 添加 `D:/CAD/Parts` 零件库”。在同一用户配置下，新项目和新对话可直接检索，无需重复提供路径。支持普通目录和 JSONL/CSV，注册不复制模型。见[检索、验证与打包](docs/Agent.md#本地零件库)。

[Skill](skills/fanshape/SKILL.md) 按任务查阅资料。安装仓库版时，可在 [CI 同步四平台程序](docs/Build.md#仓库-skill-同步)后复制整个 `skills/fanshape/`，保留 `bin/<平台>/` 运行库和可执行权限，或[从源码构建完整 Skill](docs/Build.md#构建)。

| 层级 | 适用任务 |
|---|---|
| [核心操作](skills/fanshape/references/core/modeling.md) | [根据照片或尺寸图建模](skills/fanshape/references/core/reconstruction.md)、[修改设计](skills/fanshape/references/core/editing.md)、[回读导出文件](skills/fanshape/references/core/delivery.md)。 |
| [工程方法](skills/fanshape/references/engineering/index.md) | 检查公差、紧固、装配空间、运动范围和[制造工艺限制](skills/fanshape/references/engineering/manufacturing/index.md)。 |
| [领域指南](skills/fanshape/references/domains/index.md) | [电子机壳](skills/fanshape/references/domains/enclosures/index.md)：[插头与开孔的间隙](skills/fanshape/references/domains/enclosures/port-study.md)。[FRC 机器人](skills/fanshape/references/domains/frc-robotics/index.md)：[进料滚轮间距](skills/fanshape/references/domains/frc-robotics/gap-study.md)。 |

[参数试算](docs/Agent.md#批量参数试算)（`trial`）可比较多组尺寸，不改原件；[命名验收](docs/Agent.md#一次性工程验收)（`acceptance`）可检查接触和净距。导出时用 `--no-overwrite` 保护已有文件，写出 STEP/BREP 后可[复核材料差与接口位置](docs/Agent.md#按需对照材料与接口)。

[命令行手册](docs/Agent.md) · [ForgeScript 语法](docs/ForgeScript.md) · [构建与发布](docs/Build.md) · [MIT 许可](LICENSE) · [OCCT 许可](licenses/README.md)
