// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
/**
 * Layout document validation — guidelines L1/L2/L5. Two modes in one walker:
 * every finding is an issue with a level; `strict` mode treats deprecations
 * as failures (the Phase 2 editor save-gate), `legacy` mode (the CLI default)
 * reports them BY NAME — the day-one counts ARE the technical-debt inventory.
 *
 * The walker is deliberately tolerant-reader shaped: unknown keys are fine
 * (that is policy), only *known-legacy* and *known-dead* keys are flagged,
 * plus structural errors the renderer would trip on.
 */
import { Topics } from '../topics/builders.js'
import { classifyWidgetType, RETIRED_WIDGET_TYPES } from './widget-types.js'
import { KomandBindingSchema, lintKomandBinding } from './komand-binding.js'

export type LayoutIssueLevel = 'error' | 'deprecation'

export interface LayoutIssue {
  level: LayoutIssueLevel
  /** stable machine code — the ratchet baseline keys on (file, code, path) */
  code: string
  /** JSON-pointer-ish location inside the document */
  path: string
  message: string
}

/** v40 flat keys the renderer only accepts via compatibility shims (FieldComponent.jsx:16-66). */
const LEGACY_FLAT_KEYS = ['min', 'max', 'value_default', 'units', 'step', 'label_active', 'label_inactive'] as const

/** Keys NOTHING reads — errors even in legacy mode (guidelines L2). */
const DEAD_KEYS = ['subscribe', 'widget_type'] as const

/**
 * Every key whose value IS a topic. `stream`, `sub`, `topic_publish_path` and
 * `topic_trigger` were missing: a census of the panel tree found 56 topic
 * values living under them, none of which any rule had ever read.
 */
const TOPIC_OVERRIDE_KEYS = ['topic', 'shared_topic', 'stream', 'sub', 'topic_publish_path', 'topic_trigger'] as const

/**
 * Keys on a WIDGET node whose value is a PROPERTY BAG, not a child node.
 *
 * The walker is deliberately structure-blind — "the renderer walks whatever it
 * finds, so we do too" — and that is right for containers, whose child maps are
 * named by the panel author. It is wrong for a styling group, because a styling
 * group is allowed to have a key called `type` that means something else
 * entirely. `5_Samples/8_Panels/0_Screws/screws.json` is the proof:
 *
 *     "cosmetics": { "screw": { "size_px": 40, "type": "fillister", … } }
 *
 * `fillister` and `countersunk` are HEAD STYLES read by `Screw.jsx`
 * (`node?.cosmetics?.screw`). They were reported as four `unknown-widget-type`
 * errors — a widget dispatch that is never asked for them, on a panel that
 * renders correctly. PLAN-692.01 measured the same fault in the cascade census.
 *
 * The list is the editor's own: `editorWYSIWYG/Constants/composite_schemas.jsx`
 * declares `PROPERTY_BAG_KEYS` as `KEEP` (the top-level groups that are styling
 * surface rather than structure) plus `SUB_CONFIG_KEYS` (the embedded
 * sub-configs). Take a new bag name from there, not from this file.
 *
 * This copy is HELD to it: `.apk.scripts/check_property_bag_parity.mjs`
 * (`check.sh propbag`) lifts both declarations and fails on a name in one and
 * not the other, in either direction. Before that lane the two had already
 * drifted -- `knob_config` was here and in neither of the editor's lists.
 * PLAN-824.01.
 *
 * The skip is gated on the OWNER having a string `type`: these names are only
 * property bags when they hang off a widget node. A field legitimately NAMED
 * `scale` lives under `fields`, whose parent map carries no `type`, so it is
 * still walked as the node it is.
 */
const PROPERTY_BAG_KEYS = new Set([
  'cosmetics', 'style', 'readout', 'interaction', 'dynamics', 'scale', 'styling', 'pointer', 'style_flags',
  'dial_config', 'fader_config', 'knob_config', 'value_config',
])

function isPlainObject(v: unknown): v is Record<string, unknown> {
  return typeof v === 'object' && v !== null && !Array.isArray(v)
}

/**
 * Validate one parsed panel document. Returns every issue found; empty array
 * means strict-valid. Root shape rule (LoaderOrchestrator.jsx:45): a document
 * is EITHER a single node (root has string `type`) or a map of named nodes.
 */
