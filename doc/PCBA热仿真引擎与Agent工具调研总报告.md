# PCBA 热仿真引擎与 Agent 工具调研总报告

> 调研日期：2026-12-09（Asia/Shanghai）。7 路并行调研 + 汇总方交叉核对。
> 证据分三档：**【官方已验证】** 厂商/标准组织/项目官方文档、官方 changelog、同行评议论文且有可复现数据；**【社区说法】** 论坛/博客/经销站/GitHub issue（附链接，不可作准）；**【待实测】** 需本机跑验证或暂无公开证据。
> 本文所有版本号均为"截至 2026-12-09 查询到的当前版本"。分支完整证据与逐条来源见第八章索引（合计 250+ 条 URL）。

---

## 一、十条结论

1. **商业三强的差距不在方程，在生态。** Flotherm、Celsius EC Solver（原 6SigmaET）、Icepak 解的是同一套守恒方程，真正的壁垒在前处理链路、器件紧凑模型库、EDA 直导、铜层/过孔解析与标定审查生态。【官方已验证 + 汇总判断；分支 1 §Q-D】
2. **厂商归属在五年内被重排过三轮。** 6SigmaET/Future Facilities → Cadence（2022-07-15 交割，更名 Celsius EC Solver）；CD-adapco/STAR-CCM+ → Siemens（2016-07-04）；Mentor → Siemens（2017-03-31）；C&R Technologies/SINDA → Ansys（2022-11）；Ansys → Synopsys（2025-07-17 交割）。采购与选型必须以当前主体为准，老资料里的"6SigmaET"和"FloTHERM"在产品名上都已不准确。【官方已验证；分支 1 §Q-A】
3. **开源侧没有开箱即用工具，但引擎齐全且工业级。** OpenFOAM 有两条独立发行线：ESI/Keysight-OpenCFD 线半年一发，当前 **v2606（2026-06-26）**；Foundation/CFD Direct 线年度一发，当前 **v14（2026-07-14）**；两线均 GPLv3，字典与模块路径已不完全兼容。【官方已验证；https://www.openfoam.com/current-release 、https://github.com/OpenFOAM/OpenFOAM-14 】
4. **"OpenFOAM 与 FloTHERM 差 5%/15%" 没有任何公开出处。** 逐源核查 SEMI-THERM、IMAPS、IEEE TCPMT/ITHERM、ASHRAE、OpenFOAM 官方教程库与 GitHub 后：公开文献只有单边验证（OpenFOAM 对实验）或商业软件互比（Icepak vs Flotherm），**未找到同板头对头 benchmark**；15% 是 XJTU 2024 综述对 Fluent/Icepak 对实测的行业接受偏差，不能移植。【待实测；分支 2 §Q5】
5. **固体域首选 Elmer，热-力耦合看 CalculiX，非线性看 Code_Aster。** Elmer FEM **26.2.1（2026-04-29）** 支持各向异性导热、灰体辐射、相变并有官方固-液 CHT 教程；CalculiX **2.24（2026-11）** 输入兼容 Abaqus `.inp`、热-力顺序耦合齐全，但**无内置 Anand 本构**（仅 Norton/用户子程序）；Code_Aster **17.4.0 稳定（2026-01-21）** 非线性最强，代价是法语文档与安装体量。【官方已验证；分支 3】
6. **EDA 导入链路的瓶颈是"铜"，不是"格式"。** IPC-2581 现行修订版是 **C（2020-11-20 发布，替代 2581B-WAM1）**；**IDF 2.0/3.0 不带铜走线与铜层图形**，IDF 4.0 才加走线/焊盘/过孔但采纳缓慢；KiCad 8 原生 IPC-2581 导出并支持带铜几何的 STEP，KiCad 9 新增原生 ODB++ 导出。最现实链路是 **KiCad → STEP → FreeCAD(StepUp) → Gmsh**。【官方已验证 + 部分待实测；分支 4】
7. **器件紧凑模型：开源有骨架、无库，参数必须自建。** Modelica 标准库 `Modelica.Thermal.HeatTransfer` 与 numpy/scipy 足以承载 3 节点网络，但**未发现可自由再分发的 DELPHI/2R 器件模型数据库**；2R 网络只能由 θJC/θJB 落参（可辨识参数仅两个），仅凭 θJA 无法反推内部热阻。【官方已验证 + 社区说法；分支 5】
8. **Agent 侧要核实的三件事：Foam-Agent 是真的，88% 是自评的，SIMD Agent 不是论文项目。** Foam-Agent v1 为 arXiv:2505.04997（CMAME 2026, Vol.461, 119271），仓库 `csml-rpi/Foam-Agent` 活跃维护；88.2% 是其在自有 FoamBench-Basic 上的自评成功率，Advanced 分布外任务仅 **62.5%**；Foam-Agent 2.0 为 arXiv:2509.18178v2；**SIMD Agent 是 simd.space 公司产品（2026-03-17 发布、2026-05-22 以 AGPL v3 开源），无论文/预印本**。【官方已验证；分支 6 §Q1–Q3】
9. **任务书的 MVP 顺序有一处跳步。** 建议改为 **热网络 → 2D 板导热 FEM（scikit-fem/FEniCSx）→ OpenFOAM CHT 插件 → EDA 直导 → 对话前端**：固体导热未经解析解/网格收敛验证就上 CFD，误差会被湍流与网格混杂、无法定位；EDA 直导与对话前端在 MVP 阶段均可后置。【本路判断 + 依据见第五章；分支 7 §Q1】
10. **合规红线：开源结果不能签字放行。** GPLv3 允许内部专有使用、不强制公开自有修改，但"convey"（分发二进制）须提供对应源码；放行结论的责任留在出具结论的法律实体与责任工程师，许可证不转移质量责任。无实测校准时只能声明"一阶筛选估算"。【官方已验证（openfoam.com/licensing、FSF）+ 汇总判断；分支 7 §Q6】

