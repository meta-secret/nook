import { describe, expect, mock, spyOn, test } from 'bun:test'
import {
  RuntimePageKind,
  simpleVaultRuntime,
} from '../src/lib/simple-vault-runtime'
import {
  VAULT_REVISION_CHANNEL,
  VaultRevisionAnnouncement,
} from '../src/lib/vault-revision-signal'

function browserTab(url: string, id: number | false = false): chrome.tabs.Tab {
  const tab: chrome.tabs.Tab = {
    url,
    index: 0,
    pinned: false,
    highlighted: false,
    windowId: 1,
    active: true,
    incognito: false,
    selected: true,
    discarded: false,
    autoDiscardable: true,
    frozen: false,
    lastAccessed: 0,
    groupId: -1,
  }
  if (typeof id === 'number') tab.id = id
  return tab
}

type AuthenticationSurfaceNotification = { type: string }
type AuthenticationSurfaceHost = {
  tabs: chrome.tabs.Tab[]
  sendMessage: (
    tabId: number,
    message: AuthenticationSurfaceNotification,
  ) => Promise<{ ok: boolean }>
}

function installAuthenticationSurfaceHost({
  tabs,
  sendMessage,
}: AuthenticationSurfaceHost): void {
  Object.assign(globalThis, {
    location: new URL('chrome-extension://nook/service-worker.js'),
    chrome: {
      runtime: {
        sendMessage: (
          message: { payload: { candidateUrl: string } },
          callback: (response: { ok: true; result: boolean }) => void,
        ) => {
          const hostname = new URL(message.payload.candidateUrl).hostname
          callback({
            ok: true,
            result:
              hostname === 'simple.example.test' ||
              hostname === 'sentinel.example.test',
          })
        },
      },
      tabs: {
        query: (
          _query: chrome.tabs.QueryInfo,
          callback: (result: chrome.tabs.Tab[]) => void,
        ) => callback(tabs),
        sendMessage,
      },
    },
  })
}

describe('ensureExtensionSessionDocument', () => {
  test('uses a browser-confirmed existing offscreen session', async () => {
    let createAttempts = 0
    Object.assign(globalThis, {
      __NOOK_SIMPLE_VAULT_URL__: 'https://simple.example.test/',
    })
    Object.assign(globalThis, {
      chrome: {
        offscreen: {
          Reason: { WORKERS: 'WORKERS' },
          createDocument: () => {
            createAttempts += 1
            return Promise.reject('single offscreen document')
          },
        },
        runtime: {
          ContextType: { OFFSCREEN_DOCUMENT: 'OFFSCREEN_DOCUMENT' },
          getURL: (path: string) => `chrome-extension://nook/${path}`,
          getContexts: () =>
            Promise.resolve([
              {
                contextType: 'OFFSCREEN_DOCUMENT',
                documentUrl: 'chrome-extension://nook/offscreen/session.html',
              },
            ]),
        },
      },
    })
    const { ExtensionSessionLifecycle } =
      await import('../src/background/service-worker/session-lifecycle')

    await new ExtensionSessionLifecycle().ensureExtensionSessionDocument()
    expect(createAttempts).toBe(0)
  })
})

