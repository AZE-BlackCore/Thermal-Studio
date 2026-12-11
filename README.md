# Thermal Studio

确定性 PCBA 热仿真工作台。当前版本 **0.3.0**：Rust 内核、CLI、WASM C ABI、可在线重算的 WebGL2 前端、Tauri 2 桌面客户端、嘉立创 EDA 专业版 CLI 导入，以及器件库管理器、规格书分析与可切换的本地库目录已可运行。

## 桌面客户端

安装包 `Thermal Studio_0.3.0_x64-setup.exe` 为当前用户安装，不写系统目录。启动后选择：

1. **EDA 导出 JSON**：嘉立创 EDA CLI 导出的板框/器件/叠层/BOM。
2. **STEP 装配模型**：可选，用于器件的真实包围盒和显示几何。
3. **工况热参数 CSV**：可选，用于覆盖功耗或确有依据的热阻；留空则由内置器件库提供。
4. **输出目录**：写入 `board.ir.json`、`result.json`、`field.csv`。

点“运行热仿真”后，导入、器件库匹配和 Rust 求解都在本机完成；页面展示模型结温、板面最高温度、总功耗、库覆盖、器件明细和可信度警告。结果卡片可在“板面”与“STEP 3D”之间切换：STEP 3D 由 `crates/tl-scene` 统一场景内核驱动——SolidCraft `solidcore` 解析 B-rep 与装配，IR 提供板框、厚度和位号锚点，`field.csv` 提供板面温度色；同一 `TSM2` 二进制包交给 WebGL2 展示，不上传模型。真实 46 MB 主控板 STEP 的解析/装配/拓扑/三角化合计约 18–22 秒，加载层会显示阶段。器件库随客户端二进制内置，不联网查库，也不上传工程。

桌面端的构建、目录结构和限制见 [桌面客户端开发说明](doc/20261209-桌面客户端.md)。

## Agent MCP 与 CLI

安装包同时内置 `thermal-studio-agent.exe`，可被外部 Agent 通过 **MCP stdio** 调用，也可直接当命令行工具使用。它复用同一套 Rust 导入与求解内核，不依赖桌面窗口；所有计算仍在本机完成。

首次使用先打开客户端右上角 **设置 → Agent MCP 与 CLI**：

- 分别启用 MCP 服务与 CLI。
- 添加“允许目录”（每行一个绝对路径）。MCP / CLI 只接受白名单内的输入和输出路径；白名单为空时全部拒绝。
- 可关闭“允许写入”，此时 Agent 只能读取已有结果，不能生成 IR 或求解输出。
- 勾选同意书后保存。设置页会显示配置文件、Agent 可执行文件和可直接复制的接入配置。

配置文件为 `%APPDATA%\com.aze.thermalstudio.desktop\agent-settings.json`。MCP 默认关闭，必须由设置页显式开启并同意后才能调用工具。

MCP 客户端配置：

```json
{
  "mcpServers": {
    "thermal-studio": {
      "command": "C:\\Path\\To\\thermal-studio-agent.exe",
      "args": ["mcp"]
    }
  }
}
```

MCP 工具：`thermal_run`（EDA JSON → IR → 求解）、`thermal_import`（只生成 `board.ir.json`）、`thermal_inspect`（读取 `result.json` 摘要、全部器件与最热 Top5）、`thermal_studio_status`（查看开关与允许目录）、`thermal_library_list`（查询合并器件库）、`thermal_library_save`（新增/覆盖用户条目）、`thermal_library_delete`（删除自定义条目）、`thermal_library_reset`（恢复内置覆盖）、`thermal_library_directory`（切换/恢复用户库目录）、`thermal_analyze_datasheet`（解析 PDF/Markdown/TXT 候选参数）。

CLI 示例：

```powershell
thermal-studio-agent run --export board.json --out .\out --solver fd3d
thermal-studio-agent inspect .\out\result.json
thermal-studio-agent library list --query SLN30N03T --filter thermal
thermal-studio-agent library save --entry '{"mpn":"...","theta_jc_k_w":3.5}'
thermal-studio-agent library delete --mpn ...
thermal-studio-agent library reset --mpn ...
thermal-studio-agent library dir --directory D:\libraries\thermal-studio
thermal-studio-agent analyze --path .\datasheet.md
thermal-studio-agent doctor
```

