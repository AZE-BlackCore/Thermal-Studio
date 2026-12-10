import fs from 'node:fs';

const root = new URL('../../', import.meta.url).pathname.replace(/^\/([A-Za-z]:)/,'$1');
const scene = JSON.parse(fs.readFileSync(`${root}/target/step-scene.json`, 'utf8'));
const tpl = fs.readFileSync(`${root}/studio/step-model.template.html`, 'utf8');
const payload = JSON.stringify(scene).replace(/<\//g, '<\\/');
if (!tpl.includes('window.STEP_SCENE = null;\n/*__STEP_DATA__*/')) {
  throw new Error('STEP_DATA placeholder missing');
}
const out = tpl.replace('window.STEP_SCENE = null;\n/*__STEP_DATA__*/', `window.STEP_SCENE = ${payload};`);
fs.writeFileSync(`${root}/studio/step-model.html`, out);
console.log(JSON.stringify({ out: 'studio/step-model.html', bytes: Buffer.byteLength(out), parts: Object.keys(scene.parts || {}).length }, null, 2));
