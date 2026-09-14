// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
/**
 * check_topic_citations.mjs — no shipped topic family may cite a file:line.
 *
 *   node scripts/check_topic_citations.mjs [path/to/topic-grammar.json]
 *
 * A `file:line` in a COMMENT is one thing; a `file:line` in a `producer` or
 * `consumers` FIELD is another, and it is the one this gate is for. Those two
 * fields are data: `gen.ts` emits them into `generated/topic-grammar.json` and
 * that file ships, so a line number typed there is a moving target published as
 * a fact. PLAN-724.01 found four of them in `tree.ts` — the `timeMark` producer
 * row cited `index.html:632` while the prose four paragraphs down said `:644`,
 * the same publish call before and after a twelve-line insertion — and removed
 * all four rather than correcting them, on the argument that a census derives
 * the live number on every run and a comment cannot.
 *
 * THE CORRECT COUNT IS 0 AND THERE IS NO BASELINE FILE. The population is empty
 * today; this is what keeps it empty. A row that genuinely needs to point at
 * code names the FILE, or the symbol — neither of which moves when somebody
 * inserts a line above it. PLAN-834.01.
 *
 * It reads the emitted JSON rather than `tree.ts`, because the emitted JSON is
 * what consumers get; run `npm run gen:check` alongside it, which is what says
 * the emitted file still matches the source it was generated from.
 */
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';

const HERE = dirname(fileURLToPath(import.meta.url));
const target = process.argv[2] ?? join(HERE, '..', 'generated', 'topic-grammar.json');

// `<something>.<ext>:<digits>` — the shape of a citation, not of a topic. A
// topic segment cannot contain a dot-extension followed by a colon and digits,
// and a port (`localhost:1883`) has no file extension in front of it.
const CITATION = /[A-Za-z0-9_./\\-]+\.(?:ts|tsx|js|jsx|mjs|cjs|rs|py|sh|html|json|toml|yml|yaml):\d+/g;

const grammar = JSON.parse(readFileSync(target, 'utf8'));
const families = grammar.families ?? {};

const offenders = [];
for (const [name, family] of Object.entries(families)) {
    const fields = [['producer', family.producer]];
    for (const [i, who] of (family.consumers ?? []).entries()) {
        fields.push([`consumers[${i}]`, who]);
    }
    for (const [field, value] of fields) {
        if (typeof value !== 'string') continue;
        for (const hit of value.match(CITATION) ?? []) {
            offenders.push(`${name}.${field} cites ${hit}`);
        }
    }
}

if (offenders.length) {
    console.error(`✗ ${offenders.length} shipped topic field(s) cite a file:line:`);
    for (const line of offenders) console.error(`    ${line}`);
    console.error('  Name the file or the symbol instead — a line number is stale on the next insertion.');
    process.exit(1);
}

console.log(`${offenders.length}`);
console.log(`✓ ${Object.keys(families).length} topic families, no file:line in a shipped field`);