`run` 的 `--step` / `--thermal` 与桌面端含义一致；`doctor` 会列出配置、同意状态和允许目录。求解前会先校验 solver、体元上限、环境温度、对流系数、网格尺寸和输入/输出路径，非法参数不会进入求解链路。器件库写操作受“允许写入”开关控制；规格书与库目录切换目标也必须位于允许目录内。MCP 只使用本地 stdio，不监听端口，也不上传工程。MCP/CLI 的开关、同意书、允许目录和写权限仍只能由桌面设置页写入，Agent 接口不能自行提权；文件选择对话框、资源管理器打开和 TSM2 二进制 3D 场景包属于桌面显示层，不通过 stdio 暴露。

## 器件库管理器与规格书分析

客户端右上角 **器件库 · 规格书** 打开内置器件库管理器：

- 浏览、搜索按 MPN / 别名 / 封装 / 厂商，按来源（内置 / 用户覆盖 / 自定义）和“只看带热阻”筛选。
- 编辑内置条目会写入**用户覆盖库**，不改动随程序编译的 `component-library.json`；“恢复内置”删除该覆盖。
- 管理器顶部可 **选择目录 / 打开目录 / 恢复默认**，把用户库放到任意本地目录；文件名固定为 `component-library-user.json`。切换时若新目录还没有用户库，会复制当前条目；旧文件不删除。
- 新增自定义条目、维护 θJB / θJC / θJA、Tj 上限、Pd max/typ、封装、厂商和备注。
- **导入规格书** 支持文本层 PDF、Markdown 或 TXT；提取热阻、结温上限、最大功耗，并列出原文证据行和页码。
- 提取结果只作为**候选**填入表单，不会自动写库；保存前必须核对证据、封装条件和缺失项。

用户库默认位于 `%APPDATA%\com.aze.thermalstudio.desktop\component-library-user.json`；目录设置保存在同目录的 `component-library-settings.json`。合并后的库按 MPN 与内置库合并，下一次导入和 Agent CLI / MCP 求解都会使用合并后的值。同一套库查询、条目保存/删除/恢复、目录切换与规格书分析也已通过 Agent CLI/MCP 暴露；扫描件没有文字层时客户端会拒绝解析，需要先做 OCR 或提供文本版；复杂跨页表格仍可能漏项，以证据行和人工复核为准。

## 它做什么

- 用严格的 `thermal-ir/v1` 描述板框、叠层、过孔、器件热模型、边界与求解设置。
- 2D 稳态板导热：面内叠层等效 `k_in`，覆铜多边形按单元内 3×3 采样覆盖分数参与局部 `k_in`，面内有限差分、顶/底对流与线性化辐射分开计。
- 内置元器件库：从工作区 `03-Knowledge/ComponentLibrary/器件档案` 生成，收录 369 个型号，32 个带规格书热阻；客户端可维护用户覆盖/自定义条目；按 MPN / Device 精确匹配，热阻、结温上限与证据页码随 IR 进入结果。
- 器件结温：`2r` 并联保守取大、`psi` 表征参数、`single_r` 单热阻、`none` 无规格书热阻；每条结果带来源（`datasheet:型号@页码` / `missing:datasheet`）。
- 可信度门：收敛残差、能量平衡、网格被迫放大都会标 `quality=warn`。
- 确定性诊断：超温、余量、功率密度、组合 `h` 口径等规则，不依赖 LLM。
- 修订号：模型、网格、结果各自 SHA-256，支持乐观并发校验。

## 快速开始

要求 Rust 1.85+（当前验证 1.100）。

```bash
cargo test --workspace
cargo run -p tl-cli -- validate examples/demo_board.json
cargo run -p tl-cli -- solve examples/demo_board.json --out examples/demo_result.json --embed-field
cargo run -p tl-cli -- advise examples/demo_result.json --out examples/demo_advice.json
cargo run -p tl-cli -- oracle --dir tests/oracle
```

前端工作台：

打开 `studio/thermal-studio.html`。页面内联 Result、IR 与 wasm；可改环境温度、顶面 `h`、功耗倍率，直接调用 `tl_solve_json` 重算并刷新温度场与诊断。`k_in/k_z` 由叠层决定，页面只读。wasm 加载失败时自动退回只读 Result。

