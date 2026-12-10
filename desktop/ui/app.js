const $ = (id) => document.getElementById(id);
const fmt = (value, digits = 1) => (
  Number.isFinite(value)
    ? (Math.round(value * 10 ** digits) / 10 ** digits).toFixed(digits)
    : '—'
);
const escapeHtml = (value) => String(value ?? '')
  .replaceAll('&', '&amp;')
  .replaceAll('<', '&lt;')
  .replaceAll('>', '&gt;')
  .replaceAll('"', '&quot;');

const tauri = window.__TAURI__;
const invoke = tauri?.core?.invoke;

const state = {
  busy: false,
  result: null,
  filter: '',
  outputDir: '',
  view: 'board',
  inspector: 'result',
  selectedRef: null,
  boardLayout: null,
  agentSettings: null,
  library: null,
  librarySelectedMpn: null,
  libraryOrigin: '',
  libraryDraft: null,
  libraryAnalysis: null,
};

function toast(message, kind = '') {
  const el = $('toast');
  el.textContent = message;
  el.className = `toast show ${kind}`.trim();
  clearTimeout(toast.timer);
  toast.timer = setTimeout(() => {
    el.className = 'toast';
  }, 4200);
}

function log(message, kind = '') {
  const el = $('log');
  const line = document.createElement('div');
  line.className = `log-line ${kind}`.trim();
  const time = new Date().toLocaleTimeString('zh-CN', { hour12: false });
  line.textContent = `[${time}] ${message}`;
  el.appendChild(line);
  el.scrollTop = el.scrollHeight;
}

function pathValue(id) {
  return $(id).value.trim();
}

function setBusy(busy, message = '') {
  state.busy = busy;
  $('btnRun').disabled = busy || !pathValue('exportPath') || !pathValue('outputDir');
  $('btnRunTop').disabled = busy || !pathValue('exportPath') || !pathValue('outputDir');
  $('btnOpenOutput').disabled = busy || !state.result;
  updateStepAvailability();
  if (busy) {
    $('btnRun').innerHTML = '<span class="run-icon">…</span><span>正在求解</span>';
    $('btnRunTop').textContent = '… 求解中';
    $('status').textContent = message || '本地求解中';
  } else {
    $('btnRun').innerHTML = '<span class="run-icon">▶</span><span>运行热仿真</span>';
    $('btnRunTop').textContent = '▶ 运行';
    $('status').textContent = message || '就绪';
  }
  $('runHint').textContent = busy
    ? '内核正在计算，页面保持响应；结果会写入输出目录。'
    : (pathValue('exportPath') && pathValue('outputDir')
      ? '参数就绪，点击运行；热量只在本机计算。'
      : '先选择 EDA 导出 JSON 和输出目录。');
}

function updateReady() {
  if (!state.busy) setBusy(false);
}

function updateStepAvailability() {
  const hasStep = !!pathValue('stepPath');
  $('stepTab').disabled = state.busy || !hasStep;
  if (!hasStep && state.view === 'step') setView('board');
}

function stepContext(result) {
  return {
    irPath: result?.irPath || result?.ir_path || '',
    fieldCsvPath: result?.fieldCsvPath || result?.field_csv_path || '',
  };
}

function setView(view) {
  const next = view === 'step' ? 'step' : 'board';
  state.view = next;
  const stepMode = next === 'step';
  document.querySelector('.board-card').classList.toggle('step-mode', stepMode);
  $('stepPane').hidden = !stepMode;
  $('boardTitle').textContent = stepMode ? 'STEP 3D 装配' : '板面温度分布';
  $('boardMeta').textContent = stepMode ? '真实 B-rep · 本地' : (state.result ? '结果已加载' : '等待结果');
  $('emptyBoard').style.display = stepMode ? 'none' : (state.result ? 'none' : 'grid');
  for (const button of document.querySelectorAll('[data-view]')) {
    const active = button.dataset.view === next;
    button.classList.toggle('on', active);
    button.setAttribute('aria-selected', active ? 'true' : 'false');
  }
  if (!window.StepView) return;
  if (stepMode) {
    const stepPath = pathValue('stepPath');
    if (!stepPath) {
      toast('请先选择 STEP 装配模型。', 'err');
      setView('board');
      return;
    }
    StepView.load(stepPath, stepContext(state.result));
    StepView.show();
    $('boardMeta').textContent = stepContext(state.result).fieldCsvPath
      ? '真实 B-rep · 温度场叠加'
      : '真实 B-rep · 本地';
    log(`切换到 STEP 3D：${stepPath}`);
  } else {
    StepView.hide();
    if (state.result) drawBoard(state.result);
  }
}

function setQuality(quality) {
  const badge = $('qualityBadge');
  const q = String(quality || 'idle').toLowerCase();
  badge.textContent = q === 'ok' ? 'OK' : q === 'warn' ? 'WARN' : q === 'fail' ? 'FAIL' : 'IDLE';
  badge.className = `quality ${q === 'ok' || q === 'warn' || q === 'fail' ? q : 'idle'}`;
}

function renderSummary(result) {
  const s = result.summary;
  $('caseTitle').textContent = s.case || '未命名工程';
  $('caseSub').textContent = `板框 ${fmt(s.board_w_mm, 1)} × ${fmt(s.board_d_mm, 1)} mm · ${s.copper_layers} 层铜 · 网格 ${s.nx}×${s.ny} · ${s.active_cells.toLocaleString()} 体元`;
  $('caseName').textContent = s.case || '已载入工程';
  $('caseMeta').textContent = `${fmt(s.board_w_mm, 1)} × ${fmt(s.board_d_mm, 1)} mm · ${s.active_cells.toLocaleString()} 体元 · ${result.method || 'fd3d'}`;
  $('revChip').textContent = `IR v1 · ${result.method || 'fd3d'}`;
  $('statTj').textContent = fmt(s.max_tj_c);
  $('statBoard').textContent = fmt(s.t_max_c);
  $('statPower').textContent = fmt(s.power_total_w, 3);
  $('statMargin').textContent = fmt(s.min_margin_c);
  $('statTjNote').textContent = result.components.some(c => c.model !== 'none')
    ? '仅带热阻器件'
    : '无带热阻器件';
  $('statMarginNote').textContent = result.components.some(c => c.model !== 'none')
    ? '上限 - Tj'
    : '无带热阻器件';
  $('statPowerNote').textContent = `工况表合计 · ${s.power_total_w > 0 ? '含非零热源' : '当前全为 0'}`;
  $('runTime').textContent = `${fmt(result.elapsedMs, 0)} ms`;
  $('status').textContent = '求解完成';
  setQuality(result.quality);
}

