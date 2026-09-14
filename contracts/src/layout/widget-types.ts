// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
/**
 * Widget type vocabulary — guidelines L1. Seeded from the live dispatch code
 * on 2026-07-17 (WidgetFactory.jsx container registry + fuzzy gate,
 * FieldComponent.jsx exact matches + substring cascade) and a full scan of
 * Gui_Frames (477 files, 157 distinct `type` strings). In Phase 2 this
 * becomes GENERATED from the typed widget registry; until then it documents
 * what actually renders vs. what falls to the dashed fallback box.
 */

/** Exact container registry (WidgetFactory.jsx COMPONENT_REGISTRY). */
export const CONTAINER_TYPES = [
  'OcaBin',
  'OcaBlock',
  'OcaArray',
  'OcaCollapsibleBlock',
  'OcaNotebook',
  'OcaSplit',
  'OcaTable',
  // 'Sampler' / 'AudioEditor' / 'Sequencer' were listed here until 2026-08-28.
  // WidgetFactory.jsx dropped them from COMPONENT_REGISTRY on 2026-07-18 and
  // this list did not follow, so for six weeks the validator called a type
  // VALID that the renderer draws as the dashed fallback box — the vocabulary
  // and the registry disagreeing in the one direction that cannot be seen from
  // either file alone. They are in RETIRED_WIDGET_TYPES below.
  // Both were missing here on 2026-08-27: KomandAutoBuilder had been in
  // COMPONENT_REGISTRY all along, and Scanalyzer was added to it the same day
  // (its .jsx shipped in index.html but nothing dispatched to it). This list
  // mirrors the registry — a type belongs in both places or neither.
  'KomandAutoBuilder',
  'Scanalyzer',
] as const
export type ContainerType = (typeof CONTAINER_TYPES)[number]

/** Exact leaf matches in FieldComponent.jsx (type === '...'). */
export const EXACT_LEAF_TYPES = new Set([
  'AnimationDisplay', '_AudioAnalyzerDemo', '_AudioDynamics', '_BarGraph', '_Checkbox',
  '_CMDP_Editor', '_CMDPEditor', '_DataJsonTree', 'DynamicBarGraph', 'DynamicGraph',
  '_DynamicsEnvelope', '_DynamicsPresets', '_Equalization', '_FaderWithBarGraph',
  '_GCA', 'GCA', '_GuiDropDownOption', '_GuiImage', '_GuiLabel',
  '_Horizontal_with_dial_Value', '_Listbox', '_Meter', '_Meter_Knob_With_Vu_Meter',
  '_MidiMessageLog', 'panel', 'Panel', 'plot_widget', '_ProgressBar', 'ProgressBar',
  'ProtocolConfigDisplay', '_Radar', '_Reverb', 'screw', 'Screw', 'SelectorSwitch',
  '_SliderValue', '_SmartFader', '_SmartIncDec', '_SmartInput', '_SmartLight',
  '_SmartList', '_SmartMeter', '_SmartNav', '_SmartProgress', 'Spacer', '_TextInput',
  'OcaTextInput',
  // Added 2026-08-28 (PLAN-18.05 step 3). FieldComponent.jsx:390 dispatches
  // `CrossMatrix` to window.CrossMatrix, CrossMatrix.jsx:166 sets that global,
  // and it ships in index.html:134 and apkos-frame-host.html:80 — so it RENDERS
  // and this file was calling it `unknown`. That is the Scanalyzer/
  // KomandAutoBuilder omission of 2026-08-27 for the third time, and it is the
  // likeliest reason the widget has zero declarations across 357 frames: the
  // validator said error to a widget that works. `LinkGang` and `MidiKeyboard`
  // reach 'leaf' through the substring cascade ('link', 'keyboard') and `GCA` is
  // listed above, so CrossMatrix was the only one of the four unreachable.
  'CrossMatrix',
  // Added 2026-09-07 with the widget. FieldComponent.jsx dispatches `clockSync`
  // to window.ClockSync, widgetDispatch.js declares the type, ClockSync.jsx sets
  // that global and both shells load it — the fourth time this list has had to
  // follow a widget that already renders. `check.sh clocksync` is the lane that
  // now holds the whole vocabulary together, this entry included.
  '_ClockSync', 'ClockSync',
])

