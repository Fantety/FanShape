# FanShape MCP

Headless parametric CAD with exact Open CASCADE Technology (OCCT) geometry. No CAD SDK, compiler, Python or post-install download required. Requires Node.js 22.20+ and npm with optional dependencies enabled.

```json
{
  "mcpServers": {
    "fanshape": { "command": "npx", "args": ["-y", "fanshape-mcp"] }
  }
}
```

The server speaks newline-delimited JSON-RPC over stdio and runs with your local file permissions. Only connect trusted clients. Pin `fanshape-mcp@VERSION` for reproducible installations.

For the capabilities of the running server, call `inspect` with `{"topic":"core"}` alone. Use `{"topic":"scene"}` for named datums, dependencies and definition-space interfaces, or `{"topic":"sketches"}` for sketch points. After `eval`, query the active design for solved positions. External STEP/BREP inspection is read-only and does not create a design.

The platform dependency contains the native server in `bin/` with its own runtime. The launcher checks the package version before starting the server. The four tools are `eval`, `inspect`, `tx` and `export`; use `inspect` with `{"topic":"parameters"}` for incremental edits and recovery.

FanShape is MIT licensed. OCCT 8.0.2 is dynamically linked under LGPL 2.1 with the Open CASCADE exception. The native package contains the notices in `licenses/`. Run `npm pack fanshape-occt-source@VERSION` for the matching source archive and build configuration.