function renderCoverage(result) {
  const imp = result.import || {};
  $('covEntries').textContent = imp.library_entries ?? '—';
  $('covThermal').textContent = imp.library_with_thermal ?? '—';
  $('covMatched').textContent = imp.library_matched_components ?? '—';
  $('covUsed').textContent = imp.library_thermal_components ?? '—';
  $('covMissing').textContent = imp.library_missing_components ?? '—';
  $('covNone').textContent = imp.placeholder_components ?? '—';
  $('libraryChip').textContent = `器件库 · ${imp.library_entries || '—'} 型号`;

  const lines = [
    ['库版本', imp.library_schema || '内置'],
    ['命中 / 带热阻', `${imp.library_matched_components ?? 0} / ${imp.library_thermal_components ?? 0}`],
    ['无档案', imp.library_missing_components ?? 0],
    ['无热阻', imp.placeholder_components ?? 0],
    ['非零未核功耗', imp.power_unverified_components ?? 0],
    ['STEP 位号', imp.step_components ?? 0],
  ];
  $('libraryLines').innerHTML = lines
    .map(([key, value]) => `<div><span>${escapeHtml(key)}</span><b>${escapeHtml(value)}</b></div>`)
    .join('');
}

function thermalComponents(result) {
  return (result?.components || []).filter(component => component.model !== 'none');
}

function hottestThermal(result, limit = 5) {
  return thermalComponents(result)
    .filter(component => Number.isFinite(component.tJunctionC))
    .sort((a, b) => b.tJunctionC - a.tJunctionC)
    .slice(0, limit);
}

function setInspector(name) {
  const allowed = ['result', 'diagnostics', 'library'];
  const next = allowed.includes(name) ? name : 'result';
  state.inspector = next;
  for (const button of document.querySelectorAll('[data-inspector]')) {
    const active = button.dataset.inspector === next;
    button.classList.toggle('on', active);
    button.setAttribute('aria-selected', active ? 'true' : 'false');
  }
  $('inspectorResult').hidden = next !== 'result';
  $('inspectorDiagnostics').hidden = next !== 'diagnostics';
  $('inspectorLibrary').hidden = next !== 'library';
}

function renderBrief(result) {
  const s = result?.summary;
  if (!s) {
    $('briefState').textContent = '等待结果';
    $('briefHotRef').textContent = '—';
    $('briefHotNote').textContent = '运行后显示最热器件';
    $('briefHotTj').textContent = '—';
    $('briefBoard').textContent = '—';
    $('briefPower').textContent = '—';
    $('briefMargin').textContent = '—';
    $('briefTop').innerHTML = '<div class="muted small-note">运行后显示高温 Top5</div>';
    return;
  }
  const thermal = thermalComponents(result);
  const hottest = hottestThermal(result, 1)[0];
  const labeled = hottest?.modelLabel || hottest?.model || '无热阻';
  $('briefState').textContent = `${thermal.length} 个热阻器件`;
  $('briefHotRef').textContent = hottest?.reference || '—';
  $('briefHotNote').textContent = hottest
    ? `${hottest.footprint || '—'} · ${labeled}`
    : '本板没有带热阻器件';
  $('briefHotTj').textContent = hottest ? fmt(hottest.tJunctionC) : '—';
  $('briefBoard').textContent = fmt(s.t_max_c);
  $('briefPower').textContent = fmt(s.power_total_w, 3);
  $('briefMargin').textContent = fmt(s.min_margin_c);
  const list = hottestThermal(result, 5);
  $('briefTop').innerHTML = list.length
    ? list.map((component, index) => `<button class="brief-row" data-select-ref="${escapeHtml(component.reference)}">
        <span><b>${index + 1}. ${escapeHtml(component.reference)}</b><small>${escapeHtml(component.footprint || '—')}</small></span>
        <span class="${component.marginC < 10 ? 'hot' : ''}">${fmt(component.tJunctionC)}℃</span>
      </button>`).join('')
    : '<div class="muted small-note">本板没有带热阻器件，板面温度仍可查看。</div>';
}

function renderInspector(result) {
  const s = result.summary;
  const component = (result.components || []).find(item => item.reference === state.selectedRef);
  $('selectedEmpty').hidden = !!component;
  $('selectedCard').hidden = !component;
  if (component) {
    $('selRef').textContent = component.reference;
    $('selSub').textContent = `${component.footprint || '—'} · ${component.modelLabel || component.model || '—'}`;
    $('selTag').innerHTML = modelTag(component);
    $('selTj').textContent = component.model === 'none' ? '—' : fmt(component.tJunctionC);
    $('selTb').textContent = fmt(component.tBoardC);
    $('selP').textContent = fmt(component.powerW, 3);
    $('selMargin').textContent = component.model === 'none' ? '—' : fmt(component.marginC);
    $('selDetails').innerHTML = [
      ['封装', component.footprint || '—'],
      ['模型', component.modelLabel || component.model || '—'],
      ['热上限', `${fmt(component.tLimitC, 0)} ℃`],
      ['来源', component.source || 'missing:datasheet'],
    ].map(([key, value]) => `<div><span>${escapeHtml(key)}</span><b title="${escapeHtml(value)}">${escapeHtml(value)}</b></div>`).join('');
  }

  $('projectFacts').innerHTML = [
    ['板框', `${fmt(s.board_w_mm, 1)} × ${fmt(s.board_d_mm, 1)} × ${fmt(s.board_thickness_mm, 2)} mm`],
    ['网格', `${s.nx} × ${s.ny} · ${s.active_cells.toLocaleString()} 体元 · ${fmt(s.grid_mm, 3)} mm`],
    ['铜层', `${s.copper_layers} 层 · K in ${fmt(s.k_in_w_mk, 2)} W/mK`],
    ['边界', `h ${fmt(s.h_top_w_m2k)} / ${fmt(s.h_bottom_w_m2k)} · h_rad ${fmt(s.h_rad_w_m2k)}`],
    ['环境', `${fmt(s.ambient_c)} ℃`],
    ['方法', `${result.method || 'fd3d'} · ${fmt(result.elapsedMs, 0)} ms`],
  ].map(([key, value]) => `<div><span>${escapeHtml(key)}</span><b>${escapeHtml(value)}</b></div>`).join('');

  const list = hottestThermal(result, 5);
  $('inspectorTop').innerHTML = list.length
    ? list.map((component, index) => `<button class="top-row" data-select-ref="${escapeHtml(component.reference)}">
        <span class="rank">${String(index + 1).padStart(2, '0')}</span>
        <span class="name"><span>${escapeHtml(component.reference)} · ${escapeHtml(component.footprint || '—')}</span><small>余量 ${fmt(component.marginC)} K</small></span>
        <span class="temp ${component.marginC < 10 ? 'hot' : ''}">${fmt(component.tJunctionC)}℃</span>
      </button>`).join('')
    : '<div class="muted small-note">本板没有带热阻器件。</div>';
}

function selectComponent(reference) {
  state.selectedRef = reference || null;
  if (!state.result) {
    $('status').textContent = '就绪';
    return;
  }
  renderInspector(state.result);
  renderComponents(state.result);
  if (state.view === 'board') drawBoard(state.result);
  const selected = (state.result.components || []).find(item => item.reference === state.selectedRef);
  $('status').textContent = selected ? `已选中 ${selected.reference}` : '求解完成';
}

function modelTag(component) {
  const model = component.model || 'none';
  if (model === 'single_r') {
    return `<span class="tag single">单热阻${component.rthKW == null ? '' : ` ${component.rthKW}`}</span>`;
  }
  if (model === 'none') return '<span class="tag none">无热阻</span>';
  return `<span class="tag">${escapeHtml(component.modelLabel || model)}</span>`;
}

