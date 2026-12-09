# PCBA 热仿真工作台 · 内核重构与前端设计方案 v0.1

- 日期：2026-12-08
- 状态：草案（供评审，未动代码）
- 适用项目：`pcba-thermal-lab`（当前版本 0.6.3）
- 参考对象：SolidCraft 0.58.3、FieldCraft 0.10.0、PCBCraft 0.2.0（均为 2026-12-08 仓库快照）

---

## 0. 结论先行

1. **重构的切口是"内核契约"，不是"换个前端皮肤"。** 现在同一套物理在 Python（`thermal_core.py`、`run_case.py`）和 JS（`workbench-solver.js`）里各写一遍，参数表、色标锚点、结温口径又各有副本。只要这三份不收敛，前端做得再漂亮，数字仍然不可信。
2. **选型建议：Rust 内核（std + serde）+ wasm 双端 + WebGL2 前端。** 内核单一源码，桌面端、EDA iframe、CLI、MCP 全部调同一批命令；Python 退居"STEP 网格化与格式转换"；JS 只负责渲染，不算物理。这与三个参考项目的共同骨架一致，但把它们的重型基础设施裁到我们能维护的规模。
3. **交付节奏：先冻结契约与验收，再换实现。** P0 用 1 周把 Thermal IR v1、命令注册表、oracle 案例表冻结；P1 用 2 周让 Rust 2D 内核接管主链路，旧 Python 降级为转换器；3D 体素与报告放 P2。**任何阶段都不允许两套物理同时对外出数。**
4. **前端按"仪器面板"设计，而不是"网页看板"。** 三段式（左：板卡与结论 / 中：3D + 工具条 / 右：结果·参数·诊断），数据色不做色调映射，几何体走双面光照 + 接触阴影 + 像素宽线 + MSAA，目标是把"可信"和"好看"同时立住。

---

## 1. 现状诊断（0.6.3）

| # | 问题 | 证据 | 后果 |
|---|---|---|---|
| 1 | 物理实现双份 | `scripts/thermal_core.py` 与 `extension-lab/build/workbench-solver.js` | 改一处忘一处，结果对不上 |
| 2 | 口径混用 | 现式 `Tj = Tb + P·Rcs + P·Rjc` 是"结→壳→板"串联 | 与 JEDEC 2R 的"结→板 / 结→壳 并联"不一致，误差可达 ±30% |
| 3 | 板导热单值 | 只有面内 `k_eff` | 垂向散热被高估或低估，过孔贡献无法表达 |
| 4 | 缺省值无出处 | `h=10 W/(m²·K)`、`ε=0.90`、过孔"+5%/封顶 2×" | 评审一问就穿；且过孔倍率乘在面内 k 上，方向都不对 |
| 5 | 结果通道手写 | `thermal3d/v1` + manifest 分块 + SHA-256 自校验 | 协议无 schema、无修订号，跨端靠约定 |
| 6 | 前端是"模板改造" | `workbench.template.html` 由 EDA 面板改造，3D 用 Three.js 默认管线 | 布局靠绝对定位补丁，观感与交互落后于参考项目 |

> 结论：0.6.3 的功能面已经够用，欠的是**契约、口径、验证**。重构要把这三样补上，而不是重写一遍功能。

---

## 2. 三个项目里值得拿的，和不值得拿的

