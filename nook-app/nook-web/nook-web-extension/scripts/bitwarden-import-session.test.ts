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
    const postMessage = mock((_message: VaultRevisionAnnouncement) => {})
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
    const stop = new ImportSession({
      hasCurrentDevice: () => pending.promise,
      confirmed,
      ended: () => {
        fields.masterPassword = ''
        fields.clientSecret = ''
        ended.resolve()
      },
    }).follow()
    try {
      // The offscreen lease expiry and an explicit session close send this
      // announcement even when the tab is still focused.
      new VaultRevisionSignal(channel).sessionChanged()
      await ended.promise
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

  test('a focused tab detects an identity change, and teardown stops further reads', async () => {
    let sameIdentity = true
    const ready = Promise.withResolvers<void>()
    const ended = Promise.withResolvers<void>()
    const hasCurrentDevice = mock(async () => sameIdentity)
    const stop = new ImportSession({
      hasCurrentDevice,
      confirmed: ready.resolve,
      ended: ended.resolve,
    }).follow()
    await ready.promise
    sameIdentity = false
    window.dispatchEvent(new Event('focus'))
    await ended.promise
    stop()
    window.dispatchEvent(new Event('focus'))
    document.dispatchEvent(new Event('visibilitychange'))
    expect(hasCurrentDevice).toHaveBeenCalledTimes(2)
  })
})
