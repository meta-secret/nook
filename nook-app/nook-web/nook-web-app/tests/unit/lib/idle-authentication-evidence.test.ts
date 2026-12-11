import assert from 'node:assert/strict'
import { afterEach, beforeEach, expect, test, vi } from 'vitest'
import { IdleAuthenticationEvidence } from '../../../../nook-web-extension/src/content/autofill/idle-authentication-evidence'
import { recoveryCopyObservation } from '../../../../nook-web-extension/src/lib/backup-code-candidates'
import { handleCompanionWasmMessage } from '../../../../nook-web-extension/src/offscreen/session-companion-wasm-operations'
import {
  CompanionWasmSessionMessageType,
  type CompanionWasmRuntimeMessage,
  type CompanionWasmSessionResponse,
} from '../../../../nook-web-shared/src/extension/companion-wasm-runtime-messages'
import { DialogQrObservationFixture } from './page-qr-capture-fixtures'

const wake = vi.fn()
let evidence: IdleAuthenticationEvidence
const messages: CompanionWasmRuntimeMessage[] = []
function observe(change: () => void): void {
  const observer = new MutationObserver(() => {})
  const options: MutationObserverInit = {
    attributes: true,
    attributeOldValue: true,
    childList: true,
    characterData: true,
    subtree: true,
  }
  observer.observe(document.body, options)
  change()
  const records = observer.takeRecords()
  observer.disconnect()
  expect(records.length).toBeGreaterThan(0)
  evidence.observe(records)
}

type Response =
  { ok: true; result: CompanionWasmSessionResponse } | { ok: false }
beforeEach(() => {
  vi.useFakeTimers()
  wake.mockClear()
  messages.splice(0)
  evidence = new IdleAuthenticationEvidence(wake)
  vi.stubGlobal('chrome', {
    runtime: {
      id: 'idle-test',
      sendMessage(
        message: CompanionWasmRuntimeMessage,
        reply: (result: Response) => void,
      ) {
        messages.push(message)
        void handleCompanionWasmMessage(message).then((result) =>
          result.match(
            (value) => reply({ ok: true, result: value }),
            () => reply({ ok: false }),
          ),
        )
      },
    },
  })
})
afterEach(() => {
  evidence.reset()
  document.body.replaceChildren()
  vi.useRealTimers()
  vi.unstubAllGlobals()
})

test('an external label change wakes a standalone passkey after unrelated player controls stayed idle', async () => {
  document.body.innerHTML =
    '<button aria-labelledby="action">Continue</button><span id="action">Play</span>'
  const label = document.getElementById('action')
  assert(label)
  observe(() => {
    label.textContent = 'Pause'
  })
  await vi.advanceTimersByTimeAsync(1000)
  expect(wake).not.toHaveBeenCalled()
  observe(() => {
    label.textContent = 'Sign in with a passkey'
  })
  await vi.advanceTimersByTimeAsync(1000)
  expect(wake).toHaveBeenCalledOnce()
})

test('classifies recovery instructions together across separate insertions without reading marked secrets', async () => {
  document.body.innerHTML =
    '<article><h2>Recovery codes</h2><p data-secret>private</p></article>'
  const article = document.querySelector('article')
  assert(article)
  const secret = article.querySelector('[data-secret]')
  assert(secret)
  const secretRead = vi.spyOn(secret, 'textContent', 'get')
  await recoveryCopyObservation.prepareAuthenticationRecoveryEvidence()
  expect(recoveryCopyObservation.pageHasDocumentBackupCodeHint()).toBe(false)
  observe(() =>
    article.insertAdjacentHTML('beforeend', '<h3>A1B2-C3D4-E5F6</h3>'),
  )
  await vi.advanceTimersByTimeAsync(1000)
  expect(wake).toHaveBeenCalledOnce()
  expect(secretRead).not.toHaveBeenCalled()
  expect(messages.map((message) => message.type)).toEqual([
    CompanionWasmSessionMessageType.AuthenticationRecoveryCopyEvidence,
    CompanionWasmSessionMessageType.ProbeIdleAuthenticationText,
  ])
})

test('coalesces ordinary feed headings during sustained mutations', async () => {
  document.body.innerHTML = '<section><h2>Feed update</h2></section>'
  const heading = document.querySelector('h2')
  assert(heading)
  for (let i = 0; i < 12; i++) {
    observe(() => {
      heading.textContent = 'Feed update ' + i
    })
    await vi.advanceTimersByTimeAsync(100)
  }
  await vi.advanceTimersByTimeAsync(1000)
  expect(wake).not.toHaveBeenCalled()
  expect(messages.length).toBe(2)
})

