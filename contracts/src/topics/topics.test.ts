// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
/**
 * Vector-driven suite: every case comes from ../../vectors/topics.json, the
 * language-neutral contract shared with contracts/rust. Add cases THERE, not
 * here — a vector added on one side fails the other side's CI until
 * implemented.
 */
import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

import { describe, expect, it } from 'vitest'

import { countersTopic, countersWildcard } from '../agent-counters.js'
import { Topics } from './builders.js'
import { guiPrefixFromPanelPath } from './gui-path.js'

interface BuildVector {
  family: string
  args: Record<string, string | string[]>
  topic?: string
  why?: string
}
interface ParseVector {
  topic: string
  parsed: Record<string, unknown>
}
interface GuiVector {
  filePath: string
  topic: string
}
interface Vectors {
  build: BuildVector[]
  buildInvalid: BuildVector[]
  parse: ParseVector[]
  guiFromPanelPath: GuiVector[]
}

const vectorsPath = join(dirname(fileURLToPath(import.meta.url)), '../../vectors/topics.json')
const vectors = JSON.parse(readFileSync(vectorsPath, 'utf8')) as Vectors

function build(family: string, rawArgs: Record<string, string | string[]>): string {
  // `tests`, `repositoryManager`, `protocols` and the three `bareMetal*`
  // families take an array `path`; the rest are flat strings, and each case
  // below picks the one it needs off `rawArgs` rather than off this narrowed view.
  const args = rawArgs as Record<string, string>
  switch (family) {
    case 'webrtcSignal':
      return Topics.webrtc.signal({
        room: args['room'] as string,
        role: args['role'] as Parameters<typeof Topics.webrtc.signal>[0]['role'],
      })
    case 'webrtcSignalWildcard':
      return Topics.webrtc.wildcard(args['room'])
    case 'midiControl':
      return Topics.midi.control({
        device: args['device'] as string,
        channel: args['channel'] as Parameters<typeof Topics.midi.control>[0]['channel'],
        control: args['control'] as string,
      })
    case 'midiWildcard':
      return Topics.midi.wildcard(args['device'])
    case 'timeMark':
      return Topics.timeMark()
    case 'komandClockArmed':
      return Topics.komandClockArmed()
    case 'discovery':
      return Topics.discovery(args as { protocol: string; deviceId: string })
    case 'discoveryWildcard':
      return Topics.discoveryWildcard(args['protocol'])
    case 'guiWildcard':
      return Topics.gui.wildcard()
    case 'guiState':
      return Topics.gui.state({
        stateRoot: args['stateRoot'] as Parameters<typeof Topics.gui.state>[0]['stateRoot'],
        path: (rawArgs['path'] as string[]) ?? [],
      })
    case 'guiStateWildcard':
      return Topics.gui.stateWildcard(args['stateRoot'] as Parameters<typeof Topics.gui.stateWildcard>[0])
    case 'komandCmd':
      return Topics.komand.cmd(args as Parameters<typeof Topics.komand.cmd>[0])
    case 'komandState':
      return Topics.komand.state(args as Parameters<typeof Topics.komand.state>[0])
    case 'komandMonitor':
      return Topics.komand.monitor(args['dir'] as Parameters<typeof Topics.komand.monitor>[0])
    case 'tests':
      return Topics.tests.topic({ suite: args['suite'] as string, path: (rawArgs['path'] as string[]) ?? [] })
    case 'testsPrefix':
      return Topics.tests.prefix(args['suite'] as string)
    case 'testsWildcard':
      return Topics.tests.wildcard(args['suite'])
    case 'agents':
      return Topics.agents.topic(args['agent'] as string)
    case 'agentsWildcard':
      return Topics.agents.wildcard()
    case 'config':
      return Topics.config(args['agent'] as string)
    case 'log':
      return Topics.log(args as Parameters<typeof Topics.log>[0])
    case 'dataMigration':
      return Topics.dataMigration.topic(args as { source: string; key: string })
    case 'dataMigrationWildcard':
      return Topics.dataMigration.wildcard()
    case 'repositoryManager':
      return Topics.repositoryManager.topic((rawArgs['path'] as string[]) ?? [])
    case 'repositoryManagerWildcard':
      return Topics.repositoryManager.wildcard()
    case 'capturePoint':
      return Topics.capturePoints.point(args as { category: string; key: string; terminal: string })
    case 'capturePointSweep':
      return Topics.capturePoints.sweep()
    case 'capturePointPoke':
      return Topics.capturePoints.poke()
    case 'capturePointsWildcard':
      return Topics.capturePoints.wildcard()
    case 'capture':
      return Topics.captures.topic(args as { kind: string; capture: string })
    case 'capturesWildcard':
      return Topics.captures.wildcard()
    case 'protocols':
      return Topics.protocols.topic({ proto: args['proto'] as string, path: (rawArgs['path'] as string[]) ?? [] })
    case 'protocolsScanLog':
      return Topics.protocols.scanLog({ proto: args['proto'] as string })
    case 'protocolsWildcard':
      return Topics.protocols.wildcard()
    case 'fileBrowser':
      return Topics.fileBrowser(args['key'] as string)
    // Minted by agent-counters.ts rather than by Topics: the payload and its
    // topic are one contract, and the family has no parse arm on either side.
    case 'agentCounters':
      return countersTopic(args['agent'] as string)
    case 'agentCountersWildcard':
      return countersWildcard()
    case 'bareMetal':
      return Topics.bareMetal.topic({
        target: args['target'] as Parameters<typeof Topics.bareMetal.topic>[0]['target'],
        path: (rawArgs['path'] as string[]) ?? [],
      })
    case 'bareMetalCommand':
      return Topics.bareMetal.command({
        target: args['target'] as Parameters<typeof Topics.bareMetal.command>[0]['target'],
        path: (rawArgs['path'] as string[]) ?? [],
      })
    case 'bareMetalStream':
      return Topics.bareMetal.stream({
        target: args['target'] as Parameters<typeof Topics.bareMetal.stream>[0]['target'],
        path: (rawArgs['path'] as string[]) ?? [],
        leaf: args['leaf'] as Parameters<typeof Topics.bareMetal.stream>[0]['leaf'],
      })
    case 'bareMetalWildcard':
      return Topics.bareMetal.wildcard(args['target'] as Parameters<typeof Topics.bareMetal.wildcard>[0])
    default:
      throw new Error(`vector family not implemented in TS: ${family}`)
  }
}

