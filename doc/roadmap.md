# 重构路线与验收

> 起点：设计 v0.1 的 P0/P1；本次完成“契约 + 2D 内核 + CLI/ WASM”部分。

## 1. 已完成（v0.1.0）

| 项 | 状态 | 证据 |
|---|---|---|
| Rust workspace 分层 | 完成 | 10 个 crate，依赖单向 |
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
| 嘉立创 EDA 导入（首版） | 完成 | `lceda-pro invoke` 导出契约 + `tl-cli eda-import`；外轮廓/叠层/器件/覆盖率；3 个导入测试 + JS mock 测试 |
| 嘉立创 3D 与原理图 | 完成 | 器件 `getState_Model3D` 高度、整板 STEP、Protel2 网表、BOM；真实板 139 模型 / 68 网络 / 105 BOM |
| 3D 体素求解（首版） | 完成 | `solve3d`：板 + 器件块体、6 邻接 CG、暴露面 Robin；真实板 `112×115×14`，能量平衡 `0.000%` |
| STEP 装配接入 | 完成 | `eda-import --step` 解析 143 产品/218 实例，104 位号实体、35 个缺实体、76 个高度覆盖；真实板 STEP 三维 `quality=Ok` |
| STEP 真实结果页 | 完成 | `studio/thermal-studio-step.html` 按板框裁切，显示 3D 顶面切片与真实 STEP 三角网格（104/139 位号）；`tools/lceda/build_step_scene.mjs` + `build_step_studio.mjs` 可重建 |
| STEP 独立模型页 | 完成 | `studio/step-model.html` 只渲染真实机械几何，等轴测/顶视/底视/正视/侧视与自由旋转；`build_step_model.mjs` 可重建 |

## 1.1 已完成（v0.2.0）

| 项 | 状态 | 证据 |
|---|---|---|
| Tauri 2 桌面工作台 | 完成 | 导入、求解、结果、诊断、设置与输出目录在本机闭环 |
| STEP 真实装配接入 | 完成 | 46 MB 主控板 B-rep 解析、三角化与 WebGL2 展示，热求解仍用体素 |
| Agent MCP + CLI | 完成 | 本地 sidecar、只读/写入权限、路径白名单与设置页 |
| 器件库管理器 | 完成 | 369 个内置 MPN，本机用户覆盖/自定义库按 MPN 合并，桌面与 Agent 共用 |
| 规格书分析 | 完成 | 文本层 PDF/Markdown/TXT 提取 θJA/θJC/θJB/Tj/Pd，候选附证据行，人工复核后入库 |

## 1.2 已完成（v0.3.0）

| 项 | 状态 | 证据 |
|---|---|---|
| 本地库目录 | 完成 | 管理器支持选择 / 打开 / 恢复默认；设置写入 `component-library-settings.json`，用户库固定为目录下 `component-library-user.json` |
| 目录切换迁移 | 完成 | 新目录无库文件时复制当前用户库；目标已有库不覆盖；旧文件保留 |

## 1.3 Agent P0 收口（2026-12-11）

| 项 | 状态 | 证据 |
|---|---|---|
| MCP 工具契约 | 完成 | `tool_definitions()` 自动化校验 10 个工具名、必填参数与 handler 清单一致 |
| RPC / 工具负向门禁 | 完成 | 未知方法、未知工具、缺少 `name`、缺少必填参数均返回 JSON-RPC 或业务错误；关闭其他工具时 `thermal_studio_status` 仍可读 |
| 求解参数校验 | 完成 | `RunOptions::validate()` 拒绝非法 solver、小于 10,000 的体元上限、越界环境温度、非正顶面对流系数 / 网格尺寸和空输入输出路径 |
| 器件库边界测试 | 完成 | 覆盖缺 MPN 条目、白名单外规格书路径、白名单外目录切换、写权限关闭、库来源 / 热阻过滤 |
| 全量回归 | 完成 | `cargo test --workspace` 46 个测试通过；`desktop/src-tauri` 内 2 个桌面测试通过 |
| Sidecar 重建 | 完成 | release `thermal-studio-agent` 已复制到 `desktop/src-tauri/binaries`；stdio 握手、10 个工具清单与既有结果读取烟雾通过 |

## 1.4 P1 EDA 几何深化（第一切片，2026-12-11）

| 项 | 状态 | 证据 |
|---|---|---|
| 挖槽进入 IR 与 2D 网格 | 完成 | `board.cutouts_mm` 保留挖槽环；Mesh2d 将环内单元置为非激活；新增挖槽网格测试 |
| 过孔清单进入 IR | 完成 | `board.via_instances` 保留位置/外径/孔径/网络/类型；顶层聚合 `vias` 用中位外径进入面积分数等效 |
| 覆铜多边形追溯 | 完成 | `board.copper_polygons` 保留层位、网络、类型、点列与面积；导出脚本读取 `PCB_PrimitivePoured` 填充区域 |
| 几何校验 | 完成 | 校验挖槽/多边形点数、有限坐标、多边形面积与过孔孔径/外径关系 |
| 回归 | 完成 | `cargo test --workspace` 48 个测试通过；`desktop/src-tauri` 内 2 个桌面测试通过；release sidecar 已按当前源码重建，MCP 10 个工具清单烟雾通过 |

