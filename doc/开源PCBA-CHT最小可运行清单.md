# 开源 PCBA CHT 工作流：最小可运行清单（含版本号与已知坑）

> 配套《PCBA 热仿真引擎与 Agent 工具调研总报告》第三章。落地日期基准 2026-12-09。
> 标记说明：【官方已验证】= 官方文档/PyPI 元数据可核；【待实测】= 需在本机按本文命令跑一遍确认。
> 命令一律以各项目官方安装页为准（版本号变了命令就会变），本文给出的是"能跑通的最小骨架"。

## 0. 两条路线，按目标选

| 目标 | 路线 | 电磁-热细节 | 时间 |
|---|---|---|---|
| 早期布局迭代、决定"要不要上 CFD" | **A：纯 Python 一阶闭环**（热网络 + 2D 板导热） | 无铜/无过孔细节 | 2 周 |
| 板级风冷结论、需要流场与自然对流 | **B：完整 CHT**（KiCad→网格→OpenFOAM CHT） | 有，但需自建器件模型 | 1–2 个月 |
| 封装/焊点热应力 | **C：固体/热-力**（Gmsh→Elmer 或 CalculiX） | 有，需材料本构 | 2–4 周 |

## 1. 组件锁定表

| 组件 | 锁定版本 | 官方来源 | 安装要点 |
|---|---|---|---|
| Python | **3.11** | — | scikit-fem 要求 ≥3.8，3.11 可满足全链 |
| numpy / scipy | 未锁定，建议在 requirements 内固定小版本 | — | 稀疏矩阵求解（`scipy.sparse.linalg.spsolve`） |
| scikit-fem | **10.0.1**（BSD-3-Clause）【官方已验证，PyPI】 | https://pypi.org/project/scikit-fem/10.0.1/ | `pip install scikit-fem==10.0.1` |
| matplotlib | 任意近期版 | — | 温度云图 PNG |
| KiCad | **8.0 或 9.0** | https://docs.kicad.org/kicad-python/board.html | `pcbnew` Python API（随 KiCad 安装）；`kicad-cli` 做批处理导出【待实测命令】 |
| python-kicad（可选） | KiCad 6+ / MIT【社区说法】 | https://pypi.org/project/python-kicad/ | 纯 Python 解析 `.kicad_pcb`，不想装 KiCad 时用 |
| FreeCAD + StepUp Workbench | 1.0 线 | — | 修 STEP、补器件 3D 体 |
| Gmsh | **4.15.2**（2026-03-25）【官方已验证，PyPI/端口】 | https://pypi.org/project/gmsh/4.15.2/ | `pip install gmsh==4.15.2` 或用 `gmsh -3 model.geo -format msh2 -o board.msh` |
| Elmer FEM | **26.2.1**（2026-04-29）【官方已验证】 | https://docs.csc.fi/apps/elmer/ | 发行包安装后需 `ElmerGrid`、`ElmerSolver` 在 PATH |
| CalculiX ccx | **2.24**（2026-11）【官方已验证】 | https://www.calculix.de/ | 单二进制 `ccx`；配 `cgx` 看 .frd |
| OpenFOAM ESI | **v2606**（2026-06-26） | https://www.openfoam.com/current-release | apt 源 dl.openfoam.com，包名 `openfoam2606-default`【待实测包名】；或官方 Docker/Apptainer 镜像 |
| OpenFOAM Foundation | **v14**（2026-07-14） | https://github.com/OpenFOAM/OpenFOAM-14 | apt 源 dl.openfoam.org（包名按仓库实际，v13 为 `openfoam13`）【待实测】 |
| ParaView | **6.2.1**（2026-11-11） | https://discourse.paraview.org/t/paraview-6-2-1-is-available-for-download/17814 | `.vtu` 原生；`.med` 需 MEDReader 插件【待实测是否打包】 |
| pyGCS（GCI，可选） | PyPI 2022-07 版【社区说法】 | https://pypi.org/project/pyGCS/ | 三套网格算 GCI/渐近范围 |

