// Cuts a release: bumps the version in Cargo.toml and Cargo.lock, prepends the
// Conventional Commits since the last tag to CHANGELOG.md, commits and tags.
// Usage: node scripts/release.mjs [major|minor|patch|X.Y.Z]   (default: from commits)
// Then: git push --follow-tags
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';

const git = (...args) => execFileSync('git', args, { encoding: 'utf8' }).trim();
if (git('status', '--porcelain')) throw new Error('Commit or stash your changes first');

const cargo = readFileSync('Cargo.toml', 'utf8');
const current = cargo.match(/^version = "(\d+)\.(\d+)\.(\d+)"/m).slice(1).map(Number);
let lastTag = '';
try { lastTag = git('describe', '--tags', '--abbrev=0', '--match', 'v*'); } catch {}

const log = git('log', '--format=%H%x1f%B%x1e', ...(lastTag ? [`${lastTag}..HEAD`] : []));
const commits = log.split('\x1e').map((entry) => entry.trim()).filter(Boolean).map((entry) => {
    const [hash, body] = entry.split('\x1f');
    const match = body.match(/^(\w+)(?:\(([^)]+)\))?(!)?: (.+)/);
    if (!match) return null;
    const breaking = !!match[3] || /^BREAKING[ -]CHANGE:/m.test(body);
    return { hash, type: match[1], scope: match[2], subject: match[4], breaking };
}).filter(Boolean);

const arg = process.argv[2];
let next;
if (/^\d+\.\d+\.\d+$/.test(arg || '')) next = arg.split('.').map(Number);
else {
    const level = arg || (commits.some((c) => c.breaking) ? 'major' : commits.some((c) => c.type === 'feat') ? 'minor' : 'patch');
    const [major, minor, patch] = current;
    next = level === 'major' ? [major + 1, 0, 0] : level === 'minor' ? [major, minor + 1, 0] : [major, minor, patch + 1];
}
const version = next.join('.');
if (git('tag', '--list', `v${version}`)) throw new Error(`Tag v${version} already exists`);

let repo = '';
try { repo = git('remote', 'get-url', 'origin').replace(/^git@github\.com:/, 'https://github.com/').replace(/\.git$/, ''); } catch {}
const link = (hash) => repo ? ` ([${hash.slice(0, 7)}](${repo}/commit/${hash}))` : '';
const line = (c) => `* ${c.scope ? `**${c.scope}:** ` : ''}${c.subject}${link(c.hash)}`;
const sections = [
    ['BREAKING CHANGES', (c) => c.breaking],
    ['Features', (c) => c.type === 'feat'],
    ['Bug Fixes', (c) => c.type === 'fix'],
    ['Performance', (c) => c.type === 'perf'],
    ['Refactoring', (c) => c.type === 'refactor'],
    ['Reverts', (c) => c.type === 'revert'],
];
const date = new Date().toISOString().slice(0, 10);
const heading = repo && lastTag ? `[${version}](${repo}/compare/${lastTag}...v${version})` : version;
let entry = `## ${heading} (${date})\n`;
for (const [title, test] of sections) {
    const list = commits.filter(test);
    if (list.length) entry += `\n### ${title}\n\n${list.map(line).join('\n')}\n`;
}

const header = '# Changelog\n\nAll notable changes are documented here. The format follows [Conventional Commits](https://www.conventionalcommits.org/) and the version scheme is [Semantic Versioning](https://semver.org/).\n';
const old = existsSync('CHANGELOG.md') ? readFileSync('CHANGELOG.md', 'utf8').replace(header, '').trimStart() : '';
writeFileSync('CHANGELOG.md', `${header}\n${entry}\n${old}`.trimEnd() + '\n');
writeFileSync('Cargo.toml', cargo.replace(/^version = ".*"/m, `version = "${version}"`));
const lock = readFileSync('Cargo.lock', 'utf8');
writeFileSync('Cargo.lock', lock.replace(/(name = "wallpapo"\r?\nversion = )".*"/, `$1"${version}"`));

git('add', 'Cargo.toml', 'Cargo.lock', 'CHANGELOG.md');
git('commit', '-m', `chore(release): ${version}`);
git('tag', '-a', `v${version}`, '-m', `v${version}`);
console.log(`Tagged v${version}. Publish with: git push --follow-tags`);