## 1.5 P1 EDA 几何深化（第二切片，2026-12-11）

| 项 | 状态 | 证据 |
|---|---|---|
| 多边形 2D 单元命中 | 完成 | `Mesh2d.copper_polygon_hit` 记录每个激活单元中心点是否落在任一多边形内；网格修订号纳入命中向量 |
| 局部面内导热 | 完成 | `stackup_in_plane_at` 按 `layer_id` 匹配铜层，命中单元满铜，未匹配回退叠层覆盖率；2D 边导纳取相邻单元平均 |
| 假设与边界 | 完成 | 有多边形时 Result assumptions 标注中心点命中、未做面积积分、未匹配层回退；三维体素仍按整板叠层等效 |
| 回归 | 完成 | `cargo test --workspace` 51 个测试通过；`desktop/src-tauri` 内 2 个桌面测试通过；release sidecar 已重建，MCP 10 个工具清单烟雾通过 |

## 1.6 P1 EDA 几何深化（第三切片，2026-12-11）

| 项 | 状态 | 证据 |
|---|---|---|
| 多边形单元覆盖分数 | 完成 | `polygon_overlap_fraction` 用单元内 3×3 采样估算多边形覆盖比例；包围盒快速排除；新增模型层采样测试 |
| 局部面内导热接入分数 | 完成 | `stackup_in_plane_at_cell` 按 `layer_id` 匹配铜层，将采样分数叠加到基线覆盖率；2D 边导纳仍取相邻单元平均 |
| 假设与边界 | 完成 | Result assumptions 标注 3×3 采样、未做精确裁剪积分、未匹配层回退；三维体素仍按整板叠层等效 |
| 回归 | 完成 | `cargo test --workspace` 52 个测试通过；`desktop/src-tauri` 内 2 个桌面测试通过；JS 导出脚本 1 个测试通过；相关 crate `cargo clippy --all-targets` 无警告；release sidecar 已重建，CLI `run/inspect` 与 MCP `initialize/tools/list/thermal_run` 烟雾通过，工具清单仍为 10 个 |

## 2. 未完成（按优先级）

1. **EDA 几何深化剩余部分**：覆铜多边形精确裁剪积分与三维体素映射、走线中心线段、板边安装孔、三维孔壁几何；过孔仍按聚合面积分数等效。
2. **器件档案与热参数补齐**：主控板无热阻位号继续补规格书；填写热参数 CSV 后复核设计结论。
3. **其他 EDA**：KiCad/Altium 导入。
4. **板边边界**：当前板边绝热；需 Robin/Dirichlet 混合与安装孔固定温度。
5. **STEP 热几何深化**：显示层已完成 B-rep 三角化；热求解仍用装配包围盒/体素，下一步接体网格、封装内部与焊球、铜箔多边形。
6. **网格无关性/GCI**：至少三套网格，记录表观阶与渐近范围。
7. **CFD 适配器**：OpenFOAM CHT 作为 SolverAdapter，不作为并列工具。
8. **报告**：Markdown/JSON 先行，HTML/PDF 后置；必须带输入哈希、假设、收敛证据。

## 3. 验收指标

- 解析基准：均匀源板温偏差 ≤0.5%；叠层/过孔/网络 ≤1e-9。
- 能量平衡：≤0.5%（本机 demo 为 9e-6%）。
- 复现率：同输入两次 `result_revision` 与温度场逐位一致。
- 命令目录：`catalog_revision` 连续调用稳定。
- WASM：`validate + solve` 冒烟通过，返回 schema 正确。
- 前端在线重算：改环境温度 25→35℃ 后 Tj,max 同步上升；修订号变化；页面无物理公式。
- 前端离线回退：wasm 加载失败时仍可展示内联 Result，不白屏。
- 嘉立创 EDA 导入：`lceda-pro invoke` 的 JSON 外壳可解析；外轮廓平移到左下角；4 层叠层与器件数一致；无热参数时 `placeholder_components` > 0 且 assumptions 明确标注。

## 4. 下一刀

继续 **P1 EDA 几何深化**：第三切片已把 2D 覆铜多边形从中心点命中升级为单元内 3×3 采样覆盖分数；下一步先做精确多边形裁剪积分与三维体素映射，再补走线、安装孔和三维孔壁。器件库已接入（369 型号 / 32 带热阻），主控板仍有无热阻位号，需继续补档案后复核结论。