| 机制 | 来源 | 判断 | 我们的落地形态 |
|---|---|---|---|
| 分层 crate + CI 强制依赖方向 | SolidCraft / FieldCraft / PCBCraft | **拿** | `crates/` 分层 + `cargo xtask layers`，越层即失败 |
| 命令注册表（UI/CLI/MCP 共用） | 三家都有 | **拿** | `tl-engine::Registry`，约 18 条命令，带 JSON Schema |
| `catalog_revision` + `command_api_version` | PCBCraft | **拿** | 目录 SHA-256 + `if_none_match`，Agent 侧可缓存 |
| `expected_revision` 乐观并发 | PCBCraft | **拿** | 求解/报告必须携带模型与网格修订号，过期即拒 |
| oracle（expected + fixture + 公差理由） | FieldCraft | **拿，优先级最高** | `tests/oracle/<case>/{recipe,expected,fixture}.json` |
| 结果与线程数无关 | FieldCraft | **拿** | 固定归约顺序；`--threads` 只影响速度 |
| 禁止 panic/unwrap（生产代码） | 三家 | **拿** | workspace lints：`unwrap_used`/`expect_used`/`panic` deny |
| 模型决策用精确几何，网格只做显示 | SolidCraft | **拿（简化）** | 板框/开孔用精确多边形；渲染网格另生成 |
| live / headless 双作用域 + 读写根 | PCBCraft | **拿** | `--read-root` / `--write-root`；只读模式禁 `*.save` |
| WASM 插件沙箱 + 审批哈希 | SolidCraft | **暂不拿** | 成本高，先预留 `solver` 能力接口，P3 再评估 |
| 多内核路由（命名门 + 精度门） | SolidCraft | **暂不拿** | 我们只有一套内核，但保留"换求解器必须过 oracle"的规则 |
| 品牌/图标视觉资产 | SolidCraft | **不拿** | LICENSE-BRAND 限制，只借方法不借资产 |
| 纯 Rust GPU 管线（wgpu） | SolidCraft / FieldCraft | **不拿** | 前端必须进 EDA WebView，WebGL2 更稳、包更小 |

---

## 3. 架构总览

```
┌───────────────────────────── 前端（WebGL2，零物理） ─────────────────────────────┐
│  studio/  ·  视口（拾取/剖面/图例/相机）  ·  面板（结果/参数/诊断）  ·  报告预览      │
└───────────────▲───────────────────────────────────────────────▲──────────────────┘
                │ 命令 JSON（同一份契约）                        │ 只读结果流
┌───────────────┴───────────────────┐              ┌────────────┴─────────────┐
│  桌面壳 desktop/server.py（过渡）   │              │  EDA 扩展 iframe（过渡）   │
│  最终 → Tauri 或 wb 静态服务        │              │  .eext + wasm            │
└───────────────▲───────────────────┘              └────────────▲─────────────┘
                │                                               │
        ┌───────┴───────────────────────────────────────────────┴───────┐
        │                     tl-engine（命令注册表 / 修订号）            │
        │  project.*  mesh.*  solve.*  results.*  report.*  params.*    │
        └───────▲───────────────────────▲───────────────────────▲───────┘
                │                       │                       │
        ┌───────┴───────┐       ┌───────┴───────┐       ┌───────┴───────┐
        │  tl-model     │       │  tl-mesh      │       │  tl-solve     │
        │  IR + 校验     │       │  2D 网格/3D 体素 │       │  FD / FVM     │
        └───────▲───────┘       └───────▲───────┘       └───────▲───────┘
                │                       │                       │
        ┌───────┴───────────────────────┴───────────────────────┴───────┐
        │  tl-physics（2R/Ψ、叠层各向异性、过孔、对流关联式、辐射线性化）    │
        │  tl-geom（板框/焊盘/过孔；STEP 三角形导入）                      │
        │  tl-core（单位、量纲、ID、错误码）                              │
        └───────────────────────────────▲───────────────────────────────┘
                                        │
                              ┌─────────┴─────────┐
                              │  tl-oracle（金标）  │
                              └───────────────────┘
```

运行形态：

- **桌面**：`thermal-studio`（静态前端）+ 本地 `tl-cli serve`（127.0.0.1，随机端口 + 一次性 token）。
- **EDA 扩展**：`.eext` 里加载 `tl-wasm`，前端同一份 `studio/` 构建产物。
- **Agent / CI**：`tl-cli run case.json --out result.json` 或 `tl-cli mcp`（stdio）。
- **兼容**：`thermal3d/v1` 作为导出适配器保留一个版本周期，新前端只吃 `thermal3d/v2`。

---

## 4. 选型理由（为什么是这套）