真实 STEP 结果页：打开 `studio/thermal-studio-step.html`，加载主控板 STEP 覆盖后的 3D 结果，按板框多边形裁切，显示 3D 顶面切片（`y≈0.833 mm`）与真实 STEP 三角网格：104/139 个位号直接渲染 B-rep 网格，35 个缺 3D 实体的位号回退为 EDA 封装体；板体也使用 STEP `Board` 网格。页面只读，顶部标注“器件库 · 规格书”。重新生成：

```powershell
node tools/lceda/build_component_library.mjs
node tools/lceda/build_step_studio.mjs
```

器件库的字段、匹配规则与当前主控板覆盖情况见 [内置元器件库](doc/20261209-内置元器件库.md)。

独立 STEP 模型查看器：打开 `studio/step-model.html`，只看真实机械几何，不叠加温度场或器件块体；支持等轴测、顶视、底视、正视、侧视和鼠标自由旋转。重新生成：

```powershell
node tools/lceda/build_step_model.mjs
```

同一份模型也可以留在 Thermal Studio 内查看：在 `studio/thermal-studio-step.html` 的视口工具栏点“模型”，或直接打开 `studio/thermal-studio-step.html#model`；点“热结果”切回温度场页面。U4、H2 等 35 个没有 STEP 实体的位号使用 EDA 原始封装尺寸、旋转角和层位回退显示；H1、Cp11、CN1 仍按 STEP 真实网格显示，不做人工平移。

## 嘉立创 EDA 导入

要求嘉立创 EDA 专业版客户端 **V4.1.70+**，并可在终端调用 `lceda-pro`。导出走官方 CLI 的扩展 API，不直接读写 `.eprj3`：

```powershell
pwsh .\tools\lceda\export.ps1 -ProjectPath <工程>.eprj3 -Import
```

脚本会打开工程，通过 `PCB_PrimitivePolyline` 取板框、`PCB_Layer.getStackup` 取叠层、`PCB_PrimitiveVia` 取过孔清单、`PCB_PrimitivePoured` 取覆铜多边形，`PCB_PrimitiveComponent` 与 `getState_Model3D` 取器件/3D 模型名，并通过 `SCH_ManufactureData` 导出 Protel2 网表与 BOM；同时导出整板 STEP 到 `*.step`。`-Import` 会自动把这个 `.step` 交给 `eda-import --step`，按装配树取每个位号的世界包围盒，覆盖器件位置、层位和高度，再生成 `*.ir.json` 与 `*.thermal.csv`。

几何导入同时接入内置元器件库：`eda-import` 默认按 `ManufacturerPart / Device / Value` 查库，命中后写入规格书热阻、结温上限与来源；库内没有热阻的器件标 `thermal.model=none`，不再回填 `theta_jb=30 / theta_jc=20`。结果里的 `Tj,max` 只统计有热阻模型的器件，`none` 器件只给板温代理，不参与结温汇总。`*.thermal.csv` 只用于覆盖**工况功耗**或用户确有依据的热参数，留空时保留器件库值：

```powershell
pwsh .\tools\lceda\export.ps1 -SessionId <id> -Import -ThermalMap .\board.thermal.csv
```

`--library <json>` 可替换内置库，`--no-library` 显式关闭。详细映射与限制见 [嘉立创 EDA 对接](doc/eda/lceda-pro.md)。

需要厚度方向温度时，导入时加 `-Solver fd3d`，再用 `solve3d` 求解。`-Import` 会自动使用同目录的 `.step`；没有 STEP 时退回模型名高度：

```powershell
pwsh .\tools\lceda\export.ps1 -ProjectPath <工程>.eprj3 -Import -Solver fd3d
cargo run -p tl-cli -- solve3d .\examples\lceda_export.ir.json --out result3d.json --embed-field
```

手动导入 STEP：

```powershell
cargo run -p tl-cli -- eda-import examples\lceda_export.json --out board.ir.json `
  --solver fd3d --step board.step --max-cells 1000000
```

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
tl-cli solve3d <ir.json> [--out result.json] [--field-csv field.csv] [--embed-field]
                         [--expect-model <revision>] [--expect-mesh <revision>]
tl-cli advise <result.json> [--out advice.json] [--margin 15] [--power-density 2]
tl-cli eda-import <export.json> --out ir.json [--thermal-map map.csv] [--solver fd2d|fd3d]
                       [--step board.step] [--max-cells 1000000]
                       [--template template.csv] [--copper-coverage 0.5,0.6,...]
                       [--library library.json | --no-library]
tl-cli catalog [--if-none-match <catalog_revision>]
tl-cli oracle [--dir tests/oracle]
```

