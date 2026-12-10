import fs from 'node:fs';
import path from 'node:path';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
const req = createRequire(import.meta.url);
const occtimportjs = req('occt-import-js')();

const stepPath = process.argv[2] || path.join(root, 'target/lceda-real-export.step');
const outPath = process.argv[3] || path.join(root, 'target/step-scene.json');

function base64(typed) {
  return Buffer.from(typed.buffer, typed.byteOffset, typed.byteLength).toString('base64');
}

function bboxOf(pos) {
  const b = [Infinity, Infinity, Infinity, -Infinity, -Infinity, -Infinity];
  for (let i = 0; i < pos.length; i += 3) {
    for (let a = 0; a < 3; a++) {
      b[a] = Math.min(b[a], pos[i + a]);
      b[a + 3] = Math.max(b[a + 3], pos[i + a]);
    }
  }
  return b;
}

function isRef(name) {
  const base = String(name || '').split('~')[0].trim();
  if (!/^[A-Za-z][A-Za-z0-9]*[0-9]$/.test(base)) return null;
  if (['Board', 'TopCopper', 'BottomCopper', 'TopSilkscreen', 'BottomSilkscreen'].includes(base)) return null;
  return base;
}

function collectMeshes(node, out, seen) {
  for (const i of node.meshes || []) {
    if (!seen.has(i)) {
      seen.add(i);
      out.push(i);
    }
  }
  for (const ch of node.children || []) collectMeshes(ch, out, seen);
}

(async () => {
  const step = await occtimportjs;
  const t0 = Date.now();
  const imported = step.ReadStepFile(new Uint8Array(fs.readFileSync(stepPath)), {
    linearUnit: 'millimeter',
    linearDeflectionType: 'bounding_box_ratio',
    linearDeflection: 0.002,
    angularDeflection: 0.5
  });
  if (!imported.success) throw new Error('STEP 读取失败');
  const parseMs = Date.now() - t0;

  const boardNode = (imported.root.children || [])
    .flatMap(c => c.children || [])
    .find(n => String(n.name || '').split('~')[0] === 'Board');
  if (!boardNode || !boardNode.meshes.length) throw new Error('STEP 缺少 Board 网格');
  const boardMesh = imported.meshes[boardNode.meshes[0]];
  const boardPos = Float32Array.from(boardMesh.attributes.position.array);
  const boardBbox = bboxOf(boardPos);
  const off = [boardBbox[0], boardBbox[1], boardBbox[2]];
  const toPage = (p) => [p[0] - off[0], p[2] - off[2], p[1] - off[1]];

  function packMesh(m) {
    const src = Float32Array.from(m.attributes.position.array);
    const pos = new Float32Array(src.length);
    for (let i = 0; i < src.length; i += 3) {
      const p = toPage([src[i], src[i + 1], src[i + 2]]);
      pos[i] = p[0]; pos[i + 1] = p[1]; pos[i + 2] = p[2];
    }
    const idx = Uint32Array.from(m.index.array);
    const bbox = bboxOf(pos);
    return {
      pos: base64(pos),
      idx: base64(idx),
      verts: pos.length / 3,
      tris: idx.length / 3,
      color: (m.color || [0.72, 0.75, 0.79]).map(v => Math.round(Math.max(0, Math.min(1, v)) * 255)),
      bbox
    };
  }

  const board = packMesh(boardMesh);
  const parts = {};
  const top = imported.root.children?.[0];
  if (!top) throw new Error('STEP 装配树为空');
  for (const child of top.children || []) {
    const ref = isRef(child.name);
    if (!ref) continue;
    const ids = [];
    collectMeshes(child, ids, new Set());
    if (!ids.length) continue;
    const meshes = ids.map(i => packMesh(imported.meshes[i]));
    const bbox = [Infinity, Infinity, Infinity, -Infinity, -Infinity, -Infinity];
    for (const m of meshes) for (let a = 0; a < 3; a++) {
      bbox[a] = Math.min(bbox[a], m.bbox[a]);
      bbox[a + 3] = Math.max(bbox[a + 3], m.bbox[a + 3]);
    }
    parts[ref] = {
      ref,
      meshes,
      bbox,
      center: [(bbox[0] + bbox[3]) / 2, (bbox[1] + bbox[4]) / 2, (bbox[2] + bbox[5]) / 2],
      h_mm: bbox[4] - bbox[1]
    };
  }

  const scene = {
    source: path.basename(stepPath),
    parse_ms: parseMs,
    board,
    board_bbox: boardBbox,
    parts
  };
  fs.writeFileSync(outPath, JSON.stringify(scene));
  console.log(JSON.stringify({
    out: outPath,
    bytes: fs.statSync(outPath).size,
    parse_ms: parseMs,
    meshes: imported.meshes.length,
    parts: Object.keys(parts).length,
    board_tris: board.tris,
    part_meshes: Object.values(parts).reduce((s, p) => s + p.meshes.length, 0),
    part_tris: Object.values(parts).reduce((s, p) => s + p.meshes.reduce((t, m) => t + m.tris, 0), 0),
    board_bbox: boardBbox.map(v => +v.toFixed(4))
  }, null, 2));
})();