| 决策 | 选择 | 理由 | 放弃的方案与原因 |
|---|---|---|---|
| 内核语言 | **Rust 2024，std + serde** | 与三家同栈；无 GC、可 wasm、数值可复现；`#![forbid(unsafe_code)]` | Python：双端要再写一份 JS；C++：构建与离线分发成本高 |
| 内核接口 | **C ABI + JSON 字符串**（`tl_alloc/tl_free/tl_call`） | 不引 `wasm-bindgen`，EDA WebView 与 Node 都能直接用 | bindgen：版本耦合、包体大 |
| 前端 | **原生 WebGL2 + 原生 JS** | 无构建、可离线、可内联进 `.eext`；渲染完全可控 | Three.js：包 600 KB+、默认管线正是当前短板；wgpu：WebView 兼容性差 |
| 桌面壳 | **P1 保留 `server.py`，P3 再评估 Tauri** | 先换内核，壳的替换不影响契约 | 立刻上 Tauri：引入 Rust GUI 依赖与签名问题 |
| 求解器 | **2D 有限差分（主）+ 3D 体素 FVM（P2）** | 与现有能力连续，oracle 可逐级扩展 | 直接上 CFD：周期与验证成本都不可控 |
| 数据契约 | **Thermal IR v1（JSON，显式单位）** | 跨端/跨语言/可存档；Agent 可读 | 自定义二进制：调试与评审不友好 |

Rust workspace 依赖策略：**运行时只允许 `serde` / `serde_json`**；`clap` 不进内核（CLI 手写参数解析）；不引 `anyhow`（错误码自己定义）。

---

## 5. 内核数据契约：Thermal IR v1

### 5.1 顶层结构

```json
{
  "schema": "thermal-ir/v1",
  "meta": { "case": "ZYXM2605-01", "created": "2026-12-08T10:00:00+08:00",
            "source": { "eda": "lceda", "project": "ZYXM2605-01.eprj3", "step_sha256": "…" } },
  "revisions": { "model": "sha256:…", "mesh": "sha256:…", "result": null },
  "board": { "outline_mm": [[0,0],[100,0],[100,80],[0,80]],
             "thickness_mm": 1.6, "origin": "bottom-left" },
  "stackup": { "layers": [
      { "name": "L1", "kind": "copper", "t_mm": 0.035, "coverage": 0.62 },
      { "name": "core", "kind": "dielectric", "t_mm": 1.53, "k": 0.25 } ] },
  "vias": { "count": 412, "diameter_mm": 0.3, "plating_um": 25, "pitch_mm": 0.8 },
  "components": [
      { "ref": "U1", "footprint": "QFN48", "x_mm": 42.0, "z_mm": 38.0,
        "w_mm": 7, "d_mm": 7, "h_mm": 0.9, "power_w": 3.2,
        "thermal": { "model": "2r", "theta_jb": 12.0, "theta_jc": 4.5,
                     "theta_jc_top": 6.0, "source": "datasheet:p.7" },
        "t_limit_c": 125 } ],
  "boundary": { "ambient_c": 25, "h_top": 8.0,
                "h_correlation": "natural_vertical_plate",
                "emissivity": 0.85, "t_surround_c": 25,
                "radiation": "linearized" },
  "solver": { "kind": "fd2d", "grid_mm": 0.5, "tol_rel": 1e-4,
              "max_iter": 20000, "threads": 1 },
  "provenance": [ { "field": "components.U1.power_w", "from": "params", "note": "TDP 3.2 W" } ]
}
```

规则：

1. **单位显式**：所有几何 `_mm`、温度 `_c`、功率 `_w`、热阻 `K/W`；内核入口统一换算 SI，出口再换回。
2. **修订号是内容哈希**：`model` 覆盖除 `revisions.result` 外的规范化 JSON；`mesh` 覆盖网格与求解设置；`result` 覆盖结果体。命令返回 `result_revision`，前端与 Agent 用它判断"这份数是不是这份模型算的"。
3. **口径必须显式**：`thermal.model` 取 `"2r" | "psi" | "single_r"`；`psi` 时字段为 `psi_jb/psi_jc/psi_jt`，且 `source` 必填。禁止"缺省按 2R 处理"。
4. **未知即拒绝**：校验器拒绝未知字段与缺失 `source`，不做静默兜底。
5. **几何决策用精确值**：板框、开孔、器件占地用多边形/矩形精确计算；渲染网格单独生成，不参与面积与重叠判定。

### 5.2 器件热网络