退出码：`0` 成功；`2` 输入/校验失败；`3` 诊断 fail 或 oracle 失败；`4` 修订冲突；`5` 数值失败；`6` IO。

## 安全边界

- 结果是**一阶筛选估算**，不能用于量产签字放行；签字责任不因使用本工具转移。
- 2D 模型把板厚方向视为均温，`k_z` 只进报告，不参与面内温度场；需要厚度方向温度时用 `solve3d`。
- `solve3d` 是体素近似：器件按 `w/d/h` 建成块体，器件体导热固定 `k=5 W/(m·K)`，未解析封装内部结构、焊球和真实铜箔；结果仍需网格无关性复核。
- 不解流场；`h` 是常系数，必须自己给出处（关联式、实测或用户输入）。
- 辐射按上下两面、视角因子 1、线性化计；`h≤10` 且开辐射会提示“可能重复计辐射”。
- 2R 的壳温支路以板温为参考（未解壳-环境节点），取两支路较大值，属保守近似。
- 前端可在线重算环境温度、顶面 `h` 与功耗倍率；`k_in/k_z` 由叠层决定，不能在页面直接改。EDA 侧目前只接入嘉立创 EDA 专业版 CLI；无 KiCad/Altium、OpenFOAM CHT 和报告导出。
- 嘉立创 EDA 导入取板框、挖槽、过孔清单、覆铜多边形、器件本体/3D 模型名、物理叠层、Protel2 网表与 BOM；CLI 的 `eda-import --step` 只解析装配树和包围盒，不三角化 B-rep；桌面客户端显示层由 SolidCraft `solidcore` 另行解析和三角化，热求解仍不解析封装内部、焊球或三维铜箔多边形。2D 网格会扣除挖槽单元；覆铜多边形按单元内 3×3 采样估算覆盖分数并参与局部面内导热，但未做精确多边形裁剪积分，三维体素仍按整板叠层等效；过孔按聚合面积分数等效 `k_z`。缺 STEP 实体时退回模型名高度；铜覆盖率缺失时按 0.5 估算。器件库只提供**规格书热参数**，实际功耗必须由工况输入；库内无热阻的器件标 `none`，不估算结温。
- 内置库当前覆盖 369 个型号、32 个带热阻；主控板 139 个位号中 26 个命中型号，仅 4 个有可用热阻，135 个为 `none`。本板只有 PTC1 的 0.775 W 保险丝损耗，而 PTC1 无热阻；4 个带热阻器件功耗为 0，`Tj=Tb`。因此当前页面只能证明链路和参数来源，不能给出有发热的结温结论，也不能替代完整热参数补齐。
- 3D 视口中的板面底纹、走线为示意纹理，不代表真实 PCB 布线；温度场、器件位置与数值均来自 Result。

## 文档

- [内核架构](doc/architecture.md)
- [内置元器件库](doc/20261209-内置元器件库.md)
- [桌面客户端开发说明](doc/20261209-桌面客户端.md)
- [嘉立创 EDA 对接](doc/eda/lceda-pro.md)
- [Thermal IR v1](doc/ir-v1.md)
- [边界口径与可信度门](doc/boundary-and-credibility.md)
- [重构路线与验收](doc/roadmap.md)
- [调研总报告](doc/PCBA热仿真引擎与Agent工具调研总报告.md)
- [商业 vs 开源对比表](doc/商业引擎vs开源引擎对比表.md)
- [开源最小可运行清单](doc/开源PCBA-CHT最小可运行清单.md)
- [内核重构与前端设计方案 v0.1](doc/PCBA热仿真-内核重构与前端设计方案-v0.1.md)

## 第三方几何内核

桌面端 3D 几何使用 SolidCraft `solidcore`（NVIDIA SMLib Rust 移植，Apache-2.0），源码与许可证在 `third_party/solidcraft`。PCBCraft 的几何 crate 复用同一套 `solidcore`，不额外打包第二套 B-rep 内核。`crates/tl-scene` 只抽取 PCBCraft 的板级语义边界与 FieldCraft 的场着色职责，二者都不作为第二套几何内核进入桌面包。
