// Prints the CHANGELOG.md section for a version, followed by a Full Changelog link.
// Usage: node scripts/release-notes.mjs <version> <output file>
import { readFileSync, writeFileSync } from 'node:fs';

const [version, output] = process.argv.slice(2);
const changelog = readFileSync('CHANGELOG.md', 'utf8');
const sections = changelog.split(/^## /m).slice(1);
const section = sections.find((s) => s.startsWith(`${version} `) || s.startsWith(`[${version}]`));
if (!section) throw new Error(`CHANGELOG.md has no section for ${version}`);
let notes = section.slice(section.indexOf('\n') + 1).trim();
const { GITHUB_SERVER_URL: server, GITHUB_REPOSITORY: repo, PREVIOUS_TAG: previous } = process.env;
if (server && repo) {
    const url = previous ? `compare/${previous}...v${version}` : `commits/v${version}`;
    notes += `\n\n**Full Changelog**: ${server}/${repo}/${url}`;
}
writeFileSync(output, notes + '\n');