---

## 二、商业引擎 vs 开源引擎对比表

完整对照（含逐项来源）另见 `商业引擎vs开源引擎对比表.md`。核心九列概览：

| 方案 | 求解器/网格 | EDA 导入 | 器件库 | 精度（公开口径） | 成本 | 适用场景 |
|---|---|---|---|---|---|---|
| **Simcenter Flotherm / XT** | 有限体积，经典版结构化笛卡尔；XT 用 SmartCells 浸入式 | XT 的 EDA Bridge：IDF/IDX/CCE/ODB++/IPC-2581B；经典版经 FloEDA【官方已验证】 | 数百 SmartParts；2R/DELPHI/ECXML；ROHM 等厂商库 | 官方未给 ±℃ 定量；早期第三方对比 ±10% 以内【待实测】 | 无公开价；中文经销称 50–80 万元/套【社区说法】 | 封装-板-机箱-机柜风冷迭代，业内基准工具 |
| **Cadence Celsius EC Solver**（原 6SigmaET） | 有限体积，多级非结构化网格 MLUS，自动碰撞检查 | ODB++、IPC-2581【官方已验证】；IDF/BRD/EMN/IDX/Gerber 为经销页【社区说法】 | 100+ 电子智能对象；可接 Celsius ROM | 官方仅称"快速准确"，无数字【待实测】 | 未找到可靠报价【待实测】 | 板-机箱-数据中心风冷/液冷，Allegro 流程绑定 |
| **Ansys Icepak** | 调用 Fluent 求解器，非结构贴体网格，2025 R2 起扩 GPU | IDF 2.0/3.0、IDX、IPC-2581（B 推荐）、ODB++ v8、Gerber、EDB、ANF | UDM/3D 组件、2R/DELPHI、TZR、ECXML/PDML | 无官方数字；ITherm'98 双工具对比 ±10% 内 | 无公开价；$18.5k/年、18 万元/年、$2.5–5 万/年 三说并存【社区说法】 | 电热-结构耦合、液冷异形流道、Ansys 平台联动 |
| **Simcenter FLOEFD** | CAD 嵌入式，SmartCells 笛卡尔浸入式，有限体积+经验混合 | EDA Bridge（可选）：IDF/CCE/ODB++/IPC-2581B | Electronics Cooling：>1000 款风扇库、2R、SmartPCB | 官方称开发周期缩短 65–75%（非温度精度） | 未找到公开价【待实测】 | 机构工程师在 CAD 内边画边算 |
| **Simcenter STAR-CCM+** | 有限体积，多面体/切割六面体/棱柱层，表面包裹 | E-cool：IDF（官方）、ODB++（合作方博客） | 模板级，无成规模厂商 CTM 库 | 无电子散热专项数字【待实测】 | 高端通用 CFD 订阅，无公开价 | 复杂流场/多物理场/数据中心/电池热管理 |
| **COMSOL** | 有限元，非结构网格，多物理场紧耦合 | 需 **ECAD Import Module** 才读 ODB++/IPC-2581/GDSII | 无电子器件库，需自建 | 无数字【待实测】 | 模块化订阅，无公开价 | 科研、多物理场耦合（热-电-力-磁） |
| **SINDA/FLUINT + Thermal Desktop** | 集总参数网络 + 有限差分/有限元 | **无 EDA 直导**，只接 CAD/FEM/网络【官方已验证】 | 需自建网络节点 | 系统级集总，精度取决于节点划分 | 无公开价 | 系统级热架构、航天/整机串联 |
| **OpenFOAM（ESI v2606 / Foundation v14）** | 有限体积；`chtMultiRegionSimpleFoam` 稳态 CHT 首选 | **无**（需自建/自研桥接） | **无** | 无公开同板 benchmark，仅单边对实验【待实测】 | 0 license（GPLv3），人力成本高 | 板级自然/强制对流 CHT，可二次开发、可脚本化批算 |
| **Elmer FEM 26.2.1** | 有限元，Gmsh 网格 | 无（经 STEP/几何） | 无 | 有解析解/标准算例验证；板级应用待校准 | 0 license | 固体导热、辐射、相变、热应力、固-液 CHT |
| **CalculiX 2.24** | 有限元，Abaqus 兼容 | 无 | 无 | 与 Abaqus 同类；焊点疲劳需自建本构 | 0 license | 热-力耦合、焊点热疲劳（Norton 蠕变） |
| **Code_Aster 17.4 + Salome-Meca 2025** | 有限元，MED 网格 | 无 | 无 | 工业级非线性验证充分 | 0 license，学习成本高 | 强非线性热-力耦合、核电级验证习惯 |
| **Gmsh 4.15.2 + FreeCAD + ParaView 6.2.1** | 前后处理链 | KiCad STEP / 自研 2581 解析 | 无 | — | 0 license | 多域网格（FR-4/铜/器件/空气）、可视化 |
| **Python 热网络 + scikit-fem 2D 导热** | 集总网络 / 有限元（2D 板） | KiCad 解析（pcbnew/python-kicad） | 自建 JSON | 一阶估算，±15℃ 量级【待实测】 | 0 license，2 周可出闭环 | 早期布局迭代、上不上 CFD 的分流决策 |
| **SimScale（云端）** | 底层 OpenFOAM + Code_Aster，浏览器 CHT | 有几何/EDA 上传入口 | 少 | 无独立公开对标 | 免费学术层 + 订阅 | 无本地算力时的过渡方案 |