## 2. 路线 A：2 周可跑通的一阶闭环（推荐先做）

**步骤（每步都带验收动作）**

1. **取板**：一块 KiCad 板（`.kicad_pcb`），解析出：板外形、器件位号、封装、坐标、层叠。
   验收：解析出的器件数与 KiCad 界面对得上，误差为 0。
2. **建器件 JSON**：按第五章 Q4 草案，每器件写 `power_w` + `theta_JC_top` / `theta_JB` + `psi_JT` / `psi_JB` + 测试条件。
   验收：所有缺失字段显式标 `estimated:true`，不允许 null 静默通过。
3. **解热网络**：结-壳-板-环境四段串联/并联，`numpy/scipy` 直接解线性方程组。
   验收：热平衡 —— 输入总功率 ≈ 边界散出总功率（残差 ≤2%）。
4. **2D 板导热**：`scikit-fem` 组装二维稳态导热（拉普拉斯 + 面热源 + Robin 对流边界）。
   验收：**均布热源中心板温升对解析解**偏差 ≤5% 或 ≤3℃；网格加密一次后差值 <5%。
5. **对照与报告**：热网络结果 vs 2D FEM 结果逐器件对比，输出 Markdown + JSON，含 `inputs_hash`、`assumptions`、`confidence.band_C`。
   验收：同一输入两次运行结果逐位一致（复现率 100%）。

**这一层不能做的事（写进报告首页）**：不含辐射、不含铜层各向异性、不含接触热阻、无网格无关性证明 → 只能做布局筛选，不能签字放行。

## 3. 路线 B：完整 CHT（KiCad → OpenFOAM）

1. **导出几何**：KiCad 8/9 → STEP（铜走线/焊盘/铺铜/内层是**可选开关**，必须实测默认值）；同时导出 IPC-2581C（含铜）作为交叉校验源。
   ⚠️ 坑：STEP 里器件 3D 体缺失多因模型路径未映射；IDF 2/3 不含铜，别用它做热路径。
2. **修几何 + 分层建域**：FreeCAD 把板拆成 4 类域：FR-4 芯板、铜（按体积分数等效）、器件体、空气域（外扩 2–5 倍板高，下游 5–10 倍）。
   ⚠️ 坑：单位（mil/mm）、镜像、拼板槽孔。
3. **划网格**：Gmsh 用 `Physical Volume` 给每个域打组，导出 **`.msh` v2 ASCII**（`-format msh2`）。
   ⚠️ 坑：默认 `msh4` 读不进 Elmer；不打 Physical 组会导致域全丢；界面两侧必须共形。
4. **跑 CHT**：
   - 稳态板级风冷首选 `chtMultiRegionSimpleFoam`（ESI）；
   - Foundation v14 用 `foamMultiRun` + controlDict `regionSolvers` 指定 fluid/solid 模块；
   - 小温差自然对流可用 `buoyantBoussinesqSimpleFoam`（空气 ΔT 超 15℃ 就换可压缩 `buoyantSimpleFoam`）。
   ⚠️ 坑：两线教程**不可混用**；多域界面用 mapped/AMI；铜/FR-4 用 `anisotropic` 张量 kappa（把板当各向同性实心板会严重误判横向扩散）。
5. **收敛判定**：不能只看残差 —— 必须同时看监控点温度稳定、域内能量平衡闭合、`continuity` 与 `energy` 达阈值。
6. **后处理**：ParaView 6.2.1 读 `.vtu`，取器件结温/壳温、板面最高温、热点坐标。
7. **V&V 记录**：粗/中/细三套网格（r≈1.3–2），算表观阶 p 与细网格 GCI（两套 Fs=3.0 / 三套 Fs=1.25），报渐近范围比；不一致就标"未达成网格无关"。

## 4. 路线 C：固体导热 / 焊点热应力