- `2r`：`Tj = Tb + P·θJB` 与 `Tj = Tc + P·θJC` 两条并联支路；出数时同时给 `Tj_from_board`、`Tj_from_case`，取高者并标注"保守取大"。
- `psi`：`Tj = Tb + P_total·ΨJB`；`Tc = Tj − P_total·ΨJT`；不参与 θ 混算。
- `single_r`：仅 `Rth_ja` 或 `Rth_jc` 单值，结果强制打 `assumption: single_resistance` 标签，报告里单列。
- 加散热器时：`psi` 失效，切回 `2r` 并新增 `Rth_tim + Rth_sink` 串联到环境。

### 5.3 板等效导热（照公开公式落地）

面内并联：

\[
K_{in}=\frac{\sum_i t_i\left(\frac{A_i}{100}K_{Cu}+\left(1-\frac{A_i}{100}\right)K_{FR4}\right)+\left(t-\sum_i t_i\right)K_{FR4}}{t}
\]

垂向串联：

\[
K_{thro}=\frac{t}{\sum_i \frac{t_i}{\frac{A_i}{100}K_{Cu}+\left(1-\frac{A_i}{100}\right)K_{FR4}}+\frac{t-\sum_i t_i}{K_{FR4}}}
\]

过孔（体积分数法，替代"每孔 +5%"）：

\[
f_v=\frac{n\cdot \pi d^2/4}{A},\qquad k_{z,eff}=f_v k_{Cu}+(1-f_v)k_{FR4}
\]

这三条都进 `tl-physics`，并在 oracle 里各配一个可手算案例。

### 5.4 边界与辐射

- 对流：`h` 由关联式给出（自然对流竖直板 / 水平板 / 强制对流），必须记录 `h_correlation` 与特征长度；查不到就退回用户显式输入并打 `assumption`。
- 辐射：`q = ε σ (T^4 - T_s^4)` 线性化为 `h_r = 4 ε σ T_m^3`，在报告里单列辐射占比。
- 缺省值只允许出现在示例工程，不写在物理层。

---

## 6. 求解器设计

**2D 稳态（主）**：矩形网格有限差分，面导热系数取调和平均；边界为 Robin（对流+辐射）与 Dirichlet（安装孔/固定温度）混合。迭代用 SOR（红黑交替，固定顺序），收敛判据双条件：

\[
\frac{\|r\|_2}{\|b\|_2}<10^{-4}\ \wedge\ \frac{|Q_{in}-Q_{out}|}{Q_{in}}<1\%
\]

**3D 体素（P2）**：同一套守恒式，六面体 FVM；叠层与过孔各向异性直接进面导纳，不再做"等效 k"二次近似。

**确定性**：所有归约按索引顺序展开，禁止 `HashMap` 迭代参与数值；`threads>1` 只切分扫描区间，结果必须逐位一致（oracle 里用 `--threads 1|4` 各跑一次比对）。

**输出**：节点温度场、器件 `Tc/Tj`、残差历史、能量平衡、警告列表（`assumption` / `out_of_model`）。

---

## 7. 命令与协议（tl-engine）

```json
{ "command": "solve.run",
  "params": { "expected_model_revision": "sha256:…", "expected_mesh_revision": "sha256:…" },
  "revision": 42 }
```

| 命令 | 作用 | 作用域 | 关键参数 |
|---|---|---|---|
| `project.open` | 打开/导入工程 | read | path、format |
| `project.validate` | IR 校验并返回问题清单 | read | strict? |
| `params.list` / `params.set` | 参数表读写（带来源） | read/write | key、value、expected_revision |
| `mesh.build` | 生成 2D 网格/3D 体素 | headless | grid_mm、refine |
| `mesh.inspect` | 网格质量与面数 | read | — |
| `solve.run` | 稳态求解 | headless/live | expected_*_revision |
| `results.summary` | 器件榜、全局指标 | read | top_n |
| `results.field` | 温度场（压缩/分块） | read | layer、encoding |
| `results.diff` | 两次结果对比 | read | base、head |
| `report.export` | 报告（HTML/PDF/MD） | write | template、path |
| `case.run` | 端到端流水线 | headless | case.json |
| `catalog.describe` | 命令目录 + 版本 | read | if_none_match |