function renderComponents(result) {
  const rows = result.components || [];
  const filter = state.filter.toLowerCase();
  const list = rows.filter((component) => {
    if (!filter) return true;
    return [component.reference, component.footprint, component.source, component.model]
      .some(value => String(value || '').toLowerCase().includes(filter));
  });
  $('tableCount').textContent = `${list.length} / ${rows.length} 行`;
  if (!list.length) {
    $('componentRows').innerHTML = '<tr class="empty-row"><td colspan="9">没有匹配的器件</td></tr>';
    return;
  }
  $('componentRows').innerHTML = list.map((component) => {
    const hot = component.model !== 'none' && component.marginC < 10;
    const selected = component.reference === state.selectedRef;
    return `<tr class="${hot ? 'row-hot' : ''} ${selected ? 'selected' : ''}" data-ref="${escapeHtml(component.reference)}">
      <td class="ref">${escapeHtml(component.reference)}</td>
      <td>${escapeHtml(component.footprint)}</td>
      <td>${modelTag(component)}</td>
      <td class="num">${fmt(component.powerW, 3)}</td>
      <td class="num">${fmt(component.tBoardC)}</td>
      <td class="num">${component.model === 'none' ? '—' : fmt(component.tJunctionC)}</td>
      <td class="num">${fmt(component.tLimitC, 0)}</td>
      <td class="num">${component.model === 'none' ? '—' : fmt(component.marginC)}</td>
      <td class="src" title="${escapeHtml(component.source)}">${escapeHtml(component.source || 'missing:datasheet')}</td>
    </tr>`;
  }).join('');
}

function renderDiagnostics(result) {
  const reasons = result.qualityReasons || [];
  $('qualityText').textContent = String(result.quality || '—').toUpperCase();
  $('qualityReasons').classList.toggle('muted', reasons.length === 0);
  $('qualityReasons').innerHTML = reasons.length
    ? reasons.map(reason => `<div>${escapeHtml(reason)}</div>`).join('')
    : '<div class="muted">没有质量门警告；仍需人工复核边界条件。</div>';

  const warnings = result.warnings || [];
  if (warnings.length) {
    for (const warning of warnings) log(`警告：${warning}`, 'warn');
  }
  $('outputLines').innerHTML = [
    ['IR', result.irPath],
    ['Result', result.resultPath],
    ['场 CSV', result.fieldCsvPath || '—'],
  ].map(([key, value]) => `<div><span>${escapeHtml(key)}</span><b title="${escapeHtml(value)}">${escapeHtml(value)}</b></div>`).join('');
}

function tempColor(temp, ambient, max) {
  const t = Math.max(0, Math.min(1, (temp - ambient) / Math.max(1, max - ambient)));
  const stops = [
    [0.00, [39, 59, 143]],
    [0.28, [47, 143, 191]],
    [0.52, [55, 199, 160]],
    [0.74, [215, 194, 77]],
    [1.00, [240, 120, 58]],
  ];
  let i = 0;
  while (i < stops.length - 2 && t > stops[i + 1][0]) i += 1;
  const a = stops[i];
  const b = stops[i + 1];
  const f = (t - a[0]) / Math.max(1e-6, b[0] - a[0]);
  const rgb = a[1].map((v, idx) => Math.round(v + (b[1][idx] - v) * f));
  return `rgb(${rgb.join(',')})`;
}

function drawBoard(result) {
  const canvas = $('boardCanvas');
  const ctx = canvas.getContext('2d');
  const W = canvas.width;
  const H = canvas.height;
  ctx.clearRect(0, 0, W, H);

  const bg = ctx.createLinearGradient(0, 0, 0, H);
  bg.addColorStop(0, '#0A141B');
  bg.addColorStop(1, '#070D12');
  ctx.fillStyle = bg;
  ctx.fillRect(0, 0, W, H);

  ctx.strokeStyle = 'rgba(70, 116, 137, .12)';
  ctx.lineWidth = 1;
  for (let x = 16; x < W; x += 32) {
    ctx.beginPath(); ctx.moveTo(x, 0); ctx.lineTo(x, H); ctx.stroke();
  }
  for (let y = 12; y < H; y += 32) {
    ctx.beginPath(); ctx.moveTo(0, y); ctx.lineTo(W, y); ctx.stroke();
  }

  const outline = result.board?.outlineMm || [];
  if (!outline.length) {
    state.boardLayout = null;
    $('emptyBoard').textContent = '结果里没有板框轮廓';
    $('emptyBoard').style.display = 'grid';
    return;
  }
  const minX = Math.min(...outline.map(point => point[0]));
  const maxX = Math.max(...outline.map(point => point[0]));
  const minZ = Math.min(...outline.map(point => point[1]));
  const maxZ = Math.max(...outline.map(point => point[1]));
  const pad = 30;
  const scale = Math.min((W - pad * 2) / Math.max(1, maxX - minX), (H - pad * 2) / Math.max(1, maxZ - minZ));
  const boardW = (maxX - minX) * scale;
  const boardD = (maxZ - minZ) * scale;
  const ox = (W - boardW) / 2 - minX * scale;
  const oy = (H - boardD) / 2 - minZ * scale;
  const project = (x, z) => [ox + x * scale, oy + z * scale];
  state.boardLayout = { W, H, scale, ox, oy };

  ctx.fillStyle = 'rgba(11, 38, 51, .72)';
  ctx.beginPath();
  outline.forEach((point, index) => {
    const [x, y] = project(point[0], point[1]);
    if (index === 0) ctx.moveTo(x, y); else ctx.lineTo(x, y);
  });
  ctx.closePath();
  ctx.fill();
  ctx.strokeStyle = '#2A6A82';
  ctx.lineWidth = 1.4;
  ctx.stroke();

  const ambient = result.summary.ambient_c ?? 25;
  const maxTemp = result.summary.t_max_c ?? 125;
  const components = result.components || [];
  const top = [...components]
    .filter(component => component.model !== 'none')
    .sort((a, b) => b.tJunctionC - a.tJunctionC)
    .slice(0, 7);

  for (const component of components) {
    const x = component.xMm;
    const z = component.zMm;
    const w = Math.max(0.8, component.wMm || 0.8);
    const d = Math.max(0.8, component.dMm || 0.8);
    if (![x, z, w, d].every(Number.isFinite)) continue;
    const [px, py] = project(x, z);
    const pw = w * scale;
    const pd = d * scale;
    const noThermal = component.model === 'none';
    const selected = component.reference === state.selectedRef;
    const color = noThermal
      ? 'rgba(128, 151, 165, .38)'
      : tempColor(component.tJunctionC, ambient, maxTemp);
    ctx.fillStyle = noThermal ? 'rgba(138, 160, 173, .18)' : color;
    ctx.strokeStyle = selected ? '#EAF8FF' : (noThermal ? 'rgba(138, 160, 173, .45)' : 'rgba(222, 244, 255, .65)');
    ctx.lineWidth = selected ? 2 : 0.7;
    ctx.fillRect(px - pw / 2, py - pd / 2, pw, pd);
    ctx.strokeRect(px - pw / 2, py - pd / 2, pw, pd);
    if (selected) {
      ctx.strokeStyle = 'rgba(85, 204, 247, .95)';
      ctx.lineWidth = 1;
      ctx.strokeRect(px - pw / 2 - 4, py - pd / 2 - 4, pw + 8, pd + 8);
    }
  }

  ctx.font = '10px "Cascadia Mono", Consolas, monospace';
  ctx.textBaseline = 'bottom';
  const selectedComponent = components.find(component => component.reference === state.selectedRef);
  const labels = selectedComponent && !top.some(component => component.reference === state.selectedRef)
    ? [...top, selectedComponent]
    : top;
  for (const component of labels) {
    const [px, py] = project(component.xMm, component.zMm);
    const label = `${component.reference} ${fmt(component.model === 'none' ? component.tBoardC : component.tJunctionC)}℃`;
    const width = ctx.measureText(label).width + 8;
    ctx.fillStyle = 'rgba(7, 15, 21, .86)';
    ctx.fillRect(px + 4, py - 18, width, 14);
    ctx.strokeStyle = 'rgba(85, 204, 247, .22)';
    ctx.strokeRect(px + 4, py - 18, width, 14);
    ctx.fillStyle = component.reference === state.selectedRef ? '#F1FBFF' : '#B8D9EA';
    ctx.fillText(label, px + 8, py - 6);
  }

  ctx.fillStyle = '#597386';
  ctx.font = '10px "Cascadia Mono", Consolas, monospace';
  ctx.textAlign = 'left';
  ctx.fillText('板框坐标系 · mm', 14, H - 12);
  ctx.textAlign = 'right';
  ctx.fillText(`色标 ${fmt(ambient, 0)}—${fmt(maxTemp, 0)}℃`, W - 14, H - 12);
  ctx.textAlign = 'left';
  $('legendMin').textContent = `${fmt(ambient, 0)}℃`;
  $('legendMid1').textContent = `${fmt(ambient + (maxTemp - ambient) / 3, 0)}℃`;
  $('legendMid2').textContent = `${fmt(ambient + (maxTemp - ambient) * 2 / 3, 0)}℃`;
  $('legendMax').textContent = `${fmt(maxTemp, 0)}℃`;
  $('emptyBoard').style.display = componentCount(components) ? 'none' : 'grid';
  $('boardMeta').textContent = `${components.length} 位号 · 上表面 ${fmt(result.summary.t_max_c)}℃`;
}