export function validateLayoutDocument(doc: unknown): LayoutIssue[] {
  const issues: LayoutIssue[] = []
  if (!isPlainObject(doc)) {
    issues.push({ level: 'error', code: 'root-not-object', path: '', message: 'document root must be an object' })
    return issues
  }
  if (typeof doc['type'] === 'string') {
    walkNode(doc, '', issues)
  } else {
    for (const [key, node] of Object.entries(doc)) {
      if (isPlainObject(node)) walkNode(node, `/${key}`, issues)
      else if (key !== '$comment') {
        issues.push({ level: 'error', code: 'root-entry-not-node', path: `/${key}`, message: 'top-level entry is not a node object' })
      }
    }
  }
  return issues
}

function walkNode(node: Record<string, unknown>, path: string, issues: LayoutIssue[]): void {
  const type = node['type']
  // Every per-node check is gated on the node being a WIDGET node (string
  // `type`): pillar sub-objects like domain/{min,max} are the accepted nested
  // form, not legacy flat keys, and must not be re-flagged during descent.
  if (typeof type === 'string') {
    switch (classifyWidgetType(type)) {
      case 'legacy':
        issues.push({ level: 'deprecation', code: 'legacy-widget-type', path, message: `legacy widget type "${type}" (v0 discovered-frame schema)` })
        break
      case 'data-model':
        issues.push({ level: 'deprecation', code: 'data-model-type', path, message: `data-model type "${type}" living in the panel tree — needs a data-set schema or relocation` })
        break
      case 'retired':
        issues.push({ level: 'error', code: 'retired-widget-type', path, message: `retired widget type "${type}" — ${RETIRED_WIDGET_TYPES.get(type)}; renders as the dashed fallback box` })
        break
      case 'unknown':
        issues.push({ level: 'error', code: 'unknown-widget-type', path, message: `unknown widget type "${type}" — renders as the dashed fallback box` })
        break
      default:
        break
    }

    for (const key of LEGACY_FLAT_KEYS) {
      if (key in node) {
        issues.push({ level: 'deprecation', code: `legacy-flat-key:${key}`, path, message: `flat "${key}" — v41 shape nests it under domain/value/label pillars` })
      }
    }
    for (const key of DEAD_KEYS) {
      if (key in node) {
        issues.push({ level: 'error', code: `dead-key:${key}`, path, message: `"${key}" is read by nothing — remove it` })
      }
    }

    // Old third-generation label form from build_discovered_gui.py. NOTE:
    // plain `label:{En:...}` is a legitimate CURRENT form for group titles
    // (FieldComponent.jsx: "without disturbing a plain `label` group title"),
    // so this only fires on the legacy widget generation, where it marks the
    // discovered-frame schema.
    const label = node['label']
    if (
      classifyWidgetType(type) === 'legacy' &&
      isPlainObject(label) && !('active' in label) && !('inactive' in label) && ('En' in label)
    ) {
      issues.push({ level: 'deprecation', code: 'legacy-label-form', path: `${path}/label`, message: 'label:{En:...} on a legacy widget — v41 uses label.active/.inactive pillars' })
    }

    // L3: the binding block, schema + lints.
    const komand = node['komand_handler']
    if (isPlainObject(komand)) {
      const res = KomandBindingSchema.safeParse(komand)
      if (!res.success) {
        for (const issue of res.error.issues) {
          issues.push({ level: 'error', code: 'komand-binding-invalid', path: `${path}/komand_handler/${issue.path.join('/')}`, message: issue.message })
        }
      }
      for (const note of lintKomandBinding(komand)) {
        issues.push({ level: 'deprecation', code: 'komand-binding-lint', path: `${path}/komand_handler`, message: note })
      }
    }
  }

  // L5: explicit topic overrides must parse against the grammar.
  //
  // NOT gated on the node being a widget node. This check used to live inside
  // the `typeof type === 'string'` block above, and a table row carries no
  // `type` — so every topic in an OcaTable's `data` was traversed and then
  // silently skipped. A census put the hole at 538 of 791 topic values in the
  // panel tree, i.e. the grammar was unenforced on two thirds of the topics
  // that exist. PLAN-12.01 read this as "the validator never walks table
  // data"; it does walk it, and then declines to look. Same blind spot,
  // different cause, and the cause is the fix.
  for (const key of TOPIC_OVERRIDE_KEYS) {
    const t = node[key]
    if (typeof t === 'string' && t !== '') {
      const parsed = Topics.parse(t)
      if (parsed.kind === 'unknown') {
        issues.push({ level: 'error', code: 'invalid-topic-override', path: `${path}/${key}`, message: `"${t}" does not parse against the topic grammar` })
      } else if (parsed.kind === 'legacy') {
        issues.push({ level: 'deprecation', code: 'legacy-topic-override', path: `${path}/${key}`, message: `"${t}" targets the ${parsed.family} legacy namespace` })
      }
    }
  }

  // Recurse — containers keep children under blocks/fields/tabs/panels maps,
  // but the renderer walks whatever it finds, so we do too.
  //
  // An OcaArray's `blueprint` is the exception: it is a TEMPLATE, not a node
  // the renderer ever mounts as written. OcaArray.jsx substitutes `{{token}}`
  // from each `data` entry and mounts one instance per entry, so a blueprint
  // topic is only a topic after substitution — validating the raw text reads
  // `Strip/{{deliverable}}/LevelDb` as a segment containing braces and calls a
  // correct panel invalid. Expanding it here checks what actually reaches the
  // broker, once per entry, which is strictly more than the raw walk saw: a
  // `data` row whose token value breaks the grammar is now an error too.
  const blueprintIssues = walkArrayBlueprint(node, path)
  if (blueprintIssues) issues.push(...blueprintIssues)

  const isWidgetNode = typeof node['type'] === 'string'
  for (const [key, value] of Object.entries(node)) {
    if (key === 'komand_handler') continue
    if (key === 'blueprint' && blueprintIssues) continue
    if (isWidgetNode && PROPERTY_BAG_KEYS.has(key)) continue
    if (isPlainObject(value)) {
      // only descend into subtrees that can contain nodes
      walkNode(value, `${path}/${key}`, issues)
    } else if (Array.isArray(value)) {
      value.forEach((item, i) => {
        if (isPlainObject(item)) walkNode(item, `${path}/${key}[${i}]`, issues)
      })
    }
  }
}

