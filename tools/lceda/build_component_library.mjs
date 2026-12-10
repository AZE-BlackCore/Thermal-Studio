// Build the built-in component library from the workspace datasheet archive.
//
// Source of truth:
//   03-Knowledge/ComponentLibrary/器件档案/*.md      (structured extracts, 9 sections)
//   03-Knowledge/ComponentLibrary/原厂资料/**/*.pdf  (original vendor datasheets)
//
// Output:
//   crates/tl-eda/data/component-library.json
//
// Only values that appear verbatim in an archive/datasheet are emitted. Missing
// thermal parameters stay null; the importer must not invent them.
import fs from 'node:fs';
import path from 'node:path';

const PROJECT = path.resolve(import.meta.dirname, '../..');
const WORKSPACE = path.resolve(PROJECT, '../..', '..');
const LIB_ROOT = path.join(WORKSPACE, '03-Knowledge', 'ComponentLibrary');
const ARCHIVE_DIR = path.join(LIB_ROOT, '器件档案');
const RAW_DIR = path.join(LIB_ROOT, '原厂资料');
const OUT = path.join(PROJECT, 'crates', 'tl-eda', 'data', 'component-library.json');

const clean = (s) => s.replace(/`/g, '').replace(/\*\*/g, '').replace(/\s+/g, ' ').trim();

function pickTableValue(text, keys) {
  for (const line of text.split(/\r?\n/)) {
    if (!line.trim().startsWith('|')) continue;
    const cells = line.split('|').slice(1, -1).map(clean);
    if (cells.length < 2) continue;
    const label = cells[0];
    if (keys.some((k) => label.includes(k))) return { value: cells[1], row: line.trim() };
  }
  return null;
}

function parseNumber(s) {
  if (s == null) return null;
  const m = String(s).match(/-?\d+(?:\.\d+)?/);
  return m ? Number(m[0]) : null;
}

function parsePowerW(s) {
  if (s == null) return null;
  const m = String(s).match(/(\d+(?:\.\d+)?)\s*(mW|W)/i);
  if (!m) return null;
  return Number(m[1]) / (m[2].toLowerCase() === 'mw' ? 1000 : 1);
}

function parseThermal(text) {
  // Archive convention: "**热阻**：RθJC = 3.52 ℃/W；RθJA = 62 ℃/W（p1）。"
  // Accept θJC, RthJC, RθJC, junction-to-case etc.
  const out = { theta_jc: null, theta_ja: null, theta_jb: null, evidence: null };
  const lines = text.split(/\r?\n/);
  for (const line of lines) {
    if (!/(θ|Rth|Rθ)/i.test(line)) continue;
    if (!/(℃\/W|K\/W|C\/W)/i.test(line)) continue;
    const jc = line.match(/(?:R?θ\s*JC|Rth\s*JC|RθJC|θJC)\s*[=:：]\s*\**\s*(\d+(?:\.\d+)?)/i);
    const ja = line.match(/(?:R?θ\s*JA|Rth\s*JA|RθJA|θJA)\s*[=:：]\s*\**\s*(\d+(?:\.\d+)?)/i);
    const jb = line.match(/(?:R?θ\s*JB|Rth\s*JB|RθJB|θJB)\s*[=:：]\s*\**\s*(\d+(?:\.\d+)?)/i);
    if (jc && out.theta_jc == null) out.theta_jc = Number(jc[1]);
    if (ja && out.theta_ja == null) out.theta_ja = Number(ja[1]);
    if (jb && out.theta_jb == null) out.theta_jb = Number(jb[1]);
    if ((jc || ja || jb) && !out.evidence) {
      const page = line.match(/\bp\s*\d+(?:\s*[~-]\s*\d+)?/i);
      out.evidence = page ? page[0].replace(/\s+/g, '') : clean(line).slice(0, 90);
    }
  }
  return out;
}

function parseTjMax(text) {
  let best = null;
  for (const line of text.split(/\r?\n/)) {
    if (!/(结温|\bTj\b|TJ\(MAX\)|TJ,|Tj\(max\))/i.test(line)) continue;
    const nums = [...line.matchAll(/(\d{2,3})\s*℃/g)].map((m) => Number(m[1]));
    for (const n of nums) {
      if (n >= 60 && n <= 200) best = best == null ? n : Math.max(best, n);
    }
  }
  return best;
}

function parseAbsMaxPower(text) {
  const byTable = pickTableValue(text, ['最大耗散功率', '最大功耗', 'PDMAX', 'Pd max']);
  const fromTable = byTable ? parsePowerW(byTable.value) : null;
  if (fromTable != null) return { watts: fromTable, row: byTable.row };
  const m = text.match(/(?:最大耗散功率|最大功耗)[^\n]{0,40}?(\d+(?:\.\d+)?)\s*(mW|W)/i);
  return m ? { watts: parsePowerW(`${m[1]}${m[2]}`), row: clean(m[0]) } : { watts: null, row: null };
}

function parseFilename(file) {
  const base = file.replace(/\.md$/i, '');
  const parts = base.split('_');
  // 器件档案_<类别>_<型号>_<封装>_<品牌>_V<n>_<日期>
  // model/package may itself contain underscores, so use the tail anchors.
  const cat = parts[1] || '';
  const tail = parts.slice(2);
  let vIdx = tail.findIndex((p) => /^V\d+$/i.test(p));
  if (vIdx < 0) vIdx = tail.length - 1;
  const model = tail[0] || '';
  const pkg = tail[1] || '';
  const brand = tail.slice(2, vIdx).join('_');
  return { category: cat, model, package: pkg, brand };
}

function main() {
  const files = fs.readdirSync(ARCHIVE_DIR).filter((f) => f.endsWith('.md')).sort();
  const pdfByBase = new Map();
  const walk = (dir) => {
    for (const ent of fs.readdirSync(dir, { withFileTypes: true })) {
      const p = path.join(dir, ent.name);
      if (ent.isDirectory()) walk(p);
      else if (ent.name.toLowerCase().endsWith('.pdf')) pdfByBase.set(ent.name, p);
    }
  };
  walk(RAW_DIR);

  const entries = [];
  const skipped = [];
  for (const file of files) {
    const text = fs.readFileSync(path.join(ARCHIVE_DIR, file), 'utf8');
    const meta = parseFilename(file);
    // The filename's model segment is the canonical MPN. The "型号" table often
    // appends decoding prose, so it must not become the lookup key.
    const mpn = clean(meta.model);
    const modelRow = pickTableValue(text, ['型号']);
    const tableModel = modelRow
      ? clean(modelRow.value).split(/[（(，,\s]/)[0]
      : '';
    if (!mpn) { skipped.push({ file, reason: 'no mpn' }); continue; }

    const pkgRow = pickTableValue(text, ['封装']);
    const mfrRow = pickTableValue(text, ['厂商']);
    const thermal = parseThermal(text);
    const tJMax = parseTjMax(text);
    const pd = parseAbsMaxPower(text);
    const pdfRow = pickTableValue(text, ['归档 PDF']);
    const pdfName = pdfRow ? clean(pdfRow.value) : '';
    const pdfPath = pdfByBase.get(pdfName) || null;

    const hasThermal = thermal.theta_jc != null || thermal.theta_ja != null || thermal.theta_jb != null;
    let modelKind = 'none';
    if (thermal.theta_jb != null && thermal.theta_jc != null) modelKind = '2r';
    else if (thermal.theta_jc != null || thermal.theta_ja != null) modelKind = 'single_r';

    entries.push({
      mpn,
      aliases: [...new Set([meta.model, mpn, tableModel].filter(Boolean))],
      category: meta.category,
      package: clean(pkgRow?.value || meta.package),
      manufacturer: clean(mfrRow?.value || meta.brand),
      thermal_model: modelKind,
      theta_jb_k_w: thermal.theta_jb,
      theta_jc_k_w: thermal.theta_jc,
      theta_ja_k_w: thermal.theta_ja,
      t_junction_max_c: tJMax,
      pd_max_w: pd.watts,
      // Archive "Pd typ" is not an operating load; keep it separately and do not
      // use it as simulation power.
      pd_typ_w: (() => {
        const row = pickTableValue(text, ['Pd typ', '典型功耗']);
        return row ? parsePowerW(row.value) : null;
      })(),
      evidence: thermal.evidence,
      source_md: path.relative(WORKSPACE, path.join(ARCHIVE_DIR, file)).replace(/\\/g, '/'),
      source_pdf: pdfPath ? path.relative(WORKSPACE, pdfPath).replace(/\\/g, '/') : null,
      notes: hasThermal
        ? (modelKind === '2r'
            ? 'RθJB/RθJC 来自规格书，2R 模型'
            : '仅有单点热阻，按 single_r 使用；缺失的另一条路径不做假设')
        : '档案未给出热阻，保持 none；不得回填默认热阻',
    });
  }

  // Multiple archives can describe the same MPN (V1/V2). Prefer the newest
  // archive that carries thermal data, otherwise the newest one.
  const byMpn = new Map();
  for (const e of entries) {
    const key = e.mpn.toUpperCase();
    const prev = byMpn.get(key);
    const score = (e.theta_jc_k_w != null || e.theta_ja_k_w != null) ? 2 : 1;
    const prevScore = prev ? ((prev.theta_jc_k_w != null || prev.theta_ja_k_w != null) ? 2 : 1) : 0;
    if (!prev || score >= prevScore) {
      // merge aliases so older device names still resolve
      if (prev) e.aliases = [...new Set([...prev.aliases, ...e.aliases])];
      byMpn.set(key, e);
    } else if (prev) {
      prev.aliases = [...new Set([...prev.aliases, ...e.aliases])];
    }
  }

  const finalEntries = [...byMpn.values()].sort((a, b) => a.mpn.localeCompare(b.mpn));
  const out = {
    schema: 'thermal-component-library/v1',
    generated_at: new Date().toISOString(),
    source_root: '03-Knowledge/ComponentLibrary',
    description: '内置元器件库：型号、封装、规格书热阻/结温上限/最大功耗与证据页码。实际功耗是工况输入，不取自规格书。',
    count: finalEntries.length,
    entries: finalEntries,
  };
  fs.mkdirSync(path.dirname(OUT), { recursive: true });
  fs.writeFileSync(OUT, JSON.stringify(out, null, 2) + '\n');
  const withThermal = finalEntries.filter((e) => e.theta_jc_k_w != null || e.theta_ja_k_w != null).length;
  console.log(`library: ${finalEntries.length} MPNs, ${withThermal} with thermal resistance, ${skipped.length} skipped -> ${path.relative(PROJECT, OUT)}`);
}

main();