function componentCount(components) {
  return components.filter(component => Number.isFinite(component.xMm) && Number.isFinite(component.zMm)).length;
}

function renderResult(result) {
  state.result = result;
  const current = (result.components || []).find(component => component.reference === state.selectedRef);
  if (!current) {
    state.selectedRef = hottestThermal(result, 1)[0]?.reference || null;
  }
  renderSummary(result);
  renderCoverage(result);
  renderComponents(result);
  renderBrief(result);
  renderInspector(result);
  renderDiagnostics(result);
  if (state.view === 'step') {
    const stepPath = pathValue('stepPath');
    if (stepPath && window.StepView) {
      window.StepView.load(stepPath, { ...stepContext(result), force: true });
      $('boardMeta').textContent = stepContext(result).fieldCsvPath ? '真实 B-rep · 温度场叠加' : '真实 B-rep · 本地';
    } else {
      $('boardMeta').textContent = '真实 B-rep · 本地';
    }
    $('emptyBoard').style.display = 'none';
  } else {
    drawBoard(result);
  }
  $('btnOpenOutput').disabled = false;
  setBusy(false, '求解完成');
  $('status').textContent = state.selectedRef ? `已选中 ${state.selectedRef}` : '求解完成';
}

async function pick(kind) {
  if (!invoke) return;
  const path = await invoke('pick_file', { kind });
  if (!path) return;
  const target = { export: 'exportPath', step: 'stepPath', thermal: 'thermalPath' }[kind];
  if (target) {
    $(target).value = path;
    updateReady();
    if (kind === 'step' && state.view === 'step' && window.StepView) {
      window.StepView.clear();
      window.StepView.load(path, stepContext(state.result));
    }
  }
}

async function pickOutput() {
  if (!invoke) return;
  const path = await invoke('pick_folder');
  if (!path) return;
  $('outputDir').value = path;
  state.outputDir = path;
  updateReady();
}

async function openOutput() {
  if (!invoke) return;
  const path = $('outputDir').value.trim();
  if (!path) return;
  try {
    await invoke('open_path', { path });
  } catch (error) {
    toast(String(error), 'err');
  }
}

async function run() {
  if (!invoke) {
    toast('当前页面不在 Tauri 客户端内，无法调用本地内核。', 'err');
    return;
  }
  if (state.busy) return;
  const exportPath = pathValue('exportPath');
  const outputDir = pathValue('outputDir');
  if (!exportPath || !outputDir) {
    toast('请先选择 EDA 导出 JSON 和输出目录。', 'err');
    return;
  }
  setBusy(true, '正在导入并求解');
  log(`开始：${exportPath}`);
  try {
    const req = {
      exportPath,
      stepPath: pathValue('stepPath') || null,
      thermalPath: pathValue('thermalPath') || null,
      outputDir,
      caseName: pathValue('caseInput') || null,
      ambientC: Number($('ambient').value),
      hTopWm2k: Number($('hTop').value),
      gridMm: Number($('grid').value),
      maxCells: Number($('maxCells').value),
      solver: $('solver').value,
    };
    const result = await invoke('run_simulation', { req });
    log(`完成：${result.import.components} 位号 · ${fmt(result.summary.power_total_w, 3)} W · ${fmt(result.summary.t_max_c)}℃`, 'ok');
    renderResult(result);
    toast(`求解完成，耗时 ${fmt(result.elapsedMs, 0)} ms`, 'ok');
  } catch (error) {
    setBusy(false, '求解失败');
    const message = typeof error === 'string' ? error : (error?.message || JSON.stringify(error));
    log(`失败：${message}`, 'err');
    toast(message, 'err');
  }
}

function settingsDemo() {
  return {
    settings: {
      schema: 'thermal-studio-agent-settings/v1',
      mcpEnabled: true,
      cliEnabled: true,
      requireConsent: true,
      consentAcceptedAt: null,
      allowedRoots: [],
      allowWrite: true,
      defaultSolver: 'fd3d',
      maxCells: 650000,
      ambientC: 25,
      hTopWm2k: 10,
      gridMm: 0.5,
      updatedAt: 0,
    },
    configPath: '（浏览器预览）%APPDATA%\\com.aze.thermalstudio.desktop\\agent-settings.json',
    agentPath: 'thermal-studio-agent.exe',
    agentExists: false,
    configExists: false,
    agentVersion: '0.3.0',
  };
}

