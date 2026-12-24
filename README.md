# FanShape

**English** | [简体中文](README.zh-CN.md)

FanShape is a headless parametric CAD tool for AI agents. Create, inspect, and export mechanical parts and assemblies locally using an Agent Skill, the CLI, or the MCP server.

<p align="center">
  <a href="docs/images/enclosure-assembled.png"><img src="docs/images/enclosure-assembled.png" alt="Electronics enclosure with the cover installed" width="49%"></a>
  <a href="docs/images/enclosure-interior.png"><img src="docs/images/enclosure-interior.png" alt="Open enclosure showing the circuit board, heat sinks, and connectors" width="49%"></a>
</p>

## Features

- **Parts:** Constrained sketches, extrusions, revolves, sweeps, lofts, Boolean operations, holes, chamfers, and fillets.
- **Assemblies:** Position parts, apply mates, analyze degrees of freedom, check for interference, and sample motion.
- **[Linked assets](docs/Agent.md#持久化外部模型):** Pin STEP/BREP members or rigid subprojects, align local frames, inspect revisions and BOMs, and export a portable directory. Try `fanshape eval examples/paired-units.iforge --bundle delivered --json`.
- **Inspection:** Measure dimensions, area, and volume. Check geometry validity and [inspect](docs/Agent.md) coaxial segments, hole layouts, symmetry, repeated geometry, and local wall thickness on active parts or read-only STEP/BREP files.
- **Cross-model checks:** Page mixed STEP/BREP files, align verified occurrences with parts or instances, and check pairs for interference and required clearance without importing them. See `fanshape spec --topic reference`.
- **Path analysis:** Sample temporary rigid motion without mates, inspect analytic bends and section frames, and measure a swept body's clearance to its neighbors. See `fanshape spec --topic paths`.
- **[Delivery checks](docs/Agent.md#导出与交付验证):** Verify binary STL files or compare STEP/BREP to an editable source with `inspect file.step --against design.iforge --json`. Use `eval --profile --json` to diagnose rebuild and export costs.
- **[Engineering views](docs/Agent.md#工程视图与场景交接):** Compare poses at fixed scale, clip or isolate objects, and hand off colored world meshes via `.fscene`. See `fanshape spec --topic views`.
- **Editing and export:** Change parameters in an `.iforge` source file, rebuild the model, and export STEP/BREP solids, STL meshes, or PNG previews.

**New in 0.2.1:** [Find a collision between two clear end poses](examples/clearance-route.iforge) with `reach`, then check the bend radius and swept solid with `path`. For motion governed by a joint, try the [travel window example](examples/travel-window.iforge).

## Downloads

The links below target v0.2.1. If the assets are not available yet, see [published releases](https://github.com/Fantety/FanShape/releases).

The **Skill** includes the CLI and MCP server. For CLI or MCP use only, download the **portable package**. Both include the runtime libraries. No separate CAD installation is required.

| Platform | Full Skill | Portable CLI / MCP |
|---|---|---|
| Windows x64 | [ZIP](https://github.com/Fantety/FanShape/releases/download/v0.2.1/FanShape-0.2.1-windows-x64-skill.zip) | [ZIP](https://github.com/Fantety/FanShape/releases/download/v0.2.1/FanShape-0.2.1-windows-x64.zip) |
| Linux x64 (glibc) | [TAR.GZ](https://github.com/Fantety/FanShape/releases/download/v0.2.1/FanShape-0.2.1-linux-x64-skill.tar.gz) | [TAR.GZ](https://github.com/Fantety/FanShape/releases/download/v0.2.1/FanShape-0.2.1-linux-x64.tar.gz) |
| macOS Apple Silicon | [TAR.GZ](https://github.com/Fantety/FanShape/releases/download/v0.2.1/FanShape-0.2.1-macos-arm64-skill.tar.gz) | [TAR.GZ](https://github.com/Fantety/FanShape/releases/download/v0.2.1/FanShape-0.2.1-macos-arm64.tar.gz) |
| macOS Intel | [TAR.GZ](https://github.com/Fantety/FanShape/releases/download/v0.2.1/FanShape-0.2.1-macos-x64-skill.tar.gz) | [TAR.GZ](https://github.com/Fantety/FanShape/releases/download/v0.2.1/FanShape-0.2.1-macos-x64.tar.gz) |

[Release notes · v0.2.1](https://github.com/Fantety/FanShape/releases/tag/v0.2.1) · [SHA-256 checksums](https://github.com/Fantety/FanShape/releases/download/v0.2.1/SHA256SUMS)

## Usage

### Skill

1. Extract the Skill archive and copy the entire `fanshape/` folder into your agent's skills directory.
2. Ask the agent to use `fanshape` and specify the part dimensions and output format. No MCP configuration is required. When updating, replace the complete folder, not just `SKILL.md`, so the guide, examples and executable stay in sync.

### CLI

Run these commands from the root of the extracted portable package. In Windows PowerShell, replace `./fanshape` with `.\fanshape.exe`.

```sh
./fanshape doctor --json
./fanshape spec
./fanshape eval examples/plate.iforge --set width=160 --save plate.iforge --out plate.step --out plate.png
```

`doctor` checks the runtime. `spec` lists available topics. `eval` changes the plate width from 120 mm to 160 mm and saves the updated source, a STEP model, and a PNG preview.

### MCP

Add the following to your MCP client configuration. Set `command` to the absolute path of the executable in the portable package root or the Skill's `bin/` directory. On Windows, use `fanshape.exe`.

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
