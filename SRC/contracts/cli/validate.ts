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
import { spawnSync } from 'node:child_process'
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
const GUI_ROOT = roots[0] ?? join(REPO_ROOT, 'APK:DOCKERS/APK:audio:WebPortal/SRC/APK:FrontEnd/Gui_Frames')
const BACKEND_ROOT = BAREMETAL_ROOT
const KOMAND_SUBTREE = join(GUI_ROOT, '5_Protocols/10_Komand')

const reports: FileReport[] = []
const treeIssues: LayoutIssue[] = []

function push(file: string, issues: LayoutIssue[]) {
  if (issues.length) reports.push({ file, issues })
}

// ---------------------------------------------------------------- walkers

// TRACKED trees that are generated anyway, keyed by path relative to GUI_ROOT.
//
// This list used to be the ONLY defence against generated output, and it was a
// hand-kept second copy of an answer `.gitignore` already gives. Three trees
// were appended to it one at a time -- `0_discovered` (PLAN-12.04),
// `1_Instruments/left_100`, `7_Device_Consoles` (PLAN-15.01) -- each after the
// same failure: a bench that had run a scan produced findings a fresh checkout
// cannot produce, so they could never be baselined away and the ratchet failed
// locally and nowhere else. `6_Capture_Points` and `7_Captures` were the fourth
// and fifth instance (PLAN-678.01), and by then the shape of the fix was not in
// doubt: ASK GIT. `ignoredTrees()` below does, so ignoring a tree is now the
// only act needed to keep it out of the ratchet.
//
// What is left here is the residue git cannot answer: trees that ARE tracked
// (394 and 180 files respectively) and are still written by a builder rather
// than authored by hand -- `instruments.rs` and the orchestrator restamp both
// per discovered device, so their paths and ordering prefixes change with
// whatever is plugged into the bench. `0_discovered` left this list on
// 2026-09-07: it is gitignored, so git now names it and this file need not.
const GENERATED_TREES = new Set(['1_Instruments/left_100', '7_Device_Consoles'])

/**
 * Every directory under GUI_ROOT that git's ignore rules exclude, as paths
 * relative to GUI_ROOT.
 *
 * Level-by-level so one `git check-ignore` answers a whole depth at once and an
 * ignored tree is never descended into: eight spawns for the panel tree rather
 * than one per directory. Every path goes over as `./<path>` because a pathspec
 * beginning `:` is MAGIC to git and a panel folder is free to be named
 * anything; `--literal-pathspecs`, the obvious answer, is one this command
 * rejects outright ("pathspec magic not supported by this command: 'literal'").
 * git echoes each path back exactly as it was given, so the prefix comes off
 * again on the way in.
 *
 * INDEX-AWARE ON PURPOSE (no `--no-index`): git does not call a TRACKED path
 * ignored even when a pattern matches it, which is exactly the rule this
 * validator wants -- tracked means somebody authored it, and authored UI is
 * this validator's business whatever `.gitignore` says.
 */
function ignoredTrees(root: string): Set<string> | null {
  const ignored = new Set<string>()
  let frontier = ['']
  while (frontier.length) {
    const candidates: string[] = []
    for (const rel of frontier) {
      const dir = rel ? join(root, rel) : root
      let entries: string[]
      try {
        entries = readdirSync(dir)
      } catch {
        continue
      }
      for (const e of entries) {
        try {
          if (!statSync(join(dir, e)).isDirectory()) continue
        } catch {
          continue
        }
        candidates.push(rel ? `${rel}/${e}` : e)
      }
    }
    if (!candidates.length) break
    const res = spawnSync('git', ['check-ignore', '-z', '--stdin'], {
      cwd: root,
      input: candidates.map((c) => `./${c}`).join('\0'),
      encoding: 'utf8',
      maxBuffer: 64 * 1024 * 1024,
    })
    // 0 = something is ignored, 1 = nothing is. Anything else (128, a missing
    // binary, a signal) means git did not answer and the caller must not
    // pretend the answer was "nothing".
    if (res.error || res.status === null || res.status > 1) return null
    const hits = new Set(
      (res.stdout ?? '').split('\0').filter(Boolean).map((p) => p.replace(/^\.\//, '')),
    )
    for (const h of hits) ignored.add(h)
    frontier = candidates.filter((c) => !hits.has(c))
  }
  return ignored
}

const IGNORED_TREES = ignoredTrees(GUI_ROOT)
if (!IGNORED_TREES) {
  // The same refusal the unreadable baseline gets below, for the same reason: a
  // walk that cannot tell generated output from authored UI reports findings CI
  // can never reproduce, and passing quietly is how that went unnoticed five
  // times. There is no second copy of `.gitignore` here to fall back to.
  console.error(`apkaudio-validate: git could not be asked which trees are ignored, so this walk`)
  console.error(`cannot tell generated output from authored UI and proves nothing.`)
  console.error(`  root: ${GUI_ROOT}`)
  console.error(`Run it inside the checkout, with git on PATH. Refusing to pass.`)
  process.exit(2)
}

/** Skipped by BOTH walkers: gitignored (git's answer) or tracked-but-generated. */
function isSkippedTree(rel: string): boolean {
  return GENERATED_TREES.has(rel) || IGNORED_TREES!.has(rel)
}

// `rel` is always relative to GUI_ROOT, whatever directory the walk starts in:
// the skip set is keyed that way, and a caller starting mid-tree (the KOMAND
// subtree) would otherwise compare a sub-path against root-relative names.
function* jsonFiles(dir: string, rel = ''): Generator<string> {
  for (const e of readdirSync(dir).sort()) {
    const childRel = rel ? `${rel}/${e}` : e
    if (isSkippedTree(childRel)) continue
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
  if (isSkippedTree(relative(GUI_ROOT, dir))) return
  const entries = readdirSync(dir).sort()
  // Excluded from the CHILD LIST, not merely from the recursion: a generated
  // tree still occupies an ordering prefix in its parent, so skipping only the
  // descent left `7_Device_Consoles` colliding with `7_Captures` at the GUI
  // root. The collision was real on a bench and impossible in CI, which is the
  // one shape of finding the ratchet can never hold.
  const dirs = entries.filter(
    (e) => statSync(join(dir, e)).isDirectory() && !isSkippedTree(relative(GUI_ROOT, join(dir, e))),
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
    files = [...jsonFiles(KOMAND_SUBTREE, relative(GUI_ROOT, KOMAND_SUBTREE))]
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
