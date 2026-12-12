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
import { NookPageInputClassifier } from '../../../../nook-web-shared/src/extension/nook-companion-wasm/nook_companion_wasm.js'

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
  vi.restoreAllMocks()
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
  expect(messages).toHaveLength(0)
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

test('ordinary feed headings and player controls do not contact the runtime', async () => {
  document.body.innerHTML = '<section><h2>Feed update</h2></section>'
  const heading = document.querySelector('h2')
  assert(heading)
  const button = document.createElement('button')
  document.body.append(button)
  for (let i = 0; i < 12; i++) {
    observe(() => {
      heading.textContent = 'Feed update ' + i
      button.textContent = 'Play video ' + i
    })
    await vi.advanceTimersByTimeAsync(100)
  }
  await vi.advanceTimersByTimeAsync(1000)
  expect(wake).not.toHaveBeenCalled()
  expect(messages).toHaveLength(0)
})

test('coalesces plausible controls and lets Rust reject destructive actions', async () => {
  const button = document.createElement('button')
  document.body.append(button)
  for (let i = 0; i < 12; i++) {
    observe(() => {
      button.textContent = 'Delete passkey ' + i
    })
    await vi.advanceTimersByTimeAsync(100)
  }
  await vi.advanceTimersByTimeAsync(1000)
  expect(wake).not.toHaveBeenCalled()
  expect(messages.length).toBe(2)
})

test('ordinary video labels with unrelated word fragments never trigger a passkey probe', async () => {
  const button = document.createElement('button')
  document.body.append(button)
  const schedule = vi.spyOn(globalThis, 'setTimeout')
  for (let i = 1; i <= 6; i++) {
    observe(() => button.setAttribute('aria-label', 'Facebook video ' + i))
    await vi.advanceTimersByTimeAsync(500)
  }
  expect(schedule).not.toHaveBeenCalled()
  expect(messages).toHaveLength(0)
  expect(wake).not.toHaveBeenCalled()
})

test('a burst shares one wakeup and waits for 250 ms of relevant quiet', async () => {
  const control = document.createElement('button')
  document.body.append(control)
  const schedule = vi.spyOn(globalThis, 'setTimeout')
  for (let i = 0; i < 10; i++) {
    observe(() => {
      control.textContent = 'Sign in with a passkey ' + i
    })
    vi.advanceTimersByTime(20)
  }
  expect(schedule).toHaveBeenCalledTimes(1)
  vi.advanceTimersByTime(229)
  expect(messages).toHaveLength(0)
  expect(schedule).toHaveBeenCalledTimes(2)
  await vi.advanceTimersByTimeAsync(1)
  expect(messages).toHaveLength(1)
  expect(wake).toHaveBeenCalledOnce()
})

test('playback toggles stay timer-free until the same button advertises a passkey', async () => {
  const button = document.createElement('button')
  document.body.append(button)
  const schedule = vi.spyOn(globalThis, 'setTimeout')
  for (const label of ['Play', 'Pause', 'Play', 'Pause', 'Play', 'Pause']) {
    observe(() => {
      button.textContent = label
      button.setAttribute('aria-label', label)
    })
    vi.advanceTimersByTime(380)
  }
  expect(schedule).not.toHaveBeenCalled()
  expect(messages).toHaveLength(0)
  observe(() => button.setAttribute('aria-label', 'Sign in with a passkey'))
  expect(schedule).toHaveBeenCalledOnce()
  await vi.advanceTimersByTimeAsync(250)
  expect(wake).toHaveBeenCalledOnce()
})

test('an unrelated insertion or playback change cannot postpone a pending passkey', async () => {
  const control = document.createElement('button')
  const play = document.createElement('button')
  document.body.append(control, play)
  observe(() => {
    control.textContent = 'Use your security key'
  })
  vi.advanceTimersByTime(200)
  observe(() => {
    play.textContent = 'Pause'
    play.setAttribute('aria-label', 'Pause')
    document.body.append(document.createElement('span'))
  })
  await vi.advanceTimersByTimeAsync(50)
  expect(messages).toHaveLength(1)
  expect(wake).toHaveBeenCalledOnce()
})