协议细节（照 PCBCraft 的做法裁剪）：

- `list_commands` 返回 `{command_api_version, catalog_revision, commands[]}`；`describe_command` 带参数 schema。
- `catalog_revision` 为目录规范化 JSON 的 SHA-256；客户端可用 `if_none_match` 跳过重复拉取。
- 所有写命令要求 `expected_revision`；不匹配返回 `E_REVISION_CONFLICT`，并回传当前修订。
- 大结果（温度场）走 `results.field` 分块：首帧 64 KiB，超限切 16 MiB 帧通道，保留修订校验。
- 只读模式（EDA 内）拒绝 `report.export` 之外的所有写命令，且写根必须是用户显式授权目录。

---

## 8. 验证体系（oracle）

目录：

```
tests/oracle/<case-id>/
  recipe.json      # 用命令构造模型（可复现）
  expected.json    # 解析解/文献值 + 公差 + 理由
  fixture.json     # 冻结的本次输出（超出 1e-9 相对即红）
```

首批 12 个案例（P0 必须全绿）：

| ID | 验什么 | 期望来源 | 公差 |
|---|---|---|---|
| `plate-1d` | 一维导热+对流 | 解析解 | 1e-6 rel |
| `plate-2layer` | 叠层 K_in / K_thro | 手算 | 1e-9 rel |
| `via-fraction` | 过孔 f_v 等效 k_z | 手算 | 1e-9 rel |
| `2r-network` | 2R 并联结温 | 解析 | 1e-9 rel |
| `psi-network` | ΨJB/ΨJT 口径 | JESD51-12 例子 | 1e-6 rel |
| `hotspot-3chip` | 三热源叠加 | 解析（格林函数近似） | 2% rel |
| `edge-robin` | 边界换热 | 解析 | 1% rel |
| `radiation-only` | 辐射线性化 | Stefan–Boltzmann 手算 | 1% rel |
| `mesh-convergence` | 网格 0.5/0.25/0.125 mm | 自收敛 | 单调收敛 |
| `energy-balance` | 能量守恒 | 内部 | <1% |
| `determinism` | threads 1 vs 4 | 自身 | 逐位一致 |
| `case-zyxm` | 真实主控板回归 | 冻结基线 | 2% rel |

门禁：`cargo xtask oracle`（本地）/ CI 跑同一套；任何 `fixture.json` 变更必须在 PR 里单独解释。

---

## 9. 前端设计

### 9.1 信息架构

```
┌ 顶栏 48px ───────────────────────────────────────────────────────────────┐
│ 品牌 · 案例选择 · 修订号 · 运行状态 · 运行/重算 · 对比 · 导出        │
├ 左栏 280px ─────┬ 视口（自适应） ──────────────────┬ 右栏 360px ────────┤
│ 板卡信息         │ 工具条：选择/剖面/图层/正交/截图  │ 结果｜参数｜诊断    │
│ 关键结论（3 条） │                                    │ （Tab 内容）        │
│ 高温榜 Top5      │        3D 场景                     │ 器件详情 / 参数滑杆 │
│ 色标 + 锚点      │                                    │ 警告与假设清单      │
├ 状态栏 28px ────────────────────────────────────────────────────────────┤
│ 网格节点 · 迭代 · 残差 · 能量平衡 · 版本 · 离线标志                      │
└─────────────────────────────────────────────────────────────────────────┘
```

### 9.2 视觉语言（tokens）

| token | 值 | 用途 |
|---|---|---|
| `--bg` | `#0B0F14` | 页面底 |
| `--panel` | `#111821` | 面板 |
| `--panel-2` | `#151E29` | 卡片/输入 |
| `--line` | `#1F2B38` | 分隔线 |
| `--text` | `#E6EDF5` | 主文字 |
| `--muted` | `#8FA3B8` | 次级文字 |
| `--accent` | `#4CC2FF` | 主操作/选中 |
| `--warn` | `#FFB454` | 假设/警告 |
| `--danger` | `#FF6B6B` | 超限 |
| `--ok` | `#57D9A3` | 收敛/通过 |
| 字号 | 20/13/12/11 | 标题/正文/标签/微标签 |
| 圆角 | 6px | 统一 |
| 间距 | 8 的倍数 | 栅格 |