---

## 三、开源 PCBA CHT 最小可运行清单

完整版（含命令、坑、替代方案）另见 `开源PCBA-CHT最小可运行清单.md`。锁定版本与关键坑：

| 环节 | 组件 | 锁定版本 | 关键坑 |
|---|---|---|---|
| 几何/EDA | KiCad 8 或 9 + StepUp Workbench + `kicad-cli` | KiCad 8.0 / 9.0 | STEP 里走线/焊盘/铺铜是**可选开关**，默认值须实测；IDFv3 导出仅 GUI、无 CLI 子命令；KiCad 9 的 ODB++ 导出仍挂崩溃/英寸单位 issue【官方已验证 + 待实测】 |
| 几何修整 | FreeCAD（含 StepUp WB） | 1.0 线 | 器件 3D 体缺失多因模型路径未映射；布尔/缝合对薄铜层易失败 |
| 网格 | Gmsh | **4.15.2（2026-03-25）** | 5.0.0-git 是预研快照，不要用；多域必须用 Physical Volume 分组，否则转换后丢域 |
| 固体求解 | Elmer FEM | **26.2.1（2026-04-29）** | `.msh` 必须 **v2 ASCII**，经 `ElmerGrid 14 2` 转换；ElmerGUI 对复杂网格易崩，建议脚本化 SIF |
| 热-力求解 | CalculiX ccx | **2.24（2026-11）** | 直读 `.inp` 但节点集/物理组可能丢失；**无 Anand 本构**，焊料粘塑性只能 Norton 或用户子程序 |
| 通用 CHT | OpenFOAM ESI | **v2606**（apt 包 `openfoam2606-default`，源 dl.openfoam.com） | 与 Foundation 线字典不兼容，教程不可混用；多域界面必须共形或用 mapped/AMI；各向异性须用 `anisotropic`/`constAnisoSolidThermo` 张量 |
| 通用 CHT（备选） | OpenFOAM Foundation | **v14（2026-07-14）** | v11 起 `foamRun`/`foamMultiRun` + `regionSolvers`；官方板级案例 `circuitBoardCooling` 是唯一官方 CHT 板例 |
| 后处理 | ParaView | **6.2.1（2026-11-11）** | `.vtu` 原生；`.med` 需 MEDReader 插件，部分发行版/ARM64 未打包 |
| 快速预筛 | Python 3.11 + numpy/scipy + **scikit-fem 10.0.1** | scikit-fem 10.0.1（BSD-3，Python ≥3.8） | 2D 板导热建议 ≤2 万单元；必须做解析基准（均布热源中心温升）与热平衡残差 ≤2% |
| 网格收敛 | pyGCS（第三方，2022-07） | — | 未找到 OpenFOAM 官方 GCI 脚本；两套网格 Fs=3.0、三套及以上 Fs=1.25（NASA 教程） |
| 器件模型 | 自建 JSON（θJC/θJB → 2R） | 草案见第五章 Q4 | 仅 θJA 不可反推；缺参用 θJA 顶替并标 `estimated:true` |

---

## 四、第四章 7 问逐条回答

### Q1 开源清单是否完整？Kratos / MOOSE / FEniCS 在电子散热有没有用例？
**判定：清单方向正确、大类无重大遗漏，但有四处该补。**
- 该补①：**Salome-Meca**（任务书只写 Salome，实际工程入口是 Salome-Meca 2025 内嵌 Code_Aster 17.4）【官方已验证；分支 3】。
- 该补②：**scikit-fem**（纯 Python FEM，10.0.1，适合 2D 板导热预筛，任务书未提，却是 2 周闭环的关键件）【官方已验证（PyPI 元数据）】。
- 该补③：**OpenFOAM 双发行线必须分开写**（ESI v2606 / Foundation v14），任务书把两者混为"OpenFOAM"【官方已验证】。
- 该补④：**KiCad 9 原生 ODB++ 导出**（任务书只提"KiCad 导出 STEP 或 ODB++ 转换"，实际 9.0 已原生支持）【官方已验证；分支 4】。
- Kratos：有 CHT 验证题，但电子成套案例稀少 → **进阶备选**，不进最小清单。【社区说法】
- MOOSE：框架 + 热传导模块，社区重心在核工/热电 → **不进清单**，需写 Kernel 的框架税太高。【社区说法】
- FEniCSx：discourse 活跃，公开用例集中在散热器学术算例 → **不进主链**，但可作为 2D 板导热的备选求解器。【社区说法】