test('a continuously changing label still probes at the one-second ceiling', async () => {
  const control = document.createElement('button')
  document.body.append(control)
  for (let i = 0; i < 10; i++) {
    observe(() => {
      control.textContent = 'Delete passkey ' + i
    })
    vi.advanceTimersByTime(99)
  }
  vi.advanceTimersByTime(9)
  expect(messages).toHaveLength(0)
  await vi.advanceTimersByTimeAsync(1)
  expect(messages).toHaveLength(1)
  expect(wake).not.toHaveBeenCalled()
})

test('leaf admission checks all sources and keeps split labels, nested and oversized controls', async () => {
  const control = document.createElement('button')
  document.body.append(control)
  observe(() => {
    control.textContent = 'Face'
    control.setAttribute('title', 'ID')
  })
  await vi.advanceTimersByTimeAsync(250)
  expect(wake).toHaveBeenCalledOnce()
  observe(() => {
    control.removeAttribute('title')
    control.innerHTML = '<span>Use your passkey</span>'
  })
  await vi.advanceTimersByTimeAsync(250)
  expect(wake).toHaveBeenCalledTimes(2)
  observe(() => {
    control.textContent = 'Long '.repeat(100) + 'Windows Hello'
  })
  await vi.advanceTimersByTimeAsync(250)
  expect(wake).toHaveBeenCalledTimes(3)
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
  expect(fixture.payloads).toHaveLength(0)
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

test('a QR appearing after setup instructions wakes without decoding the picture', async () => {
  const fixture = new DialogQrObservationFixture(
    '<section><p>Scan this QR code with your authenticator app</p><canvas></canvas></section>',
  )
  const media = document.querySelector('canvas')
  const section = document.querySelector('section')
  assert(media && section)
  media.remove()
  observe(() => section.append(media))
  await vi.advanceTimersByTimeAsync(1000)
  expect(wake).toHaveBeenCalledOnce()
  expect(fixture.payloads).toHaveLength(1)
  expect(fixture.resolveRequests).toHaveLength(0)
})

test('a paragraph inserted inside a new wrapper can explain an earlier QR', async () => {
  const fixture = new DialogQrObservationFixture(
    '<section><div><div><p>Scan this QR code with your authenticator app</p></div></div><img alt="QR"></section>',
  )
  const outer = document.querySelector('div')
  const wrapper = document.querySelector('div div')
  const copy = document.querySelector('p')
  const media = document.querySelector('img')
  assert(outer && wrapper && copy && media)
  wrapper.remove()
  copy.remove()
  observe(() => media.setAttribute('alt', 'account QR code'))
  await vi.advanceTimersByTimeAsync(250)
  expect(wake).not.toHaveBeenCalled()
  observe(() => {
    outer.append(wrapper)
    wrapper.append(copy)
  })
  await vi.advanceTimersByTimeAsync(250)
  expect(wake).toHaveBeenCalledOnce()
  expect(fixture.resolveRequests).toHaveLength(0)
})

test('a stale setup response cannot wake a newer workflow', async () => {
  const fixture = new DialogQrObservationFixture(
    '<div role="dialog"><h2>Settings</h2></div>',
  )
  const title = document.querySelector('h2')
  assert(title)
  observe(() => {
    title.textContent = 'Enter this setup key in your authenticator app'
  })
  vi.advanceTimersByTime(250)
  expect(fixture.payloads).toHaveLength(1)
  evidence.reset()
  await vi.advanceTimersByTimeAsync(1000)
  expect(wake).not.toHaveBeenCalled()
  expect(fixture.resolveRequests).toHaveLength(0)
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
  expect(fixture.payloads).toHaveLength(0)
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
  ['Sign in with a passkey', 'News', ['Sign in with a passkey'], []],
  ['Play', 'Save your recovery codes', [], ['Save your recovery codes']],
  [
    'Sign in with a passkey',
    'Save your recovery codes',
    ['Sign in with a passkey'],
    ['Save your recovery codes'],
  ],
] as const)(
  'one paired probe containing only plausible evidence for %s and %s',
  async (label, heading, passkeyLabels, recoveryInstructions) => {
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
        payload: { passkeyLabels, recoveryInstructions },
      },
    ])
    expect(wake).toHaveBeenCalledOnce()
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
  evidence.reset()
  button.setAttribute('aria-labelledby', 'action')
  observe(() => {
    label.textContent = 'Sign in with a passkey'
  })
  await vi.advanceTimersByTimeAsync(1000)
  expect(wake).toHaveBeenCalledOnce()
})