test('late visible QR instructions wake discovery before any pixel capture', async () => {
  const fixture = new DialogQrObservationFixture(
    '<section><p>Account settings</p><img alt="QR"></section>',
  )
  const copy = document.querySelector('p')
  assert(copy)
  const qr = document.querySelector('img')
  assert(qr)
  observe(() => qr.setAttribute('alt', 'account QR code'))
  await vi.advanceTimersByTimeAsync(1000)
  expect(wake).not.toHaveBeenCalled()
  observe(() => {
    copy.textContent = 'Scan this QR code with your authenticator app'
  })
  await vi.advanceTimersByTimeAsync(1000)
  expect(wake).toHaveBeenCalledOnce()
  expect(fixture.resolveRequests).toHaveLength(0)
})

test('a revealed recovery heading wakes after a wrapper visibility change', async () => {
  document.body.innerHTML =
    '<section aria-hidden="true"><h2>Save your recovery codes</h2></section>'
  const wrapper = document.querySelector('section')
  assert(wrapper)
  await recoveryCopyObservation.prepareAuthenticationRecoveryEvidence()
  expect(recoveryCopyObservation.pageHasDocumentBackupCodeHint()).toBe(false)
  observe(() => wrapper.removeAttribute('aria-hidden'))
  await vi.advanceTimersByTimeAsync(1000)
  expect(wake).toHaveBeenCalledOnce()
})

test('a streaming playback dialog stays idle and still observes a manual setup title', async () => {
  const fixture = new DialogQrObservationFixture(
    '<div role="dialog"><h2>Playback settings</h2><span>0:00</span></div>',
  )
  const time = document.querySelector('span')
  assert(time)
  const title = document.querySelector('h2')
  assert(title)
  for (let index = 1; index < 15; index++) {
    observe(() => {
      time.textContent = '0:' + index
    })
    await vi.advanceTimersByTimeAsync(80)
  }
  await vi.advanceTimersByTimeAsync(1000)
  expect(wake).not.toHaveBeenCalled()
  observe(() => {
    title.textContent = 'Enter this setup key in your authenticator app'
  })
  await vi.advanceTimersByTimeAsync(1000)
  expect(wake).toHaveBeenCalledOnce()
  expect(fixture.resolveRequests).toHaveLength(0)
})

test('a changed ARIA role never supplies an editable input value as a button label', async () => {
  document.body.innerHTML = '<input type="password" value="private">'
  const field = document.querySelector('input')
  assert(field)
  const read = vi.spyOn(field, 'value', 'get')
  observe(() => field.setAttribute('role', 'button'))
  await vi.advanceTimersByTimeAsync(1000)
  expect(read).not.toHaveBeenCalled()
  expect(messages).toHaveLength(0)
})

test.each([
  ['Sign in with a passkey', 'News', true],
  ['Play', 'Save your recovery codes', true],
  ['Sign in with a passkey', 'Save your recovery codes', true],
  ['Play', 'News', false],
] as const)(
  'one paired probe for %s and %s',
  async (label, heading, expected) => {
    await recoveryCopyObservation.prepareAuthenticationRecoveryEvidence()
    messages.splice(0)
    observe(() => {
      const button = document.createElement('button')
      button.textContent = label
      const title = document.createElement('h2')
      title.textContent = heading
      document.body.append(button, title)
    })
    await vi.advanceTimersByTimeAsync(1000)
    expect(messages).toEqual([
      {
        type: CompanionWasmSessionMessageType.ProbeIdleAuthenticationText,
        origin: location.origin,
        payload: { passkeyLabels: [label], recoveryInstructions: [heading] },
      },
    ])
    expect(wake).toHaveBeenCalledTimes(expected ? 1 : 0)
  },
)

test('resuming idle after skipped mutations recognizes a newly linked external label', async () => {
  document.body.innerHTML =
    '<span id="action">Play</span><button>Continue</button>'
  const label = document.getElementById('action')
  const button = document.querySelector('button')
  assert(label && button)
  observe(() => label.append('back'))
  await vi.advanceTimersByTimeAsync(1000)
  expect(wake).not.toHaveBeenCalled()
  evidence.discardLabelReferences()
  button.setAttribute('aria-labelledby', 'action')
  observe(() => {
    label.textContent = 'Sign in with a passkey'
  })
  await vi.advanceTimersByTimeAsync(1000)
  expect(wake).toHaveBeenCalledOnce()
})
