import { readFileSync } from 'node:fs';

const types = 'feat|fix|perf|refactor|docs|style|test|build|ci|chore|revert';
const headerPattern = new RegExp('^(?:' + types + ')(?:\\([a-z0-9]+(?:[-/][a-z0-9]+)*\\))?!?: \\S.*$');
const text = process.argv[2] ? readFileSync(process.argv[2], 'utf8') : process.env.PR_TITLE;
const header = (text || '').split(/\r?\n/, 1)[0];
const gitCreated = !!process.argv[2] && /^(Merge |Revert ")/.test(header);
if (!gitCreated && (!headerPattern.test(header) || header.length > 72)) {
    console.error('Expected type(scope): summary, up to 72 characters. Example: feat(themes): add lake reflections');
    process.exitCode = 1;
}
