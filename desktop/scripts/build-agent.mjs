import { execFileSync, execSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const desktopRoot = join(here, '..');
const repoRoot = join(desktopRoot, '..');

const rustc = execSync('rustc -vV', { encoding: 'utf8' });
const host = rustc.match(/^host:\s*(.+)$/m)?.[1]?.trim();
if (!host) throw new Error('无法从 rustc -vV 读取 host target');

const ext = process.platform === 'win32' ? '.exe' : '';
const source = join(repoRoot, 'target', 'release', `thermal-studio-agent${ext}`);
const targetDir = join(desktopRoot, 'src-tauri', 'binaries');
const target = join(targetDir, `thermal-studio-agent-${host}${ext}`);

console.log(`[agent] cargo build -p tl-agent --release (${host})`);
execFileSync('cargo', ['build', '--manifest-path', join(repoRoot, 'Cargo.toml'), '-p', 'tl-agent', '--release'], {
  stdio: 'inherit',
  cwd: repoRoot,
});
if (!existsSync(source)) throw new Error(`Agent 构建产物不存在: ${source}`);
mkdirSync(targetDir, { recursive: true });
copyFileSync(source, target);
console.log(`[agent] bundled ${target}`);
