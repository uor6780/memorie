/* The measured result in README.md: its picture and the block of text under it. The figures, and how they are rounded, are
   the website's own (site/tools/figures.mjs), read from the newest bench/results/<version>.json. Nothing is typed by hand. */
import {readFileSync, writeFileSync} from 'node:fs';
import {join} from 'node:path';
import {figures} from '../../site/tools/figures.mjs';

const README = join(import.meta.dirname, '../../README.md'), START = '<!-- result: written by design/readme/render.mjs -->', END = '<!-- /result -->';

/* RESULT names another file, to try the picture. Without a result, or without a saving, there is no picture. */
export const result = () => process.env.RESULT ? figures(process.env.RESULT) : figures();

const block = f => `
<a href="docs/evaluation.md">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/readme/result-dark.webp">
  <img src="docs/images/readme/result-light.webp" alt="The same task drawn as two piles of sheets on one scale: ${f.without} tokens without Memorie, ${f.with} with Memorie. ${f.percent}% fewer tokens, ${f.saved} saved." width="100%">
</picture>
</a>

**${f.percent}% fewer tokens in our test:** ${f.without} without Memorie, ${f.with} with it, ${f.saved} saved, summed over every run.
Measured on ${f.task}, ${f.runs} each way, with ${f.model} and ${f.agent}. Checks passed: ${f.passed}, without Memorie ${f.passedWithout}. All tokens count, cached ones included. Savings vary with use.
[How we measured](docs/evaluation.md).

`;
/* puts the block between its two marks, or takes it out when there is nothing measured */
export function writeReadme(f) {
  const text = readFileSync(README, 'utf8'), from = text.indexOf(START), to = text.indexOf(END);
  if (from < 0 || to < from) throw new Error('README.md has lost the marks around the result');
  writeFileSync(README, text.slice(0, from+START.length)+(f ? block(f) : '\n')+text.slice(to));
}
