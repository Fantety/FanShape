# InduForge MCP

Headless parametric CAD with exact Open CASCADE Technology (OCCT) geometry. No CAD SDK, compiler, Python or post-install download required. Requires Node.js 22.20+ and npm with optional dependencies enabled.

```json
{
  "mcpServers": {
    "induforge": { "command": "npx", "args": ["-y", "induforge-mcp"] }
  }
}
```

The server speaks newline-delimited JSON-RPC over stdio and runs with your local file permissions. Only connect trusted clients. Pin `induforge-mcp@VERSION` for reproducible installations.

The matching native dependency includes the complete `skills/induforge` directory. To use it separately, install that platform package as a direct project dependency, then run `npx skills sync`. Copy the whole directory, not just SKILL.md.

InduForge is MIT licensed. OCCT 8.0.2 is dynamically linked under LGPL 2.1 with the Open CASCADE exception. The native package contains the notices in `skills/induforge/licenses/`. Run `npm pack induforge-occt-source@VERSION` for the matching source archive and build configuration.
