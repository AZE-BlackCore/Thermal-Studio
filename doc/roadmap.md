# 重构路线与验收

> 起点：设计 v0.1 的 P0/P1；本次完成“契约 + 2D 内核 + CLI/ WASM”部分。

## 1. 已完成（v0.1.0）

| 项 | 状态 | 证据 |
|---|---|---|
| Rust workspace 分层 | 完成 | 9 个 crate，依赖单向 |
| Thermal IR v1 严格 schema | 完成 | `deny_unknown_fields`，未知字段拒绝 |
| 叠层 `k_in/k_z` | 完成 | 手算 oracle 1e-9 |
| 过孔面积分数 | 完成 | 手算 oracle 1e-9 |
| 2D FD + Robin + 辐射线性化 | 完成 | 均匀源零维解析 0.5% 内 |
| 2R/Ψ/single-R | 完成 | oracle 精确匹配 |
| `quality` 可信度门 | 完成 | 收敛/能量/网格三条件 |
| 确定性 `advise` | 完成 | fail/warn 清单，退出码 3 |
| 模型/网格/结果修订号 | 完成 | SHA-256，冲突返回 4 |
| 命令目录 `catalog_revision` | 完成 | 连续调用稳定 |
| WASM C ABI | 完成 | 452 KB，Node 冒烟通过 |
| Oracle | 9 案例 / 12 检查 | `cargo test` 与 `tl-cli oracle` 双跑 |
| 前端只读 Result | 完成 | `studio/thermal-studio.html` 无内嵌物理；数据全部来自 Result |

## 2. 未完成（按优先级）

1. **前端在线重算**：接入 wasm，参数改动后重新 solve，替换只读 Result。
2. **EDA 导入**：KiCad 板框/器件/铜层 → IR；先做板框+器件+覆盖率，不做走线几何。
3. **板边边界**：当前板边绝热；需 Robin/Dirichlet 混合与安装孔固定温度。
4. **3D 体素 / 剖面**：k_z 与过孔进入三维面导纳，验证薄板极限。
5. **网格无关性/GCI**：至少三套网格，记录表观阶与渐近范围。
6. **CFD 适配器**：OpenFOAM CHT 作为 SolverAdapter，不作为并列工具。
7. **报告**：Markdown/JSON 先行，HTML/PDF 后置；必须带输入哈希、假设、收敛证据。

## 3. 验收指标

- 解析基准：均匀源板温偏差 ≤0.5%；叠层/过孔/网络 ≤1e-9。
- 能量平衡：≤0.5%（本机 demo 为 9e-6%）。
- 复现率：同输入两次 `result_revision` 与温度场逐位一致。
- 命令目录：`catalog_revision` 连续调用稳定。
- WASM：`validate + solve` 冒烟通过，返回 schema 正确。
- 前端接入后：页面不得再出现物理公式；所有数字来自 Result。

## 4. 下一刀

做 **前端在线重算**：把 wasm 的 `tl_solve_json` 接进页面，参数改动后生成新 IR、重算并替换当前 Result；保留只读 Result 作为回退。这样页面才从“查看器”变成“工作台”。
