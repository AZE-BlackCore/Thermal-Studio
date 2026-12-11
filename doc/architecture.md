# 内核架构（v0.3.0）

## 1. 依赖方向

```text
tl-cli ───────────────► tl-engine ──────► tl-solve
  │                        │                 │
  │                        ├─────────────► tl-model
  │                        └─────────────► tl-oracle
  ├──────────────────────► tl-oracle
  ├──────────────────────► tl-eda ───────► tl-model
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
- `tl-eda` 只把嘉立创 EDA CLI 导出契约映射成 IR；不解析 `.eprj3/.epcb2`，不复制物理。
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

- 面导纳：单元面内 `k_in` 由单元内 3×3 采样得到的覆铜多边形覆盖分数局部重算；边导纳取相邻两单元 `k_in` 平均，`g_x = k_in · t · dz / dx`，`g_z = k_in · t · dx / dz`。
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

CLI 命令：`validate / solve / advise / eda-import / catalog / oracle`。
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

`studio/thermal-studio-step.html` 是真实 STEP 结果的只读页面：数据来自 `target/lceda-real-step-result3d.json`，把 `field3d` 取板顶层 `k=33`（`y≈0.833 mm`）压成 `field`，按 `THERMAL_IR.board.outline_mm` 裁掉板外三角形，并重建板框多边形；页面不加载 wasm，禁止在线重算。板体与器件几何来自 `target/step-scene.json`：`tools/lceda/build_step_scene.mjs` 用 OpenCascade WASM 三角化 STEP，`tools/lceda/build_step_studio.mjs` 把 `window.STEP_SCENE` 内联进页面。104/139 个位号直接绘制真实网格，35 个无 STEP 实体的位号回退 EDA 块体。

`studio/step-model.html` 是只显示机械几何的独立查看器：同样内联 `window.STEP_SCENE`，不叠加温度场；`tools/lceda/build_step_model.mjs` 用 `studio/step-model.template.html` 生成，提供等轴测/顶视/底视/正视/侧视和自由旋转。`thermal-studio-step.html` 也内置同一模型视图：工具栏“模型”切换，URL `#model` 直接进入。

### 5.1.1 桌面统一场景内核

桌面端不再把参考项目的内核并排接入，而是由 `crates/tl-scene` 承担一个场景内核：

```text
STEP ── solidcore_step/product/ops/tess ──┐
IR ─── tl-model BoardModel/Anchor ─────────┼── TSM2 ── WebGL2
field.csv ── SurfaceField/sample/color ────┘
```

- `geometry.rs`：唯一几何入口；`solidcore` 负责 B-rep、装配变换和三角化，不引入第二套 B-rep。
- `board.rs`：从 `ThermalIr` 取板框、厚度和器件锚点；STEP body 中心按板框归一化后匹配最近位号，未命中保留机械件。
- `field.rs`：按板厚取 `field.csv` 的板顶面层，双线性采样到板体顶点，生成 RGB；图例元数据随 header 返回。
- `TSM2`：`magic + u32 header 长度 + JSON header + 顶点/索引/颜色`，header 带 `reference_count`、`matched_bodies`、`field`、`skipped`、`warnings`。前端只读二进制并上传 VAO。

PCBCraft 的 `board-solid` 仍不进入桌面依赖，避免拖入编辑器和引擎层；FieldCraft 的 `fieldcraft-render` 也不作为几何依赖，只抽取其“场与几何分离”的职责。旧 `studio/` 预生成页面继续使用 `occt-import-js` 的 `step-scene.json`，与桌面 TSM2 是两条独立链路。

### 5.1.2 内置 Agent MCP / CLI

```text
桌面设置页 ── save_agent_settings ──┐
                                   ├── agent-settings.json
thermal-studio-agent ── config ────┘
        ├─ mcp: stdio JSON-RPC
        │   ├─ thermal_run / thermal_import / thermal_inspect
        │   ├─ thermal_studio_status
        │   └─ thermal_library_list/save/delete/reset/directory
        │      thermal_analyze_datasheet
        └─ cli: run / import-only / inspect / library / analyze / config / doctor
                     │
                     ├─ tl_agent::engine ── tl-eda + tl-solve
                     └─ tl_agent::library_ops ── tl-library
```