describe('authentication surface notifications', () => {
  test('only refreshes tabs confirmed by the runtime as ordinary websites', async () => {
    const sendMessage = mock(async () => ({ ok: true }))
    const host: AuthenticationSurfaceHost = {
      tabs: [
        browserTab('https://unavailable.example.test/', 5),
        browserTab('https://login.example.test/', 7),
      ],
      sendMessage,
    }
    installAuthenticationSurfaceHost(host)
    const lookup = spyOn(simpleVaultRuntime, 'isRuntimeNookVaultAppUrl')
      .mockResolvedValueOnce(RuntimePageKind.Unavailable)
      .mockResolvedValueOnce(RuntimePageKind.Website)
    try {
      const { extensionSessionLifecycle } =
        await import('../src/background/service-worker/session-lifecycle')
      await extensionSessionLifecycle.refreshAuthenticationSurfaces()
      expect(sendMessage).toHaveBeenCalledTimes(1)
      expect(sendMessage).toHaveBeenCalledWith(7, expect.anything())
    } finally {
      lookup.mockRestore()
    }
  })

  test('refreshes every available tab and tolerates tabs without ids', async () => {
    const messages: Array<{ tabId: number; type: string }> = []
    installAuthenticationSurfaceHost({
      tabs: [
        browserTab('https://login.example.test/', 7),
        browserTab('https://missing-id.example.test/'),
        browserTab('https://account.example.test/', 11),
      ],
      sendMessage: (tabId, message) => {
        messages.push({ tabId, type: message.type })
        return Promise.resolve({ ok: true })
      },
    })
    const { extensionSessionLifecycle } =
      await import('../src/background/service-worker/session-lifecycle')

    await extensionSessionLifecycle.refreshAuthenticationSurfaces()

    expect(messages).toEqual([
      { tabId: 7, type: 'nook:refresh-authentication-surfaces' },
      { tabId: 11, type: 'nook:refresh-authentication-surfaces' },
    ])
  })

  test('announces the change to the side panel on the vault revision channel, even when a tab refuses', async () => {
    installAuthenticationSurfaceHost({
      tabs: [browserTab('https://login.example.test/', 7)],
      sendMessage: () => Promise.reject(new Error('tab unavailable')),
    })
    const panel = new BroadcastChannel(VAULT_REVISION_CHANNEL)
    const announced = new Promise<string>((resolve) => {
      panel.addEventListener('message', (event: MessageEvent<string>) =>
        resolve(event.data),
      )
    })
    const { extensionSessionLifecycle } =
      await import('../src/background/service-worker/session-lifecycle')

    const refreshed = extensionSessionLifecycle
      .refreshAuthenticationSurfaces()
      .then(
        () => true,
        () => false,
      )
    expect(await announced).toBe(VaultRevisionAnnouncement.Changed)
    expect(await refreshed).toBe(false)
    panel.close()
  })

  test('reports refresh failure when every eligible tab rejects delivery', async () => {
    installAuthenticationSurfaceHost({
      tabs: [
        browserTab('https://login.example.test/', 7),
        browserTab('https://missing-id.example.test/'),
        browserTab('https://account.example.test/', 11),
      ],
      sendMessage: () => Promise.reject(new Error('tab unavailable')),
    })
    const { extensionSessionLifecycle } =
      await import('../src/background/service-worker/session-lifecycle')

    let refreshRejected = false
    try {
      await extensionSessionLifecycle.refreshAuthenticationSurfaces()
    } catch (failure) {
      refreshRejected = true
      expect(failure).toBeInstanceOf(Error)
      if (failure instanceof Error)
        expect(failure.message).toContain(
          'authentication surface refresh delivery failed',
        )
    }
    expect(refreshRejected).toBe(true)
  })

  test('reports refresh failure when every eligible tab replies with failure', async () => {
    installAuthenticationSurfaceHost({
      tabs: [
        browserTab('https://login.example.test/', 7),
        browserTab('https://account.example.test/', 11),
      ],
      sendMessage: () => Promise.resolve({ ok: false }),
    })
    const { extensionSessionLifecycle } =
      await import('../src/background/service-worker/session-lifecycle')

    let refreshRejected = false
    try {
      await extensionSessionLifecycle.refreshAuthenticationSurfaces()
    } catch (failure) {
      refreshRejected = true
      expect(failure).toBeInstanceOf(Error)
      if (failure instanceof Error)
        expect(failure.message).toContain(
          'authentication surface refresh delivery failed',
        )
    }
    expect(refreshRejected).toBe(true)
  })

  test('reports refresh failure when any eligible tab rejects delivery', async () => {
    installAuthenticationSurfaceHost({
      tabs: [
        browserTab('https://login.example.test/', 7),
        browserTab('https://account.example.test/', 11),
      ],
      sendMessage: (tabId) =>
        Promise.resolve(tabId === 7 ? { ok: true } : { ok: false }),
    })
    const { extensionSessionLifecycle } =
      await import('../src/background/service-worker/session-lifecycle')

    let refreshRejected = false
    try {
      await extensionSessionLifecycle.refreshAuthenticationSurfaces()
    } catch (failure) {
      refreshRejected = true
      expect(failure).toBeInstanceOf(Error)
      if (failure instanceof Error)
        expect(failure.message).toContain(
          'authentication surface refresh delivery failed',
        )
    }
    expect(refreshRejected).toBe(true)
  })

  test('ignores restricted and Nook vault tabs without autofill listeners', async () => {
    const messages: number[] = []
    installAuthenticationSurfaceHost({
      tabs: [
        browserTab('chrome://newtab/', 3),
        browserTab('https://simple.example.test/', 5),
        browserTab('https://sentinel.example.test/', 7),
      ],
      sendMessage: (tabId) => {
        messages.push(tabId)
        return Promise.reject(new Error('content script unavailable'))
      },
    })
    const { extensionSessionLifecycle } =
      await import('../src/background/service-worker/session-lifecycle')

    await extensionSessionLifecycle.refreshAuthenticationSurfaces()

    expect(messages).toEqual([])
  })
})
