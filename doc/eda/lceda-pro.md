# 嘉立创 EDA 专业版对接

通过嘉立创 EDA 专业版内置 CLI 的扩展 API 导出 PCB 几何，再由 `tl-cli eda-import` 转成 `thermal-ir/v1`。不直接解析 `.eprj3` / `.epcb2`；编辑器与磁盘双向同步，绕过编辑器写盘会引入冲突风险。

参考：

- CLI：<https://prodocs.lceda.cn/cn/api/guide/cli.html>
- PCB 图元：<https://prodocs.lceda.cn/cn/api/reference/pro-api.pcb_primitivepolyline.html>
- 叠层：<https://prodocs.lceda.cn/cn/api/reference/pro-api.pcb_layer.getstackup.html>
- 封装几何：<https://prodocs.lceda.cn/cn/api/reference/pro-api.lib_footprint.getgeometry.html>

## 1. 前置条件

- 客户端版嘉立创 EDA 专业版，版本 **V4.1.70+**；浏览器版没有 CLI 桥接。
- `lceda-pro` 在 `PATH` 中，或位于 `C:\Software\SZJLC\lceda-pro\lceda-pro.exe`、`C:\Program Files\lceda-pro\lceda-pro.exe`。
- 工程以半离线/离线 `.eprj3` 文件夹工程打开；云端工程无法通过 `SYS_FileSystem` 直接落盘。

先确认桥接：

```powershell
lceda-pro doctor
```

`connected=true` 表示已有编辑器在运行。

## 2. 一条命令

```powershell
pwsh .\tools\lceda\export.ps1 -ProjectPath D:\boards\Demo\Demo.eprj3 -Import
```

输出：

```text
examples/lceda_export.json       # thermal-eda/export/v1
examples/lceda_export.ir.json    # thermal-ir/v1
examples/lceda_export.thermal.csv
```

- 不传 `-ProjectPath` 时，脚本从 `lceda-pro session list` 里挑一个已打开且带工程路径的会话；不会关闭用户已有会话。
- 脚本自己 `open` 的会话默认导出后 `session close --destroy`；加 `-KeepSession` 保留。
- `-Headless` 让 `open` 使用隐藏窗口。
- `-CopperCoverage 0.7,0.6,0.6,0.7` 直接覆盖各铜层覆盖率。
- `-ThermalMap <csv>` 重新导入时覆盖功耗与热阻。

手工分步等价于：

```powershell
$S = (lceda-pro open --path D:\boards\Demo\Demo.eprj3 | ConvertFrom-Json).value.sessionId
lceda-pro invoke --session $S --code-file tools\lceda\export_thermal.js --timeout 120000 > demo_export.json
cargo run -p tl-cli -- eda-import demo_export.json --out demo.ir.json --template demo.thermal.csv
lceda-pro session close --session $S --destroy
```

## 3. 导出契约

`schema = thermal-eda/export/v1`，坐标统一为 mm：

