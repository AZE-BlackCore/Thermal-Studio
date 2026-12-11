# Thermal IR v1

> schema: `thermal-ir/v1`。所有字段显式单位；未知字段拒绝；入口统一换算 SI。

## 1. 顶层

```json
{
  "schema": "thermal-ir/v1",
  "meta": { "case": "...", "created": "...", "source": { "eda": "...", "project": "...", "step_sha256": "..." } },
  "board": {
    "outline_mm": [[0,0],[100,0],[100,80],[0,80]],
    "cutouts_mm": [[[40,30],[60,30],[60,50],[40,50]]],
    "thickness_mm": 1.6,
    "stackup": { "layers": [...] },
    "copper_polygons": [{ "layer_id": 1, "net": "VCC", "kind": "pour", "points_mm": [...], "area_mm2": 12.5 }],
    "via_instances": [{ "x_mm": 2.0, "z_mm": 2.0, "diameter_mm": 0.6, "hole_diameter_mm": 0.3, "net": "GND", "via_type": "thru" }]
  },
  "vias": { "count": 412, "diameter_mm": 0.3, "plating_um": 25 },
  "components": [...],
  "boundary": {...},
  "solver": {...},
  "provenance": [...],
  "assumptions": ["..."]
}
```

`meta.created`、`provenance` 不参与 `model_revision`；板框、叠层、过孔、器件、边界、求解设置与 `assumptions` 参与。

## 2. 板与叠层

`board.outline_mm`：简单多边形，至少 3 点，逆时针/顺时针均可；奇偶规则填充。

`board.cutouts_mm`：板内挖槽/开孔环，坐标与外轮廓同系。2D 网格会把环内单元置为非激活；当前三维体素尚未解析孔壁，这一点在导入报告和 assumptions 中保留告警。

`board.copper_polygons[]`：导出的覆铜/填充多边形。2D 求解按单元内 3×3 采样估算与 `layer_id` 匹配多边形的覆盖分数；分数叠加在该铜层基线覆盖率上，未匹配层位回退叠层 `coverage`。当前是采样估算，不做精确多边形裁剪积分；三维体素仍未按多边形逐单元映射。

`board.via_instances[]`：逐个过孔的位置、外径、孔径、网络和类型；顶层聚合 `vias` 仍用于面积分数等效 `k_z`。

`board.stackup.layers[]`：

| 字段 | 类型 | 规则 |
|---|---|---|
| `name` | string | 层名 |
| `kind` | `copper` \| `dielectric` | 层类型 |
| `t_mm` | number | > 0 |
| `coverage` | number? | 铜层必填，0–1 |
| `k_w_mk` | number? | 介质层必填，> 0 |

未覆盖的板厚余量按 FR-4 `0.3 W/(m·K)` 处理。

等效物性按整板叠层给出报告值；2D 求解时每个激活单元按 3×3 采样得到的覆铜多边形覆盖分数重算面内等效 `k_in`，相邻单元边导纳取两侧单元平均值。

整板等效物性：

\[
k_{in}=\frac{\sum_i t_i k_i + t_{rem}k_{FR4}}{t}
\]

\[
k_z=\frac{t}{\sum_i t_i/k_i + t_{rem}/k_{FR4}}
\]

过孔按面积分数混合：

\[
f_v=\frac{n\pi d^2/4}{A},\qquad k_{z,eff}=f_v k_{Cu}+(1-f_v)k_z
\]

## 3. 器件

```json
{
  "ref": "U1", "footprint": "QFN48",
  "x_mm": 42, "z_mm": 38, "w_mm": 7, "d_mm": 7, "h_mm": 0.9,
  "power_w": 2.4,
  "thermal": { "model": "2r", "theta_jb": 12.0, "theta_jc": 4.5, "source": "datasheet:p7" },
  "t_limit_c": 125
}
```

`thermal.model`：

- `2r`：必须 `theta_jb`、`theta_jc`；`Tj = max(Tb+P·θJB, Tb+P·θJC)`，壳温支路以板温为参考。
- `psi`：必须 `psi_jb`、`psi_jt`；`Tj = Tb+P·ΨJB`，`Tc = Tj−P·ΨJT`。
- `single_r`：必须 `rth`；只作一阶筛选。只有 `θJA` 或单条 `θJC` 时使用，来源必须写清。
- `none`：无规格书热阻；`Tj = 板温`，不估算结温。功耗仍进入板级热源，报告单独统计 `power_unverified_components`。

`thermal.source` 必填，取值建议 `datasheet:<mpn>@p1`、`thermal-map:<file>`、`no-thermal:datasheet:<mpn>`、`missing:datasheet`。`θJA` 只能作为 `single_r` 上界，不能冒充 2R 的 `θJB`。

## 4. 边界

```json
{
  "ambient_c": 25,
  "h_top_w_m2k": 24,
  "h_bottom_w_m2k": 24,
  "h_correlation": "user:natural_convection_estimate",
  "emissivity": 0.85,
  "t_surround_c": 25,
  "radiation": "linearized",
  "t_mean_c": 45
}
```

- `h_top_w_m2k` 是**纯对流**，不含辐射；`h_bottom_w_m2k` 缺省取顶面值。
- `h_correlation` 必填，记录关联式/实测/用户来源。
- `radiation=linearized` 时 `h_r=4εσT_m³`；`t_mean_c` 缺省按 `ambient+20℃`。
- `h≤10` 且开辐射会给出“组合口径/重复计辐射”警告，不直接拒绝。

## 5. 求解设置

```json
{
  "kind": "fd2d",
  "grid_mm": 0.5,
  "max_cells": 200000,
  "tol_rel": 0.0001,
  "max_iter": 20000,
  "balance_tol_pct": 1.0
}
```

求解器 `kind` 支持 `fd2d` 与 `fd3d`；`solve` 对应 `fd2d`，`solve3d` 对应 `fd3d`，不能混用。`max_cells` 触顶时网格自动放大，并在 Result 的 `quality` 里标 warn。

## 6. 结果与修订号

Result schema：`thermal-ir/result/v1`。

- `model_revision`：物理模型内容 SHA-256。
- `mesh_revision`：板框 + 实际网格 + 网格设置 SHA-256。
- `result_revision`：结果体（该字段置空）SHA-256。

`summary` 固化板框尺寸、`k_in/k_z`、铜层数、`p02/p50/p90`；三维结果另带 `t_max_3d_c/t_min_3d_c`（全体激活体元），`t_max_c` 仍指板面。`components` 固化每个器件的几何、`Tb/Tj/Tc`、余量与热阻来源，前端无需再读 IR。

`field` 为可选二维显示场：CLI `--embed-field` 写入，`tl_solve_json` 固定写入；schema `thermal-ir/field/v1`。单元中心温度平均到网格顶点，`nx/ny` 是顶点数，仅供渲染，不参与求解。

三维结果用可选 `field3d`：schema `thermal-ir/field3d/v1`，`nx*ny*nz` 的 `Option<f64>`，未激活体元为 `null`；`field` 为空。

诊断 schema：`thermal-ir/advice/v1`，`summary.quality` 为 `ok|warn|fail`，有 `fail` 时 CLI 退出码 3。
