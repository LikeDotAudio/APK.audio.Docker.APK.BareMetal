// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
import { describe, expect, it } from 'vitest'

import { findOrderCollisions, parseFolderName } from './folder-grammar.js'
import { validateLayoutDocument } from './node.js'
import { CONTAINER_TYPES, EXACT_LEAF_TYPES, RETIRED_WIDGET_TYPES, classifyWidgetType } from './widget-types.js'
import { KomandBindingSchema, lintKomandBinding } from './komand-binding.js'
import { KomandIncomingMessageSchema } from '../komand/verbs.js'

describe('classifyWidgetType', () => {
  it.each([
    ['OcaBin', 'container'],
    ['OcaBlock', 'container'],
    ['_SmartKnob', 'leaf'],
    ['SelectorSwitch', 'leaf'],
    ['OcaTextInput', 'leaf'],
    ['Spacer', 'leaf'],
    ['_GuiValue', 'legacy'],
    ['OcaMap<OcaONo, OcaList<OcaMediaClockRate>>', 'data-model'],
    ['OcaProperty', 'data-model'],
    ['tv', 'unknown'],
    ['Sampler', 'retired'],
    ['AudioEditor', 'retired'],
    ['Sequencer', 'retired'],
    // The four PLAN-18.05 found declared zero times. All four have a .jsx and
    // all four must classify as renderable, or a zero count means "the
    // validator forbade it" rather than "nothing needed one".
    ['CrossMatrix', 'leaf'],
    ['LinkGang', 'leaf'],
    ['MidiKeyboard', 'leaf'],
    ['GCA', 'leaf'],
  ] as const)('%s → %s', (type, expected) => {
    expect(classifyWidgetType(type)).toBe(expected)
  })

  // The defect this guards against is the one that actually happened:
  // WidgetFactory.jsx dropped the three Sampler types on 2026-07-18 and
  // CONTAINER_TYPES kept affirming them until 2026-08-28. A name cannot be
  // both retired and renderable, and nothing but a test says so.
  it('no retired type is also claimed as renderable', () => {
    for (const type of RETIRED_WIDGET_TYPES.keys()) {
      expect(CONTAINER_TYPES as readonly string[]).not.toContain(type)
      expect(EXACT_LEAF_TYPES.has(type)).toBe(false)
    }
  })

  it('every retired type explains itself', () => {
    for (const [type, why] of RETIRED_WIDGET_TYPES) {
      expect(why, `${type} must say when and why it went`).toMatch(/removed \d{4}-\d{2}-\d{2}/)
    }
  })
})