```json
{
  "schema": "thermal-eda/export/v1",
  "source": {"tool": "lceda-pro", "version": "4.1.x", "project": "...", "board": "...", "pcb": "...", "exported_at": "...",
             "step_path": ".../thermal-studio-board.step", "step_sha256": "...", "step_size": 46074669},
  "board": {
    "outline_mm": [[0, 0], [60, 0], [60, 40], [0, 40]],
    "cutouts_mm": [[[20, 10], [40, 10], [40, 20], [20, 20]]],
    "thickness_mm": 1.6,
    "stackup": [{"name": "L1", "kind": "copper", "t_mm": 0.035, "coverage": 0.7, "material": "Cu"}],
    "copper_coverage": [0.7, 0.6, 0.6, 0.7],
    "copper_layers": 4,
    "pcb_info": "<PCB 信息文件的截断原文>",
    "vias": [{"x_mm": 5.0, "z_mm": 5.0, "diameter_mm": 0.6, "hole_diameter_mm": 0.3, "net": "GND", "via_type": "thru"}],
    "copper_polygons": [{"layer_id": 1, "net": "VCC", "kind": "pour", "points_mm": [[1, 1], [8, 1], [8, 4], [1, 4]], "area_mm2": 21.0}]
  },
  "components": [
    {"ref": "U1", "footprint": "QFN48", "x_mm": 20, "z_mm": 20, "w_mm": 8, "d_mm": 8,
     "h_mm": 0.9, "rotation_deg": 0, "layer_id": 1, "power_w": 2.0, "t_limit_c": 125,
     "theta_jb": 15.0, "theta_jc": 5.0,
     "model_3d": {"name": "QFN48_L8.0-W8.0-H0.9", "uuid": "...", "library_uuid": "..."},
     "attrs": {"Value": "MCU", "Model3D": "QFN48_L8.0-W8.0-H0.9"}}
  ],
  "schematic": {
    "page": "...", "netlist_format": "Protel2",
    "nets": [{"name": "VCC", "pins": [{"ref": "U1", "pin": "1", "footprint": "QFN48-1", "pin_type": "Power"}]}],
    "bom": [{"ref": "U1", "value": "MCU", "footprint": "QFN48", "supplier_part": "C...", "device": "..."}]
  },
  "warnings": []
}
```

`lceda-pro invoke` 返回的 `{ok,value,logs,durationMs}` 外壳也可直接喂给 `tl-cli eda-import`；`ok=false` 会被拒绝。

## 4. 映射规则

| EDA 来源 | Thermal IR |
|---|---|
| `PCB_PrimitivePolyline.getAll()` 后按 `getState_Layer()==11` 过滤，读 `getState_Polygon().getSource()` 的 `L` / `ARC` 路径 | `board.outline_mm`，取面积最大闭合环；平移左下角到原点 |
| `getSource()` 不可用时回退 `getState_Polygon().discretize()` | 同上；V4.1.126 的 `discretize()` 未实现，实际走 `getSource()` |
| 板框层其余闭合环 | 记入 `board.cutouts_mm`；2D 网格扣除环内单元，三维体素孔壁仍未建模 |
| `PCB_PrimitiveVia.getAll()` 的 `getState_X/Y/Diameter/HoleDiameter/Net/ViaType` | 逐个写入 `board.via_instances`；顶层聚合 `vias.count/diameter_mm` 取有效过孔，镀层厚度按 25 µm 默认值进入等效 k_z |
| `PCB_PrimitivePoured.getAll()` 的 `getState_PourFills()` + 复杂多边形路径 | 写入 `board.copper_polygons`；保留层位、网络、类型、点列与面积；2D 求解按单元内 3×3 采样匹配 `layer_id` 的覆盖分数重算局部 `k_in`，未匹配层位回退叠层覆盖率 |
| `PCB_PrimitiveLine.getAll()` 的开放边 | V4.1.126 该接口返回 `Not implemented`，脚本捕获后只用折线，不再阻断导出 |
| `PCB_Layer.getStackup().layers` | `board.stackup.layers`；只保留 copper/dielectric，丝印、阻焊、钢网等非结构层跳过并记一条警告 |
| `IPCB_Stackup.totalThickness` | `board.thickness_mm` |
| `PCB_ManufactureData.getPcbInfoFile()` 的百分数 | 铜层 `coverage`；解析不到的层按 0.5 估算 |
| `PCB_PrimitiveComponent.getState_X/Y/Rotation` | 器件中心、`rotation_deg` |
| `LIB_Footprint.getGeometry().bodyBBox` | 器件本体宽深；读不到时用 `getAllPinsByPrimitiveId()` 的焊盘中心 + 焊盘尺寸反算局部包围盒，再按旋转角还原到板坐标 |
| `PCB_PrimitiveComponent.getState_Model3D()` | 模型名称 `L/W/H`；`H` 写入 `Component.h_mm`，同时保存 `model_3d` |
| 整板 STEP 的 `PRODUCT` / `NEXT_ASSEMBLY_USAGE_OCCURRENCE` / `ITEM_DEFINED_TRANSFORMATION` | 解析装配树，按位号得到 STEP 世界包围盒；匹配到的器件用 STEP 的 `x/z/h` 覆盖，层位按 STEP 的 Z 范围校正 |
| `PCB_ManufactureData.get3DFile('step', ['Component Model'], 'Outfit', true)` | 整板 STEP 落盘，`source.step_path / step_size / step_sha256` |
| `SCH_ManufactureData.getNetlistFile('Protel2')` | `schematic.nets`；只保留位号/引脚/封装/引脚类型 |
| `SCH_ManufactureData.getBomFile('csv')` | `schematic.bom`，并把 Value/Device/Manufacturer Part 合并到器件 `attrs` |
| `getState_OtherProperty()` 的 Power / Tj Max | 初始功率、结温上限；没有则由 CSV 覆盖 |

