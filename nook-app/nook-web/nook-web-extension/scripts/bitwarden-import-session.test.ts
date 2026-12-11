import { afterEach, beforeEach, describe, expect, mock, test } from 'bun:test'
import { ExtensionSessionMessageType } from '../src/lib/extension-session-message-type'
import {
  VAULT_REVISION_CHANNEL,
  VaultRevisionAnnouncement,
  VaultRevisionSignal,
} from '../src/lib/vault-revision-signal'
import { ImportSession } from '../src/popup/import-session'

describe('credential entry in an unlocked import tab', () => {
  beforeEach(() => {
    Object.assign(globalThis, {
      window: new EventTarget(),
      document: Object.assign(new EventTarget(), {
        visibilityState: 'visible',
      }),
    })
  })
  afterEach(() => {
    Reflect.deleteProperty(globalThis, 'window')
    Reflect.deleteProperty(globalThis, 'document')
  })

  test.each([
    ExtensionSessionMessageType.Lock,
    ExtensionSessionMessageType.Reset,
    ExtensionSessionMessageType.ActivateIdentity,
    ExtensionSessionMessageType.BeginIdentityConnection,
    ExtensionSessionMessageType.BeginPasskeySetup,
    ExtensionSessionMessageType.CreatePin,
  ])('invalidates credential entry before %s', (type) => {
    const postMessage = mock((message: VaultRevisionAnnouncement) => message)
    const signal = new VaultRevisionSignal({ postMessage })
    signal.beforeSessionRequest(type)
    expect(postMessage).toHaveBeenCalledWith(
      VaultRevisionAnnouncement.SessionChanged,
    )
  })

  test('an ended session clears new input and a late unlocked reply cannot re-enable it', async () => {
    const channel = new BroadcastChannel(VAULT_REVISION_CHANNEL)
    const pending = Promise.withResolvers<boolean>()
    const ended = Promise.withResolvers<void>()
    const confirmed = mock(() => {})
    const fields = {
      masterPassword: 'test-fixture',
      clientSecret: 'test-fixture',
    }
    const session = new ImportSession({
      hasCurrentDevice: () => pending.promise,
      confirmed,
      ended: () => {
        fields.masterPassword = ''
        fields.clientSecret = ''
        ended.resolve()
      },
    })
    const stop = session.follow()
    try {
      // The offscreen lease expiry and an explicit session close send this
      // announcement even when the tab is still focused.
      new VaultRevisionSignal(channel).sessionChanged()
      await ended.promise
      expect(session.signal.aborted).toBe(true)
      expect(fields).toEqual({ masterPassword: '', clientSecret: '' })
      pending.resolve(true)
      await pending.promise
      window.dispatchEvent(new Event('focus'))
      await Promise.resolve()
      expect(confirmed).not.toHaveBeenCalled()
    } finally {
      stop()
      channel.close()
    }
  })

  test.each(['pagehide', 'teardown'])(
    'aborts pending sealing on %s',
    async (action) => {
      const confirmed = Promise.withResolvers<void>()
      const session = new ImportSession({
        hasCurrentDevice: async () => true,
        confirmed: confirmed.resolve,
        ended: () => {},
      })
      const stop = session.follow()
      await confirmed.promise
      expect(session.signal.aborted).toBe(false)
      if (action === 'pagehide') window.dispatchEvent(new Event('pagehide'))
      else stop()
      expect(session.signal.aborted).toBe(true)
      if (action === 'pagehide') stop()
    },
  )

  test('a focused tab detects an identity change, and teardown stops further reads', async () => {
    let sameIdentity = true
    const ready = Promise.withResolvers<void>()
    const ended = Promise.withResolvers<void>()
    const hasCurrentDevice = mock(async () => sameIdentity)
    const session = new ImportSession({
      hasCurrentDevice,
      confirmed: ready.resolve,
      ended: ended.resolve,
    })
    const stop = session.follow()
    await ready.promise
    sameIdentity = false
    window.dispatchEvent(new Event('focus'))
    await ended.promise
    expect(session.signal.aborted).toBe(true)
    stop()
    window.dispatchEvent(new Event('focus'))
    document.dispatchEvent(new Event('visibilitychange'))
    expect(hasCurrentDevice).toHaveBeenCalledTimes(2)
  })
})