### Q2 OpenFOAM `chtMultiRegionFoam` 与 FloTHERM 的精度与耗时差距，有无公开 benchmark？
**判定：没有公开 benchmark，任何"差 5%/15%"的说法都不能进结论。**【待实测】
- 逐源核查结果：SEMI-THERM 未检索到同板对比；IMAPS 的 Eveloy 2000 是 **FloTHERM 单边对实测**（组件结温误差 +2℃ 到 +22℃，最高约 35%），不含 OpenFOAM；IEEE TCPMT/ITHERM 的 Yang 2000 是 **Icepak vs Flotherm 商业互比**；ASHRAE 无 OpenFOAM 板级数据集；OpenFOAM 官方只有 `circuitBoardCooling` 教程（无商业对照、无实测误差表）；GitHub 只有 0 star 的个人自动化项目。
- 单边学术验证倒是有：Laitinen 2020（液冷冷板，k-ω SST/LES 对实测热像）、Schiano 2018（微通道，边界层/湍流模型敏感）、MATEC 2018（封闭机箱 `buoyantBoussinesqSimpleFoam` 对热电偶）、arXiv 2608.22787（2.7 kW 多芯片液冷通道）。
- 耗时：单板 10⁶–10⁷ 网格的核·小时**无公开基准**，本报告拒绝给网传数字；排期须预留粗/中/细三套网格的实测成本。【待实测】
- 结论：想做"精度差距"的结论，只能自己做同算例对跑（同一几何、同一功耗、同一 h/辐射设置），并公开算例与脚本，否则一律标待实测。

### Q3 ODB++ / IPC-2581 / IDF → 开源网格的现有转换工具与踩坑点？
**判定：格式解析在追赶，真正缺的是封装建模与材料赋值。**【官方已验证 + 待实测】
- 现行版本：ODB++ 归 Siemens，v8.1（产品页 v8.1.2，Wiki 记 8.1 Update 4 / 2024-08），规范注册后免费下载；IPC-2581 现行是 **2581C（2020-11-20）**。【官方已验证；https://odbplusplus.com/design/why-odb-d 】
- 承载能力：**IDF 2.0/3.0 只有板框、开孔、孔位、器件位号/外形/高度，没有铜**；IDF 4.0 才加走线/焊盘/过孔但生态采纳慢。
- 导出侧：KiCad 8 原生 IPC-2581 + 带铜 STEP，KiCad 9 原生 ODB++；Allegro 四路径（IDF 2/3、ODB++ Inside、IPC-2581、STEP），ODB++ 转换器历史上要单独下载。
- 开源解析：ODB++ 有 `OdbDesign`(AGPL-3.0)、`emcad`、`pcb2svg`；IPC-2581 有 Rust `ipc2581` crate（MIT/Apache）；Gerber 有 pygerber，但**无成熟 Gerber→STEP 实体管线**；FreeCAD 核心**没有** ECAD 导入工作台。
- 踩坑（按伤害排序）：① 铜层厚度与体积分数决定横向扩散，错一个量级热点就跑偏；② 过孔热路径（阵列等效 vs 单孔建模）；③ 器件高度拉伸与简化过度；④ 单位与坐标镜像（mil/mm 混用）；⑤ 转换后节点集/物理组丢失（Gmsh→CalculiX `.inp`）；⑥ 拼板与槽孔处理。
- 推荐：MVP 走 **KiCad→STEP→FreeCAD(StepUp)→Gmsh**；商业板卡走 **IPC-2581/ODB++→自研解析→分层多边形重建→Gmsh**；IDF 只作位号/高度兜底。

### Q4 开源侧有无 DELPHI / JEDEC 紧凑热模型库？
**判定：没有可再分发的库，必须自建参数；但求解骨架是现成的。**【官方已验证 + 社区说法】
- 标准分层：**JESD51 系列管测量与报告**（51-1 ETM 电测法、51-2A 自然对流、51-6 强制对流、51-7 高导热测试板、51-8 结-板条件、51-12 报告规则/多芯片矩阵、51-14 瞬态双界面法）；**JESD15 系列管仿真紧凑模型**（15-1 综述、15-3 双热阻指南、15-4 DELPHI 指南）；交换格式为 JEP181（ECXML）与 JEP30-T100。
- 参数纪律：θJA 是**系统级对比指标**（强依赖标准板、铜层、风况、辐射），绝不可当器件常量；θJC/θJB 是传导热阻；ψJT/ψJB 是多路径表征参数，五者不可互换。
- 厂商公开面很窄：TI 对部分 Sitara/KeyStone 提供 ECXML，详细模型按需给 Icepak/Flotherm 格式；NXP 部分器件可取 Icepak/Flotherm/3D 模型；Infineon/ST/Nexperia 公开的是 SPICE/Saber 的 Cauer/Foster RC 链；**未发现面向开源 CFD、可自由再分发的 CTM 库**。
- 自建路径：2R 网络由 θJC、θJB 直接落参（可辨识参数只有两个）；**仅凭 θJA 无法反推内部热阻**；多芯片、瞬态、仅给 ψ 值的 datasheet 属不可行，需升级模型。DELPHI 式边界无关降阶需一整套边界算例（SEED 沿用 38 个工况，平均 1–2%、最大 ≤10%）。
- 开源骨架：`Modelica.Thermal.HeatTransfer`（1 维集总热阻/对流/热容/环境端口）可承载 3 节点网络；Python 侧仅研究级 PyRC / PyRth。
- 最小方案（草案，可直接照抄）：

```json
{"device_id":"VQFN-48-EXAMPLE","package":"VQFN48","power_w":0.5,
 "metrics":{"theta_JA":27.8,"theta_JC_top":13.6,"theta_JB":4.7,"psi_JT":0.2,"psi_JB":4.7,
            "board_condition":"JESD51-7 2S2P","airflow":"still air"},
 "network":{"nodes":["J","C_top","B"],
            "resistances":[{"from":"J","to":"C_top","R_K_per_W":"theta_JC_top"},
                           {"from":"J","to":"B","R_K_per_W":"theta_JB"}]},
 "uncertainty":{"level":"datasheet-2R","transient":false}}
```

