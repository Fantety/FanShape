# 基准方法

在 Windows x64 开发机运行 `./scripts/package.ps1`，然后执行 `./scripts/benchmark.ps1 -Samples 7`。默认使用本地 Release 构建。报告写入 `target/bench/report.json`，原始文本样本在 `target/bench/messages.json`。`baseline-windows-x64.json` 是本次发布候选的测量记录。

若要测量 Token，可在基准前运行 `npm.cmd install --prefix target/bench --ignore-scripts --no-audit --no-fund gpt-tokenizer@3.4.0`。脚本用本地 `o200k_base` 编码器计数，无需将数据上传。缺少开发机 Node.js 或编码器时该项为 `null`，仍记录 UTF-8 字节数。Node.js 和编码器均不进入运行包。

- 双零件场景使用 `examples/plate.iforge` 与 `examples/enclosure.iforge` 的完整源文件，测试独立命名零件的复用。两者位于同一原点，不做装配或干涉判定。
- `cliNewProcess` 包含启动 CLI、启动子进程、建模、回传 JSON 和进程结束。保留操作系统文件缓存。`firstEval` 是 MCP 握手后第一次建模，包含 Worker 启动。
- `fullBuild` 在会话重置后计时。`edit` 仅修改底板宽度并检查返回零件集。`warmEdit` 连续 32 次交替修改宽度。每轮另用负宽度检查一次自动回滚。
- `stepExport` 包含文件落盘。`pngQuadInline` 包含独立三角化、1024 像素四视图、写盘、Base64 内联与响应读取。`booleanModel`、`filletModel`、`arrayModel` 包含完整单零件请求，分别测一次圆柱差集、四边圆角和 12 个孔的矩形阵列。
- `ms` 是从写请求至读完单行响应的本机耗时。按最近秩法给出中位数和 P95，小样本 P95 接近最大值。`working_set_bytes` 为 Windows 进程工作集，含共享页，主进程和几何进程各自记录峰值。
- `requests` 包含协议握手和工具清单，不含无响应通知。只统计预期的失败改参，出现其他错误时脚本直接失败。`tools` 统计紧凑序列化的四工具数组，回复统计 `content[0].text`。完整 JSON-RPC 消息还包含高精度结构化数据和可能的内联图像。SDK 字节数排除嵌套 ZIP。

测量结果用于同机、同模型的版本对比。改变硬件、后端版本、负载或设计后需重新测量。

## 连续重建与故障恢复

先运行 `cargo build --release --offline --locked`，再运行 `.\scripts\soak.ps1 -Rounds 500`。脚本单独启动 MCP，每轮改变孔径、尝试一次非法改参、重新检查实体，并与解析体积及固定零件比较。每 10 轮采样主进程和 Worker 的私有内存，在中点定向停止测试自身的 Worker 一次，验证下一请求失败且最后一次提交得到恢复。输出为 JSON，内存单位为字节。比较同一 Worker 内的样本趋势，跨重启分别统计。该脚本不依赖发布压缩包。