未映射：板边安装孔、走线中心线段、多边形精确裁剪积分、三维多边形/孔壁几何。过孔位置/外径/孔径已进入 IR，但热过孔仍按聚合面积分数等效；有功耗但无过孔数据时 validation 会给出 `no_via_data` 警告。

## 4.5 STEP 3D 模型接入

`export.ps1` 把整板 STEP 写到 `*.step`，`eda-import --step` 读取它；`-Import` 会自动带上同名的 `.step`。解析器只读 STEP 文本，不调用 CAD 内核，也不修改工程：

- 143 个 `PRODUCT`、218 个装配实例；`Board` 包围盒约 `55.96×57.43×1.000` mm（IR 记录经板坐标校正后的 `54.50×52.52×1.000` mm）；
- 按 `NEXT_ASSEMBLY_USAGE_OCCURRENCE` + `ITEM_DEFINED_TRANSFORMATION` 组合世界变换，取每个位号的 B-rep 点云包围盒；
- 真实板 139 个位号中 104 个在 STEP 里有实体；35 个没有 3D 实体，保留 EDA 封装尺寸与模型名高度；
- 3 个位号的 STEP 包围盒与 EDA 位置相差超过 3 mm，保留 EDA 位置；76 个器件高度由 STEP 覆盖（如 K1 从 1.0 mm 变为 4.7 mm）；
- STEP 与 EDA 板坐标存在约 `(0, -2.000) mm` 原点偏移，按位号中位差校正后，C1 等器件中心与 EDA 对齐到 0.01 mm 量级；
- `eda-import --step` 只用包围盒，不三角化；结果页的真实几何由单独的 OpenCascade WASM 三角化流程生成。

### 4.5.1 显示用 B-rep 三角化

STEP 文本里没有 `TRIANGULATED_FACE` / `TESSELLATED`，所以页面不能直接从 STEP 文本取三角面。`tools/lceda/build_step_scene.mjs` 用 `occt-import-js@0.0.23`（OpenCascade WASM）解析 `target/lceda-real-export.step`，输出 `target/step-scene.json`：

- 884 个网格、104 个有位号的装配件；Board 2,884 个三角形，器件合计 266,998 个三角形；
- 每个网格保存 base64 的 `pos`/`idx`、颜色、顶点数、三角形数和包围盒；每个位号按装配树归并 `meshes`；
- 解析约 80 秒，会有 2 个 `Unresolved Reference` 警告但 `success=true`；
- 缺失 STEP 实体的 35 个位号用 EDA 原始 `w_mm`、`d_mm`、`rotation_deg`、`layer_id` 生成回退块，而不是用旋转后的 IR 包围盒当未旋转盒子；U4、H2 属于这一类；
- 真实 STEP 件（含 H1、Cp11、CN1）按装配几何原样显示，不做人工平移。
- 页面坐标映射：STEP `x→x`、`z→y`、`y→z`，以 Board 包围盒最小点为原点。

演练：

```powershell
npm install --prefix tools/lceda
node tools/lceda/build_step_scene.mjs
node tools/lceda/build_step_studio.mjs
node tools/lceda/build_step_model.mjs
```