字重只用 400/600；数字全部 `font-variant-numeric: tabular-nums`，避免跳动。

### 9.3 3D 渲染管线（P0 全部实现）

1. `powerPreference: high-performance`、`antialias: true`（MSAA）。
2. 颜色管理：着色器内 sRGB→线性，输出线性→sRGB；**数据色不做色调映射**。
3. 双面光照：法线翻转到朝向视线，key + fill + rim，高光指数 40；器件 `flatShading` 才读得出体积。
4. 接触阴影：板下柔和投影 + 地面渐隐网格；不投射真实阴影贴图（成本/收益不划算）。
5. 像素宽线：器件轮廓、板框用实例化四边形在屏幕空间展开，宽度 1–1.5 px。
6. 深度偏置：焊盘/丝印叠在板面上用 `polygonOffset` 等价的分层绘制顺序，杜绝 z-fighting。
7. 相机：阻尼轨道、双击聚焦、`F` 适配、正交/透视切换、方位立方体。
8. 拾取：ID 缓冲离屏渲染，`readPixels` 一次取 1 像素；悬停 60 Hz 节流。
9. 图例即色标：改动色标锚点，画面同帧重算顶点温度→颜色。
10. 截图：2× 离屏渲染，带状态栏信息，供报告直接用。

### 9.4 交互流

- **选中**：单击器件 → 右栏"结果"显示 `Tj/Tc/P/θ` 与来源；再点空白取消。
- **聚焦**：双击器件 → 相机 300 ms 缓动到近景；`Esc` 回全局。
- **剖面**：`剖面` 开关按 X 平面裁切，露出内层与过孔（P1）。
- **参数即改即算**：滑杆松手 150 ms 防抖后重算；旧结果保留，直到新结果回来（避免闪烁）。
- **对比**：顶部"对比"切换，色标改为 ΔT 双色发散图，右栏给 Top5 变化。
- **状态**：空工程、求解中、收敛失败、超温、离线、只读六种状态都要有明确文案与下一步动作。

### 9.5 交互与状态补充

- 首屏默认选中 U1（最高结温器件），右栏直接给"结论 + 口径 + 来源"，避免用户先面对空面板。
- 悬停提示只给"功耗 / 外壳温度 / 结温"三项，避免浮层遮挡；完整字段进右栏。
- 参数滑杆松手后 150 ms 防抖重算，重算期间保留旧画面，结果回来再换色，不闪屏。
- 任何"模型外"与"假设"在诊断页常驻，并进入报告；不允许只写日志。
- 顶部"对比上版"在本期置灰并注明 P1，不做假按钮。

### 9.6 原型实现范围（本期交付）

已实现（可在 `thermal-studio.html` 中实际操作）：

- 三段式布局、设计 token、结果/参数/诊断三页签；
- 原生 WebGL2 视口：sRGB 管线、双面光照、像素宽线、多边形偏移分层、接触阴影、地面网格、MSAA、ID 缓冲拾取；
- 悬停提示、单击选中 + 轮廓高亮、双击聚焦、适配/正交/器件显隐/截图；
- 参数即改即算（环境温度、h、K_in、K_thro、功耗倍率），色标四锚点随结果更新；
- 能量平衡、残差、迭代数、耗时在状态栏与诊断页同步。

未实现（下一阶段）：

- 真实 STEP / 工程板导入与 Rust 内核联调（当前用内嵌演示求解器，示例数据）；
- 剖面视图、结果对比（ΔT）、报告导出、MCP 工具调用；
- 多板/多工况与历史版本管理。

### 9.7 性能预算

| 指标 | 目标 |
|---|---|
| 首屏（本地文件） | ≤ 1.5 s |
| 30 万三角面 | ≥ 60 fps（1080p，集显 ≥ 30 fps） |
| 拾取延迟 | ≤ 5 ms |
| 求解（160×120 网格） | ≤ 150 ms |
| 包体（studio，未压缩） | ≤ 600 KB |

---

## 10. 目录结构（目标态）