缺参保守默认：缺 θJC → 取 R_JC=θJA 并标 `estimated:true`（偏安全）；缺 θJB → 同法；缺 ψ → 置 null，不估算；对流默认自然 h≈8–12 W/(m²·K)（MSL 文档自由对流取 12，任务书取 8），强制 h≈7.8·v^0.78 W/(m²·K)（v 单位 m/s）。

### Q5 Foam-Agent、SIMD Agent、自研 MCP，哪种更适合"PCBA 热设计前台"？
**判定：自研 MCP 工具链做主干，借鉴 Foam-Agent 的 schema 与自愈循环；Foam-Agent 类与 SIMD 类都不适合直接当前台。**【官方已验证 + 本路评估】
- Foam-Agent v1：arXiv:2505.04997（CMAME 2026, 461, 119271），LangGraph+LangChain 编排、Pydantic schema、MCP 服务化（11 个强类型函数）；默认 OpenFOAM Foundation v10，兼容 ESI v2006；论文自评 **88.2% Basic / 62.5% Advanced**（Claude 3.5 Sonnet，自有 FoamBench）；失败恢复率：语法/边界条件 100%、缺文件 95.5%、**求解器错配仅 0–12.5%**。
- Foam-Agent 2.0：arXiv:2509.18178v2（2025-09-30），增量是外部网格/Gmsh 几何、HPC 脚本、ParaView 可视化、MCP 可组合化；88.2% 沿用 v1 基准，**无独立新 benchmark**。
- SIMD Agent：simd.space 公司产品，2026-03-17 发布、2026-05-22 以 AGPL v3 开源，三仓库（FastAPI+WebSocket），**无论文/预印本**；与"SIMD 指令并行"、Ansys SimAI 无关。任务书把它写成"LLM 选求解器 + 自愈循环"属**描述不准确**。
- 其他：ChatCFD（arXiv:2506.02019）、OpenFOAMGPT（arXiv:2501.06327，代码未公开）、CFD-copilot（arXiv:2512.07917）、MetaOpenFOAM、CFDagent（arXiv:2507.23693）。AnsysGPT / SimScale AI 是问答助手，不是端到端 Agent；PhysicsNeMo/Modulus 是神经网络 surrogate，必须与 Agent 区分。
- 为什么不直接用：以上全部面向**流体算例生成**，没有板卡热网络、器件热阻、规则诊断层——正是"热设计前台"的核心。所以主干自研，把 Foam-Agent 的 `schema + reviewer 三步循环 + 错误分类` 搬过来，是性价比最高的做法。适配度：自研 MCP 高 > SIMD 类中 > Foam-Agent 类中低。
- LLM 职责边界（硬约束）：**数值计算、收敛判定、可信度判定、合规声明四项必须确定性**；LLM 只做意图解析、参数抽取（须过 schema 校验）、异常解释、报告措辞与建议生成。

### Q6 MVP 顺序是否合理？有无更短路径做出可演示闭环？
**判定：原顺序有一处跳步，改后更稳；2 周可出可演示闭环。**【本路判断 + 待实测】
- 逐段评价：热网络（正确且必要，成本最低）；OpenFOAM 插件（物理最硬，但**排在 2D 导热之前属跳步**——固体导热未验证就上 CFD，误差归因不清）；EDA 直导（只解决录入效率，不解决物理有效性，可后置）；对话前端（MVP 阶段是**伪需求优先**，CLI + Markdown/JSON 才是真交付物）。
- 建议顺序：**热网络 → 2D 板导热 FEM → OpenFOAM CHT 插件 → EDA 直导 → 对话前端**。
- 更短路径：Python 3.11 + KiCad 解析（pcbnew / python-kicad）+ 器件 JSON + numpy/scipy 热网络 + scikit-fem 2D 导热 + Markdown/JSON 报告；规模 ≤20 器件、≤2 万单元；验收：均布热源中心温升对解析解 ±5% 或 ±3℃、热平衡残差 ≤2%、报告带输入 SHA-256 与假设清单。定位必须写明"一阶筛选，不能放行"。

### Q7 开源栈做"量产签字放行"的合规与校准路径怎么补？
**判定：物理能算准 ≠ 能签字放行，中间隔着 V&V、实测校准、可追溯报告三层。**【官方已验证 + 待实测】
1. **网格独立性**：至少三套网格，估表观阶 p，Richardson 外推，报细网格 GCI（两套 Fs=3.0 / 三套及以上 Fs=1.25，NASA Glenn 教程口径）与渐近范围比；参照 **ASME V&V 20-2009(R2021)**，注意其范围只覆盖"指定验证点上的指定变量"。未找到 OpenFOAM 官方 GCI 脚本，pyGCS 是第三方。
2. **实测校准**：主链 JESD51-1/2/4/6/12/14；风洞/受控舱 + 热电偶/红外热像/thermal test die；h、发射率、接触热导的反演是病态问题（多界面独立值难恢复，比值可辨识），必须做不确定度评定（ASME PTC 19.1 思路）。
3. **报告可追溯**：输入文件 SHA-256、求解器与版本、边界参数表、收敛证据（残差+热平衡闭合）、网格质量指标、假设与限制、复现步骤、评审签署七件套。目前**没有专门针对"仿真报告"的强制行业模板**，只能拼装 ASME V&V 20 + JESD51-12 + ISO/IEC 17025 §7.8 的报告要求。
4. **采信与责任**：开源报告不自动被客户采信；测量证据通常需 ISO/IEC 17025 认可（国内 CNAS，法定资质是 CMA）的实验室；放行签字责任留在出具结论的法律实体与责任工程师。
5. **许可证**：openfoam.com/licensing 明确 GPLv3——内部专有使用允许、不强制公开自有修改；convey 二进制须给源码；纯网络 SaaS 自用不触发源码义务（区别 AGPLv3，FSF 口径）。商业化打包前须做一次 convey 触发点排查与商标复核。