function renderAgentSettings(view) {
  state.agentSettings = view;
  const settings = view.settings || {};
  $('agentMcp').checked = !!settings.mcpEnabled;
  $('agentCli').checked = !!settings.cliEnabled;
  $('agentWrite').checked = !!settings.allowWrite;
  $('agentConsent').checked = !!settings.consentAcceptedAt;
  $('agentSolver').value = settings.defaultSolver || 'fd3d';
  $('agentMaxCells').value = settings.maxCells ?? 650000;
  $('agentAmbient').value = settings.ambientC ?? 25;
  $('agentHTop').value = settings.hTopWm2k ?? 10;
  $('agentRoots').value = (settings.allowedRoots || []).join('\n');
  $('agentConfigPath').textContent = view.configPath || '—';
  $('agentBinaryPath').textContent = view.agentPath || '—';
  $('agentPathsState').textContent = view.agentExists ? '可执行文件已找到' : '未找到可执行文件';
  const consent = settings.consentAcceptedAt
    ? `已同意 · ${new Date(settings.consentAcceptedAt * 1000).toLocaleString('zh-CN')}`
    : '尚未同意';
  $('agentStatus').textContent = `${settings.mcpEnabled ? 'MCP 开' : 'MCP 关'} · ${settings.cliEnabled ? 'CLI 开' : 'CLI 关'} · ${consent}`;
  $('agentMcpCommand').textContent = JSON.stringify({
    mcpServers: {
      'thermal-studio': {
        command: view.agentPath || 'thermal-studio-agent.exe',
        args: ['mcp'],
      },
    },
  }, null, 2);
  $('agentCliCommand').textContent = `"${view.agentPath || 'thermal-studio-agent.exe'}" run --export <eda.json> --out <dir> --solver fd3d`;
}

async function openSettings() {
  if (!invoke) {
    renderAgentSettings(settingsDemo());
    $('settingsNote').textContent = '浏览器预览：设置未连接本地配置文件。';
    $('settingsOverlay').hidden = false;
    return;
  }
  try {
    $('agentStatus').textContent = '读取中';
    renderAgentSettings(await invoke('get_agent_settings'));
    $('settingsNote').textContent = '设置会写入本机配置文件，重启 Agent 后生效。';
    $('settingsOverlay').hidden = false;
  } catch (error) {
    toast(String(error), 'err');
  }
}

function closeSettings() {
  $('settingsOverlay').hidden = true;
}

function addRoot(root) {
  const value = String(root || '').trim();
  if (!value) return;
  const roots = $('agentRoots').value.split(/\r?\n/).map((item) => item.trim()).filter(Boolean);
  if (!roots.some((item) => item.toLowerCase() === value.toLowerCase())) roots.push(value);
  $('agentRoots').value = roots.join('\n');
}

function addOutputRoot() {
  if (!pathValue('outputDir')) {
    toast('请先选择输出目录，再添加到允许目录。', 'err');
    return;
  }
  addRoot(pathValue('outputDir'));
  toast('已加入输出目录，保存后生效。', 'ok');
}

function addExportRoot() {
  if (!pathValue('exportPath')) {
    toast('请先选择 EDA 导出 JSON，再添加其所在目录。', 'err');
    return;
  }
  const normalized = pathValue('exportPath').replaceAll('\\', '/');
  const cut = normalized.lastIndexOf('/');
  addRoot(cut > 0 ? normalized.slice(0, cut) : normalized);
  toast('已加入 EDA 文件目录，保存后生效。', 'ok');
}

function settingsPayload() {
  const current = state.agentSettings?.settings || {};
  return {
    schema: 'thermal-studio-agent-settings/v1',
    mcpEnabled: $('agentMcp').checked,
    cliEnabled: $('agentCli').checked,
    requireConsent: true,
    consentAcceptedAt: current.consentAcceptedAt ?? null,
    allowedRoots: $('agentRoots').value.split(/\r?\n/).map((item) => item.trim()).filter(Boolean),
    allowWrite: $('agentWrite').checked,
    defaultSolver: $('agentSolver').value,
    maxCells: Number($('agentMaxCells').value) || 650000,
    ambientC: Number($('agentAmbient').value),
    hTopWm2k: Number($('agentHTop').value),
    gridMm: Number(current.gridMm) || 0.5,
    updatedAt: current.updatedAt || 0,
  };
}

async function saveSettings() {
  if (!invoke) {
    toast('浏览器预览模式不能保存设置。', 'err');
    return;
  }
  const payload = settingsPayload();
  try {
    const view = await invoke('save_agent_settings', {
      settings: payload,
      consentAccepted: $('agentConsent').checked,
    });
    renderAgentSettings(view);
    closeSettings();
    toast('Agent 设置已保存。', 'ok');
  } catch (error) {
    toast(String(error), 'err');
  }
}

async function copyCommand(elementId) {
  const text = $(elementId).textContent;
  try {
    await navigator.clipboard.writeText(text);
    toast('已复制到剪贴板。', 'ok');
  } catch {
    const area = document.createElement('textarea');
    area.value = text;
    document.body.appendChild(area);
    area.select();
    const ok = document.execCommand('copy');
    area.remove();
    toast(ok ? '已复制到剪贴板。' : '复制失败，请手动选择文本。', ok ? 'ok' : 'err');
  }
}

function errorMessage(error) {
  return typeof error === 'string' ? error : (error?.message || JSON.stringify(error));
}

const LIB_ORIGIN_LABEL = {
  builtin: '内置',
  override: '覆盖',
  custom: '自定义',
};

function blankLibraryEntry() {
  return {
    mpn: '',
    aliases: [],
    category: '',
    package: '',
    manufacturer: '',
    thermal_model: 'none',
    theta_jb_k_w: null,
    theta_jc_k_w: null,
    theta_ja_k_w: null,
    t_junction_max_c: null,
    pd_max_w: null,
    pd_typ_w: null,
    evidence: null,
    source_md: '',
    source_pdf: null,
    notes: '',
  };
}

function libraryDemo() {
  const base = (mpn, extra) => ({ ...blankLibraryEntry(), mpn, aliases: [mpn], ...extra });
  const entries = [
    base('HUSB238', {
      package: 'DFN-10L', manufacturer: 'Hynetek', category: 'USBPD受电芯片',
      theta_ja_k_w: 75, theta_jc_k_w: 54, t_junction_max_c: 125,
      thermal_model: 'single_r', source_md: '03-Knowledge/ComponentLibrary/器件档案/...HUSB238...md',
      notes: '仅有单点热阻，按 single_r 使用。',
    }),
    base('TPS54360', {
      package: 'HSOIC-8', manufacturer: 'TI', category: 'DC-DC转换器',
      theta_ja_k_w: 42, theta_jc_k_w: 45.8, theta_jb_k_w: 23.4, t_junction_max_c: 150,
      thermal_model: '2r', notes: 'θJCtop 45.8；θJCbot 3.6，按封装条件选择。',
    }),
    base('MY-2R-DEMO', {
      package: 'DFN-8', manufacturer: 'Demo', theta_jb_k_w: 8, theta_jc_k_w: 12,
      t_junction_max_c: 150, thermal_model: '2r', notes: '浏览器预览用自定义条目。',
    }),
  ];
  return {
    configPath: '（浏览器预览）%APPDATA%\\com.aze.thermalstudio.desktop\\component-library-user.json',
    settingsPath: '（浏览器预览）%APPDATA%\\com.aze.thermalstudio.desktop\\component-library-settings.json',
    libraryDir: '（浏览器预览）%APPDATA%\\com.aze.thermalstudio.desktop',
    defaultDir: '（浏览器预览）%APPDATA%\\com.aze.thermalstudio.desktop',
    configSource: 'custom',
    builtinCount: 369,
    userCount: 1,
    totalCount: entries.length + 367,
    thermalCount: 33,
    entries: entries.map((entry) => ({
      origin: entry.mpn === 'MY-2R-DEMO' ? 'custom' : 'builtin',
      entry,
    })),
  };
}

