# FanShape · Portable CLI and MCP server / 便携程序

Run from the extracted directory. Use `./fanshape.exe` on Windows. Keep `runtime/` beside the executable. No separate CAD SDK or server installation is needed.

在解压目录运行，Windows 使用 `./fanshape.exe`。保留同目录的 `runtime/`。无需安装 CAD SDK；请为每次输出使用新文件名。

```sh
./fanshape doctor --json
./fanshape spec --topic parameters
./fanshape eval examples/incremental-base.iforge --patch 'extend plate | hole(d=8)' --save next.iforge --out next.step --json
./fanshape inspect next.step --against next.iforge --json
```

For MCP, put the executable's **absolute path** in `mcp-config.example.json` and copy the entry to your client. The argument is `mcp`. Use `inspect` with `{"topic":"core"}` to discover the server's capabilities. Save the complete `.iforge` before closing the connection.

使用 MCP 时将 `mcp-config.example.json` 的 `command` 改为程序的绝对路径，再将配置复制到客户端，参数为 `mcp`。用 `inspect` 单独传 `{"topic":"core"}` 查询能力，断开前保存完整 `.iforge`。

Manuals / 手册：`docs/Agent.md`、`docs/ForgeScript.md`、`docs/Design.md`。Licenses / 许可：`LICENSE`、`licenses/`。