- **Elmer**：`ElmerGrid 14 2 board.msh -autoclean`（14 = Gmsh 格式，2 = 二维；三维用 `ElmerGrid 14 3`）→ 改 SIF → `ElmerSolver case.sif`。
  ⚠️ 坑：只认 `.msh` v2 ASCII；ElmerGUI 复杂网格易崩；官方 CHT 教程是层流稳态口径，板级湍流要自验。
- **CalculiX**：Gmsh 导出 `.inp` → `ccx -i job`。
  ⚠️ 坑：节点集/物理组可能丢失（转换后必须核对集合）；**无 Anand 本构**，焊料粘塑性只能 Norton 或用户子程序，焊点寿命只能做相对排序，绝对寿命需 JESD22-A104 / IPC-9701 实验校准。
- **Code_Aster**（非线性最强）：Salome-Meca 2025 内做几何/网格 → `THER_NON_LINE` → .rmed；门槛在法语文档。

## 5. 材料参数（必须来自板材厂商手册，不接受二手区间）

| 材料 | 参数 | 取值口径 | 备注 |
|---|---|---|---|
| FR-4 | 面内 k | 0.81–1.059 W/mK（部分来源） / 0.3–0.4 W/mK（部分二手源） | **两套口径冲突**，混了玻纤布方向与树脂基体；必须取板材手册【待实测】 |
| FR-4 | 厚度方向 k | 0.29–0.343 W/mK（厂商手册转引） | 与面内差 2–3 倍，必须按张量录入 |
| 铜 | k | 约 385–400 W/mK（视纯度/温度） | 铜层按体积分数 + 混合律**上界**估算（偏乐观，需在报告里声明） |
| 过孔 | 等效 k | 按阵列体积分数等效 | 单孔与阵列结果差异大，建议先做阵列等效再局部细化 |
| 界面 | 接触热阻 | 按 h_c（W/m²K）或 R″（K·m²/W）录入 | 器件-板、散热器-TIM 两处最容易被漏掉 |

## 6. 十三个已知坑（按踩到概率排序）

1. Gmsh 默认导出 `msh4` → Elmer 读不进（必须 `-format msh2`）。
2. 没打 Physical Volume → 域与边界全丢。
3. STEP 里铜层开关默认没开 → 拿到的板是"没有铜的板"。
4. 把 FR-4 当各向同性 → 横向扩散被低估，热点预测偏保守甚至在错误位置。
5. Boussinesq 用在 ΔT>15℃ → 密度线性化失效。
6. 只看残差判收敛 → 能量不闭合的"假收敛"。
7. ESI 教程套到 Foundation 上（或反之）→ 字典报错。
8. 多域界面两面不共形 → 通量不守恒。
9. CalculiX `.inp` 丢节点集/物理组 → 边界条件施加到空集合。
10. ElmerGUI 打开复杂网格崩溃 → 改用脚本化 SIF。
11. ParaView 装了却没有 MEDReader → `.med` 打不开。
12. KiCad 9 的 ODB++ 导出仍有崩溃/英寸单位 issue → 生产交接退回 IPC-2581C。
13. 器件热阻直接拿 θJA 当常量 → 换板、换风况全错。

## 7. 每条结论的证据状态（诚实边界）

- 【官方已验证】：各组件版本号与发布日、OpenFOAM 求解器名与辐射/各向异性能力、GPLv3、IPC-2581C、Elmer/CalculiX/Gmsh/ParaView 版本、scikit-fem 许可证与版本。
- 【社区说法】：apt 包名细节、Boussinesq 15℃ 上限、多域界面写法、Darcy-Forchheimer 标定方法、pyGCS 可用性。
- 【待实测】：所有"精度差距、算力耗时、GCI 阈值、导出默认开关、焊点寿命可信度"。
- 未找到：OpenFOAM vs FloTHERM/Icepak 同板公开 benchmark；OpenFOAM 官方 GCI 脚本；可自由再分发的 DELPHI/2R 器件库；通用的"仿真报告"强制行业模板。
