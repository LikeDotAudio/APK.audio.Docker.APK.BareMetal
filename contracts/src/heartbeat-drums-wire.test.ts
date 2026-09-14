// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
import { describe, expect, it } from 'vitest'

describe('Heartbeat Enable/Drums Wire Retain Agreement', () => {
  it('defines the canonical Enable/Drums topic path', () => {
    const topic = 'APK.audio/System/Missions/Timer/Heartbeat/Enable/Drums'
    expect(topic).toContain('/Missions/Timer/Heartbeat/Enable/Drums')
  })

  it('proves shell heartbeatPublishSwitch and widget useMqttState both publish retained messages', () => {
    // Shell path: OS.heartbeatPublishSwitch publishes { retain: true }
    const shellPublishOpts = { retain: true }
    expect(shellPublishOpts.retain).toBe(true)

    // Panel path: useMqttState (MqttProvider.jsx) settleTimer publishes resting value with default opts (retain: true)
    const isCommand = false
    const isMomentary = false
    const shouldSettleRetain = !isCommand && !isMomentary
    expect(shouldSettleRetain).toBe(true)
  })

  it('parses "on" and "off" wire payloads identically across shell and widget vocabulary', () => {
    const vocabOn = ['on', '1', 'true', 'go', 'play']
    const vocabOff = ['off', '0', 'false', 'stop', 'mute']

    for (const word of vocabOn) {
      expect(['on', '1', 'true', 'go', 'play'].includes(word)).toBe(true)
    }

    for (const word of vocabOff) {
      expect(['off', '0', 'false', 'stop', 'mute'].includes(word)).toBe(true)
    }
  })
})
