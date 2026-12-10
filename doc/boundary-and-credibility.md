# 边界口径与可信度门

## 1. 为什么拆 h

`h≈8 W/(m²·K)` 常被当作自然对流常数，但它通常是**对流+辐射**的组合值。若再单独加辐射，会重复计入，直接抬高或压低板温。

本内核：

- `h_top_w_m2k` / `h_bottom_w_m2k` 只表示纯对流；
- 辐射按 `ε`、`T_mean` 线性化为 `h_r`，单列；
- 结果同时给 `convection_share_pct` 与 `radiation_share_pct`；
- 当 `h≤10` 且开辐射时，`advise` 会提示组合口径风险。

`h_correlation` 必填，取值如：

- `natural_vertical_plate`：竖直板自然对流；
- `forced:7.8*v^0.78`：风速关联式；
- `datasheet:pN` / `measured` / `user:...`。

查不到关联式时就明确写“用户输入估算”，不要把经验值伪装成物理常数。

## 2. 辐射

线性化点 `T_m` 默认 `ambient+20℃`，可由 `t_mean_c` 覆盖。当前假设：

- 上下两面都参与辐射；
- 视角因子 = 1；
- 环境壁温均匀且等于 `t_surround_c`。

这些假设会进入 Result 的 `assumptions`，不是隐式默认。

## 3. 2R 的壳温支路

JEDEC 2R 网络是 `J—B` 与 `J—C` 两条支路，C 节点还要连到环境。只给 `θJB/θJC` 时，壳-环境热阻未知，无法唯一解出 `Tc`。

本内核采用保守读法：

\[
T_j=\max(T_b+P\theta_{JB},\ T_b+P\theta_{JC})
\]

即把壳温支路也以板温为参考，取较大值；`Tc = Tj − P·θJC`。该假设会写进结果。它适合筛选，不适合作为最终签字口径。

`psi` 模型不参与 θ 混算：`Tj=Tb+P·ΨJB`，`Tc=Tj−P·ΨJT`。

`none` 表示器件库/规格书没有可用热阻：`Tj=Tb`，不估算结温；功耗仍作为板级热源。导入报告用 `placeholder_components` 与 `power_unverified_components` 区分“无热阻”和“有功耗但无热阻”，不能把 `none` 当作 30/20 占位值。

## 4. 可信度门

`quality` 只看数值证据，不看温度是否“好看”：

| 条件 | 结果 |
|---|---|
| `‖r‖/‖b‖ > tol_rel` | warn：迭代未收敛 |
| 能量平衡 > `balance_tol_pct` | warn： inflow/outflow 不闭合 |
| `max_cells` 触顶、网格被放大 | warn：网格分辨率不足 |

`quality=warn` 时温度只能当趋势看。`advise` 会把原因原样列出。

## 5. 诊断阈值

默认值可在 CLI 覆盖：

- 余量告警：`<15℃`（经验值，应替换为客户降额规范）；
- 功率密度：`≥2 W/cm²`；
- `h≤10` 且开辐射：组合口径告警；
- 总功耗 `>5W` 且 `h≤10`：弱对流告警；
- 超温：`Tj > t_limit_c`，`fail`，退出码 3。

规则是确定性的；LLM 不参与数值判定。

## 6. 不能声称的事

- 不能声称与 FloTHERM/Icepak 精度相差某个百分比：没有同板公开 benchmark。
- 不能把 `θJA` 当器件常数或反推 `θJB/θJC`。
- 不能把 2D 均厚结果当 3D 焊点/内层温度。
- 不能把未校准的 `h`、`ε` 结果当实测结论。
