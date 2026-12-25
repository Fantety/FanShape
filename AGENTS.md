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
- [Skill 与 MCP 独立性要求](docs/AgentInterfaces.md)是交付门槛。Skill 只通过本地 CLI、文件和随附资源工作；MCP 只通过协议工具、内置说明和自己的会话工作。禁止互相发现、调用、依赖、回退、共享隐式状态或将对方的说明作为必读资料。
- 新增或调整 Agent 可见功能时，分别检查 CLI/Skill 和 MCP 的可达性、使用说明与验收用例。可以共享引擎、语言注册表、模型样例和验证逻辑，不强求交互形式相同。用 `tests/verify.ps1` 对解压后的两种产品独立验收；不能只测链接或用一条路径的成功代替另一条。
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