结果页 `studio/thermal-studio-step.html` 由 `node tools/lceda/build_step_studio.mjs` 生成：取 `field3d` 的板顶层切片，按 `THERMAL_IR.board.outline_mm` 裁切板面；板体与器件优先使用 `STEP_SCENE` 的真实三角网格，只有 35 个无 STEP 实体的位号回退为 EDA 块体。页面只读。

独立模型页 `studio/step-model.html` 由 `node tools/lceda/build_step_model.mjs` 生成，只渲染 `STEP_SCENE` 的机械几何，不叠加温度场；支持等轴测、顶视、底视、正视、侧视和鼠标自由旋转。

## 5. 热参数：内置库 + CSV 覆盖

`eda-import` 默认加载 `crates/tl-eda/data/component-library.json`，按 MPN / Device / Value 精确匹配。命中后热阻、结温上限与来源写入 IR；库内没有热阻的器件标 `thermal.model=none`，不回填默认值。

`--template` 现在输出库值和缺失项：

```csv
ref,footprint,mpn,power_w,theta_jb,theta_jc,t_limit_c,source
U1,QFN48,STM32F4,2.000000,15.000,5.000,125.0,datasheet:STM32F4@p120
U2,SOT23-6,TLV9002,0.800000,,,125.0,fill-required
```

- `power_w` 是工况输入，不是规格书值；模板里同一行有功耗就必须有人确认。
- `theta_jb/theta_jc` 留空时保留库值；都为空则 `none`，不会用 30/20 占位。
- `source` 列只用于人读，导入时忽略。

覆盖导入：

```powershell
tl-cli eda-import export.json --out board.ir.json `
  --thermal-map board.thermal.csv `
  --ambient 25 --h-top 10 --t-limit 125
```

`thermal.source` 取值：

- `datasheet:<mpn>@<page>`：器件库热阻；
- `thermal-map:<file>`：CSV 显式覆盖；
- `thermal-map:<file>+datasheet:<mpn>@<page>`：CSV 给功耗、库给热阻；
- `no-thermal:datasheet:<mpn>`：库内有档案，但档案没有热阻；
- `missing:datasheet`：库内无型号，且 EDA/CSV 都没有热参数。

`--library <json>` 可替换内置库，`--no-library` 关闭；库内覆盖情况见 [内置元器件库](../20261209-内置元器件库.md)。

## 6. 边界与默认值

- 环境温度 25℃；顶/底 `h=10 W/(m²·K)`，标为 `assumption:natural_convection_default`。
- 发射率 0.85，线性化辐射，`t_surround=ambient`，`t_mean=ambient+20℃`。
- 板边绝热；2D 面内模型不解流场。
- 网格 0.5 mm；可用 `--grid` 调整，随后由 validation 检查 `max_cells`。
- `--h-top` / `--h-bottom` 只改边界，不改 EDA 数据。

## 7. 验证

```powershell
cargo test -p tl-eda
node --test tools\lceda\export_thermal.test.mjs
cargo run -p tl-cli -- eda-import examples\lceda_demo_export.json `
  --out examples\lceda_demo_ir.json `
  --template examples\lceda_demo_thermal.csv
cargo run -p tl-cli -- solve examples\lceda_demo_ir.json `
  --out examples\lceda_demo_result.json --embed-field
