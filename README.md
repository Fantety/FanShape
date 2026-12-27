# FanShape

**English** | [简体中文](README.zh-CN.md)

FanShape is a headless parametric CAD tool for AI agents. Create, inspect, and export mechanical parts and assemblies locally using an Agent Skill, the CLI, or the MCP server.

<p align="center">
  <a href="docs/images/enclosure-assembled.png"><img src="docs/images/enclosure-assembled.png" alt="Electronics enclosure with the cover installed" width="49%"></a>
  <a href="docs/images/enclosure-interior.png"><img src="docs/images/enclosure-interior.png" alt="Open enclosure showing the circuit board, heat sinks, and connectors" width="49%"></a>
</p>

## Features

- **Parts:** Constrained sketches, extrusions, revolves, sweeps, lofts, Boolean operations, holes, chamfers, and fillets.
- **Function geometry:** Define pure equations with `let`, then feed them to `profile`, `path` or `surface`. Try the [spring and fluted post](examples/function-spring.iforge), [periodic ring](examples/function-ring.iforge) or [normal-offset saddle](examples/function-saddle.iforge).
- **Assemblies:** Position parts, apply mates, analyze degrees of freedom, check for interference, and sample motion.
- **[Linked assets](docs/Agent.md#持久化外部模型):** Pin STEP/BREP members or rigid subprojects, align local frames, inspect revisions and BOMs, and export a portable directory. Try `fanshape eval examples/paired-units.iforge --bundle delivered --json`.
- **Inspection:** Measure dimensions, area, and volume. Check geometry validity and [inspect](docs/Agent.md) coaxial segments, hole layouts, symmetry, repeated geometry, and local wall thickness on active parts or read-only STEP/BREP files.
- **Cross-model checks:** Page mixed STEP/BREP files, align verified occurrences with parts or instances, and check pairs for interference and required clearance without importing them. See `fanshape spec --topic reference`.
- **Path analysis:** Sample temporary rigid motion without mates, inspect analytic bends and section frames, and measure a swept body's clearance to its neighbors. See `fanshape spec --topic paths`.
- **[Delivery checks](docs/Agent.md#导出与交付验证):** Check binary STL files or compare STEP/BREP summaries with `inspect file.step --against design.iforge --json`. Matching summaries do not establish local shape or interface positions. Add `material` or named `interfaces` to the export query for stronger evidence.
- **[Reconstruct from references](docs/Design.md#从照片或尺寸图还原实物):** `fanshape spec --topic reconstruction` or `inspect {"topic":"reconstruction"}` guides an image-capable agent through interpreting views, checking connections and testing a parameter change. Not automatic image conversion.
- **[Engineering views](docs/Agent.md#工程视图与场景交接):** Compare poses at fixed scale, clip or isolate objects, and hand off colored world meshes via `.fscene`. See `fanshape spec --topic views`.
- **Editing and export:** Change parameters in an `.iforge` source file, rebuild the model, and export STEP/BREP solids, STL meshes, or PNG previews.

**New in 0.3.1:** Use a second view to spot missing features, check where parts connect, and retest the fit after a parameter change. [Release notes](docs/releases/v0.3.1.md).

**In the working tree, not in the downloads below:** [Named acceptance checks](docs/Agent.md#一次性工程验收) for clearances and contact at one pose, [read-only parameter trials](docs/Agent.md#批量参数试算), explicit verification scope and optional `--no-overwrite` protection.

## Downloads

Download **v0.3.1** for your platform below, or browse [all releases](https://github.com/Fantety/FanShape/releases).

Choose one independent workflow. The **offline Skill** uses a bundled local CLI and saved design files. The **portable package** provides the command line and a standalone MCP server. Both include the native runtime. Neither requires the other. See [interface requirements](docs/AgentInterfaces.md).

| Platform | Full Skill | Portable CLI / MCP |
|---|---|---|
| Windows x64 | [ZIP](https://github.com/Fantety/FanShape/releases/download/v0.3.1/FanShape-0.3.1-windows-x64-skill.zip) | [ZIP](https://github.com/Fantety/FanShape/releases/download/v0.3.1/FanShape-0.3.1-windows-x64.zip) |
| Linux x64 (glibc) | [TAR.GZ](https://github.com/Fantety/FanShape/releases/download/v0.3.1/FanShape-0.3.1-linux-x64-skill.tar.gz) | [TAR.GZ](https://github.com/Fantety/FanShape/releases/download/v0.3.1/FanShape-0.3.1-linux-x64.tar.gz) |
| macOS Apple Silicon | [TAR.GZ](https://github.com/Fantety/FanShape/releases/download/v0.3.1/FanShape-0.3.1-macos-arm64-skill.tar.gz) | [TAR.GZ](https://github.com/Fantety/FanShape/releases/download/v0.3.1/FanShape-0.3.1-macos-arm64.tar.gz) |
| macOS Intel | [TAR.GZ](https://github.com/Fantety/FanShape/releases/download/v0.3.1/FanShape-0.3.1-macos-x64-skill.tar.gz) | [TAR.GZ](https://github.com/Fantety/FanShape/releases/download/v0.3.1/FanShape-0.3.1-macos-x64.tar.gz) |

[Release notes · v0.3.1](https://github.com/Fantety/FanShape/releases/tag/v0.3.1) · [SHA-256 checksums](https://github.com/Fantety/FanShape/releases/download/v0.3.1/SHA256SUMS)

## Usage

### Skill

1. Extract the Skill archive and copy the entire `fanshape/` folder into your agent's skills directory.
2. Ask the agent to use `fanshape` and specify the part dimensions and output format. Each edit reads a file and saves a new one. When updating, replace the complete folder, not just `SKILL.md`, so the guide, examples and executable stay in sync.

For a source-only install, copy [the entire skill directory](skills/fanshape/SKILL.md) with its resources and supply a trusted absolute path to a FanShape 0.3.x CLI with its runtime (`FANSHAPE_CLI`). This variant does not contain binaries. Check `--version` and `doctor --json` first.

The skill combines [shared engineering guidance](skills/fanshape/references/engineering/index.md) with [design domains](skills/fanshape/references/domains/index.md) as needed. Ask about the actual problem, for example: “Review this robot controller housing for plug access, cable movement and lid removal.” The agent can combine FRC robotics and enclosure design without loading both for an unrelated part. See [adding a domain](docs/SkillDomains.md) for the authoring template and acceptance checks.

### CLI

Run these commands from the root of the extracted portable package. In Windows PowerShell, replace `./fanshape` with `.\fanshape.exe`.

```sh
./fanshape doctor --json
./fanshape spec
./fanshape eval examples/plate.iforge --set width=160 --save plate.iforge --out plate.step --out plate.png
```

`doctor` checks the runtime. `spec` lists available topics. `eval` changes the plate width from 120 mm to 160 mm and saves the updated source, a STEP model, and a PNG preview.

### MCP

Add the following to your MCP client configuration. Set `command` to the absolute path of the executable in the portable package root. On Windows, use `fanshape.exe`.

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

## Documentation

[Examples](examples/) · [Design and verification](docs/Design.md) · [ForgeScript syntax](docs/ForgeScript.md) · [CLI and MCP](docs/Agent.md) · [Build and release](docs/Build.md) (guides in Chinese)

FanShape: [MIT](LICENSE) · OCCT 8.0.2: [LGPL 2.1 + Open CASCADE Exception](licenses/README.md)
