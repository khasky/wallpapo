// Renames the packager's outputs on a release to Wallpapo-<version>-<os>-<arch>[-setup].<ext>
// and uploads SHA256SUMS.txt for the renamed set. Env: GH_TOKEN, REPO, TAG.
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdtempSync, readFileSync, renameSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const { REPO, TAG } = process.env;
if (!REPO || !TAG) throw new Error('REPO and TAG are required');
const version = TAG.replace(/^v/, '');
const gh = (...args) => execFileSync('gh', [...args, '--repo', REPO], { encoding: 'utf8' });

const arch = name => (/aarch64|arm64/.test(name) ? 'arm64' : 'x64');
function releaseName(name) {
  const a = arch(name);
  if (name.endsWith('-setup.exe')) return `Wallpapo-${version}-windows-${a}-setup.exe`;
  if (name.endsWith('.msi')) return `Wallpapo-${version}-windows-${a}.msi`;
  if (/portable.*\.zip$/.test(name)) return `Wallpapo-${version}-windows-${a}-portable.zip`;
  if (name.endsWith('.dmg')) return `Wallpapo-${version}-macos-${a}.dmg`;
  if (name.endsWith('.AppImage')) return `Wallpapo-${version}-linux-${a}.AppImage`;
  if (name.endsWith('.deb')) return `Wallpapo-${version}-linux-${a}.deb`;
  return null;
}

const assets = JSON.parse(gh('release', 'view', TAG, '--json', 'assets')).assets.map(a => a.name);
const dir = mkdtempSync(join(tmpdir(), 'wallpapo-release-'));
const sums = [];
for (const name of assets) {
  const next = releaseName(name);
  if (!next) continue;
  gh('release', 'download', TAG, '--pattern', name, '--dir', dir, '--clobber');
  sums.push(`${createHash('sha256').update(readFileSync(join(dir, name))).digest('hex')}  ${next}`);
  if (next === name) continue;
  renameSync(join(dir, name), join(dir, next));
  gh('release', 'upload', TAG, join(dir, next), '--clobber');
  gh('release', 'delete-asset', TAG, name, '--yes');
  console.log(`${name} -> ${next}`);
}
writeFileSync(join(dir, 'SHA256SUMS.txt'), sums.sort((a, b) => a.slice(66).localeCompare(b.slice(66))).join('\n') + '\n');
gh('release', 'upload', TAG, join(dir, 'SHA256SUMS.txt'), '--clobber');
