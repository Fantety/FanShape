# Agent 操作参考

## 连续会话

`induforge.exe mcp` 通过标准输入输出交换每行一条的 JSON-RPC 2.0 消息。客户端先 `initialize`，再发送 `notifications/initialized`。支持协商 `2025-11-25` 和若干早期协议版本。下面每行是一次 `tools/call` 的 `params`，按顺序发送给同一个进程。输出目录需要预先存在。

```jsonl
{"name":"eval","arguments":{"code":"param d=8\npart p=box(80,50,10) | hole(d=d)","out":["v1.iforge","v1.step","v1.png"]}}
{"name":"tx","arguments":{"action":"checkpoint","tag":"v1"}}
{"name":"eval","arguments":{"set":{"d":10}}}
{"name":"inspect","arguments":{"part":"p","query":{"kind":"section","axis":"z","offset":0}}}
{"name":"inspect","arguments":{"lint":true}}
{"name":"export","arguments":{"paths":["v2.iforge","v2.step","v2.png"],"part":"p","view":"iso","size":768}}
{"name":"tx","arguments":{"action":"rollback","tag":"v1"}}
```

`eval` 的 `code` 和 `file` 互斥，每次表示完整设计。`set` 可以与二者之一合用，也能单独修改当前设计。`part` 只限定几何导出和预览，`.iforge` 始终保存全部源文件。当前加载的源文件路径不接受覆盖。`export` 每个目标单独用同目录临时文件替换。版本变化后，原有导出会在 `stale` 里提示，直至对应路径重新生成或会话重置。

`inspect` 单独使用 `topic` 可在设计加载前查询文档，主题有 `core`、`features`、`profiles`、`selectors`、`patterns`、`parameters`、`validation`、`export`。省略查询可获得参数、尺寸、包围盒、体积、面积、质心和拓扑数量。`lint=true` 加入自交检查。`query` 支持下面三种形式。

```jsonl
{"part":"p","query":{"kind":"edges"}}
{"query":{"kind":"distance","a":"base","b":"cover"}}
{"part":"p","query":{"kind":"section","axis":"x","offset":3}}
```

截面返回边数和总长度。最小距离使用两个命名零件。对选边问题请指定单一零件查看 `tags` 和当前边候选。`tx` 支持 `checkpoint`、`rollback`、`undo` 和 `reset`。成功回滚和撤销各自增加修订号，重置清除设计、检查点、撤销历史和导出跟踪。退出进程会丢失会话，请及时导出设计源。

## CLI

```powershell
'part p = cyl(10, 12)' | .\induforge.exe eval - --json
.\induforge.exe inspect examples\plate.iforge --query '{"kind":"section","axis":"z","offset":0}' --json
.\induforge.exe export examples\flange.iforge --out flange.stp --out flange.png --view top --size 512 --json
```

每次 CLI 调用独立。退出码 0 表示成功，2 表示输入、解析、类型或依赖错误，3 表示建模或几何检查失败，4 表示内核或通信故障，5 表示至少一项导出失败。单次请求最多 16 个输出，预览分辨率 128 至 2048，默认 1024。源文件上限 1 MiB、32768 个词法单元。会话最多保留 32 次撤销和 64 个命名检查点。

## 出错后

MCP 以 `isError` 标识工具失败。`structuredContent.error` 包含 `code`、`reason`、`suggestion` 以及可用时的 `line` 和 `feature`。`revision` 和 `state_changed` 位于 `structuredContent` 根级。`E_SELECTION` 先检查候选边。`E_BOOLEAN_FAILED` 检查相交关系和预期体积变化。`E_FILLET_FAILED` 或 `E_CHAMFER_FAILED` 优先缩小尺寸或收紧选边。`E_KERNEL` 后先 `inspect` 确认最后有效模型。`E_EXPORT` 可能与已提交的新修订同时出现，只重试 `failures` 列出的文件。