/**
 * `{{token}}` substitution, transcribed from `OcaArray.jsx`'s `substitute` —
 * same regex, same lookup, same localized-object rule, same decision to LEAVE
 * an unresolved token in place rather than blank it. That last one is why an
 * expanded blueprint still catches a typo'd token: `{{delivrable}}` survives
 * substitution unchanged and fails the grammar exactly as it should.
 *
 * `En` is the lang because it is `OcaArray`'s own default (`useMqttLang`), and
 * a topic that differs by display language would be a defect in the panel.
 */
function substituteTokens(text: string, item: Record<string, unknown>): string {
  return text.replace(/\{\{(\w+)\}\}/g, (whole, key: string) => {
    let value = item[key]
    if (isPlainObject(value)) value = value['En'] ?? ''
    return value !== undefined && value !== null ? String(value) : whole
  })
}

/** Deep-substitute every string in a blueprint against one `data` entry. */
function expandBlueprint(template: unknown, item: Record<string, unknown>): unknown {
  if (typeof template === 'string') return substituteTokens(template, item)
  if (Array.isArray(template)) return template.map((entry) => expandBlueprint(entry, item))
  if (isPlainObject(template)) {
    const out: Record<string, unknown> = {}
    for (const [key, value] of Object.entries(template)) out[key] = expandBlueprint(value, item)
    return out
  }
  return template
}

/**
 * Validate an OcaArray's blueprint as the N instances the renderer mounts.
 *
 * Returns `null` when this is not an expandable array — no `blueprint`, or no
 * `data` to expand against — and the caller then walks the subtree raw. That
 * fallback is deliberate: a template with nothing to substitute from renders
 * its braces literally, so flagging it is right.
 *
 * Issues are deduped on the ratchet's own key (code, path, message). Eight
 * channels sharing one blueprint are one defect, not eight, and the baseline
 * would otherwise move every time a channel is added.
 */
function walkArrayBlueprint(node: Record<string, unknown>, path: string): LayoutIssue[] | null {
  if (node['type'] !== 'OcaArray') return null
  const blueprint = node['blueprint']
  const data = node['data']
  if (!isPlainObject(blueprint) || !Array.isArray(data)) return null
  const entries = data.filter(isPlainObject)
  if (entries.length === 0) return null

  const deduped = new Map<string, LayoutIssue>()
  for (const entry of entries) {
    const expanded = expandBlueprint(blueprint, entry)
    if (!isPlainObject(expanded)) continue
    const found: LayoutIssue[] = []
    walkNode(expanded, `${path}/blueprint`, found)
    for (const issue of found) {
      // The ratchet's key is (file, code, path) and the dedupe must match it:
      // the MESSAGE quotes the substituted topic, so keying on it would emit
      // one finding per data entry and move the baseline on every new channel.
      const key = `${issue.code}|${issue.path}`
      if (!deduped.has(key)) deduped.set(key, issue)
    }
  }
  return [...deduped.values()]
}

/** Phase 2 editor save-gate: strict mode — no errors AND no deprecations. */
export function isStrictValid(doc: unknown): boolean {
  return validateLayoutDocument(doc).length === 0
}