---

## 五、交叉核对：版本号与接口兼容性（冲突单列）

同一事实在不同分支/任务书里出现不同口径的，按下面处理；无冲突的版本与接口见第三章清单。

| # | 冲突点 | 各分支/任务书口径 | 裁决 |
|---|---|---|---|
| C1 | **IPC-2581 修订版** | 分支 4：现行 **2581C（2020-11-20）**，替代 2581B-WAM1；分支 1：Flotherm XT 记"IPC-2581B"、Icepak 记"修订版 B 推荐" | 标准现行是 **C**；厂商文档写"B"多为支持层级/文档滞后，不代表标准停在 B。工具实际可读版本须按各厂商最新手册核【官方已验证（标准）/待实测（工具支持层级）】 |
| C2 | **OpenFOAM 主体归属** | 分支 7 存疑"OpenCFD / ESI / Keysight"；分支 2 给出：2024-11 OpenCFD 作为 ESI 业务单元并入 Keysight，2025-11 公共仓库迁 gitlab.com/openfoam | 采用分支 2 结论（有官方公告链）；采购/商标使用前仍需以官方主体与商标政策为准 |
| C3 | **FR-4 导热系数** | 分支 3：面内 0.81–1.059、厚度 0.29–0.343 W/mK（两家厂商手册转引）vs 二手源面内 0.3–0.4 | 两者可能混了玻纤布方向与树脂基体值。**必须取板材厂商数据手册**，不得套用二手区间；建模时按各向异性张量录入【待实测】 |
| C4 | **CalculiX 版本** | 官网/论坛 2.24（2026-11）vs 维基/hivebook 2.23（滞后） | 以官网 2.24 为准 |
| C5 | **Gmsh 版本** | 稳定 4.15.2 vs FreeBSD 端口出现 5.0.0-git 预研快照 | 锁 **4.15.2**，不用 git 快照 |
| C6 | **JESD51-7 口径** | 任务书称"51-7 板级" | 核准标题为"**高导热测试板规范**"，结-板热阻测量环境在 **JESD51-8**；51-12 才是报告规则【官方已验证】 |
| C7 | **对流系数 h** | 任务书取自然对流 h≈8 W/(m²·K) 定值；分支 5 给 MSL 文档自由对流 12、强制 h≈7.8·v^0.78 | 8 是"对流+辐射"组合的经验值，不可当纯对流常数。须拆 h_conv 与 h_rad 并注明板朝向/特征长度/是否含辐射 |
| C8 | **Foam-Agent 88%** | 任务书"复杂案例成功率 ~88%" | 88.2% 是 **FoamBench-Basic 自评**；Advanced 分布外仅 **62.5%**；跨论文不可横比（ChatCFD 报 Foam-Agent 42.3%），且均为论文自评 |
| C9 | **SIMD Agent 性质** | 任务书"LLM 选求解器 + 自愈循环 + WebSocket 流式回传残差" | 项目真实（simd.space，AGPL v3，FastAPI+WebSocket），但**无 paper**；"选求解器+自愈"的能力描述属社区/产品页口径，未经同行评议 |
| C10 | **两线 OpenFOAM 教程互用** | 常见误用：拿 Foundation 教程在 ESI 上跑（或反之） | v11 起 Foundation 重构为 `foamRun`/`foamMultiRun` + `regionSolvers`，ESI 保留应用求解器命名；字典与模块路径不兼容，**禁止混用** |
| C11 | **Gmsh→CalculiX 网格传递** | 分支 3：`.inp` 直读但节点集/物理组可能丢失；分支 4：同上 | 转换后用 ccx 输出核对集合完整性，或改走 Elmer（`ElmerGrid 14 2` 读 `.msh` v2 ASCII） |
| C12 | **KiCad ODB++ 成熟度** | 分支 4：KiCad 9 已原生导出；但 9.0 里程碑仍挂崩溃/英寸单位 issue | 生产级 ODB++ 交接前必须用真实板卡回归测试，必要时退回 IPC-2581C |
| C13 | **Python 版本** | 分支 7 建议 3.11；scikit-fem 要求 ≥3.8 | 锁 3.11 即可满足全部组件；numpy/scipy 版本未锁定，须在复现包内固定 |
| C14 | **JEDEC 官网可用性** | 分支 5：jedec.org 经 Cloudflare 返回 403，标准正文靠镜像/GlobalSpec/厂商转引 | 正式引用前必须核对 JEDEC 官网正版标题与现行修订版；本报告的 JESD 条款均标"需以官网为准" |

---

## 六、第三章 Agent 架构评审

> 评审对象：3.1 理念、3.2 工具链（`load_board / simulate / advise / report / run_openfoam`）、3.3 分层、3.5 已知边界。

**总体判断**：分层（意图层→工具层→求解层→输出层）与"LLM 只做前台"的定位都对，边界的诚实度也在线。但它还缺三个模块、犯了一个数值陷阱、工具粒度切错了一次。

