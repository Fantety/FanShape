# AGENTS.md

## 项目说明

FanShape 是面向 AI Agent 的无界面参数化机械建模工具。Rust 负责 ForgeScript、参数依赖、事务、诊断和 Agent 接口；OCCT 8.0.2 通过 `native/occt-bridge` 的 C ABI 提供精确 B-Rep 运算。

## 开发约定

- 读取文本文件时使用 UTF-8。
- 统一使用毫米、度、右手坐标系和 Z 轴向上。
- `fanshape-core` 只通过 `fanshape-kernel` 访问几何后端，不直接依赖 OCCT 类型；集成测试可使用 `fanshape-occt`。
- 不以网格替代精确 B-Rep；STL/PNG 只能从独立三角化结果生成。
- 设计源 `.iforge` 是参数化模型的权威来源；STEP/BREP/STL/PNG 是导出结果。
- 修改建模语义或操作签名时，同时更新 `crates/fanshape-lang/src/registry.rs`、`grammar/ForgeScript.ebnf`、`docs/ForgeScript.md` 和对应测试。
- [Skill 交付要求](docs/AgentInterfaces.md)是交付门槛。Skill 是唯一的 Agent 入口，只通过本地 CLI、显式文件和随附资源工作。不要依赖跨进程的隐式状态。
- 新增或调整 Agent 可见功能时，同步检查 CLI 可达性、Skill 指引和可执行示例。用 `tests/skill.ps1` 检查源码目录，用 `tests/verify.ps1` 验收解压后的完整 Skill，不能只检查链接。
- 构建和测试优先使用 `--offline`，OCCT SDK 由 `scripts/setup-occt.ps1` 准备。

## 常用命令

```powershell
cargo fmt --all
cargo test --workspace --offline
cargo clippy --workspace --all-targets --offline -- -D warnings
cargo build --locked --release --offline
.\scripts\package.ps1
```

不要把 `target/`、OCCT SDK、发布压缩包或本地 DLL 提交到 Git。
