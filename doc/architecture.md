# 内核架构（v0.1.0）

## 1. 依赖方向

```text
tl-cli ───────────────► tl-engine ──────► tl-solve
  │                        │                 │
  │                        ├─────────────► tl-model
  │                        └─────────────► tl-oracle
  ├──────────────────────► tl-oracle
  └──────────────────────► tl-model

tl-solve ──► tl-mesh ──► tl-model ──► tl-core
    └──────► tl-physics ──┘
tl-wasm ──► tl-engine / tl-model
```

规则：

- `tl-core` 不依赖任何业务 crate；单位、错误码、SHA-256 在此。
- `tl-model` 只做契约与校验，不做数值。
- 物理公式在 `tl-physics`，网格在 `tl-mesh`，数值在 `tl-solve`；三者不反向依赖 engine。
- `tl-engine` 是唯一编排层，负责校验门、诊断和命令目录。
- `tl-cli` 与 `tl-wasm` 是适配器，不复制物理。

## 2. 运行链路

```text
IR JSON
  │ parse + strict validation
  ▼
model_revision / mesh_revision
  │
  ▼
Mesh2d（矩形/多边形裁剪，邻接表）
  │
  ▼
2D FD 矩阵（面导热 + Robin + 源项）
  │  Jacobi-PCG，固定索引顺序
  ▼
温度场 ──► 器件 Tb/Tj/Tc ──► Result（能量账、quality、assumptions）
  │
  └──► Result.revision = SHA-256(结果体，revision 字段置空)
```

## 3. 数值口径

- 面导纳：`g_x = k_in · t · dz / dx`，`g_z = k_in · t · dx / dz`。
- 表面对流：顶/底分别 `h_top·A·(T−Tamb)`、`h_bottom·A·(T−Tamb)`。
- 辐射：线性化 `h_r = 4εσT_m³`，按上下两面计，`2h_r·A·(T−T_sur)`。
- 求解：Jacobi 预条件共轭梯度；所有归约按索引顺序，结果逐位可复现。
- 收敛：`‖r‖/‖b‖ ≤ tol_rel`；能量账另设 `balance_tol_pct`，二者不互相替代。

## 4. 可信度门

`quality=warn` 的触发条件：

1. 迭代未达 `tol_rel`；
2. 能量平衡超过 `balance_tol_pct`；
3. 网格被 `max_cells` 强制放大。

`quality` 不因“温度好看”而变 ok；任何假设都进入 `assumptions` 并随 Result 输出。

## 5. 命令与 ABI

CLI 命令：`validate / solve / advise / catalog / oracle`。
`catalog` 的 `catalog_revision` 是命令目录规范化 JSON 的 SHA-256，连续调用稳定。

WASM 导出：

```text
tl_alloc(len) -> ptr
tl_free(ptr, len)
tl_last_len() -> len
tl_validate_json(ptr, len) -> ptr
tl_solve_json(ptr, len) -> ptr
tl_advise_json(ptr, len) -> ptr
```

返回指针后必须读取 `tl_last_len()`，再调用 `tl_free`；错误以 `{"ok":false,"error":{...}}` 返回。

## 5.1 前端工作台

`studio/thermal-studio.html` 是单文件 WebGL2 工作台，内联 Result、IR 与 wasm，不写物理公式：

- 初始状态来自 `window.THERMAL_RESULT`（`tl-cli solve ... --embed-field`）。
- 参数改动只改 IR 的 `boundary.ambient_c`、`boundary.h_top_w_m2k` 与器件 `power_w`，其余沿用 IR。
- 每次重算走 `tl_validate_json → tl_solve_json → tl_advise_json`，温度场、器件值、诊断与修订号全部替换。
- `tl_solve_json` 现在固定带 `field`；`field` 把单元中心温度平均到网格顶点，仅用于显示。
- `k_in/k_z` 由叠层决定，页面只读；wasm 加载失败时自动退回只读 Result。
- 板面底纹与走线是示意纹理，不代表真实 PCB 布线。

## 6. 当前未实现

- 3D 体素 FVM、板边 Robin/Dirichlet 混合边界。
- STEP/EDA 导入、铜层多边形重建。
- CFD 适配器（OpenFOAM）与网格 GCI。
- 报告导出与多板对比。
