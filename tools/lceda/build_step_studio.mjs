import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
const srcHtml = fs.readFileSync(`${root}/studio/thermal-studio.html`, 'utf8').replace(/\r\n/g, '\n');
const stepIr = JSON.parse(fs.readFileSync(`${root}/target/lceda-real-step-ir.json`, 'utf8'));
const result = JSON.parse(fs.readFileSync(`${root}/target/lceda-real-step-result3d.json`, 'utf8'));
const stepScene = JSON.parse(fs.readFileSync(`${root}/target/step-scene.json`, 'utf8'));
const importReport = JSON.parse(fs.readFileSync(`${root}/target/import-v2-report.json`, 'utf8')).import || {};
const edaExport = JSON.parse(fs.readFileSync(`${root}/target/lceda-real-export.json`, 'utf8')).value;
const edaOutline = edaExport.board.outline_mm || [];
const edaMinX = Math.min(...edaOutline.map(p => p[0]));
const edaMinZ = Math.min(...edaOutline.map(p => p[1]));
const placements = {};
for (const c of edaExport.components || []) {
  placements[c.ref] = {
    x: +(c.x_mm - edaMinX).toFixed(4),
    z: +(c.z_mm - edaMinZ).toFixed(4),
    w: +(c.w_mm || 0).toFixed(4),
    d: +(c.d_mm || 0).toFixed(4),
    h: +(c.h_mm || 1).toFixed(4),
    rot: +(c.rotation_deg || 0).toFixed(2),
    layer: c.layer_id || 1
  };
}

const f3 = result.field3d;
if (!f3 || f3.schema !== 'thermal-ir/field3d/v1') throw new Error('missing field3d');
const { nx, ny, nz, y_mm, dy_mm, dx_mm, dz_mm, x_mm, z_mm, temperatures_c } = f3;
const stride = nx * ny;
const thickness = result.summary.board_thickness_mm;

let kTop = -1;
for (let k = 0; k < nz; k++) {
  if (y_mm + (k + 0.5) * dy_mm <= thickness + 1e-9) kTop = k;
}
if (kTop < 0) throw new Error('no board-top layer');

const top = new Array(stride);
const values = [];
let min = Infinity, max = -Infinity;
for (let j = 0; j < ny; j++) {
  for (let i = 0; i < nx; i++) {
    let v = null;
    for (let k = kTop; k >= 0 && v === null; k--) {
      v = temperatures_c[k * stride + j * nx + i];
    }
    if (v !== null) {
      top[j * nx + i] = v;
      values.push(v);
      if (v < min) min = v;
      if (v > max) max = v;
    }
  }
}
for (let i = 0; i < stride; i++) if (top[i] === undefined) top[i] = min;

const sorted = values.sort((a, b) => a - b);
const q = (p) => sorted[Math.min(sorted.length - 1, Math.max(0, Math.round((sorted.length - 1) * p)))];
const p02 = q(0.02), p50 = q(0.50), p90 = q(0.90);
const mean = top.reduce((s, v) => s + v, 0) / top.length;

const field2d = {
  schema: 'thermal-ir/field/v1',
  nx, ny, x_mm, z_mm, dx_mm, dz_mm,
  temperatures_c: top.map(v => Math.round(v * 1000) / 1000)
};

const summary = {
  ...result.summary,
  t_max_c: +max.toFixed(6),
  t_min_c: +min.toFixed(6),
  t_mean_c: +mean.toFixed(6),
  t_p02_c: +p02.toFixed(6),
  t_p50_c: +p50.toFixed(6),
  t_p90_c: +p90.toFixed(6)
};

const compact = {
  schema: result.schema,
  method: result.method,
  kernel_version: result.kernel_version,
  model_revision: result.model_revision,
  mesh_revision: result.mesh_revision,
  result_revision: result.result_revision,
  summary,
  components: result.components,
  energy: result.energy,
  convergence: result.convergence,
  quality: result.quality,
  quality_reasons: result.quality_reasons,
  assumptions: result.assumptions,
  field: field2d
};