```
pcba-thermal-lab/
  crates/
    tl-core/      单位、ID、错误码
    tl-model/     IR 结构、校验、修订哈希
    tl-geom/      板框/焊盘/过孔、STEP 三角形导入
    tl-mesh/      2D 网格、3D 体素、质量门
    tl-physics/   叠层、过孔、2R/Ψ、对流、辐射
    tl-solve/     FD / FVM、收敛、确定性
    tl-engine/    命令注册表、作用域、修订冲突
    tl-oracle/    金标案例加载与比对
    tl-cli/       run / serve / mcp
    tl-wasm/      C ABI 导出
  studio/         前端（原生 JS + WebGL2，构建=拼接）
  tools/          STEP 转换、报告模板、数据迁移（Python 保留）
  tests/oracle/   金标案例
  doc/            设计、口径、验收（README 保持对外口径）
```

迁移映射：

| 现有 | 去向 |
|---|---|
| `scripts/thermal_core.py` | 删除；公式进 `tl-physics`，对照进 oracle |
| `extension-lab/build/workbench-solver.js` | 删除；前端只读结果 |
| `scripts/step_to_mesh.py` / `step_to_workbench.py` | 保留为 `tools/` 转换器，输出 `thermal3d/v2` |
| `scripts/params.py` | 参数表迁进 `params.json`，来源字段强制 |
| `desktop/server.py` | P1 保留，接口改调 `tl-cli serve` |
| `thermal3d/v1` | 保留一个版本的导出适配器 |

---

## 11. 迁移路线与验收

**P0（1 周）契约冻结**
- 产出：IR schema、命令目录、12 个 oracle 案例骨架、前端设计稿与本原型。
- 验收：schema 校验器拒绝未知字段；`catalog_revision` 稳定；原型可交互演示。

**P1（2 周）内核接管**
- 产出：Rust 2D 内核 + wasm + CLI；桌面端跑通真实主控板；oracle 12 例全绿；`threads 1|4` 一致。
- 验收：与旧结果差异 < 2%（口径差异单独解释）；前端零物理代码；EDA iframe 可加载 wasm。

**P2（2 周）三维与报告**
- 产出：3D 体素求解、剖面、报告导出（HTML/PDF）、结果 diff。
- 验收：体素档与 2D 档在薄板极限下一致（<3%）；报告数字与画面同源。

**P3（按需）Agent 与生态**
- 产出：MCP 工具集、`case.run` 流水线、参数溯源报告、可选插件接口。

**不做**：CFD 湍流、瞬态大时间尺度、多板耦合、云端协同。这些明确写在"模型外"。

---

## 12. 风险与待定

| 风险 | 影响 | 对策 |
|---|---|---|
| Rust/wasm 工具链与 EDA WebView 兼容 | 高 | P0 先用一个 200 行 wasm 冒烟件验证；不行则退"内核 TypeScript 单源"，契约不变 |
| STEP 网格化仍在 Python | 中 | 短期保留转换器；P2 再评估 `truck`/自研 |
| oracle 基线漂移 | 中 | fixture 冻结 + 变更必须单独 PR；CI 阻断 |
| 竞品对标数据缺失 | 中 | 只用解析解/JEDEC 标准板/公开论文，不伪造"对标 Icepak" |
| 前端视觉工期 | 中 | 先做 P0 管线，P1 再补剖面与对比 |

待定项（需产品决策）：
1. 报告是否必须 PDF（涉及字体与离线打包）。
2. 是否需要多板对比（影响 IR 顶层是单板还是工程）。
3. EDA 扩展是否继续保留（影响 wasm 体积预算）。

---

## 附录 A 口径速查

- `Tc`：器件外壳温度（封装顶面），由 `Tj − P·θJC` 或 `Tj − P·ΨJT` 得到，报告必须注明用的是哪一个。
- `Tb`：器件正下方板面平均温度（占地范围内节点均值）。
- `Tj`：结温；2R 时并列给出两条支路结果，取大者并标注"保守"。
- `θ` 与 `Ψ` 不可混算；`θJA` 只用于选型对比，不用于本工具出数。
- 任何 `assumption` 必须在 UI 与报告中可见，不允许只写在日志里。