function libraryFieldValue(id) {
  return $(id).value.trim();
}

function libraryNumber(id) {
  const text = libraryFieldValue(id);
  if (!text) return null;
  const value = Number(text);
  if (!Number.isFinite(value)) throw new Error(`${id} 不是有效数字`);
  return value;
}

function fillLibraryForm(entry) {
  const value = entry || blankLibraryEntry();
  $('libMpn').value = value.mpn || '';
  $('libAliases').value = (value.aliases || []).join(', ');
  $('libManufacturer').value = value.manufacturer || '';
  $('libPackage').value = value.package || '';
  $('libCategory').value = value.category || '';
  $('libSourcePdf').value = value.source_pdf || '';
  $('libSourceMd').value = value.source_md || '';
  $('libThetaJb').value = Number.isFinite(value.theta_jb_k_w) ? value.theta_jb_k_w : '';
  $('libThetaJc').value = Number.isFinite(value.theta_jc_k_w) ? value.theta_jc_k_w : '';
  $('libThetaJa').value = Number.isFinite(value.theta_ja_k_w) ? value.theta_ja_k_w : '';
  $('libTjMax').value = Number.isFinite(value.t_junction_max_c) ? value.t_junction_max_c : '';
  $('libPdMax').value = Number.isFinite(value.pd_max_w) ? value.pd_max_w : '';
  $('libPdTyp').value = Number.isFinite(value.pd_typ_w) ? value.pd_typ_w : '';
  $('libNotes').value = value.notes || '';
}

function readLibraryForm() {
  const mpn = libraryFieldValue('libMpn');
  if (!mpn) throw new Error('MPN 不能为空。');
  const aliases = libraryFieldValue('libAliases')
    .split(/[,，;；]/)
    .map((item) => item.trim())
    .filter(Boolean);
  if (!aliases.some((item) => item.toUpperCase() === mpn.toUpperCase())) aliases.unshift(mpn);
  const draft = {
    ...(state.libraryDraft || blankLibraryEntry()),
    mpn,
    aliases,
    manufacturer: libraryFieldValue('libManufacturer'),
    package: libraryFieldValue('libPackage'),
    category: libraryFieldValue('libCategory'),
    theta_jb_k_w: libraryNumber('libThetaJb'),
    theta_jc_k_w: libraryNumber('libThetaJc'),
    theta_ja_k_w: libraryNumber('libThetaJa'),
    t_junction_max_c: libraryNumber('libTjMax'),
    pd_max_w: libraryNumber('libPdMax'),
    pd_typ_w: libraryNumber('libPdTyp'),
    notes: $('libNotes').value.trim(),
    source_pdf: libraryFieldValue('libSourcePdf') || null,
    source_md: libraryFieldValue('libSourceMd'),
  };
  draft.thermal_model = draft.theta_jb_k_w != null && draft.theta_jc_k_w != null
    ? '2r'
    : (draft.theta_jc_k_w != null || draft.theta_ja_k_w != null ? 'single_r' : 'none');
  return draft;
}

function libraryThermalText(entry) {
  if (Number.isFinite(entry.theta_ja_k_w)) return `θJA ${fmt(entry.theta_ja_k_w, 2)}`;
  if (Number.isFinite(entry.theta_jc_k_w)) return `θJC ${fmt(entry.theta_jc_k_w, 2)}`;
  if (Number.isFinite(entry.theta_jb_k_w)) return `θJB ${fmt(entry.theta_jb_k_w, 2)}`;
  return '无热阻';
}

function renderLibraryList() {
  const view = state.library;
  const entries = view?.entries || [];
  const query = ($('librarySearch').value || '').trim().toLowerCase();
  const filter = $('libraryFilter').value || 'all';
  const filtered = entries.filter((item) => {
    const entry = item.entry || {};
    if (filter === 'thermal' && !(entry.theta_ja_k_w || entry.theta_jc_k_w || entry.theta_jb_k_w)) return false;
    if (['builtin', 'override', 'custom'].includes(filter) && item.origin !== filter) return false;
    if (!query) return true;
    return [entry.mpn, entry.package, entry.manufacturer, entry.category, ...(entry.aliases || [])]
      .some((value) => String(value || '').toLowerCase().includes(query));
  });
  $('libraryList').innerHTML = filtered.length
    ? filtered.map((item) => {
      const entry = item.entry || {};
      const active = entry.mpn === state.librarySelectedMpn ? ' on' : '';
      return `<div class="library-row${active}" data-lib-mpn="${escapeHtml(entry.mpn)}" role="button" tabindex="0">
        <div class="library-row-main">
          <b>${escapeHtml(entry.mpn)}</b>
          <small>${escapeHtml([entry.package, entry.manufacturer].filter(Boolean).join(' · ') || '—')}</small>
        </div>
        <div class="library-row-side">
          <i class="library-origin ${escapeHtml(item.origin)}">${LIB_ORIGIN_LABEL[item.origin] || item.origin}</i>
          <span class="library-row-temp">${escapeHtml(libraryThermalText(entry))}</span>
        </div>
      </div>`;
    }).join('')
    : '<div class="library-list-note">没有匹配条目。换个关键词，或新增一条。</div>';
  $('libraryListNote').textContent = `${filtered.length} / ${entries.length} 条 · 内置库只读，编辑写入用户覆盖库`;
}

function renderLibraryEvidence(analysis) {
  const panel = $('libraryEvidencePanel');
  const rows = analysis?.evidence || [];
  panel.hidden = !rows.length;
  $('libraryEvidenceCount').textContent = `${rows.length} 条`;
  $('libEvidence').innerHTML = rows.map((item) => `<div class="library-evidence-row">
    <b>${escapeHtml(item.field)}</b>
    <em>${escapeHtml(item.value)}${item.page ? ` · p${item.page}` : ''}</em>
    <span>${escapeHtml(item.line || '')}</span>
  </div>`).join('');
}

function renderLibraryAnalysis(analysis) {
  state.libraryAnalysis = analysis || null;
  const panel = $('libraryAnalysis');
  if (!analysis) {
    panel.hidden = true;
    $('libraryAnalysisMeta').textContent = '—';
    $('libWarnings').innerHTML = '';
    renderLibraryEvidence(null);
    return;
  }
  panel.hidden = false;
  $('libraryAnalysisMeta').textContent = `${analysis.sourceKind || 'file'} · ${analysis.textChars || 0} 字符`;
  const warnings = analysis.warnings || [];
  $('libWarnings').innerHTML = warnings.length
    ? warnings.map((item) => `<div class="library-warning">${escapeHtml(item)}</div>`).join('')
    : '<div class="library-warning">未发现自动警告，仍需人工核对原文。</div>';
  renderLibraryEvidence(analysis);
}