const polyFns = String.raw`let OUTLINE=[];
function pointInPoly(x,z){
  if (OUTLINE.length<3) return true;
  let inside=false;
  for(let i=0,j=OUTLINE.length-1;i<OUTLINE.length;j=i++){
    const xi=OUTLINE[i][0], zi=OUTLINE[i][1], xj=OUTLINE[j][0], zj=OUTLINE[j][1];
    if(((zi>z)!==(zj>z)) && (x < (xj-xi)*(z-zi)/(zj-zi)+xi)) inside=!inside;
  }
  return inside;
}
function pointInTri(p,a,b,c){
  const s=(q,r,t)=>(q[0]-t[0])*(r[1]-t[1])-(r[0]-t[0])*(q[1]-t[1]);
  const d1=s(p,a,b), d2=s(p,b,c), d3=s(p,c,a);
  const neg=(d1<0)||(d2<0)||(d3<0), pos=(d1>0)||(d2>0)||(d3>0);
  return !(neg&&pos);
}
function polyTriangles(poly){
  if(poly.length<3) return [];
  const p=poly.map(q=>[q[0],q[1]]);
  let area=0; for(let i=0;i<p.length;i++){ const a=p[i], b=p[(i+1)%p.length]; area+=a[0]*b[1]-b[0]*a[1]; }
  if(area<0) p.reverse();
  const ids=p.map((_,i)=>i), out=[];
  let guard=0;
  while(ids.length>3 && guard++<p.length*6){
    let ear=false;
    for(let a=0;a<ids.length;a++){
      const i0=ids[(a+ids.length-1)%ids.length], i1=ids[a], i2=ids[(a+1)%ids.length];
      const A=p[i0],B=p[i1],C=p[i2];
      const cross=(B[0]-A[0])*(C[1]-A[1])-(B[1]-A[1])*(C[0]-A[0]);
      if(cross<=1e-9) continue;
      let has=false;
      for(let k=0;k<p.length;k++){
        if(k===i0||k===i1||k===i2) continue;
        if(pointInTri(p[k],A,B,C)){ has=true; break; }
      }
      if(!has){ out.push([A,B,C]); ids.splice(a,1); ear=true; break; }
    }
    if(!ear) break;
  }
  if(ids.length===3) out.push([p[ids[0]],p[ids[1]],p[ids[2]]]);
  return out;
}
function buildBoardBody(){
  const poly=OUTLINE.length>=3?OUTLINE:[[0,0],[BOARD.w,0],[BOARD.w,BOARD.d],[0,BOARD.d]];
  const V=[],N=[],C=[]; const col=hex2rgb('#0C2B24');
  const add=(p,n)=>{ V.push(p[0],p[1],p[2]); N.push(n[0],n[1],n[2]); C.push(col[0],col[1],col[2]); };
  for(let i=0;i<poly.length;i++){
    const a=poly[i], b=poly[(i+1)%poly.length];
    const dx=b[0]-a[0], dz=b[1]-a[1], len=Math.hypot(dx,dz)||1;
    const n=[dz/len,0,-dx/len];
    const p0=[a[0],0,a[1]], q0=[b[0],0,b[1]], q1=[b[0],TH,b[1]], p1=[a[0],TH,a[1]];
    add(p0,n); add(q1,n); add(q0,n); add(p0,n); add(p1,n); add(q1,n);
  }
  for(const t of polyTriangles(poly)) for(const p of t) add([p[0],0,p[1]],[0,-1,0]);
  boardBody=meshFrom({v:new Float32Array(V),n:new Float32Array(N),c:new Float32Array(C)});
}
`;
const boardBodyNeedle = "// 板体（深绿 FR4）\nconst boardBody = meshFrom(makeBox(50, TH/2, 40, BOARD.w, TH, BOARD.d, hex2rgb('#0C2B24'), true));";
const boardBodyReplace = polyFns + "let boardBody=null;";

const meshFns = String.raw`
function decodeB64(s){
  const bin=atob(s); const bytes=new Uint8Array(bin.length);
  for(let i=0;i<bin.length;i++) bytes[i]=bin.charCodeAt(i);
  return bytes.buffer;
}
function computeNormals(pos,idx){
  const n=new Float32Array(pos.length);
  for(let t=0;t<idx.length;t+=3){
    const ia=idx[t]*3, ib=idx[t+1]*3, ic=idx[t+2]*3;
    const ux=pos[ib]-pos[ia], uy=pos[ib+1]-pos[ia+1], uz=pos[ib+2]-pos[ia+2];
    const vx=pos[ic]-pos[ia], vy=pos[ic+1]-pos[ia+1], vz=pos[ic+2]-pos[ia+2];
    const nx=uy*vz-uz*vy, ny=uz*vx-ux*vz, nz=ux*vy-uy*vx;
    n[ia]+=nx; n[ia+1]+=ny; n[ia+2]+=nz;
    n[ib]+=nx; n[ib+1]+=ny; n[ib+2]+=nz;
    n[ic]+=nx; n[ic+1]+=ny; n[ic+2]+=nz;
  }
  for(let i=0;i<n.length;i+=3){
    const l=Math.hypot(n[i],n[i+1],n[i+2]);
    if(l>1e-12){ n[i]/=l; n[i+1]/=l; n[i+2]/=l; }
    else { n[i]=0; n[i+1]=1; n[i+2]=0; }
  }
  return n;
}
function meshFromIndexed(pos,nrm,col,idx){
  const m={vao:gl.createVertexArray()};
  gl.bindVertexArray(m.vao);
  const buf=(arr,loc,size)=>{ const b=gl.createBuffer(); gl.bindBuffer(gl.ARRAY_BUFFER,b);
    gl.bufferData(gl.ARRAY_BUFFER,arr,gl.STATIC_DRAW); gl.enableVertexAttribArray(loc);
    gl.vertexAttribPointer(loc,size,gl.FLOAT,false,0,0); return b; };
  m.pb=buf(pos,0,3); m.nb=buf(nrm,1,3); m.cb=buf(col,2,3);
  const ib=gl.createBuffer(); gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER,ib);
  gl.bufferData(gl.ELEMENT_ARRAY_BUFFER,idx,gl.STATIC_DRAW);
  gl.bindVertexArray(null);
  m.count=idx.length; m.indexed=true; return m;
}
function stepMesh(sm, shift){
  const key = shift ? (shift[0].toFixed(3)+','+shift[2].toFixed(3)) : '';
  if(sm._gl && sm._glKey===key) return sm._gl;
  const pos=new Float32Array(decodeB64(sm.pos));
  const idx=new Uint32Array(decodeB64(sm.idx));
  if(shift){ for(let i=0;i<pos.length;i+=3){ pos[i]+=shift[0]; pos[i+2]+=shift[2]; } }
  const nrm=computeNormals(pos,idx);
  const col=new Float32Array(pos.length);
  const c=(sm.color||[190,195,200]).map(v=>v/255);
  for(let i=0;i<pos.length;i+=3){ col[i]=c[0]; col[i+1]=c[1]; col[i+2]=c[2]; }
  sm._gl=meshFromIndexed(pos,nrm,col,idx);
  sm._glKey=key;
  return sm._gl;
}
`;