test('a retargeted external label uses final ownership and still requires Rust approval', async () => {
  document.body.innerHTML =
    '<button aria-labelledby="old"></button><section><span id="old">Play</span></section>'
  const button = document.querySelector('button')
  const section = document.querySelector('section')
  const label = document.querySelector('span')
  assert(button && section && label)
  observe(() => {
    label.textContent = 'Delete passkey'
    button.setAttribute('aria-labelledby', 'temporary')
    label.id = 'temporary'
    section.remove()
    document.body.append(section)
    label.id = 'current'
    button.setAttribute('aria-labelledby', 'current')
  })
  await vi.advanceTimersByTimeAsync(250)
  expect(messages).toHaveLength(1)
  expect(wake).not.toHaveBeenCalled()
  observe(() => {
    label.textContent = 'Sign in with a passkey'
  })
  await vi.advanceTimersByTimeAsync(250)
  expect(messages).toHaveLength(2)
  expect(wake).toHaveBeenCalledOnce()
})

test('a nested marker remains an explicit wake after repeated moves', async () => {
  const group = document.createElement('section')
  const button = document.createElement('button')
  button.setAttribute('data-nook-passkey-control', '')
  observe(() => {
    document.body.append(group)
    group.append(button)
    group.remove()
    document.body.append(group)
  })
  vi.advanceTimersByTime(249)
  expect(wake).not.toHaveBeenCalled()
  await vi.advanceTimersByTimeAsync(1)
  expect(wake).toHaveBeenCalledOnce()
  expect(messages).toHaveLength(0)
})

test('the companion supplies all three nonempty wake dependencies', () => {
  const hints = NookPageInputClassifier.idle_text_dependencies()
  expect(hints.passkey_labels.length).toBeGreaterThan(0)
  expect(hints.recovery_instructions.length).toBeGreaterThan(0)
  expect(hints.setup_instructions.length).toBeGreaterThan(0)
})

test.each(NookPageInputClassifier.idle_text_dependencies().passkey_labels)(
  'preserves every Rust passkey dependency including separated labels for %s',
  async (phrase) => {
    const button = document.createElement('button')
    document.body.append(button)
    observe(() => {
      button.textContent = phrase.toUpperCase().replaceAll(' ', '_')
    })
    await vi.advanceTimersByTimeAsync(1000)
    expect(wake).toHaveBeenCalledOnce()
  },
)

test.each([
  'TouchId',
  'PassKey',
  'Face/ID',
  'Face#ID',
  'hardware-key',
  'pass\u2003key',
  'Windows.Hello',
  'security\u0085key',
  'FIDO2',
])('recognizes a late control labeled %s', async (label) => {
  const button = document.createElement('button')
  button.setAttribute('aria-label', label)
  observe(() => document.body.append(button))
  await vi.advanceTimersByTimeAsync(1000)
  expect(wake).toHaveBeenCalledOnce()
})

test.each(
  NookPageInputClassifier.idle_text_dependencies().recovery_instructions,
)('allows Rust to recognize %s instructions', async (phrase) => {
  const title = document.createElement('h2')
  title.textContent = 'Print your ' + phrase.toUpperCase()
  observe(() => document.body.append(title))
  await vi.advanceTimersByTimeAsync(1000)
  expect(wake).toHaveBeenCalledOnce()
})

test.each(NookPageInputClassifier.idle_text_dependencies().setup_instructions)(
  'allows Rust to recognize the %s setup reference',
  async (phrase) => {
    const fixture = new DialogQrObservationFixture(
      '<div role="dialog"><h2>Settings</h2></div>',
    )
    const title = document.querySelector('h2')
    assert(title)
    observe(() => {
      title.textContent = 'Enter this setup key in your ' + phrase.toUpperCase()
    })
    await vi.advanceTimersByTimeAsync(1000)
    expect(fixture.payloads).toHaveLength(1)
    expect(fixture.resolveRequests).toHaveLength(0)
    expect(wake).toHaveBeenCalledOnce()
  },
)

test('reset retires a pending positive reply and cancels a queued probe', async () => {
  const button = document.createElement('button')
  button.textContent = 'Sign in with a passkey'
  observe(() => document.body.append(button))
  vi.advanceTimersByTime(250)
  expect(messages).toHaveLength(1)
  observe(() => {
    button.textContent = 'Use your security key'
  })
  evidence.reset()
  await vi.advanceTimersByTimeAsync(1000)
  expect(messages).toHaveLength(1)
  expect(wake).not.toHaveBeenCalled()
})