### 问题 1（最关键）：缺数据契约与可信度门
四个工具只描述了流程四步，没有一个定义输入输出结构。工程上热设计的失败大多不在求解，而在板模型怎么表达、结果带不带误差带、假设有没有留痕。
**改法**：把 `simulate` 的返回值定为结构化 Result：

```
Result = {schema_version, run_id,
  method: "thermal_network_v1" | "board_fem_2d_v1" | "openfoam_cht_v1",
  per_device:[{ref, T_junction, T_case, T_board, margin_C,
               confidence:{band_C, basis}}],
  board:{T_max, T_min, hotspots:[{x,y,T,margin_C}], power_total_W},
  assumptions:["h_conv=8 W/m2K(自然对流,未含风速项)","未计辐射","过孔按等效k处理"],
  inputs_hash, solver_version}
```
没有 `confidence` 与 `assumptions`，`advise` 的建议无法被评审接受，也无法解释两次建议为何不同。

### 问题 2（数值陷阱）：h≈8 W/m²K 当常数
8 其实是**对流+辐射的组合值**（自然对流 h_c 约 4–6，辐射 h_r=εσ(T_s+T_a)(T_s²+T_a²) 约 4–6，ε≈0.8–0.9 时叠加得 8–12）。把它单列为"对流"，一旦板面发射率变化、加散热器、进风道就会系统性偏差；板级自然对流 h 还强烈依赖朝向（水平朝上/朝下/竖直）、特征长度与表面温度——100×100 mm 与 300×300 mm 能差一倍以上。
**改法**：拆 `h_conv`（带关联式，如强制 h≈7.8·v^0.78，来源 MSL 文档）与 `h_rad`（带 ε 与斯蒂芬-玻尔兹曼），在 assumptions 里显式写朝向、特征长度、是否含辐射。这个改动比任何 CFD 精度提升都更影响 ±15℃ 这个误差范围。

### 问题 3：工具粒度切错，Agent 用不上力
`simulate` 是黑箱大动作，等于把 Agent 降级成点按钮。Agent 的价值在于条件分支与迭代。建议按领域动作重切：

| 现设计 | 建议拆为 |
|---|---|
| load_board | `parse_board(file\|json)` / `resolve_power()` / `check_model()`（返回缺失参数清单） |
| simulate | `solve_network(bc)`（秒级）/ `solve_board_fem(bc)`（分钟级）/ `solve_cfd(case)`（小时级），统一返回 Result |
| advise | `diagnose(result, spec)` / `propose_fix(board)` / `evaluate_fix(fix)`（重算给 delta） |
| report | `render(result)` / `export_case(board)`（出 OpenFOAM/Elmer 算例目录） |
| 缺 | `mesh(board)`（网格+质量指标）/ `query_part(part_no)`（器件热参数）/ `compare(runA, runB)` |

真正的卖点是 `propose_fix → evaluate_fix → compare` 这个闭环，现设计里它是断的。

### 问题 4：`run_openfoam` 这个"插件预留"口子开错了
把 OpenFOAM 包成并列工具，以后接 Elmer/CalculiX/FEniCS 还得再复制一遍。应改为三级求解器适配器：

```
SolverAdapter = {name, version,
  can_handle(board) -> {ok, reason},          // 判据：板尺寸/网格量/是否强制风冷
  build_case(board, bc, workdir) -> case,     // 网格+边界+材料
  run(case, budget) -> {status, log_path, wall_time},
  normalize(case) -> Result,                  // 场→热点/结温
  quality(case) -> {mesh_check, convergence, gci}}
```
路由才有依据：按 `can_handle` 决定走 L0/L1/L2，而不是写死。

### 问题 5：advise 阈值缺来源、缺归一
"余量<15℃"是经验值，应来自客户降额规范（不同行业 10–20℃ 不等）并可配置、可记录取值来源；"高功耗"要按 W/cm² 归一而非绝对 W；规则必须区分结温/壳温/板温口径；还要做副作用检查（加散热器顶机箱限高、铺铜影响 EMI）。

### 问题 6：MVP 阶段 LLM 不该放在最前
先把确定性 CLI/MCP server 做完，再挂意图层。理由：阶段一动作集合很小，自然语言收益有限；LLM 在前会让每次失败都要先排查"是意图错了还是求解错了"；而确定性工具能被 LLM 复用的前提正是"每个工具都有 schema 与稳定返回"。**硬约束**：报告中任何数字只能来自工具返回值，LLM 不得生成或修改数值。

### 问题 7：缺失败路径
必须定义：几何破损/单位错 → `check_model` 拦下并给缺失清单；器件缺热阻 → 保守默认 + `confidence.basis="default_by_package"`；CFD 不收敛 → 返回 `diverged` + 末次残差 + 建议（降松弛/改网格/退 L1）；超时 → 返回 L0/L1 可用结果并标"未精算"。

### 问题 8：缺验收指标
建议立项即定四个数字，否则无法判断演进有效：① 误差带（L0 ±15℃ / L1 ±8℃ / L2 ±5℃，须挂具体算例集）；② 端到端时间（L0 <2 s / L1 <5 min / L2 <4 h @ 给定核数）；③ 建议可用率（`propose_fix` 经人工评审可执行的占比）；④ 复现率（同输入两次运行逐位一致的比例）。

