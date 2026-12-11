import { describe, expect, mock, test } from 'bun:test'
import {
  RuntimePageKind,
  simpleVaultRuntime,
} from '../src/lib/simple-vault-runtime'
import type { CompanionWasmRuntimeMessage } from '../../nook-web-shared/src/extension/companion-wasm-runtime-messages'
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
    __NOOK_SIMPLE_VAULT_URL__: 'https://simple.nokey.sh/',
    location: new URL('chrome-extension://nook/service-worker.js'),
    chrome: {
      runtime: {},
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

type WorkerListener = Parameters<typeof chrome.runtime.onMessage.addListener>[0]
type WorkerDelivery = [
  CompanionWasmRuntimeMessage,
  Parameters<WorkerListener>[2],
]

test('the registered worker answers startup from the authorized frame without an offscreen session', async () => {
  const listeners: WorkerListener[] = []
  const id = 'nook-extension'
  const website = new URL('https://login.example.test/sign-in')
  const vault = new URL('https://sentinel.dev.nokey.sh/')
  const sender: chrome.runtime.MessageSender = {
    id,
    tab: browserTab(website.href, 7),
    url: website.href,
  }
  const chrome = {
    runtime: {
      id,
      getURL: (path: string) => `chrome-extension://${id}/${path}`,
      onMessage: {
        addListener: (listener: WorkerListener) => listeners.push(listener),
      },
      onMessageExternal: { addListener() {} },
      sendMessage: (...[message, respond]: WorkerDelivery) => {
        for (const listener of listeners) listener(message, sender, respond)
      },
    },
    storage: {
      session: {
        get: async () => ({}),
        set: async () => {},
        remove: async () => {},
      },
    },
    sidePanel: { setPanelBehavior: async () => {} },
    tabs: { onRemoved: { addListener() {} } },
  }
  const host = {
    chrome,
    location: website,
    __NOOK_SIMPLE_VAULT_URL__: 'https://simple.nokey.sh/',
  }
  const previous = Object.keys(host).map(
    (key) => [key, Object.getOwnPropertyDescriptor(globalThis, key)] as const,
  )
  try {
    Object.assign(globalThis, host)
    await import('../src/background/service-worker')
    // The payload cannot override Chrome's own URL, even on a valid sender.
    expect(await simpleVaultRuntime.isRuntimeNookVaultAppUrl(vault.href)).toBe(
      RuntimePageKind.Website,
    )
    sender.url = vault.href
    expect(
      await simpleVaultRuntime.isRuntimeNookVaultAppUrl(website.href),
    ).toBe(RuntimePageKind.Unavailable)
    host.location = vault
    Object.assign(globalThis, host)
    expect(
      await simpleVaultRuntime.isRuntimeNookVaultAppUrl(website.href),
    ).toBe(RuntimePageKind.Vault)
  } finally {
    for (const [key, descriptor] of previous) {
      switch (true) {
        case !!descriptor:
          Object.defineProperty(globalThis, key, descriptor)
          break
        case true:
          Reflect.deleteProperty(globalThis, key)
      }
    }
  }
})

describe('authentication surface notifications', () => {
  test('refreshes ordinary tabs after lock with no offscreen receiver', async () => {
    const sendMessage = mock(async () => ({ ok: true }))
    const host: AuthenticationSurfaceHost = {
      tabs: [
        browserTab('https://simple.nokey.sh/unlock', 5),
        browserTab('https://login.example.test/', 7),
        browserTab('https://sentinel.dev.nokey.sh/', 8),
      ],
      sendMessage,
    }
    installAuthenticationSurfaceHost(host)
    const { extensionSessionLifecycle } =
      await import('../src/background/service-worker/session-lifecycle')
    await extensionSessionLifecycle.refreshAuthenticationSurfaces()
    expect(sendMessage).toHaveBeenCalledTimes(1)
    expect(sendMessage).toHaveBeenCalledWith(7, expect.anything())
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
        browserTab('https://simple.nokey.sh/', 5),
        browserTab('https://sentinel.nokey.sh/', 7),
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