function updateLibraryEditorState() {
  const origin = state.libraryOrigin;
  $('libraryEditorOrigin').textContent = origin
    ? `${LIB_ORIGIN_LABEL[origin] || origin}${origin === 'override' ? ' · 保存会更新用户覆盖' : ''}`
    : '未选择';
  $('libraryEditorBadge').textContent = state.libraryDraft?.thermal_model || '—';
  $('libraryReset').disabled = origin !== 'override';
  $('libraryDelete').disabled = origin !== 'custom';
  $('librarySave').disabled = !state.libraryDraft;
  $('librarySaveNote').textContent = origin === 'builtin'
    ? '保存会在用户库中创建覆盖，不改动内置 JSON。'
    : origin === 'override'
      ? '当前是用户覆盖；恢复内置会删除这条覆盖。'
      : origin === 'custom'
        ? '当前是自定义条目；删除只影响用户库。'
        : '保存后会立即参与下一次导入。';
}

function showLibraryEditor(entry, origin, analysis = null) {
  state.libraryDraft = JSON.parse(JSON.stringify(entry || blankLibraryEntry()));
  state.libraryOrigin = origin || 'custom';
  $('libraryEmpty').hidden = true;
  $('libraryForm').hidden = false;
  fillLibraryForm(state.libraryDraft);
  $('libraryEditorTitle').textContent = state.libraryDraft.mpn || '新条目';
  renderLibraryAnalysis(analysis);
  updateLibraryEditorState();
  renderLibraryList();
}

function selectLibraryEntry(mpn) {
  const item = (state.library?.entries || []).find((row) => row.entry.mpn === mpn);
  if (!item) return;
  state.librarySelectedMpn = mpn;
  showLibraryEditor(item.entry, item.origin, null);
}

function openLibraryEmpty() {
  state.librarySelectedMpn = null;
  state.libraryDraft = null;
  state.libraryOrigin = '';
  $('libraryEmpty').hidden = false;
  $('libraryForm').hidden = true;
  $('libraryEditorOrigin').textContent = '未选择';
  $('libraryEditorTitle').textContent = '选择一个条目';
  $('libraryEditorBadge').textContent = '—';
  $('librarySave').disabled = true;
  $('libraryReset').disabled = true;
  $('libraryDelete').disabled = true;
  renderLibraryAnalysis(null);
  renderLibraryList();
}

function renderLibraryManager(view) {
  state.library = view;
  $('libraryBuiltin').textContent = view?.builtinCount ?? '—';
  $('libraryUser').textContent = view?.userCount ?? '—';
  $('libraryTotal').textContent = view?.totalCount ?? '—';
  $('libraryThermal').textContent = view?.thermalCount ?? '—';
  $('libraryPath').textContent = view?.configPath || '—';
  const source = view?.configSource || 'default';
  const sourceLabel = source === 'env' ? '环境变量固定' : source === 'custom' ? '自定义目录' : '默认目录';
  $('libraryDir').textContent = view?.libraryDir || '—';
  $('libraryDirSource').textContent = sourceLabel;
  $('libraryDirSource').className = source === 'custom' ? 'custom' : source === 'env' ? 'env' : '';
  $('libraryPickDir').disabled = !invoke || source === 'env';
  $('libraryOpenDir').disabled = !invoke || !view?.libraryDir;
  $('libraryResetDir').disabled = !invoke || source !== 'custom';
  $('libraryNote').textContent = view?.configPath?.includes('浏览器预览')
    ? '浏览器预览：这里展示示例条目，实际保存需在 Tauri 客户端内。'
    : source === 'env'
      ? '用户库路径由 THERMAL_STUDIO_LIBRARY 环境变量固定；切换目录前请先移除该变量。'
      : '内置库只读；覆盖与自定义条目写入上面的用户库。';
  renderLibraryList();
}

async function openLibraryManager() {
  $('libraryOverlay').hidden = false;
  $('librarySearch').focus();
  if (!invoke) {
    renderLibraryManager(libraryDemo());
    openLibraryEmpty();
    $('libraryNote').textContent = '浏览器预览：展示示例条目；PDF 分析与保存需在 Tauri 客户端内。';
    return;
  }
  try {
    renderLibraryManager(await invoke('get_library_manager'));
    state.librarySelectedMpn = null;
    openLibraryEmpty();
  } catch (error) {
    toast(errorMessage(error), 'err');
  }
}

function closeLibraryManager() {
  $('libraryOverlay').hidden = true;
}

async function pickLibraryDirectory() {
  if (!invoke) {
    toast('浏览器预览模式不能切换目录。', 'err');
    return;
  }
  try {
    const directory = await invoke('pick_folder');
    if (!directory) return;
    const view = await invoke('set_library_dir', { directory });
    renderLibraryManager(view);
    openLibraryEmpty();
    toast(`用户库目录已切换到 ${directory}。`, 'ok');
  } catch (error) {
    toast(errorMessage(error), 'err');
  }
}

async function resetLibraryDirectory() {
  if (!invoke) {
    toast('浏览器预览模式不能切换目录。', 'err');
    return;
  }
  try {
    const view = await invoke('set_library_dir', { directory: null });
    renderLibraryManager(view);
    openLibraryEmpty();
    toast(`已恢复默认用户库目录：${view.libraryDir}`, 'ok');
  } catch (error) {
    toast(errorMessage(error), 'err');
  }
}

async function openLibraryDirectory() {
  if (!invoke || !state.library?.libraryDir) return;
  try {
    await invoke('open_path', { path: state.library.libraryDir });
  } catch (error) {
    toast(errorMessage(error), 'err');
  }
}

async function saveLibraryEntry() {
  if (!invoke) {
    toast('浏览器预览模式不能写入用户库。', 'err');
    return;
  }
  try {
    const entry = readLibraryForm();
    const view = await invoke('save_library_entry', { entry });
    renderLibraryManager(view);
    selectLibraryEntry(entry.mpn);
    toast(`${entry.mpn} 已写入用户器件库。`, 'ok');
  } catch (error) {
    toast(errorMessage(error), 'err');
  }
}

async function resetLibraryEntry() {
  if (!invoke || !state.libraryDraft) return;
  try {
    const view = await invoke('reset_library_entry', { mpn: state.libraryDraft.mpn });
    renderLibraryManager(view);
    selectLibraryEntry(state.libraryDraft.mpn);
    toast(`${state.libraryDraft.mpn} 已恢复内置值。`, 'ok');
  } catch (error) {
    toast(errorMessage(error), 'err');
  }
}

async function deleteLibraryEntry() {
  if (!invoke || !state.libraryDraft) return;
  if (state.libraryOrigin !== 'custom') return;
  try {
    const view = await invoke('delete_library_entry', { mpn: state.libraryDraft.mpn });
    renderLibraryManager(view);
    openLibraryEmpty();
    toast('自定义条目已删除。', 'ok');
  } catch (error) {
    toast(errorMessage(error), 'err');
  }
}