const m3 = {
  nz, k_top: kTop, y_top_mm: +(y_mm + (kTop + 0.5) * dy_mm).toFixed(6),
  y0_mm: y_mm, dy_mm,
  t_max_3d_c: result.summary.t_max_3d_c,
  t_min_3d_c: result.summary.t_min_3d_c,
  active_cells: result.summary.active_cells
};

const ptc = (result.components || []).find(c => c.reference === 'PTC1');
const ptcPower = ptc ? ptc.power_w : 0;
const ptcNoThermal = ptc && ptc.model === 'none';
const unverified = importReport.power_unverified_components || 0;
const maxTj = result.summary.max_tj_c;
const maxTjOk = maxTj <= 125;
const advice = {
  schema: 'thermal-ir/advice/v1',
  summary: {
    quality: maxTjOk ? (unverified ? 'warn' : 'ok') : 'fail',
    max_tj_c: maxTj,
    min_margin_c: result.summary.min_margin_c,
    fail_count: maxTjOk ? 0 : 1,
    warn_count: (unverified ? 1 : 0) + (importReport.library_missing_components ? 1 : 0)
  },
  findings: [
    maxTjOk ? {
      severity: 'info',
      title: '结温裕量',
      detail: `带热阻模型的器件 Tj,max ${maxTj.toFixed(2)} ℃，低于 125 ℃ 设计上限；板面最高 ${(result.summary.t_max_c || 0).toFixed(2)} ℃ 出现在 PTC1，但该型号无热阻，其读数只是板温，不参与 Tj,max 汇总。`
    } : {
      severity: 'fail',
      title: '结温超限',
      detail: `Tj,max ${maxTj.toFixed(2)} ℃，高于 125 ℃ 上限；先核对热源工况与器件库热阻，再判定设计。`,
      action: '补齐规格书热阻/工况功耗后重跑 eda-import。'
    },
    {
      severity: 'info',
      title: '内置元器件库',
      detail: `库内 ${importReport.library_entries || 0} 个型号、${importReport.library_with_thermal || 0} 个带热阻；本板 ${importReport.library_matched_components || 0} 个位号命中器件库，其中 ${importReport.library_thermal_components || 0} 个使用规格书热阻，${importReport.library_missing_components || 0} 个位号库内无档案。热参数来源列已写到器件级（datasheet:型号@页码 / missing:datasheet）。`
    },
    {
      severity: ptcNoThermal ? 'warn' : 'info',
      title: '热源工况',
      detail: `PTC1 功耗按规格书 R1max=0.031 Ω、5 A 保持电流推导为 I²R≈${ptcPower.toFixed(3)} W；2.5 W 是早期把 PPTC 保险丝当加热器的占位值，已删除。${ptcNoThermal ? '该型号档案未给热阻，Tj 只能显示板温，不能判结温。' : ''} 杯体加热膜在板外，不在本板热源内。`
    },
    {
      severity: 'warn',
      title: 'STEP 三角化网格',
      detail: `匹配 ${Object.keys(stepScene.parts || {}).length}/139 个位号使用真实 B-rep 三角网格，${139 - Object.keys(stepScene.parts || {}).length} 个位号缺 3D 实体仍用 EDA 封装；板体使用 STEP Board 网格。`,
      action: '缺 3D 实体的位号可在 EDA 里补全模型后重新导出 STEP。'
    },
    {
      severity: 'info',
      title: '3D 顶面切片',
      detail: `field3d ${nx}×${ny}×${nz}，取 y=${(y_mm + (kTop + 0.5) * dy_mm).toFixed(3)} mm 板顶层；色标是板面温度，器件 Tj 由 datasheet 2R/单热阻模型计算。`
    }
  ]
};

function replaceLine(html, prefix, next) {
  const lines = html.split('\n');
  let hit = 0;
  for (let i = 0; i < lines.length; i++) if (lines[i].startsWith(prefix)) { lines[i] = next; hit++; }
  if (!hit) throw new Error(`line not found: ${prefix}`);
  return lines.join('\n');
}

let html = srcHtml;
html = html.replace(/<script id="thermal-wasm"[\s\S]*?<\/script>\n?/, '');
html = replaceLine(html, 'window.THERMAL_IR=', 'window.THERMAL_IR=' + JSON.stringify(stepIr) + ';');
html = replaceLine(html, 'window.THERMAL_ADVICE=', 'window.THERMAL_ADVICE=' + JSON.stringify(advice) + ';');
html = replaceLine(html, 'window.THERMAL_RESULT=', 'window.THERMAL_RESULT=' + JSON.stringify(compact) + ';\nwindow.THERMAL_3D_META=' + JSON.stringify(m3) + ';\nwindow.STEP_SCENE=' + JSON.stringify(stepScene) + ';\nwindow.EDA_PLACEMENTS=' + JSON.stringify(placements) + ';');

