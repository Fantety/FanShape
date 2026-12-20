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

The matching native dependency includes the complete `skills/fanshape` directory. To use it separately, install that platform package as a direct project dependency, then run `npx skills sync`. Copy the whole directory, not just SKILL.md.

FanShape is MIT licensed. OCCT 8.0.2 is dynamically linked under LGPL 2.1 with the Open CASCADE exception. The native package contains the notices in `skills/fanshape/licenses/`. Run `npm pack fanshape-occt-source@VERSION` for the matching source archive and build configuration.
