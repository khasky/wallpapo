// Windows packages need WebView2Loader.dll beside Wallpapo.exe. It only exists in a Windows
// build, so it cannot sit in the shared [package.metadata.packager] resources: CI copies it
// out of the build tree and adds it to this checkout's Cargo.toml just before packaging.
import { copyFileSync, readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs';
import { join, sep } from 'node:path';

const target = process.argv[2] ?? '';
const release = join('target', target, 'release');
const find = dir => {
  for (const name of readdirSync(dir)) {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) { const hit = find(path); if (hit) return hit; }
    else if (name === 'WebView2Loader.dll' && dir.endsWith('x64')) return path;
  }
};
const loader = find(join(release, 'build'));
if (!loader) throw new Error('WebView2Loader.dll not found in the build output');
const copy = join(release, 'WebView2Loader.dll');
copyFileSync(loader, copy);
const manifest = readFileSync('Cargo.toml', 'utf8');
const entry = `{ src = "${copy.replaceAll(sep, '/')}", target = "WebView2Loader.dll" }, `;
const next = manifest.replace('resources = [', `resources = [${entry}`);
if (next === manifest) throw new Error('packager resources not found in Cargo.toml');
writeFileSync('Cargo.toml', next);
console.log(`Bundling ${loader}`);