const edits = [
  ['<title>Thermal Studio · PCBA 热设计工作台（设计原型）</title>', '<title>Thermal Studio · 车载恒温杯主控板 STEP 3D</title>'],
  ['<div class="brand"><b>Thermal Studio</b><span>PCBA 热设计工作台</span></div>', '<div class="brand"><b>Thermal Studio</b><span>STEP 3D · 嘉立创 EDA</span></div>'],
  ['<span id="footerMode">Result 只读 · 示例数据</span>', '<span id="footerMode">STEP 3D · 只读结果</span>'],
  ['const BASE_IR = window.THERMAL_IR;', 'const BASE_IR = window.THERMAL_IR;\nconst STEP_ONLY = true;\nconst M3 = window.THERMAL_3D_META;'],
  ['const editable = !!wasmApi;', 'const editable = !!wasmApi && !STEP_ONLY;'],
  ["document.getElementById('runlabel').textContent = editable ? '重新求解' : 'Result 只读';", "document.getElementById('runlabel').textContent = editable ? '重新求解' : (STEP_ONLY ? 'STEP · 只读' : 'Result 只读');"],
  ["if (kind==='wasm'){ chip.textContent='WASM · 在线'; foot.textContent='WASM 内核 · Result 驱动'; }", "if (kind==='step'){ chip.textContent='STEP · 只读'; foot.textContent='3D 顶面切片 · Result 只读'; }\n  else if (kind==='wasm'){ chip.textContent='WASM · 在线'; foot.textContent='WASM 内核 · Result 驱动'; }"],
  ['async function loadWasm(){', 'async function loadWasm(){\n  if (STEP_ONLY){ setMode(\'step\'); syncControls(); return; }'],
  ['document.getElementById(\'boardComps\').textContent = `${R.components.length} 个（全部建模）`;', 'document.getElementById(\'boardComps\').textContent = `${R.components.length} 个（STEP/EDA 体素）`;'],
  ['document.getElementById(\'diagGrid\').textContent = `${S.nx} × ${S.ny} · ${S.grid_mm.toFixed(3)} mm`;', 'document.getElementById(\'diagGrid\').textContent = `${S.nx} × ${S.ny} × ${M3 ? M3.nz : 1} · ${S.grid_mm.toFixed(3)} mm`;'],
  ["document.getElementById('vSrc').textContent=j?(j.p>0?'Tj 由内置器件库热阻计算：2R（θJB+θJC）或单热阻（θJA/θJC）':'器件功耗为 0，Tj 等于板温，不代表真实发热'):'规格书未给热阻，Tj 不估算';", "document.getElementById('vSrc').textContent=j?(j.p>0?'Tj 由内置器件库热阻计算：2R（θJB+θJC）或单热阻（θJA/θJC）':'器件功耗为 0，Tj 等于板温，不代表真实发热'):'规格书未给热阻，Tj 不估算';"],
  ['const cam = { yaw:-0.58, pitch:0.445, dist:168, target:[50,3.2,40], fov:31, aim:null, t0:0, from:null };', 'const cam = { yaw:-0.58, pitch:0.50, dist:168, target:[0,0,0], fov:31, aim:null, t0:0, from:null };\nfunction fitView(){ cam.t0=performance.now(); cam.aim={target:[BOARD.w/2, TH+3, BOARD.d/2], dist:Math.max(BOARD.w, BOARD.d)*1.65}; }'],
  ["document.getElementById('tFit').onclick=()=>{ cam.t0=performance.now(); cam.aim={target:[50,3.2,40], dist:168}; };", "document.getElementById('tFit').onclick=fitView;"],
  ["if (e.key==='f'||e.key==='F'){ cam.t0=performance.now(); cam.aim={target:[50,3.2,40],dist:168}; }", "if (e.key==='f'||e.key==='F'){ fitView(); }"],
  ['<span>${state.nx} × ${state.nz} · ${state.result.summary.grid_mm.toFixed(3)} mm</span>', '<span>${state.nx} × ${state.nz}${M3 ? \' × \' + M3.nz : \'\'} · ${state.result.summary.grid_mm.toFixed(3)} mm</span>'],
  ['document.getElementById(\'sMesh\').textContent=`${state.nx} × ${state.nz}`;', 'document.getElementById(\'sMesh\').textContent=`${state.nx} × ${state.nz}${M3 ? \' × \' + M3.nz : \'\'}`;'],
  ["<div class=\"m wide\"><i>参数来源</i><b>datasheet · 已确认</b></div>", "<div class=\"m wide\"><i>参数来源</i><b>${c.source || '—'}</b></div>"],
  ['p:c.power_w, tjb:c.theta_jb_k_w, tjc:c.theta_jc_k_w, tlim:c.t_limit_c,', 'p:c.power_w, tjb:c.theta_jb_k_w, tjc:c.theta_jc_k_w, rth:c.rth_k_w, model:c.model, tlim:c.t_limit_c, source:c.source,'],
  ["const modelLabel = R.components.length ? (R.components[0].model === '2r' ? '2R 并联 · 取高者' : R.components[0].model === 'psi' ? 'Ψ 网络' : 'single-R') : '—';", "const modelCount = R.components.reduce((a,c)=>{ a[c.model||'none']=(a[c.model||'none']||0)+1; return a; },{});\n  const modelLabel = R.components.length ? `库 2R ${modelCount['2r']||0} / 单 ${modelCount['single_r']||0} / 无 ${modelCount['none']||0}` : '—';"],
  ["document.getElementById('coSub').textContent=`${sel.p.toFixed(2)} W · θJB ${sel.tjb==null?'—':sel.tjb} K/W`;", "document.getElementById('coSub').textContent=`${sel.p.toFixed(2)} W · ${sel.model==='single_r' ? 'rth '+(sel.rth==null?'—':sel.rth) : 'θJB '+(sel.tjb==null?'—':sel.tjb)} K/W`;"],
  ['<div class="m"><i>θJB / θJC</i><b>${c.tjb==null?\'—\':c.tjb} / ${c.tjc==null?\'—\':c.tjc} K/W</b></div>', '<div class="m"><i>${c.model===\'single_r\'?\'单热阻 θJA/θJC\':\'θJB / θJC\'}</i><b>${c.model===\'single_r\'?(c.rth==null?\'—\':c.rth):((c.tjb==null?\'—\':c.tjb)+\' / \'+(c.tjc==null?\'—\':c.tjc))} K/W</b></div>'],
  [boardBodyNeedle, boardBodyReplace],
  ["function buildScene(){\n  buildTop();", "function buildScene(){\n  buildBoardBody();\n  buildTop();"],
  ["  for (let j=0;j<nz-1;j++) for (let i=0;i<nx-1;i++){\n    const a=j*nx+i,b=a+1,d=a+nx,e=d+1;\n    idx.push(a,d,b,b,d,e);\n  }", "  for (let j=0;j<nz-1;j++) for (let i=0;i<nx-1;i++){\n    const cx=(i+0.5)/(nx-1)*BOARD.w, cz=(j+0.5)/(nz-1)*BOARD.d;\n    if (!pointInPoly(cx,cz)) continue;\n    const a=j*nx+i,b=a+1,d=a+nx,e=d+1;\n    idx.push(a,d,b,b,d,e);\n  }"],
  ["  boardLines = linesMesh([[[0,TH+0.01,0],[BOARD.w,TH+0.01,0]],[[BOARD.w,TH+0.01,0],[BOARD.w,TH+0.01,BOARD.d]],\n                          [[BOARD.w,TH+0.01,BOARD.d],[0,TH+0.01,BOARD.d]],[[0,TH+0.01,BOARD.d],[0,TH+0.01,0]]]);", "  const poly=OUTLINE.length>=3?OUTLINE:[[0,0],[BOARD.w,0],[BOARD.w,BOARD.d],[0,BOARD.d]];\n  boardLines = linesMesh(poly.map((p,i)=>{ const q=poly[(i+1)%poly.length];\n    return [[p[0],TH+0.01,p[1]],[q[0],TH+0.01,q[1]]]; }));"],
  ["  const cross=(x1,z1,v1,x2,z2,v2,L)=>{\n    const t=(L-v1)/(v2-v1);\n    return [x1+(x2-x1)*t, z1+(z2-z1)*t];\n  };", "  const cross=(x1,z1,v1,x2,z2,v2,L)=>{\n    const t=(L-v1)/(v2-v1);\n    return [x1+(x2-x1)*t, z1+(z2-z1)*t];\n  };\n  const pushSeg=(a,b)=>{ const mx=(a[0]+b[0])/2, mz=(a[1]+b[1])/2; if(pointInPoly(mx,mz)) segs.push([a,b]); };"],
  ['if (pts.length===2) segs.push([pts[0],pts[1]]);', 'if (pts.length===2) pushSeg(pts[0],pts[1]);'],
  ['if (ctr>L){ segs.push([pts[0],pts[1]]); segs.push([pts[2],pts[3]]); }', 'if (ctr>L){ pushSeg(pts[0],pts[1]); pushSeg(pts[2],pts[3]); }'],
  ['else { segs.push([pts[0],pts[3]]); segs.push([pts[1],pts[2]]); }', 'else { pushSeg(pts[0],pts[3]); pushSeg(pts[1],pts[2]); }'],
  ['  applyResult(window.THERMAL_RESULT);', '  applyResult(window.THERMAL_RESULT);\n  OUTLINE = (BASE_IR.board && BASE_IR.board.outline_mm) ? BASE_IR.board.outline_mm : [];'],
  ['w:c.w_mm, d:c.d_mm, margin:c.margin_c, model:c.model, rth:c.rth_k_w, source:c.source', 'w:c.w_mm, d:c.d_mm, margin:c.margin_c, model:c.model, rth:c.rth_k_w, source:c.source'],
  ['<span class="chip" id="modechip">本地 · 离线</span>', '<span class="chip" id="modechip">本地 · 离线</span>\n    <span class="chip" style="border-color:#1E4D3A;background:#0B1B14;color:#57D9A3">器件库 · 规格书</span>'],
  ['const ATTR = { pos:0, nrm:1, col:2 };', meshFns + '\nconst ATTR = { pos:0, nrm:1, col:2 };'],
  ['function meshFrom(g){', 'function makeBoxY(cx,cy,cz,sx,sy,sz,color,rot){\n  const g=makeBox(0,0,0,sx,sy,sz,color);\n  const a=(rot||0)*Math.PI/180, ca=Math.cos(a), sa=Math.sin(a);\n  for(let i=0;i<g.v.length;i+=3){const x=g.v[i],z=g.v[i+2];g.v[i]=cx+x*ca-z*sa;g.v[i+1]=cy+g.v[i+1];g.v[i+2]=cz+x*sa+z*ca;}\n  for(let i=0;i<g.n.length;i+=3){const x=g.n[i],z=g.n[i+2];g.n[i]=x*ca-z*sa;g.n[i+2]=x*sa+z*ca;}\n  return g;\n}\nfunction meshFrom(g){'],
  ['function buildBoardBody(){\n  const poly=', "function buildBoardBody(){\n  if(typeof STEP_SCENE!=='undefined' && STEP_SCENE && STEP_SCENE.board){ boardBody=stepMesh(STEP_SCENE.board); return; }\n  const poly="],
  ['const STEP_ONLY = true;', 'const STEP_ONLY = true;\nconst STEP_SCENE = window.STEP_SCENE;\nconst EDA_PLACEMENTS = window.EDA_PLACEMENTS || {};'],
  ["  compLines = compMeshes.map((m,idx)=>{\n    const c=COMPS[idx];\n    return linesMesh(boxEdges(c.x, TH+0.05+c.h/2, c.z, c.w, c.h, c.d));\n  });", "  compLines = compMeshes.map(cm=>{\n    const b=cm.bbox;\n    return linesMesh(boxEdges((b[0]+b[3])/2,(b[1]+b[4])/2,(b[2]+b[5])/2,b[3]-b[0],b[4]-b[1],b[5]-b[2]));\n  });"],
  ['if (state.showParts) for (const cm of compMeshes) drawPickMesh(cm.mesh, cm.id);', 'if (state.showParts) for (const cm of compMeshes) drawPickMesh(cm.pick || cm.mesh, cm.id);'],
  ["  if (state.showParts){\n    for (let i=0;i<compLines.length;i++){\n      const L=compLines[i];\n      gl.bindVertexArray(L.vao); gl.drawArrays(gl.TRIANGLES,0,L.count);\n    }\n  }", "  // 包围框只给选中项，避免遮挡真实 STEP 几何"],
  ["function drawMesh(m, mode, overrideColor){\n  gl.bindVertexArray(m.vao);\n  if (mode===1) gl.uniform1f(U.surf.uMode, 1.0);\n  else if (overrideColor) gl.uniform1f(U.surf.uMode, 2.0);\n  else gl.uniform1f(U.surf.uMode, 0.0);\n  gl.drawArrays(gl.TRIANGLES,0,m.count);\n}", "function drawMesh(m, mode, overrideColor){\n  gl.bindVertexArray(m.vao);\n  if (mode===1) gl.uniform1f(U.surf.uMode, 1.0);\n  else if (overrideColor) gl.uniform1f(U.surf.uMode, 2.0);\n  else gl.uniform1f(U.surf.uMode, 0.0);\n  if (m.indexed) gl.drawElements(gl.TRIANGLES,m.count,gl.UNSIGNED_INT,0);\n  else gl.drawArrays(gl.TRIANGLES,0,m.count);\n}"],
  ["function drawPickMesh(m, id){\n  gl.uniform3f(U.pick.uId, (id%256)/255, Math.floor(id/256)/255, 0);\n  gl.bindVertexArray(m.vao); gl.drawArrays(gl.TRIANGLES,0,m.count);\n}", "function drawPickMesh(m, id){\n  gl.uniform3f(U.pick.uId, (id%256)/255, Math.floor(id/256)/255, 0);\n  gl.bindVertexArray(m.vao);\n  if (m.indexed) gl.drawElements(gl.TRIANGLES,m.count,gl.UNSIGNED_INT,0);\n  else gl.drawArrays(gl.TRIANGLES,0,m.count);\n}"],
  ['    cam.pitch = clamp(cam.pitch + dy*0.0055, 0.08, 1.42);', '    cam.pitch = clamp(cam.pitch + dy*0.0055, -1.50, 1.50);'],
  ["  gl.useProgram(P.ground); gl.uniformMatrix4fv(U.ground.uVP,false,vpM); gl.uniform3fv(U.ground.uEye,eye);\n  drawMesh(groundMesh,0);\n  gl.useProgram(P.shadow); gl.uniformMatrix4fv(U.shadow.uVP,false,vpM);\n  drawMesh(shadowMesh,0);\n  gl.depthMask(true); gl.disable(gl.BLEND);", "  if (eye[1] >= -0.2){\n    gl.useProgram(P.ground); gl.uniformMatrix4fv(U.ground.uVP,false,vpM); gl.uniform3fv(U.ground.uEye,eye);\n    drawMesh(groundMesh,0);\n    gl.useProgram(P.shadow); gl.uniformMatrix4fv(U.shadow.uVP,false,vpM);\n    drawMesh(shadowMesh,0);\n  }\n  gl.depthMask(true); gl.disable(gl.BLEND);"],
  ['  <button class="btn" id="btnCompare" disabled title="结果对比（P1 交付）">对比上版</button>', '  <button class="btn" id="btnCompare" disabled title="结果对比（P1 交付）">对比上版</button>'],
  ['      <button class="t on" id="tParts" title="显示/隐藏器件">器件</button>', '      <button class="t on" id="tParts" title="显示/隐藏器件">器件</button>\n      <button class="t" id="btnModel" title="切换到纯 STEP 模型视图">模型</button>'],
  ['  aside.right{width:372px;border-right:0;border-left:1px solid var(--line)}', '  aside.right{width:372px;border-right:0;border-left:1px solid var(--line)}\n  body.model-only aside.side{display:none}\n  body.model-only #compLabels,body.model-only #callout,body.model-only #selcard{display:none!important}\n  body.model-only #btnModel{background:#123246;border-color:#1F6383;color:#D8F2FF}\n  body.model-only .case,body.model-only #btnCompare{display:none}\n  body.model-only .brand{white-space:nowrap}\n  #modelBadge{display:none;position:absolute;left:16px;bottom:16px;padding:7px 10px;border:1px solid #1B2836;border-radius:5px;background:rgba(13,20,28,.84);color:#7F93A7;font:11px/1.5 var(--mono,monospace);pointer-events:none}\n  body.model-only #modelBadge{display:block}'],
  ['  showParts:true, ortho:false, scaleMode:\'auto\',', '  showParts:true, ortho:false, scaleMode:\'auto\', modelOnly:false,'],
  ['<div class="vp-hint">左键旋转 · 滚轮缩放 · 悬停查看 · 双击聚焦 · Esc 取消</div>', '<div class="vp-hint">左键旋转 · 滚轮缩放 · 悬停查看 · 双击聚焦 · Esc 取消</div>\n    <div id="modelBadge">真实 STEP 模型 · <span id="modelStats">—</span></div>'],
  ['  // 板面温度\n  gl.uniform1f(U.surf.uMode,1.0);\n  gl.uniform1f(U.surf.uHasTex,1.0);\n  gl.uniform1i(U.surf.uTex,0);\n  gl.activeTexture(gl.TEXTURE0); gl.bindTexture(gl.TEXTURE_2D, boardTex);\n  gl.bindVertexArray(topMesh.vao); gl.drawElements(gl.TRIANGLES, topMesh.count, gl.UNSIGNED_INT, 0);\n  gl.uniform1f(U.surf.uHasTex,0.0);', '  // 板面温度\n  if (!state.modelOnly){\n    gl.uniform1f(U.surf.uMode,1.0);\n    gl.uniform1f(U.surf.uHasTex,1.0);\n    gl.uniform1i(U.surf.uTex,0);\n    gl.activeTexture(gl.TEXTURE0); gl.bindTexture(gl.TEXTURE_2D, boardTex);\n    gl.bindVertexArray(topMesh.vao); gl.drawElements(gl.TRIANGLES, topMesh.count, gl.UNSIGNED_INT, 0);\n    gl.uniform1f(U.surf.uHasTex,0.0);\n  }'],
  ['  if (contourMesh){\n    gl.uniform1f(U.line.uWidth, 1.0);\n    gl.uniform3f(U.line.uColor, 0.020,0.045,0.060);\n    gl.bindVertexArray(contourMesh.vao); gl.drawArrays(gl.TRIANGLES,0,contourMesh.count);\n  }\n  gl.uniform1f(U.line.uWidth, 1.2);\n  gl.uniform3f(U.line.uColor, 0.06,0.09,0.12);\n  gl.bindVertexArray(boardLines.vao); gl.drawArrays(gl.TRIANGLES,0,boardLines.count);', '  if (!state.modelOnly){\n    if (contourMesh){\n      gl.uniform1f(U.line.uWidth, 1.0);\n      gl.uniform3f(U.line.uColor, 0.020,0.045,0.060);\n      gl.bindVertexArray(contourMesh.vao); gl.drawArrays(gl.TRIANGLES,0,contourMesh.count);\n    }\n    gl.uniform1f(U.line.uWidth, 1.2);\n    gl.uniform3f(U.line.uColor, 0.06,0.09,0.12);\n    gl.bindVertexArray(boardLines.vao); gl.drawArrays(gl.TRIANGLES,0,boardLines.count);\n  }'],
  ['if (state.showParts) for (const cm of compMeshes) drawPickMesh(cm.pick || cm.mesh, cm.id);', 'if (state.showParts) for (const cm of compMeshes) drawPickMesh(cm.pick || cm.mesh, cm.id);'],
  ['if (eye[1] >= -0.2){', 'if (!state.modelOnly && eye[1] >= -0.2){'],
  ['document.getElementById(\'tParts\').onclick=e=>{\n  state.showParts=!state.showParts; e.currentTarget.classList.toggle(\'on\',state.showParts);\n};', 'document.getElementById(\'tParts\').onclick=e=>{\n  state.showParts=!state.showParts; e.currentTarget.classList.toggle(\'on\',state.showParts);\n};\nfunction setModelMode(on){\n  state.modelOnly=on;\n  document.body.classList.toggle(\'model-only\',on);\n  const b=document.getElementById(\'btnModel\');\n  if (b){ b.textContent=on?\'热结果\':\'3D 模型\'; b.title=on?\'回到热结果\':\'切换到纯 STEP 模型视图\'; }\n  const sc=typeof STEP_SCENE!==\'undefined\'?STEP_SCENE:null;\n  let parts=0, meshes=0, tris=0;\n  if (sc){ parts=Object.keys(sc.parts||{}).length; meshes=1; tris=sc.board.tris; for(const p of Object.values(sc.parts||{})){ meshes+=p.meshes.length; tris+=p.meshes.reduce((s,m)=>s+m.tris,0); } }\n  const el=document.getElementById(\'modelStats\');\n  if (el) el.textContent=`${meshes} 网格 · ${parts} 位号 · ${tris.toLocaleString()} 三角形`;\n  if (on){ document.getElementById(\'callout\').style.display=\'none\'; document.getElementById(\'selcard\').style.display=\'none\'; hideTip(); }\n  else document.getElementById(\'callout\').style.display=\'\';\n}\ndocument.getElementById(\'btnModel\').onclick=()=>setModelMode(!state.modelOnly);'],
  ["setMode('load');", "setMode('load');\nsetModelMode(location.hash==='#model');"],
  ['  state.comp = result.components.map((c, idx)=>({', "  for (const c of COMPS){\n    const pl=EDA_PLACEMENTS[c.ref];\n    if (!pl) continue;\n    c.x=pl.x; c.z=pl.z; c.w=pl.w; c.d=pl.d; c.rot=pl.rot; c.layer=pl.layer;\n  }\n  state.comp = result.components.map((c, idx)=>({"],
];
for (const [a, b] of edits) {
  if (!html.includes(a)) throw new Error('edit not found: ' + a.slice(0, 80));
  html = html.replace(a, b);
}

