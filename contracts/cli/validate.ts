// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
/**
 * apkaudio-validate — the walk-and-report CLI (guidelines §7).
 *
 *   pnpm validate [rootDir] [--report json|pretty|summary] [--strict]
 *
 * Walks APK:FrontEnd/Gui_Frames under the WebPortal container (layout schema,
 * legacy mode), applies the KOMAND-tree rules under 5_Protocols/10_Komand,
 * checks folder grammar, and lints every BackEnd config.ini `topic*` value.
 *
 * THE RATCHET (Phase 1 §5): when APK:BareMetal/contracts/validate.baseline.json exists,
 * only debt NOT in the baseline fails the run — day-one debt is inventory,
 * new debt is impossible. `--update-baseline` rewrites the baseline from the
 * current state (use after fixing files; the number only goes down —
 * REVIEW the diff: a growing baseline is the smell this flag must not hide).
 * Without a baseline: nonzero on errors; `--strict` flips deprecations too.
 * Output is data first: --report json is the canonical debt inventory.
 */
import { createHash } from 'node:crypto'
import { readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs'
import { basename, dirname, join, relative } from 'node:path'
import { fileURLToPath } from 'node:url'

import { validateLayoutDocument, type LayoutIssue } from '../src/layout/node.js'
import { findOrderCollisions, parseFolderName } from '../src/layout/folder-grammar.js'
import { ROOT } from '../src/topics/grammar.js'
import { Topics } from '../src/topics/builders.js'

interface FileReport {
  file: string
  issues: LayoutIssue[]
}

const args = process.argv.slice(2)
const strict = args.includes('--strict')
const reportMode = args[args.indexOf('--report') + 1] && args.includes('--report')
  ? (args[args.indexOf('--report') + 1] as 'json' | 'pretty' | 'summary')
  : 'pretty'
// Resolved from this file, never from a spelling of a directory name. Both
// constants below were once hard-coded against the pre-rename directory name
// and survived the rename unchanged, pointing at a husk that still exists and
// holds almost nothing. Deriving them from `import.meta.url` is what makes a
// rename cost nothing here. PLAN-60.10, PLAN-133.05.
//
// Deriving from this file survives a RENAME; it does not survive a move that
// changes DEPTH, and this package has been moved twice: the DOCKERS reorg
// pushed both trees down two levels and apart, then the 2026-09-04 flatten
// dissolved `APK:BareMetal/` and lifted this package one back up. So there are
// two roots and they are not the same distance up: BAREMETAL_ROOT is the node
// container this package sits directly in, and it is what the config.ini
// baseline keys are relative to; REPO_ROOT is the checkout, three up, and the
// frames live under the OTHER container from this one.
//
// BACKEND_ROOT is the container itself since the flatten. `backend/` held the
// crates carrying config.ini and no longer exists -- they are direct children
// of the container now, beside this package.
const PACKAGE_ROOT = join(dirname(fileURLToPath(import.meta.url)), '..')
const BAREMETAL_ROOT = join(PACKAGE_ROOT, '..')
const REPO_ROOT = join(PACKAGE_ROOT, '../../..')
const roots = args.filter((a) => !a.startsWith('--') && a !== reportMode)
const GUI_ROOT = roots[0] ?? join(REPO_ROOT, 'APK:DOCKERS/APK:audio:WebPortal/APK:FrontEnd/Gui_Frames')
const BACKEND_ROOT = BAREMETAL_ROOT
const KOMAND_SUBTREE = join(GUI_ROOT, '5_Protocols/10_Komand')

const reports: FileReport[] = []
const treeIssues: LayoutIssue[] = []

function push(file: string, issues: LayoutIssue[]) {
  if (issues.length) reports.push({ file, issues })
}

// ---------------------------------------------------------------- walkers

// Generated panel trees, keyed by path relative to GUI_ROOT. Both are written by
// the orchestrator (discovered.rs and instruments.rs) and both are gitignored;
// neither is authored UI, so neither is this validator's to police.
//
// `0_discovered` was NOT actually gitignored when that was written - 29 of its
// panels were tracked, and a bench rewriting them underneath a session is what
// made the check-in gate credit every session with changes it did not make. It
// is ignored now (PLAN-12.04), with one dated snapshot committed under
// APK:OS/system/snapshots/ and restored into place on a checkout that has no
// bench, so the sentence above is true rather than merely intended.
//
// `1_Instruments/left_100` was missing here, and its absence was invisible in CI:
// a fresh checkout has no generated panels, so the walker found nothing to
// complain about. Locally, anyone who had run a scan got ~40 spurious findings
// against a baseline that cannot ever contain them — the tree is restamped per
// discovered device, so its paths change with the bench.
//
// `7_Device_Consoles` is the third instance of exactly the same bug, found by
// PLAN-15.01: written by instruments.rs (orchestrator), untracked, and empty
// on this checkout. It collided with `7_Captures` for the `7_` ordering prefix
// at the GUI root — a finding that CANNOT exist in CI (a fresh checkout has no
// generated panels) and therefore can never be baselined away, so it failed
// the ratchet on every bench that had run a scan and nowhere else.
const GENERATED_TREES = new Set(['0_discovered', '1_Instruments/left_100', '7_Device_Consoles'])

function* jsonFiles(dir: string, rel = ''): Generator<string> {
  for (const e of readdirSync(dir).sort()) {
    const childRel = rel ? `${rel}/${e}` : e
    if (GENERATED_TREES.has(childRel)) continue
    const p = join(dir, e)
    if (statSync(p).isDirectory()) yield* jsonFiles(p, childRel)
    else if (e.endsWith('.json') || e.endsWith('.json.old')) yield p
  }
}

function walkLayoutTree() {
  for (const file of jsonFiles(GUI_ROOT)) {
    const rel = relative(GUI_ROOT, file)
    if (file.endsWith('.json.old')) {
      // reported by the komand-tree rules below; skip schema walk
      continue
    }
    let doc: unknown
    try {
      doc = JSON.parse(readFileSync(file, 'utf8'))
    } catch (e) {
      push(rel, [{ level: 'error', code: 'parse-error', path: '', message: String(e) }])
      continue
    }
    push(rel, validateLayoutDocument(doc))
  }
}

function walkFolderGrammar(dir: string) {
  // Same exclusion as jsonFiles: a generated tree's folder names are stamped per
  // discovered device, so its ordering prefixes are the builder's business and
  // change with whatever is plugged into the bench.
  if (GENERATED_TREES.has(relative(GUI_ROOT, dir))) return
  const entries = readdirSync(dir).sort()
  // Excluded from the CHILD LIST, not merely from the recursion: a generated
  // tree still occupies an ordering prefix in its parent, so skipping only the
  // descent left `7_Device_Consoles` colliding with `7_Captures` at the GUI
  // root. The collision was real on a bench and impossible in CI, which is the
  // one shape of finding the ratchet can never hold.
  const dirs = entries.filter(
    (e) => statSync(join(dir, e)).isDirectory() && !GENERATED_TREES.has(relative(GUI_ROOT, join(dir, e))),
  )
  for (const c of findOrderCollisions(dirs)) {
    treeIssues.push({
      level: 'error',
      code: 'folder-order-collision',
      path: relative(GUI_ROOT, dir) || '.',
      message: `ordering prefix ${c.order}_ claimed by: ${c.names.join(', ')}`,
    })
  }
  for (const d of dirs) {
    const p = parseFolderName(d)
    if (!p.geometry && !p.split && p.base === '') {
      treeIssues.push({
        level: 'error',
        code: 'unparseable-folder-name',
        path: join(relative(GUI_ROOT, dir), d),
        message: `folder name "${d}" yields an empty topic segment`,
      })
    }
    walkFolderGrammar(join(dir, d))
  }
}

function walkKomandTreeRules() {
  let files: string[]
  try {
    files = [...jsonFiles(KOMAND_SUBTREE)]
  } catch (e) {
    // An absent subtree is not a finding. 5_Protocols/10_Komand is GENERATED by
    // the `APK:BareMetal/backend/apkaudio-komand` tree builder and is not tracked,
    // so every fresh checkout legitimately lacks it — CI included.
    //
    // No source path is named here on purpose: the one this comment used to give
    // (`…/apkaudio-komand/Komand`) does not exist and has not for some time. A
    // rename sweep graded by `grep -c APK:BareMetal` cannot see that — it scored
    // zero over a path that still resolved to nothing. Name the crate, which is
    // checkable, rather than a subdirectory inside it, which was not. Reporting that as an
    // error made the ratchet fail on a clean clone, which is the one state that
    // must always pass. The authoritative lint for these definitions is the
    // builder's own `validate` over the source tree; this pass only adds rules
    // about the generated copy, and there is nothing generated to have rules
    // about.
    //
    // Narrow to ENOENT on purpose: a subtree that exists but cannot be read is
    // a real fault and must keep surfacing rather than being swallowed here.
    if ((e as NodeJS.ErrnoException)?.code === 'ENOENT') return
    treeIssues.push({
      level: 'error',
      code: 'komand-tree-unreadable',
      // relative, not absolute: this string becomes a ratchet baseline key, and
      // an absolute path would key the inventory to one machine's checkout.
      path: relative(GUI_ROOT, KOMAND_SUBTREE),
      message: `KOMAND subtree could not be read: ${(e as Error)?.message ?? e}`,
    })
    return
  }
  const byMd5 = new Map<string, string[]>()
  for (const file of files) {
    const rel = relative(GUI_ROOT, file)
    if (file.endsWith('.json.old')) {
      treeIssues.push({ level: 'deprecation', code: 'komand-legacy-file:json-old', path: rel, message: '*.json.old is still ingested by the v40 KOMAND loader' })
      continue
    }
    if (rel.includes('_Legacy_Commands')) {
      treeIssues.push({ level: 'deprecation', code: 'komand-legacy-file:legacy-commands', path: rel, message: '_Legacy_Commands/ content is still ingested by the v40 KOMAND loader' })
    }
    if (basename(file).startsWith('temp_norm_')) {
      treeIssues.push({ level: 'deprecation', code: 'komand-legacy-file:temp-norm', path: rel, message: 'temp_norm_* scratch file living in the definition tree' })
    }
    const md5 = createHash('md5').update(readFileSync(file)).digest('hex')
    byMd5.set(md5, [...(byMd5.get(md5) ?? []), rel])
  }
  for (const [, dupes] of byMd5) {
    if (dupes.length > 1) {
      treeIssues.push({
        level: 'deprecation',
        code: 'komand-duplicate-definition',
        path: dupes[0]!,
        message: `byte-identical definition in ${dupes.length} places: ${dupes.join(' | ')}`,
      })
    }
  }
  // duplicate model folders across classes (the two 34401As)
  const modelHomes = new Map<string, string[]>()
  for (const cls of readdirSync(KOMAND_SUBTREE).sort()) {
    const clsPath = join(KOMAND_SUBTREE, cls)
    if (!statSync(clsPath).isDirectory()) continue
    for (const model of readdirSync(clsPath).sort()) {
      if (!statSync(join(clsPath, model)).isDirectory()) continue
      const base = parseFolderName(model).base
      if (base && !base.startsWith('_')) {
        modelHomes.set(base, [...(modelHomes.get(base) ?? []), `${cls}/${model}`])
      }
    }
  }
  for (const [model, homes] of modelHomes) {
    if (homes.length > 1) {
      treeIssues.push({
        level: 'error',
        code: 'komand-duplicate-model',
        path: `5_Protocols/10_Komand`,
        message: `model "${model}" defined in ${homes.length} classes: ${homes.join(' | ')}`,
      })
    }
  }
}

function lintConfigInis() {
  const stack = [BACKEND_ROOT]
  while (stack.length) {
    const dir = stack.pop()!
    let entries: string[]
    try {
      entries = readdirSync(dir)
    } catch {
      continue
    }
    for (const e of entries) {
      const p = join(dir, e)
      const st = statSync(p)
      if (st.isDirectory() && e !== 'target' && e !== 'node_modules') stack.push(p)
      else if (e === 'config.ini') {
        const lines = readFileSync(p, 'utf8').split('\n')
        lines.forEach((line, i) => {
          const m = /^\s*(topic[A-Za-z_]*)\s*=\s*(.+?)\s*$/.exec(line)
          if (!m) return
          // `#` IS A WILDCARD BEFORE IT IS A COMMENT MARK. MQTT spells "and
          // everything below" `<filter>/#`, so a comment strip that cuts at the
          // first `#` reads `topic_listen = APK.audio/#` as `APK.audio/` and
          // then reports the grammar's own root as unparseable. A comment here
          // opens at `;`, or at a `#` that does not follow a `/`.
          const value = m[2]!.replace(/\s*(?:;|(?<!\/)#).*$/, '').trim()
          const rel = relative(BAREMETAL_ROOT, p) // container-relative: baseline keys must be machine-independent
          // A topic key holds a LIST -- `topic_ignore` names three trees. Linting
          // the comma-joined string parses one filter nobody ever subscribes to.
          for (const filter of value.split(',').map((s) => s.trim()).filter(Boolean)) {
            // `$SYS/#` is the broker's own tree, reserved by MQTT and outside
            // this grammar by construction. It is not debt.
            if (filter.startsWith('$')) continue
            const wildcard = /\/[#+]$/.test(filter)
            const bare = filter.replace(/\/[#+]$/, '').replace(/\/$/, '')
            // `APK.audio/#` is the whole namespace. Its bare form is the root
            // itself, which is a region and not a topic, so nothing parses it.
            if (wildcard && bare === ROOT) continue
            const parsed = Topics.parse(bare)
            if (parsed.kind === 'unknown') {
              treeIssues.push({ level: 'error', code: 'config-ini-topic', path: `${rel}:${i + 1}`, message: `${m[1]} = "${filter}" does not parse against the topic grammar` })
            } else if (parsed.kind === 'legacy' && !wildcard) {
              // A WILDCARD FILTER NAMES A REGION, NOT A PUBLICATION. The prefix
              // of `.../Protocols/sql/#` happens to be a v40 status topic, but
              // the filter covers every modern leaf beneath it; reporting the
              // prefix would turn "I subscribe to a region" into "I publish a
              // v40 topic", which is a different sentence. Exact topics still
              // report -- that is what line 18 of Protocol-sql/config.ini is.
              treeIssues.push({ level: 'deprecation', code: 'config-ini-topic-legacy', path: `${rel}:${i + 1}`, message: `${m[1]} = "${filter}" targets the ${parsed.family} legacy namespace` })
            }
          }
        })
      }
    }
  }
}

// ------------------------------------------------------------------ main

walkLayoutTree()
walkFolderGrammar(GUI_ROOT)
walkKomandTreeRules()
lintConfigInis()

const allIssues = [...reports.flatMap((r) => r.issues.map((i) => ({ ...i, file: r.file }))), ...treeIssues.map((i) => ({ ...i, file: '(tree)' }))]
const errors = allIssues.filter((i) => i.level === 'error')
const deprecations = allIssues.filter((i) => i.level === 'deprecation')

const byCode = new Map<string, number>()
for (const i of allIssues) byCode.set(i.code, (byCode.get(i.code) ?? 0) + 1)
const summary = {
  generatedAt: new Date().toISOString(),
  filesScanned: reports.length,
  totals: { errors: errors.length, deprecations: deprecations.length },
  byCode: Object.fromEntries([...byCode.entries()].sort((a, b) => b[1] - a[1])),
}

// -------------------------------------------------------------- ratchet

const BASELINE_PATH = join(PACKAGE_ROOT, 'validate.baseline.json')
const updateBaseline = args.includes('--update-baseline')

/** Multiset of stable issue keys: same (file, code, path) may recur. */
function issueCounts(): Record<string, number> {
  const counts: Record<string, number> = {}
  for (const i of allIssues) {
    const key = `${(i as { file: string }).file}|${i.code}|${i.path}`
    counts[key] = (counts[key] ?? 0) + 1
  }
  return Object.fromEntries(Object.entries(counts).sort(([a], [b]) => a.localeCompare(b)))
}

// A baseline that cannot be read is not a baseline of zero: it disables the
// ratchet entirely and every lane downstream goes green on a comparison it is
// not making. That is what `catch { baseline = null }` did here for two
// renames. The only run allowed to proceed without one is the run that writes
// it. PLAN-60.10.
let baseline: { counts: Record<string, number> } | null = null
try {
  baseline = JSON.parse(readFileSync(BASELINE_PATH, 'utf8')) as { counts: Record<string, number> }
} catch (err) {
  if (!updateBaseline) {
    console.error(`apkaudio-validate: the ratchet baseline could not be read, so there is nothing to`)
    console.error(`ratchet against and this run proves nothing.`)
    console.error(`  path:   ${BASELINE_PATH}`)
    console.error(`  reason: ${(err as Error).message}`)
    console.error(`Write one with --update-baseline, or fix the path. Refusing to pass.`)
    process.exit(2)
  }
  baseline = null
}

if (updateBaseline) {
  const counts = issueCounts()
  writeFileSync(
    BASELINE_PATH,
    JSON.stringify(
      {
        $comment:
          'apkaudio-validate ratchet baseline (Phase 1 §5). This IS the technical-debt inventory: CI fails only on debt not listed here. Shrink it by fixing files and re-running with --update-baseline; review every diff — it must only go down.',
        totals: summary.totals,
        counts,
      },
      null,
      2,
    ) + '\n',
  )
  console.log(`baseline written: ${Object.keys(counts).length} keys, ${summary.totals.errors} errors + ${summary.totals.deprecations} deprecations`)
}

const newDebt: string[] = []
let paidDown = 0
if (baseline && !updateBaseline) {
  const current = issueCounts()
  for (const [key, n] of Object.entries(current)) {
    const allowed = baseline.counts[key] ?? 0
    if (n > allowed) newDebt.push(`${key} (${n} > baseline ${allowed})`)
  }
  for (const [key, n] of Object.entries(baseline.counts)) {
    const have = current[key] ?? 0
    if (have < n) paidDown += n - have
  }
}

// ------------------------------------------------------------- reporting

if (reportMode === 'json') {
  console.log(JSON.stringify({ summary, ratchet: { baselined: !!baseline, newDebt, paidDown }, files: reports, tree: treeIssues }, null, 2))
} else {
  console.log(`apkaudio-validate — ${GUI_ROOT}`)
  console.log(`  errors: ${errors.length}   deprecations: ${deprecations.length}`)
  console.log('  by code:')
  for (const [code, n] of Object.entries(summary.byCode)) console.log(`    ${String(n).padStart(6)}  ${code}`)
  if (baseline && !updateBaseline) {
    console.log(`\n  ratchet: ${newDebt.length} new vs baseline${paidDown ? `; ${paidDown} baselined issue(s) fixed — run --update-baseline to lock the gain` : ''}`)
    for (const d of newDebt.slice(0, 40)) console.log(`    NEW  ${d}`)
  }
  if (reportMode === 'pretty' && !baseline) {
    console.log('\n  errors (first 40):')
    for (const i of errors.slice(0, 40)) console.log(`    [${(i as { file: string }).file}${i.path}] ${i.code}: ${i.message}`)
  }
}

const failed = baseline && !updateBaseline
  ? newDebt.length > 0 || (strict && deprecations.length > 0)
  : errors.length > 0 || (strict && deprecations.length > 0)
process.exit(failed ? 1 : 0)
