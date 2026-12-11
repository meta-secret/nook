import { expect, mock, test } from 'bun:test'
import { WorkerVaultPolicy } from '../src/background/service-worker/worker-vault-policy'
import {
  CompanionWasmSessionMessageType,
  type CompanionWasmRuntimeMessage,
} from '../../nook-web-shared/src/extension/companion-wasm-runtime-messages'
import {
  AutofillStartup,
  type AutofillStartupRequest,
} from '../src/content/autofill/companion-wasm-gate'
import {
  RuntimePageKind,
  simpleVaultRuntime,
} from '../src/lib/simple-vault-runtime'

type PageReply = { ok: true; result: boolean | string } | { ok: false }
type PageResponse = (response: PageReply) => void
type PageRequest = [CompanionWasmRuntimeMessage, PageResponse]
interface PageCheck {
  readonly reply: () => Promise<PageReply>
  readonly expected: RuntimePageKind
}

class StartupFixture {
  private readonly previous = new Map<string, PropertyDescriptor>()
  private readonly replies: PageResponse[] = []
  readonly messages: CompanionWasmRuntimeMessage[] = []
  readonly start = mock(() => {})
  readonly discard = mock(() => {})
  readonly capture = mock(() => {})
  readonly target = new EventTarget()

  install(): AutofillStartup {
    const location = new URL('https://login.example.test/sign-in')
    const runtime = {
      sendMessage: (...[message, respond]: PageRequest) => {
        this.messages.push(message)
        this.replies.push(respond)
      },
    }
    const browser: StartupBrowser = {
      chrome: { runtime },
      location,
      __NOOK_SIMPLE_VAULT_URL__: 'https://simple.nokey.sh/',
    }
    for (const key of Object.keys(browser)) {
      const descriptor = Object.getOwnPropertyDescriptor(globalThis, key)
      switch (true) {
        case !!descriptor:
          this.previous.set(key, descriptor)
          break
        case true:
          break
      }
    }
    Object.assign(globalThis, browser)
    const request: AutofillStartupRequest = {
      target: this.target,
      check: () => simpleVaultRuntime.isRuntimeNookVaultAppUrl(location.href),
      capture: this.capture,
      start: this.start,
      discard: this.discard,
    }
    return new AutofillStartup(request)
  }

  reply(response: PageReply): void {
    expect(this.messages.map((message) => message.type)).toEqual([
      CompanionWasmSessionMessageType.IsNookVaultAppUrl,
    ])
    this.replies[0]?.(response)
  }

  restore(): void {
    for (const key of [
      'chrome',
      'location',
      '__NOOK_SIMPLE_VAULT_URL__',
    ] as const) {
      const descriptor = this.previous.get(key)
      switch (true) {
        case !descriptor:
          Reflect.deleteProperty(globalThis, key)
          break
        case true:
          Object.defineProperty(globalThis, key, descriptor)
      }
    }
  }
}

interface StartupBrowser {
  readonly chrome: {
    runtime: { sendMessage: (...request: PageRequest) => void }
  }
  readonly location: URL
  readonly __NOOK_SIMPLE_VAULT_URL__: string
}

test('one vault check gates discovery while early submit capture stays live', async () => {
  const fixture = new StartupFixture()
  try {
    const pending = fixture.install().run()
    fixture.target.dispatchEvent(new Event('submit'))
    expect(fixture.capture).toHaveBeenCalledTimes(1)
    expect(fixture.start).not.toHaveBeenCalled()
    const sender: chrome.runtime.MessageSender = { url: location.href }
    fixture.reply(await WorkerVaultPolicy.replyToSender(sender))
    expect(await pending).toBe(RuntimePageKind.Website)
    expect(fixture.start).toHaveBeenCalledTimes(1)
    expect(fixture.discard).not.toHaveBeenCalled()
    expect(fixture.messages).toHaveLength(1)
  } finally {
    fixture.restore()
  }
})

test('vault pages and invalid page checks discard capture and never start Pilot', async () => {
  const sender: chrome.runtime.MessageSender = {
    url: 'https://sentinel.dev.nokey.sh/',
  }
  const missing: chrome.runtime.MessageSender = {}
  const checks: PageCheck[] = [
    {
      reply: () => WorkerVaultPolicy.replyToSender(sender),
      expected: RuntimePageKind.Vault,
    },
    {
      reply: async () => ({ ok: true, result: 'false' }),
      expected: RuntimePageKind.Unavailable,
    },
    {
      reply: () => WorkerVaultPolicy.replyToSender(missing),
      expected: RuntimePageKind.Unavailable,
    },
  ]
  for (const check of checks) {
    const fixture = new StartupFixture()
    try {
      const pending = fixture.install().run()
      fixture.reply(await check.reply())
      expect(await pending).toBe(check.expected)
      fixture.target.dispatchEvent(new Event('submit'))
      fixture.target.dispatchEvent(new Event('click'))
      fixture.target.dispatchEvent(new Event('keydown'))
      expect(fixture.capture).not.toHaveBeenCalled()
      expect(fixture.start).not.toHaveBeenCalled()
      expect(fixture.discard).toHaveBeenCalledTimes(1)
    } finally {
      fixture.restore()
    }
  }
})