- `crates/tl-agent` 是独立库和二进制；桌面 installer 用 Tauri `externalBin` 把 `thermal-studio-agent.exe` 放到主程序同目录。
- 配置与桌面共用 `%APPDATA%\com.aze.thermalstudio.desktop\agent-settings.json`，避免两套路径规则。
- `config.rs` 保存开关、同意时间、允许目录、写权限和默认求解参数；`engine.rs` 对每次输入/输出做 canonicalize 后按允许目录前缀校验，并在进入导入/求解前校验 solver、体元上限、环境温度、顶面对流系数、网格尺寸和非空路径；`library_ops.rs` 复用 `tl-library` 并把库写操作纳入同一写权限门禁。
- MCP 初始关闭；`tools/call` 每次重新读取设置，检查 `mcpEnabled`、同意状态和允许目录。只有 `thermal_studio_status` 可在关闭时查询状态。
- 设置页的“同意”不是 UI 装饰：`save_agent_settings` 丢弃前端传入的时间戳，只接受显式 `consentAccepted` 并在 Rust 侧写入同意时间。Agent 接口不提供修改开关、同意书、允许目录或写权限的工具，避免外部 Agent 自行提权。

### 5.1.3 器件库管理与规格书分析

```text
crates/tl-eda/data/component-library.json（内置，只读）
                 │
                 ├── tl-library::merged_library ──► ImportOptions.library
                 │                                  ├─ 桌面 run_simulation
                 │                                  └─ tl-agent::engine
用户覆盖库 ◄── tl-library::store ──┘
默认：%APPDATA%\com.aze.thermalstudio.desktop\component-library-user.json
自定义：<用户目录>\component-library-user.json
目录设置：component-library-settings.json

PDF / Markdown / TXT ──► tl-library::datasheet::analyze
                          ├─ pdf-extract 文本层
                          ├─ θJA/θJC/θJB 热阻表与逐行标签
                          ├─ Tj 上限 / Pd max / 封装
                          └─ candidate + evidence + warnings（不自动写库）
```

- `crates/tl-library` 是独立层，避免把 PDF 依赖和用户库文件管理塞进 `tl-eda`；`store.rs` 按 MPN 合并内置与用户覆盖，`datasheet.rs` 只产出候选。
- 内置 JSON 不修改；编辑内置条目写同 MPN 的用户覆盖，恢复内置删除覆盖，自定义条目可直接删除。合并库在每次求解时构造并注入 `ImportOptions.library`，桌面与 Agent CLI/MCP 使用同一份用户库。
- `LibraryManagerView` 返回 `builtin` / `override` / `custom` 来源和统计，并返回用户库目录、默认目录、设置文件与来源（`default` / `custom` / `env`）；Tauri 命令为 `get_library_manager`、`set_library_dir`、`save_library_entry`、`delete_library_entry`、`reset_library_entry`、`analyze_datasheet`；Agent MCP/CLI 经 `tl-agent::library_ops` 暴露同语义接口。
- 目录切换由 `set_library_directory` 处理：目标目录必须为绝对路径；目标没有 `component-library-user.json` 时复制当前用户库，目标已有库文件则直接使用，旧文件不删除。`THERMAL_STUDIO_LIBRARY` 环境变量优先级最高，设置后管理器只读路径并禁止切换。
- 解析器优先按规格书文件名匹配内置 `source_pdf/source_md`，以便保留档案上下文；然后从正文提取。热阻支持“标签 + 数值 + °C/W”行、表头 `θJA θJC Unit` 后的数据行，以及 `THERMAL METRIC ... UNIT` 分行表。多档 θJA 取最大，θJC/θJB 取第一档，并写 warning。
- 扫描件无文本层直接拒绝；跨页复杂表格仍可能漏项。任何候选保存前都必须人工核对证据行与封装条件，这是“零容错”边界，不是自动建库。

## 5.2 嘉立创 EDA 导入