async function importDatasheet() {
  if (!invoke) {
    toast('浏览器预览模式不能解析本地 PDF；请在 Tauri 客户端内导入。', 'err');
    return;
  }
  try {
    const path = await invoke('pick_file', { kind: 'datasheet' });
    if (!path) return;
    $('librarySaveNote').textContent = '正在解析规格书…';
    const analysis = await invoke('analyze_datasheet', { path });
    const matched = (state.library?.entries || []).find((row) => row.entry.mpn === analysis.candidate.mpn);
    const origin = matched?.origin || 'custom';
    state.librarySelectedMpn = analysis.candidate.mpn || null;
    showLibraryEditor(analysis.candidate, origin, analysis);
    $('libraryEditorTitle').textContent = analysis.candidate.mpn || '规格书候选';
    renderLibraryList();
    toast(`已提取 ${analysis.evidence.length} 条证据，保存前请人工核对。`, 'ok');
  } catch (error) {
    toast(errorMessage(error), 'err');
  }
}

function newLibraryEntry() {
  state.librarySelectedMpn = null;
  state.libraryDraft = blankLibraryEntry();
  showLibraryEditor(blankLibraryEntry(), 'custom', null);
  $('libraryEditorTitle').textContent = '新器件条目';
  renderLibraryList();
}

async function init() {
  for (const el of document.querySelectorAll('[data-pick]')) {
    el.addEventListener('click', () => pick(el.dataset.pick));
  }
  $('pickOutput').addEventListener('click', pickOutput);
  $('btnOpenOutput').addEventListener('click', openOutput);
  $('btnSettings').addEventListener('click', openSettings);
  $('settingsClose').addEventListener('click', closeSettings);
  $('settingsCancel').addEventListener('click', closeSettings);
  $('settingsSave').addEventListener('click', saveSettings);
  $('addOutputRoot').addEventListener('click', addOutputRoot);
  $('addExportRoot').addEventListener('click', addExportRoot);
  $('copyMcpCommand').addEventListener('click', () => copyCommand('agentMcpCommand'));
  $('copyCliCommand').addEventListener('click', () => copyCommand('agentCliCommand'));
  $('libraryChip').addEventListener('click', openLibraryManager);
  $('libraryClose').addEventListener('click', closeLibraryManager);
  $('libraryReload').addEventListener('click', openLibraryManager);
  $('libraryImport').addEventListener('click', importDatasheet);
  $('libraryEmptyImport').addEventListener('click', importDatasheet);
  $('libraryNew').addEventListener('click', newLibraryEntry);
  $('libraryPickDir').addEventListener('click', pickLibraryDirectory);
  $('libraryOpenDir').addEventListener('click', openLibraryDirectory);
  $('libraryResetDir').addEventListener('click', resetLibraryDirectory);
  $('librarySave').addEventListener('click', saveLibraryEntry);
  $('libraryReset').addEventListener('click', resetLibraryEntry);
  $('libraryDelete').addEventListener('click', deleteLibraryEntry);
  $('librarySearch').addEventListener('input', renderLibraryList);
  $('libraryFilter').addEventListener('change', renderLibraryList);
  $('libraryList').addEventListener('click', (event) => {
    const row = event.target.closest('[data-lib-mpn]');
    if (row) selectLibraryEntry(row.dataset.libMpn);
  });
  $('libraryList').addEventListener('keydown', (event) => {
    if (event.key !== 'Enter' && event.key !== ' ') return;
    const row = event.target.closest('[data-lib-mpn]');
    if (row) {
      event.preventDefault();
      selectLibraryEntry(row.dataset.libMpn);
    }
  });
  $('libraryOverlay').addEventListener('click', (event) => {
    if (event.target === $('libraryOverlay')) closeLibraryManager();
  });
  $('settingsOverlay').addEventListener('click', (event) => {
    if (event.target === $('settingsOverlay')) closeSettings();
  });
  $('btnRun').addEventListener('click', run);
  $('btnRunTop').addEventListener('click', run);
  for (const button of document.querySelectorAll('[data-view]')) {
    button.addEventListener('click', () => setView(button.dataset.view));
  }
  for (const button of document.querySelectorAll('[data-inspector]')) {
    button.addEventListener('click', () => setInspector(button.dataset.inspector));
  }
  $('qualityBadge').addEventListener('click', () => setInspector('diagnostics'));
  $('filter').addEventListener('input', (event) => {
    state.filter = event.target.value.trim();
    if (state.result) renderComponents(state.result);
  });
  $('componentRows').addEventListener('click', (event) => {
    const row = event.target.closest('tr[data-ref]');
    if (row) selectComponent(row.dataset.ref);
  });
  document.addEventListener('click', (event) => {
    const target = event.target.closest('[data-select-ref]');
    if (target) selectComponent(target.dataset.selectRef);
  });
  $('boardCanvas').addEventListener('click', (event) => {
    if (!state.result || state.view !== 'board' || !state.boardLayout) return;
    const canvas = $('boardCanvas');
    const rect = canvas.getBoundingClientRect();
    const x = (event.clientX - rect.left) * (canvas.width / Math.max(1, rect.width));
    const y = (event.clientY - rect.top) * (canvas.height / Math.max(1, rect.height));
    const layout = state.boardLayout;
    let hit = null;
    for (const component of state.result.components || []) {
      if (![component.xMm, component.zMm, component.wMm, component.dMm].every(Number.isFinite)) continue;
      const px = layout.ox + component.xMm * layout.scale;
      const py = layout.oy + component.zMm * layout.scale;
      const halfW = Math.max(0.8, component.wMm) * layout.scale / 2 + 2;
      const halfD = Math.max(0.8, component.dMm) * layout.scale / 2 + 2;
      if (Math.abs(x - px) <= halfW && Math.abs(y - py) <= halfD) {
        if (!hit || component.wMm * component.dMm < hit.wMm * hit.dMm) hit = component;
      }
    }
    selectComponent(hit?.reference || null);
  });
  document.addEventListener('keydown', (event) => {
    if ((event.ctrlKey || event.metaKey) && event.key === 'Enter') {
      event.preventDefault();
      run();
    } else if (event.key === 'Escape') {
      if (!$('libraryOverlay').hidden) closeLibraryManager();
      else if (!$('settingsOverlay').hidden) closeSettings();
      else selectComponent(null);
    }
  });
  for (const id of ['exportPath', 'stepPath', 'thermalPath', 'outputDir']) {
    $(id).addEventListener('input', updateReady);
  }
  setInspector('result');
  updateStepAvailability();
  setQuality('idle');
  if (!invoke) {
    log('浏览器预览模式：请在 Tauri 客户端中运行求解。', 'warn');
    $('runHint').textContent = '这是 Tauri 页面源码预览，直接打开 HTML 不能调用内核。';
    return;
  }
  try {
    const dir = await invoke('default_output_dir');
    if (dir) {
      $('outputDir').value = dir;
      state.outputDir = dir;
    }
  } catch (error) {
    log(`默认输出目录不可用：${error}`, 'warn');
  }
  updateReady();
}

window.addEventListener('DOMContentLoaded', init);