/** FieldComponent.jsx substring cascade (first match wins), lowercase. */
export const LEAF_SUBSTRINGS = [
  'actuator', 'animation', 'bargraph', 'break_line', 'breakline', 'button', 'checkbox',
  'cmdp', 'composite', 'dial_value', 'directional', 'dropdown', 'dual', 'fader',
  'ganged', 'graph', 'highvis', 'image', 'image_display', 'inc_dec', 'incdec',
  'indicator', 'json', 'keyboard', 'knob', 'label', 'link', 'listbox', 'ltp', 'mdp',
  'meter', 'midi', 'needle', 'picture', 'progress', 'protocolconfig', 'radar',
  'separator', 'slider', 'status_light', 'table', 'toggle', 'toggler', 'trapezoid',
  'value', 'vu', 'wink',
  // WidgetFactory gate extras
  'selector', 'plot', 'panel', 'screw',
] as const

/**
 * The v0 widget generation the current renderer no longer speaks natively
 * (flattened via compatibility shims; `_GuiValue` is the legacy
 * discovered-frame variant — Phase 1 §2.3 marks it deprecated by name).
 */
export const LEGACY_WIDGET_TYPES = new Set(['_GuiValue'])

/**
 * Types that USED to render and deliberately no longer do. Distinct from
 * `unknown` (never existed — probably a typo) and from `legacy` (still
 * renders, via a shim): a retired type names a capability that was removed on
 * a date, so the validator can say WHICH removal a frame is standing on
 * instead of shrugging at an unrecognised string.
 *
 * A retired type is an ERROR, not a deprecation. It does not render — the
 * frame draws the dashed fallback box — so a frame declaring one is broken
 * today, and the only reason it was silent is that this file used to affirm
 * the three names below.
 */
export const RETIRED_WIDGET_TYPES = new Map<string, string>([
  ['Sampler', 'removed 2026-07-18 with the Sampler feature (WidgetFactory.jsx:59)'],
  ['AudioEditor', 'removed 2026-07-18 with the Sampler feature (WidgetFactory.jsx:59)'],
  ['Sequencer', 'removed 2026-07-18 with the Sampler feature (WidgetFactory.jsx:59)'],
])

export type WidgetTypeClass =
  | 'container'
  | 'leaf' // renders via FieldComponent (exact, substring, or `_` convention)
  | 'legacy' // renders, but is a named deprecation (_GuiValue)
  | 'retired' // rendered once, removed on a known date — dashed box, loud error
  | 'data-model' // AES70/data-set string living in the panel tree — relocate (guidelines §8)
  | 'unknown' // falls to the dashed fallback box — loud error

/** One classification rule set for the validate CLI, the editor, and Phase 2's registry. */
export function classifyWidgetType(type: string): WidgetTypeClass {
  // Retired is checked FIRST and on purpose: if a name is ever re-added to the
  // registry lists above without being taken out of the retirement map, the
  // contradiction should surface as a failing test here rather than as a type
  // that quietly starts validating again.
  if (RETIRED_WIDGET_TYPES.has(type)) return 'retired'
  if ((CONTAINER_TYPES as readonly string[]).includes(type)) return 'container'
  if (LEGACY_WIDGET_TYPES.has(type)) return 'legacy'
  if (EXACT_LEAF_TYPES.has(type)) return 'leaf'
  const lower = type.toLowerCase()
  if (LEAF_SUBSTRINGS.some((s) => lower.includes(s))) return 'leaf'
  if (type.startsWith('_')) return 'leaf' // WidgetFactory gate: any `_` type reaches FieldComponent
  if (type.startsWith('Oca')) return 'data-model'
  return 'unknown'
}