```text
lceda-pro invoke tools/lceda/export_thermal.js
  │ 扩展 API：板框、封装几何、物理叠层、器件 3D 模型、STEP、Protel2 网表、BOM
  ▼
thermal-eda/export/v1 JSON + board.step
  │ tl-eda::parse_export_text（兼容 {ok,value} 外壳）
  ▼
tl-eda::import_export
  ├─ 外轮廓取最大闭环，平移到左下角原点
  ├─ 挖槽环 → `board.cutouts_mm`，2D 网格扣除孔内单元
  ├─ 叠层 → copper/dielectric，覆盖率缺失按 0.5
  ├─ 过孔 → `board.via_instances` 与顶层聚合 `vias`
  ├─ 覆铜多边形 → `board.copper_polygons`；2D 3×3 采样覆盖分数进入局部 `k_in`，三维体素仍按整板叠层等效
  ├─ 器件中心、bbox、旋转 → 轴对齐占位
  ├─ getState_Model3D 的 H → h_mm；模型名/uuid 保留
  ├─ 整板 STEP → 装配树 + 位号包围盒；匹配项覆盖 x/z/h 与层位
  ├─ 网表 → IR.schematic.nets；BOM → 器件 attrs
  ├─ 内置器件库：MPN/Device/Value → 规格书热阻与结温上限
  └─ 热参数 CSV 覆盖功耗/热阻/结温上限
  ▼
thermal-ir/v1 + import report + thermal.csv 模板
```

约束：

- 不直接读写 `.eprj3/.epcb2`；只消费 CLI `invoke` 返回，避免和编辑器双写冲突。
- `h_mm` 与 STEP 装配包围盒是 3D 热求解依据；`solve3d` 用覆盖后的 `h_mm` 建器件块体。桌面客户端的显示层由 `crates/tl-scene` 调 SolidCraft `solidcore` 解析/三角化 STEP 并叠加板面温度场，不复用体素网格；旧 `studio/` 预生成页面仍使用 `occt-import-js` 产出的 `step-scene.json`。
- `eda-import --step` 只读 STEP 文本：`PRODUCT` + `NEXT_ASSEMBLY_USAGE_OCCURRENCE` + `ITEM_DEFINED_TRANSFORMATION` 组装配树，B-rep 点云计算世界包围盒；位置冲突 >3 mm 的位号保留 EDA 位置；不内置 CAD 内核。
- 板边安装孔、走线中心线段、三维孔壁几何仍未进入求解；2D 多边形用 3×3 采样估算覆盖分数，尚未做精确裁剪积分，未匹配层位回退叠层覆盖率；挖槽只在 2D 网格扣除单元，过孔仍按聚合面积分数等效 k_z，三维体素未按多边形逐单元映射。
- 内置器件库由 `tools/lceda/build_component_library.mjs` 从 `03-Knowledge/ComponentLibrary/器件档案` 生成，`include_str!` 编入 `tl-eda`；查不到热阻标 `thermal.model=none`，不再用 30/20 占位。
- `eda-import` 只做几何与参数映射；`solve` 走 2D，`solve3d` 走体素，随后都可走 `advise`。

## 5.3 三维体素求解

```text
Thermal IR
  │ 板 XY 网格（Mesh2d）+ 垂直分层：板厚 nz_board、器件高度 nz_top/nz_bottom
  ▼
Mesh3d（板体元 + 器件块体元，6 邻接）
  │ 板：kx=kz=k_in，ky=k_z_eff；器件：k=5 W/(m·K) 占位
  │ 所有暴露面 Robin：顶/底 h + 侧面 h_side + 线性化辐射
  ▼
3D CG（Jacobi 预条件，确定性顺序）
  ▼
thermal-ir/result/v1（method=fd3d，field3d 可选，field 仅 2D）
```

`solve3d` 与 `solve` 分开：`solver.kind=fd3d` 的 IR 不能误走二维；三维结果的可选 `field3d` 是 `nx*ny*nz` 的 `Option<f64>` 数组。

## 6. 当前未实现

- 真正的 STEP 热几何（体网格 / CAD 切片 / 板边 Robin-Dirichlet 混合边界）；桌面显示层已用 SolidCraft `solidcore` 三角化，但热求解仍用装配包围盒与体素。
- 挖槽/过孔的真实几何、三维铜箔多边形重建；当前 EDA 导入只给外轮廓、3×3 采样多边形覆盖分数和聚合覆盖率。
- KiCad/Altium 导入。
- CFD 适配器（OpenFOAM）与网格 GCI。
- 报告导出与多板对比。