function replaceBetween(html, start, end, replacement) {
  const a = html.indexOf(start);
  if (a < 0) throw new Error('start not found: ' + start.slice(0, 80));
  const b = html.indexOf(end, a + start.length);
  if (b < 0) throw new Error('end not found: ' + end.slice(0, 80));
  return html.slice(0, a) + replacement + html.slice(b);
}

const sceneBlock = String.raw`  for (let i=0;i<COMPS.length;i++){
    const c=COMPS[i];
    const part=STEP_SCENE && STEP_SCENE.parts ? STEP_SCENE.parts[c.ref] : null;
    const cm={comp:c,id:i+2,kind:part?'step':'part',meshes:[]};
    if(part){
      const b=part.bbox;
      cm.bbox=b;
      const bx=cm.bbox;
      cm.pick=meshFrom(makeBox((bx[0]+bx[3])/2,(bx[1]+bx[4])/2,(bx[2]+bx[5])/2,
        Math.max(0.1,bx[3]-bx[0]),Math.max(0.1,bx[4]-bx[1]),Math.max(0.1,bx[5]-bx[2]),hex2rgb('#FFFFFF')));
      for(const sm of part.meshes) cm.meshes.push(stepMesh(sm, null));
    } else {
      const layer=(c.layer|0)||1;
      const h=Math.max(0.6,c.h||1);
      const y0=layer===1 ? TH+0.05 : -0.05-h;
      const y1=layer===1 ? TH+0.05+h : -0.05;
      const body=makeBoxY(c.x,(y0+y1)/2,c.z,c.w,h,c.d,hex2rgb(c.shield?'#96A3B0':'#2B3642'),c.rot||0);
      cm.meshes.push(meshFrom(body));
      cm.pick=cm.meshes[0];
      const a=(c.rot||0)*Math.PI/180, ca=Math.abs(Math.cos(a)), sa=Math.abs(Math.sin(a));
      const ex=(c.w*ca+c.d*sa)/2, ez=(c.w*sa+c.d*ca)/2;
      cm.bbox=[c.x-ex,y0,c.z-ez,c.x+ex,y1,c.z+ez];
    }
    compMeshes.push(cm);
  }
  pinMesh=null;
  // 器件位号标签`;
