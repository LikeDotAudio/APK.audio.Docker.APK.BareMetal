// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
/**
 * check_topic_roles.mjs — every repository path a topic family names must exist.
 *
 *   node scripts/check_topic_roles.mjs
 *
 * `TOPIC_FAMILIES` in `src/topics/tree.ts` is the namespace of record. Four of
 * its five columns are held — `pattern` by `vectors/topics.json` in three
 * languages, `retain` and `payload` by gates of their own. `producer` and
 * `consumers` were free text that nothing read, and two live defects were found
 * in them BY HAND in two sessions days apart: `midi.producer` named a crate at
 * an address fifteen crates had left, and `protocolsScanLog.producer` named two
 * real files by paths that resolved from nowhere. PLAN-2001.01.
 *
 * WHEN THIS WAS FIRST RUN, 21 OF 21 CANDIDATE PATHS WERE UNRESOLVED — the whole
 * column, not two rows. The 2026-09-06 split moved every stack under
 * `APK:DOCKERS/<stack>/SRC/` and this table was not moved with it, so a field
 * nothing reads had rotted completely while reading exactly as it always had.
 *
 * ══ WHY A PREFIX LIST AND NOT A PATH PARSER
 *
 * The column is PROSE. It carries `+` separators, comma lists, parentheses and
 * plain English — `'browser widgets'`, `'every agent'`,
 * `'(none yet — this tree is written and not read)'` — all in one string. A
 * regex that pulls "the path" out of it is wrong for a third of the rows, which
 * is why PLAN-2001.01 asks for the field to become a tagged union first and why
 * this file is not that.
 *
 * What it does instead needs no shape change and cannot misread a sentence: a
 * candidate is a token that begins with one of the TOP-LEVEL DIRECTORY NAMES
 * THIS REPOSITORY ACTUALLY HAS. `browser widgets` starts with none of them and
 * is asserted about in no way — which is the same two-arm behaviour the tagged
 * union would give, with the prefix list standing in for the tag. The cost,
 * stated rather than hidden: a row that names a path WITHOUT one of these
 * prefixes is invisible to this gate. `FileBrowserButton.jsx` and
 * `build_capture_points.py` are two such today.
 *
 * It reads `tree.ts` rather than the emitted JSON, because the declaration is
 * where a wrong path is FIXED; `check_topic_citations.mjs` beside it reads the
 * JSON, because a citation that ships is what that one is about.
 */
import { existsSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { dirname, join, resolve } from 'node:path';

import { TOPIC_FAMILIES } from '../src/topics/tree.ts';

const HERE = dirname(fileURLToPath(import.meta.url));
// contracts/scripts -> contracts -> SRC -> APK:BareMetal -> APK:DOCKERS -> root
const ROOT = resolve(HERE, '..', '..', '..', '..', '..');

/**
 * The top-level directories of this repository, as the discriminator.
 *
 * `.apk.scripts/` and `.agents/` are DELIBERATELY ABSENT and must stay absent:
 * both trees were deleted on purpose on 2026-09-10, so a row naming one is
 * naming something that is not coming back. `protocolsScanLog.producer` cited
 * `.apk.scripts/seed_mqtt_discovery.py` and that half of the row was dropped
 * rather than repointed.
 */
const REPO_PREFIXES = [
  'APK:DOCKERS/',
  'APK:Documentation/',
  'APK:API/',
];

/** The tokens in one prose field that claim to be repository paths. */
function candidates(text) {
  return text
    .split(/\s*\+\s*|,\s*/)
    .map((part) => part.trim().replace(/\s*\(.*$/, '').trim())
    .filter((part) => REPO_PREFIXES.some((prefix) => part.startsWith(prefix)));
}

let checked = 0;
const unresolved = [];
for (const [family, row] of Object.entries(TOPIC_FAMILIES)) {
  for (const field of ['producer', 'consumers']) {
    const value = row[field];
    for (const text of Array.isArray(value) ? value : [value]) {
      for (const candidate of candidates(text)) {
        checked += 1;
        if (!existsSync(join(ROOT, candidate))) unresolved.push(`${family}.${field}: ${candidate}`);
      }
    }
  }
}

if (unresolved.length) {
  console.error(`\n  ${unresolved.length} of ${checked} declared path(s) do not exist:\n`);
  for (const line of unresolved) console.error(`    ${line}`);
  console.error('\n  Fix the address in src/topics/tree.ts, or say it in words if it is not a path.\n');
  process.exit(1);
}
console.log(`✓ ${Object.keys(TOPIC_FAMILIES).length} topic families, ${checked} declared path(s), all resolve`);
