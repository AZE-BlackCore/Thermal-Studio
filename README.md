# Thermal Studio

确定性 PCBA 热仿真工作台。当前版本 **0.1.0**：Rust 内核、CLI、WASM C ABI 与只读 Result 前端已可运行；EDA 导入尚未接入。

## 它做什么

- 用严格的 `thermal-ir/v1` 描述板框、叠层、过孔、器件热模型、边界与求解设置。
- 2D 稳态板导热：面内叠层等效 `k_in`、面内有限差分、顶/底对流与线性化辐射分开计。
- 器件结温：`2r` 并联保守取大、`psi` 表征参数、`single_r` 单热阻；每条结果带来源。
- 可信度门：收敛残差、能量平衡、网格被迫放大都会标 `quality=warn`。
- 确定性诊断：超温、余量、功率密度、组合 `h` 口径等规则，不依赖 LLM。
- 修订号：模型、网格、结果各自 SHA-256，支持乐观并发校验。

## 快速开始

要求 Rust 1.85+（当前验证 1.100）。

```bash
cargo test --workspace
cargo run -p tl-cli -- validate examples/demo_board.json
cargo run -p tl-cli -- solve examples/demo_board.json --out examples/demo_result.json
cargo run -p tl-cli -- advise examples/demo_result.json --out examples/demo_advice.json
cargo run -p tl-cli -- oracle --dir tests/oracle
```

只读前端：

```bash
cargo run -p tl-cli -- solve examples/demo_board.json --out examples/demo_result.json --embed-field
```

打开 `studio/thermal-studio.html`。页面只读取并展示 Result，不含任何物理求解；改参数需回到 CLI 重算并重新内联 `field`。

WASM：

```bash
cargo build -p tl-wasm --release --target wasm32-unknown-unknown
node tools/wasm_smoke.mjs
```

命令与退出码：

```text
tl-cli validate <ir.json>
tl-cli solve <ir.json> [--out result.json] [--field-csv field.csv] [--embed-field]
                       [--expect-model <revision>] [--expect-mesh <revision>]
tl-cli advise <result.json> [--out advice.json] [--margin 15] [--power-density 2]
tl-cli catalog [--if-none-match <catalog_revision>]
tl-cli oracle [--dir tests/oracle]
```

退出码：`0` 成功；`2` 输入/校验失败；`3` 诊断 fail 或 oracle 失败；`4` 修订冲突；`5` 数值失败；`6` IO。

## 安全边界

- 结果是**一阶筛选估算**，不能用于量产签字放行；签字责任不因使用本工具转移。
- 2D 模型把板厚方向视为均温，`k_z` 只进报告，不参与面内温度场。
- 不解流场；`h` 是常系数，必须自己给出处（关联式、实测或用户输入）。
- 辐射按上下两面、视角因子 1、线性化计；`h≤10` 且开辐射会提示“可能重复计辐射”。
- 2R 的壳温支路以板温为参考（未解壳-环境节点），取两支路较大值，属保守近似。
- 前端当前只读 Result，参数滑块禁用；没有 wasm 在线重算、EDA 导入、3D 体素、OpenFOAM CHT 和报告导出。
- 3D 视口中的板面底纹、走线为示意纹理，不代表真实 PCB 布线；温度场、器件位置与数值均来自 Result。

## 文档

- [内核架构](doc/architecture.md)
- [Thermal IR v1](doc/ir-v1.md)
- [边界口径与可信度门](doc/boundary-and-credibility.md)
- [重构路线与验收](doc/roadmap.md)
- [调研总报告](doc/PCBA热仿真引擎与Agent工具调研总报告.md)
- [商业 vs 开源对比表](doc/商业引擎vs开源引擎对比表.md)
- [开源最小可运行清单](doc/开源PCBA-CHT最小可运行清单.md)
- [内核重构与前端设计方案 v0.1](doc/PCBA热仿真-内核重构与前端设计方案-v0.1.md)
