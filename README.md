<h1 align="center">
  <img src="assets/fanshape.svg" width="96" height="96" alt=""><br>
  FanShape
</h1>

<p align="center">
  <strong>A local parametric CAD Skill for AI agents</strong><br>
  Model parts and assemblies, check fit and motion, and export STEP, BREP, STL or PNG.<br>
  Keep the editable <code>.iforge</code> file for the next change.
</p>

<p align="center">
  <a href="README.zh-CN.md">简体中文</a> · <a href="#downloads">Downloads</a> · <a href="#skill-guides">Skill guides</a> · <a href="examples/">Examples</a>
</p>

<p align="center">
  <a href="docs/images/enclosure-assembled.png"><img src="docs/images/enclosure-assembled.png" width="48%" alt="Electronics enclosure with the lid and connector openings"></a>
  <a href="docs/images/enclosure-interior.png"><img src="docs/images/enclosure-interior.png" width="48%" alt="Inside the enclosure: board, heat sinks and connectors"></a>
</p>

## Downloads

The **v0.4.0 offline Skill** includes the CLI, native runtime and examples. No CAD application is required. [Release notes](docs/releases/v0.4.0.md) · [Latest published packages](https://github.com/Fantety/FanShape/releases/latest). The direct links below become available when v0.4.0 is published.

[Windows x64 (ZIP)](https://github.com/Fantety/FanShape/releases/download/v0.4.0/FanShape-0.4.0-windows-x64-skill.zip) · [Linux x64 (glibc, tar.gz)](https://github.com/Fantety/FanShape/releases/download/v0.4.0/FanShape-0.4.0-linux-x64-skill.tar.gz) · [macOS Apple Silicon (tar.gz)](https://github.com/Fantety/FanShape/releases/download/v0.4.0/FanShape-0.4.0-macos-arm64-skill.tar.gz) · [macOS Intel (tar.gz)](https://github.com/Fantety/FanShape/releases/download/v0.4.0/FanShape-0.4.0-macos-x64-skill.tar.gz)

[SHA-256 checksums](https://github.com/Fantety/FanShape/releases/download/v0.4.0/SHA256SUMS) · [All releases](https://github.com/Fantety/FanShape/releases)

The v0.4.0 CLI checks GitHub for newer stable releases and notifies the agent. It never installs updates automatically. Modeling works offline; set `FANSHAPE_NO_UPDATE_CHECK=1` to disable the check entirely.

## First model

Extract the archive and copy the entire `fanshape/` folder into your agent’s skills directory. Open a writable project and ask:

> Use FanShape to widen the example mounting plate from 120 to 160 mm. Keep all four hole centers 12 mm from the adjacent edges. Save a new `.iforge` file, export STEP and PNG, then measure the hole spacing in the STEP file.

The [plate](examples/plate.iforge) should measure **160 × 80 × 10 mm**, with hole centers **136 mm** apart horizontally and **56 mm** apart vertically.

<details>
<summary>Run the same example with the bundled CLI</summary>

Run in a fresh directory containing the extracted `fanshape/` folder (Bash or PowerShell 7.3+).

```sh
./fanshape/bin/fanshape doctor --json
./fanshape/bin/fanshape eval fanshape/assets/examples/plate.iforge --set width=160 --save wide.iforge --out wide.step --out wide.png
./fanshape/bin/fanshape inspect wide.step --query '{"kind":"features","type":"pattern"}' --json
```

Read `features[0].pitch` along the pattern’s `u` and `v` directions, not necessarily X then Y.

</details>

## Skill guides

**Large assemblies:** browse STEP product links with `inspect --query '{"kind":"tree"}'`, then use `preview` to render CAD directly. Reuse geometry and meshes with an explicit `--cad-cache` directory. Check missing members and mesh error separately from engineering validation. See the [CAD workflow](skills/fanshape/references/core/delivery.md).

**Local parts libraries:** ask the agent to register a CAD folder or JSONL/CSV index once. New projects and chats using the same user profile can [find and verify components](skills/fanshape/references/core/parts.md) without copying the library or remembering its path.

The [Skill](skills/fanshape/SKILL.md) loads guides by task. For a repository installation, copy the entire `skills/fanshape/` directory after the [four-platform CI sync](docs/Build.md#仓库-skill-同步), or [build from source](docs/Build.md#构建). Keep the matching `bin/<platform>/` runtime and executable permissions intact.

| Guide | What to do |
|---|---|
| [Core](skills/fanshape/references/core/modeling.md) | [Model from photos or drawings](skills/fanshape/references/core/reconstruction.md), [edit a design](skills/fanshape/references/core/editing.md) and [verify exported files](skills/fanshape/references/core/delivery.md). |
| [Engineering](skills/fanshape/references/engineering/index.md) | Review tolerances, fasteners, assembly access, motion and [manufacturing constraints](skills/fanshape/references/engineering/manufacturing/index.md). |
| [Domains](skills/fanshape/references/domains/index.md) | [Enclosures](skills/fanshape/references/domains/enclosures/index.md): [plug clearance](skills/fanshape/references/domains/enclosures/port-study.md). [FRC robotics](skills/fanshape/references/domains/frc-robotics/index.md): [intake roller spacing](skills/fanshape/references/domains/frc-robotics/gap-study.md). |

Use [`trial`](docs/Agent.md#批量参数试算) to compare parameter sets without saving and [`acceptance`](docs/Agent.md#一次性工程验收) to check contact and clearance. Protect files with `--no-overwrite`, then [check for material differences and misplaced interfaces](docs/Agent.md#按需对照材料与接口) in STEP/BREP exports.

[CLI reference](docs/Agent.md) · [ForgeScript](docs/ForgeScript.md) · [Build and release](docs/Build.md) · [MIT](LICENSE) · [OCCT license](licenses/README.md)