describe('topic vectors — build', () => {
  it.each(vectors.build)('$family → $topic', (v) => {
    expect(build(v.family, v.args)).toBe(v.topic)
  })
})

describe('topic vectors — build rejects grammar violations', () => {
  it.each(vectors.buildInvalid)('$family: $why', (v) => {
    expect(() => build(v.family, v.args)).toThrow()
  })
})

describe('topic vectors — parse', () => {
  it.each(vectors.parse)('$topic', (v) => {
    expect(Topics.parse(v.topic)).toEqual(v.parsed)
  })
})

describe('topic vectors — guiFromPanelPath (canonized topicMaker.jsx semantics)', () => {
  it.each(vectors.guiFromPanelPath)('$filePath → $topic', (v) => {
    expect(guiPrefixFromPanelPath(v.filePath)).toBe(v.topic)
  })
})

describe('isLegacy', () => {
  it('classifies every legacy parse vector as legacy, and nothing else', () => {
    for (const v of vectors.parse) {
      expect(Topics.isLegacy(v.topic)).toBe(v.parsed['kind'] === 'legacy')
    }
  })
})

describe('MIDI channel segment', () => {
  // The channel arrives at `Protocol-midi/src/mapper.rs` as a `u8` — 0..=255 —
  // and left as `format!("ch{}", channel)` for as long as no family declared
  // this root. These two are the refusal that replaced it.
  it('turns a raw channel number into the segment the wire carries', () => {
    expect(Topics.midi.channel(0)).toBe('ch0')
    expect(Topics.midi.channel(15)).toBe('ch15')
  })

  it('refuses a seventeenth channel — the status byte carries four bits', () => {
    expect(() => Topics.midi.channel(16)).toThrow()
    expect(() => Topics.midi.channel(200)).toThrow()
    expect(() => Topics.midi.channel(-1)).toThrow()
  })
})