html = replaceBetween(html, '  for (let i=0;i<COMPS.length;i++){', '  // 器件位号标签', sceneBlock);

const renderBlock = String.raw`  // 器件
  if (state.showParts){
    gl.useProgram(P.surf); gl.uniformMatrix4fv(U.surf.uVP,false,vpM);
    gl.uniform3fv(U.surf.uEye,eye); gl.uniform1f(U.surf.uClip,0.0);
    for (const cm of compMeshes){
      for (const m of cm.meshes) drawMesh(m,0);
      if (cm.pad) drawMesh(cm.pad,2);
    }
  }

  gl.disable(gl.POLYGON_OFFSET_FILL);`;
html = replaceBetween(html, '  // 器件\n  if (state.showParts){', '  gl.disable(gl.POLYGON_OFFSET_FILL);', renderBlock);

const marker = "  document.getElementById('diagGrid').textContent = `${S.nx} × ${S.ny} × ${M3 ? M3.nz : 1} · ${S.grid_mm.toFixed(3)} mm`;";
html = html.replace(marker, marker + '\n  cam.target=[BOARD.w/2, TH+3, BOARD.d/2]; cam.dist=Math.max(BOARD.w, BOARD.d)*1.65;');

fs.writeFileSync(`${root}/studio/thermal-studio-step.html`, html);
console.log(JSON.stringify({ bytes: Buffer.byteLength(html), nx, ny, nz, kTop, yTop: m3.y_top_mm, topMin: min, topMax: max, p02, p50, p90, mean }, null, 2));