### 改进优先级（可直接排期）
1. 定义 Board / Result 两个 schema + `confidence`/`assumptions`（1 周，阻塞其他一切）；
2. h 拆 conv/rad 并带关联式引用（3 天，直接决定 ±15℃ 是否可信）；
3. 工具按领域动作重切，打通 `propose_fix → evaluate_fix → compare`（2 周）；
4. `run_openfoam` 改为 SolverAdapter，OpenFOAM 做第一个实现（1 周）；
5. LLM 后置：先 MCP server 暴露全部工具，再挂意图层（2 周）。

**结论**：理念对、分层对、边界诚实，但落地缺"契约、可信度、闭环、失败路径、验收指标"五件事；h=8 是最大物理隐患，`simulate` 黑箱化是最大架构隐患。按上面 5 条改，才能从"演示脚本"变成"能过工程评审的前台"。

---

## 七、MVP 路线与里程碑

| 时间 | 交付物 | 验收指标 | 闸门（继续/砍掉） |
|---|---|---|---|
| **3 个月** | CLI + 热网络 + 2D FEM 导热；1–2 块 KiCad 板算例；MD/JSON 报告（含输入哈希、假设限制清单） | 解析基准偏差在约定带宽内；热平衡残差 ≤2%；2D FEM 完成三套网格 GCI 记录；报告可复现 | 两块独立板跑通且无物理阻断 → 继续；导热层无法复现解析基准 → 暂停 CFD 投入，退回建模排查 |
| **6 个月** | OpenFOAM CHT 插件（同一 Result 结构）；1 块代表板 V&V 记录；一套实测样本（thermal test die / 热电偶 / 红外） | 热点与实测偏差在项目约定带宽内（建议 ±10℃，待实测标定）；GCI 与渐近范围已报告；不确定度来源列明 | 达到带宽 → 扩展 CFD 场景；未达到 → 收缩 CFD 范围，保留热网络+2D 导热 |
| **12 个月** | KiCad 导入优先；ODB++/IPC-2581 连接器评估；评审就绪报告模板；与认可实验室的校准合作流程；试点客户非关键产品仿真包 | 追溯链（哈希→版本→边界→收敛→网格→签署）可被审计；试点客户对非放行场景书面采信 | 取得商务采信与可复现流程 → 推进量产场景；否则维持"内部筛选工具"定位 |

四类风险要盯：物理（无辐射、各向异性、接触热阻缺失）、方法（LLM 幻觉、代理外推失效、网格未进渐近范围却声称无关）、商务（客户不认、签字责任、竞品背书）、知识产权（GPLv3 convey、器件模型再分发、EDA 数据保密、商标）。

---

## 八、分支报告与来源索引

7 份分支报告（各含 30–70 条 URL、事实清单表与机读版本登记），全部在 `/home/user/pcba-thermal-research/`：

| 分支 | 文件 | 覆盖 |
|---|---|---|
| 1 商业引擎 | `01-commercial/branch1.md` | 7 款工具逐项核查 + 归属时间线 + 53 条来源 |
| 2 开源 CFD/CHT | `02-openfoam/branch2.md` | 双发行版、求解器选型、benchmark 逐源核查、算力量级 |
| 3 固体导热/热应力 | `03-solid/branch3.md` | Elmer/CalculiX/Code_Aster + Kratos/MOOSE/FEniCS 判定 + 67 条来源 |
| 4 EDA→网格 | `04-eda/branch4.md` | 格式核准、KiCad/Allegro 导出、开源解析器、51 条来源 |
| 5 器件紧凑模型 | `05-models/branch5.md` | JESD51/15 体系、θ/ψ 辨析、自建路径、JSON 草案、42 条来源 |
| 6 Agent 框架 | `06-agents/branch6.md` | Foam-Agent v1/2.0、SIMD Agent 核实、LLM 边界表、token 成本 |
| 7 MVP 与商业化 | `07-mvp/branch7.md` | 顺序评估、V&V、JESD 校准、GPL 边界、3/6/12 月闸门、20 条来源 |
| 架构评审 | `final/part-architecture-review.md` | 第三章评审原文（本文第六章为同文） |

最高频引用的核心来源：
- OpenFOAM 版本与许可：https://www.openfoam.com/current-release 、https://www.openfoam.com/licensing 、https://github.com/OpenFOAM/OpenFOAM-14
- ODB++ 归属与版本：https://odbplusplus.com/design/why-odb-d ；IPC-2581C：IPC 官方商店页（分支 4 [S5]）
- ASME V&V 20：https://www.asme.org/codes-standards/find-codes-standards/standard-for-verification-and-validation-in-computational-fluid-dynamics-and-heat-transfer/2009/print-book
- GCI 方法：https://www.grc.nasa.gov/WWW/wind/valid/tutorial/spatconv
- ISO/IEC 17025:2017：https://www.iso.org/standard/66912.html
- Foam-Agent：https://arxiv.org/abs/2505.04997 、https://arxiv.org/abs/2509.18178v2
- SIMD Agent：https://www.simd.space/docs/agent
- Elmer / CalculiX / Gmsh / ParaView：https://docs.csc.fi/apps/elmer/ 、https://www.calculix.de/ 、https://pypi.org/project/gmsh/4.15.2/ 、https://discourse.paraview.org/t/paraview-6-2-1-is-available-for-download/17814

> 诚实边界（汇总方声明）：本报告未包含任何本机实测——所有"精度差距、算力耗时、导出开关默认值、器件模型可得性"均标为【待实测】。凡本报告没写来源的定性判断，均属汇总方基于上述分支证据的工程推理，不可当作已验证事实引用。