```

示例板 60×40 mm、4 层铜、2 个器件，`U1=2.0 W`、`U2=0.8 W`；当前结果 `quality=Ok`，`Tj,max≈103.1℃`，能量平衡 `0.000%`。示例只验证链路，不代表真实板结论。

JS 单测用 mock `eda` 跑 `export_thermal.js`，只验证契约与几何换算；真实 API 的返回以客户端版本为准。已在 V4.1.126（`4.1.126.e878aa07`）真机跑通“车载恒温杯 ZYXM2605 V1.2 / 01-主控板”：

- 板框 47 点、板面积约 2022 mm²，最大外形 56.0×57.5 mm；
- 2 层铜，器件 139 个，其中 138 个由焊盘反算出占地；
- 139 个器件均带 `getState_Model3D()` 模型名，高度 `0.4–2.3 mm`；STEP 装配体 `46,147,656` 字节，SHA-256 `d5bc5584…fdf`；
- STEP 解析得到 143 个产品、218 个实例，104 个位号有 3D 实体；76 个器件高度被 STEP 包围盒覆盖，35 个缺 3D 实体，3 个位置冲突被拒绝；
- 原理图 Protel2 网表 `68` 个网络、`335` 个引脚；BOM `105` 行；
- 内置库 369 个型号、32 个带热阻；本板 26 个位号命中，4 个使用规格书热阻，135 个标 `none`；
- 总功耗 0.775 W（PTC1 按 `Ihold=5 A`、`R1max=0.031 Ω` 推导的 I²R 保险丝损耗），`thermal-eda/import/v1` 校验 `valid=true`；
- `solve3d` 得到 `quality=Ok`、板面 `Tmax=52.00℃`、`Tj,max=42.86℃`、`margin_min=107.1℃`、能量平衡 `0.001%`、653 次迭代；网格 `112×115×49`、激活体元 `8,103`。`Tj,max` 只统计有热阻模型的器件；本板带热阻器件功耗为 0，Tj 等于板温，当前只能验证链路，不能给出发热结温结论。
- 这组结果是“器件库热阻 + PTC 保险丝 I²R 工况”，不是完整量产结论；杯体加热膜在板外，未计入。

真机导出命令：

```powershell
pwsh .\tools\lceda\export.ps1 -SessionId 744ec10f-2d82-4486-83f5-6d100650f895 `
  -Out target\lceda-real-export.json -Import -Solver fd3d
cargo run -p tl-cli -- solve3d target\lceda-real-export.ir.json `
  --out target\lceda-real-result3d.json --embed-field
```

脚本只读调用扩展 API，不写工程、不改器件、不关用户已有会话。

## 8. 已知限制

- 多板工程默认导出当前板；没有当前板时取工程里的第一块板。要导其他板，先在 EDA 里切到目标 PCB 再跑 `export.ps1`。
- 只有外轮廓和一个闭合挖槽环；PCB 信息里写的 4 个挖槽区域当前未逐条展开，内孔也不进 IR。
- 铜覆盖率依赖 `getPcbInfoFile()` 的中文/英文百分数文本。V4.1.126 对未在界面生成报表的板会返回 `顶层 ... 利用率 ...` 这类占位串，解析失败时按 0.5；需先在 EDA 里生成 PCB 信息，或用 `--copper-coverage` 覆盖。
- 器件高度优先取 STEP 包围盒；没有 STEP 实体时退回 3D 模型名 `L…-W…-H…`，再缺才用 1.0 mm。
- `solve3d` 是体素近似：器件按 `w/d/h` 建成块体，器件体导热固定 `k=5 W/(m·K)`，不解析封装内部、焊球；三维体素仍按整板叠层等效，未逐单元映射覆铜多边形。板侧与器件侧面用平均 `h`。它不是 CAD 体网格，也不解流场。
- `eda-import --step` 只做装配树 + 包围盒；显示层由 `tools/lceda/build_step_scene.mjs` 用 OpenCascade WASM 三角化，热求解仍不做体网格，也不解析封装内部、焊球或三维铜箔多边形；未被 STEP 覆盖的器件仍用模型名高度。`field3d` 为 `nx*ny*nz` 的 `Option<f64>`，未激活体元为 `null`。
- 封装几何优先读 `bodyBBox`；V4.1.126 上该接口常拿不到，实际用焊盘包围盒估算，连接器、异形封装会偏小。
- 旋转只影响轴对齐占地，不建真实旋转多边形；细长器件在 45° 时会偏保守。
- 板框外的器件仍保留并告警，常见于板边连接器/FPC 焊盘；不影响求解，但会把功耗贴在板外网格上。
- 过孔已导入实例清单，但 `k_z` 仍按聚合面积分数等效，未逐个建立孔壁导热。
- 器件功耗/热阻不是 EDA 的强约束字段；不要假设 PCB 工程里一定有。
- `lceda-pro` 是 BETA API，字段可能随版本变化；以 `lceda-pro doc api` 为准。
