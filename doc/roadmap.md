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
| WASM C ABI | 完成 | 454 KB，Node 冒烟通过 |
| Oracle | 9 案例 / 12 检查 | `cargo test` 与 `tl-cli oracle` 双跑 |
| 前端只读 Result | 完成 | `studio/thermal-studio.html` 无内嵌物理；数据全部来自 Result |
| 前端在线重算 | 完成 | 内联 wasm；环境温度/h/功耗倍率改动后走 validate→solve→advise |

## 2. 未完成（按优先级）

1. **EDA 导入**：KiCad 板框/器件/铜层 → IR；先做板框+器件+覆盖率，不做走线几何。
2. **板边边界**：当前板边绝热；需 Robin/Dirichlet 混合与安装孔固定温度。
3. **3D 体素 / 剖面**：k_z 与过孔进入三维面导纳，验证薄板极限。
4. **网格无关性/GCI**：至少三套网格，记录表观阶与渐近范围。
5. **CFD 适配器**：OpenFOAM CHT 作为 SolverAdapter，不作为并列工具。
6. **报告**：Markdown/JSON 先行，HTML/PDF 后置；必须带输入哈希、假设、收敛证据。

## 3. 验收指标

- 解析基准：均匀源板温偏差 ≤0.5%；叠层/过孔/网络 ≤1e-9。
- 能量平衡：≤0.5%（本机 demo 为 9e-6%）。
- 复现率：同输入两次 `result_revision` 与温度场逐位一致。
- 命令目录：`catalog_revision` 连续调用稳定。
- WASM：`validate + solve` 冒烟通过，返回 schema 正确。
- 前端在线重算：改环境温度 25→35℃ 后 Tj,max 同步上升；修订号变化；页面无物理公式。
- 前端离线回退：wasm 加载失败时仍可展示内联 Result，不白屏。

## 4. 下一刀

做 **EDA 导入**：先支持 KiCad 板框/器件/铜覆盖率导出到 Thermal IR，把“手填 demo”换成真实板；走线几何、STEP 与 3D 体素暂不做。
