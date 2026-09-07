// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
import { describe, expect, it } from 'vitest'
import { ONLINE_NOW, isOnlineNow, renderUptime, uptimeSecs } from './presence.js'

/**
 * The twin of the Rust tests in `contracts/rust/src/presence.rs`. Same cases,
 * same expected strings — a display that disagrees with the agent about what
 * `-1` means is the failure this pair exists to catch.
 */
describe('presence', () => {
  it('recognises the sentinel however a retained topic spells it', () => {
    expect(isOnlineNow('-1')).toBe(true)
    expect(isOnlineNow('-1.0')).toBe(true)
    expect(isOnlineNow(' -1 ')).toBe(true)
    expect(isOnlineNow(ONLINE_NOW)).toBe(true)
    // A real stamp is not presence, however fresh.
    expect(isOnlineNow('1788436572')).toBe(false)
    expect(isOnlineNow('0')).toBe(false)
    // Unreadable is `unknown`, which the caller must be able to tell apart
    // from "definitely here". Number('') is 0 in JavaScript, so this one is a
    // real trap rather than a formality.
    expect(isOnlineNow('')).toBe(false)
    expect(isOnlineNow('-')).toBe(false)
    expect(isOnlineNow('yes')).toBe(false)
  })

  it('refuses an uptime it cannot measure', () => {
    expect(uptimeSecs('1000', 1600)).toBe(600)
    expect(uptimeSecs('1000', 1000)).toBe(0)
    expect(uptimeSecs('2000', 1000)).toBeNull() // ahead of our clock
    expect(uptimeSecs('-1', 1000)).toBeNull() // the sentinel is not a stamp
    expect(uptimeSecs('', 1000)).toBeNull()
    expect(uptimeSecs('soon', 1000)).toBeNull()
  })

  it('renders an uptime the way a person would write it', () => {
    expect(renderUptime(47)).toBe('47s')
    expect(renderUptime(60)).toBe('1m')
    expect(renderUptime(15120)).toBe('4h 12m')
    expect(renderUptime(7200)).toBe('2h')
    expect(renderUptime(275400)).toBe('3d 4h')
    expect(renderUptime(259200)).toBe('3d')
    expect(renderUptime(0)).toBe('0s')
  })
})