describe('validateLayoutDocument', () => {
  const strictLeaf = {
    type: '_SmartKnob',
    label: { active: { text: { En: 'Freq' } } },
    domain: { units: 'Hz', primary: { min: 0, max: 100 } },
    komand_handler: { enable: true, komand_type: 'set', sub_path: 'freq', command: 'SetCenter', input_name: 'hz_value', converter: 'mhz_to_hz' },
  }

  it('strict-valid node produces zero issues', () => {
    expect(validateLayoutDocument({ Panel: { type: 'OcaBlock', fields: { k: strictLeaf } } })).toEqual([])
  })

  it('names legacy flat keys as deprecations', () => {
    const issues = validateLayoutDocument({ type: '_SmartKnob', min: 0, max: 10, label_active: 'On' })
    const codes = issues.map((i) => i.code).sort()
    expect(codes).toEqual(['legacy-flat-key:label_active', 'legacy-flat-key:max', 'legacy-flat-key:min'])
    expect(issues.every((i) => i.level === 'deprecation')).toBe(true)
  })

  it('dead keys are errors even in legacy mode', () => {
    const issues = validateLayoutDocument({ type: '_GuiValue', subscribe: 'x' })
    expect(issues.find((i) => i.code === 'dead-key:subscribe')?.level).toBe('error')
    expect(issues.find((i) => i.code === 'legacy-widget-type')?.level).toBe('deprecation')
  })

  it('retired widget types are errors that name the removal', () => {
    const issues = validateLayoutDocument({ type: 'Sampler' })
    expect(issues[0]).toMatchObject({
      level: 'error',
      code: 'retired-widget-type',
      message: expect.stringContaining('removed 2026-07-18'),
    })
  })

  it('unknown widget types are loud errors', () => {
    const issues = validateLayoutDocument({ type: 'FluxCapacitor' })
    expect(issues).toHaveLength(1)
    expect(issues[0]).toMatchObject({ level: 'error', code: 'unknown-widget-type' })
  })

  describe('a `type` inside a property bag is not a widget type', () => {
    // The measured case: screws.json declares four Screw leaves whose head
    // style lives at cosmetics.screw.type, and the walker read `fillister` and
    // `countersunk` as four unknown widgets on a panel that renders correctly.
    // Screw.jsx reads exactly that path (`node?.cosmetics?.screw`).
    it('does not read a screw head style as a widget dispatch', () => {
      expect(
        validateLayoutDocument({
          type: 'Screw',
          cosmetics: { screw: { size_px: 40, type: 'fillister', finish: 'chrome', angle: 0 } },
        }),
      ).toEqual([])
    })

    it('still walks a field that happens to be NAMED like a property bag', () => {
      // The skip is gated on the OWNER carrying a string `type`. A `fields` map
      // does not, so a leaf called `cosmetics` is a leaf, and a broken one is
      // still reported.
      const issues = validateLayoutDocument({
        Panel: { type: 'OcaBlock', fields: { cosmetics: { type: 'FluxCapacitor' } } },
      })
      expect(issues).toHaveLength(1)
      expect(issues[0]).toMatchObject({ code: 'unknown-widget-type', path: '/Panel/fields/cosmetics' })
    })
  })

  it('topic overrides must parse (catches APK.audio casing)', () => {
    const issues = validateLayoutDocument({ type: '_GuiLabel', topic: 'APK.audio/Fleet/Status' })
    expect(issues[0]).toMatchObject({ level: 'error', code: 'invalid-topic-override' })
    const legacy = validateLayoutDocument({ type: '_GuiLabel', topic: 'APK.audio/System/Protocols/komand/monitor/in' })
    expect(legacy[0]).toMatchObject({ level: 'deprecation', code: 'legacy-topic-override' })
  })

  describe('an OcaArray blueprint is validated as the instances it mounts', () => {
    // `System/Agents/{agent}` is the family under test on purpose: it runs the
    // segment charset over its last hop, so substitution is what decides the
    // verdict. The `Gui` family accepts any tail, and a test written on it
    // would pass whether or not the token was ever expanded.
    const arrayDoc = (blueprintTopic: string, data: unknown[]) => ({
      type: 'OcaArray',
      blueprint: { type: '_CustomFader', topic: blueprintTopic },
      data,
    })

    it('substitutes {{token}} from data rather than reading braces as a segment', () => {
      const issues = validateLayoutDocument(
        arrayDoc('APK.audio/System/Agents/{{deliverable}}', [
          { id: 'ch1', deliverable: 'backend-comprotocols' },
          { id: 'ch2', deliverable: 'backend-core' },
        ]),
      )
      expect(issues).toEqual([])
    })

    it('reports one issue per defect, not one per data entry', () => {
      const issues = validateLayoutDocument(
        arrayDoc('APK.audio/Fleet/{{deliverable}}/Status', [
          { deliverable: 'one' },
          { deliverable: 'two' },
          { deliverable: 'three' },
        ]),
      )
      expect(issues).toHaveLength(1)
      expect(issues[0]).toMatchObject({ level: 'error', code: 'invalid-topic-override' })
    })

    it('catches a data entry whose token value breaks the grammar', () => {
      const issues = validateLayoutDocument(
        arrayDoc('APK.audio/System/Agents/{{deliverable}}', [
          { deliverable: 'backend-core' },
          { deliverable: 'has a space' },
        ]),
      )
      expect(issues).toHaveLength(1)
      expect(issues[0]).toMatchObject({ level: 'error', code: 'invalid-topic-override' })
      expect(issues[0]?.message).toContain('has a space')
    })

    it('a token no data entry resolves stays literal and still fails', () => {
      const issues = validateLayoutDocument(
        arrayDoc('APK.audio/System/Agents/{{delivrable}}', [{ deliverable: 'backend-core' }]),
      )
      expect(issues[0]).toMatchObject({ level: 'error', code: 'invalid-topic-override' })
    })

    it('falls back to the raw walk when there is no data to expand against', () => {
      const issues = validateLayoutDocument(arrayDoc('APK.audio/System/Agents/{{deliverable}}', []))
      expect(issues[0]).toMatchObject({ level: 'error', code: 'invalid-topic-override' })
    })
  })

  it('nested pillar min/max are NOT flagged', () => {
    expect(validateLayoutDocument({ type: '_SmartKnob', domain: { min: 0, max: 10, primary: { min: 0 } } })).toEqual([])
  })
})

describe('KomandBindingSchema (L3)', () => {
  it('set without input_name fails', () => {
    const r = KomandBindingSchema.safeParse({ enable: true, komand_type: 'set', sub_path: 'x', command: 'C' })
    expect(r.success).toBe(false)
  })
  it('nab without input_name is fine', () => {
    const r = KomandBindingSchema.safeParse({ enable: true, komand_type: 'nab', sub_path: 'x', command: 'C' })
    expect(r.success).toBe(true)
  })
  it('lint names converters the agent does not implement', () => {
    expect(lintKomandBinding({ converter: 'bool_to_int' })[0]).toMatch(/unknown to the KOMAND agent/)
    expect(lintKomandBinding({ converter: 'mhz_to_hz' })).toEqual([])
  })
})

describe('KomandIncomingMessageSchema (Y7 wire shape)', () => {
  it('defaults every field like the agent serde does', () => {
    const msg = KomandIncomingMessageSchema.parse({ komand_handler: { enable: true, komand_type: 'set' } })
    expect(msg.komand_handler).toMatchObject({ enable: true, komand_type: 'set', command: '', input_name: '' })
  })
})

describe('folder grammar (L4)', () => {
  it.each([
    ['0_Spectrum', { order: 0, base: 'Spectrum', geometry: false }],
    ['left_50', { base: 'left_50', geometry: true }],
    ['Window_1', { base: 'Window_1', geometry: true }],
    ['Channel_1', { base: 'Channel_1', geometry: false }],
    ['42', { geometry: true }],
  ])('%s', (name, expected) => {
    expect(parseFolderName(name)).toMatchObject(expected)
  })

  it('parses split names', () => {
    expect(parseFolderName('left_50').split).toEqual({ direction: 'left', percent: 50 })
    expect(parseFolderName('top_100').split).toEqual({ direction: 'top', percent: 100 })
  })

  it('finds the 4_DMM/4_Load collision', () => {
    expect(findOrderCollisions(['4_DMM_KOMAND', '4_Load_KOMAND', '1_Spectrum_KOMAND'])).toEqual([
      { order: 4, names: ['4_DMM_KOMAND', '4_Load_KOMAND'] },
    ])
  })
})
