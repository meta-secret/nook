import {
  afterEach,
  assert,
  beforeEach,
  describe,
  expect,
  test,
  vi,
} from 'vitest'
import { Deferred, Effect } from 'effect'
import {
  focusedCredentialInteraction as interaction,
  focusedCredentialTargetSensor as sensor,
  FocusedSurfaceKind,
  FocusedUiDisposition,
} from '../../../../nook-web-extension/src/content/autofill/focused-credential-interaction'
import {
  autofillActivity,
  widgetState,
  WidgetCredentialActuation,
} from '../../../../nook-web-extension/src/content/autofill/state'
import { workflowUi } from '../../../../nook-web-extension/src/content/autofill/workflow-ui'
import { PilotVaultConnectionKind } from '../../../../nook-web-extension/src/content/autofill/widget-presentation-state'
import {
  authenticationRuntimeTransport as transport,
  RuntimeMessageDeliveryKind,
} from '../../../../nook-web-extension/src/content/autofill/runtime-message-adapter'
import { FocusedFieldRecognitionOperation } from '../../../../nook-web-extension/src/offscreen/session-focused-field-recognition'
import { FocusedCredentialOpportunity } from '../../../../nook-web-shared/src/extension/nook-companion-wasm/nook_companion_wasm.js'
import { CompanionWasmSessionMessageType as Message } from '../../../../nook-web-shared/src/extension/companion-wasm-runtime-messages'

vi.mock(
  '../../../../nook-web-extension/src/content/autofill/widget-shell',
  () => ({
    authenticationWidgetShell: {
      createWidgetShell: () => ({
        host: document.createElement('aside'),
        continueButton: document.createElement('button'),
      }),
      mountWidgetShell: ({ shell }: { shell: { host: HTMLElement } }) => {
        document.body.append(shell.host)
        widgetState.attachHost(shell.host)
      },
    },
  }),
)

type Delivery = Awaited<
  ReturnType<typeof transport.sendCompanionWasmRuntimeMessage>
>
const unavailable: Delivery = { kind: RuntimeMessageDeliveryKind.Unavailable }
const mismatch: Delivery = {
  kind: RuntimeMessageDeliveryKind.Delivered,
  response: {
    focusedOpportunity: FocusedCredentialOpportunity.Username,
    focusedSelection: { credential: 'CurrentPassword' },
  },
}

class PassiveScan {
  readonly field = document.createElement('input')
  readonly send = vi
    .spyOn(transport, 'sendCompanionWasmRuntimeMessage')
    .mockImplementation((message) => {
      switch (true) {
        case message.type === Message.ClassifyFocusedCredentialField ||
          message.type === Message.RevalidateFocusedCredentialField: {
          const delivery: Delivery = {
            kind: RuntimeMessageDeliveryKind.Delivered,
            response: new FocusedFieldRecognitionOperation(message).run(),
          }
          return Effect.runPromise(Effect.succeed(delivery))
        }
        case true:
          break
      }
      throw new Error('Unexpected runtime request during passive rescan')
    })
  async mount() {
    this.field.autocomplete = 'username'
    document.body.append(this.field)
    sensor.retain(this.field)
    expect(await interaction.tryRender()).toBe(FocusedUiDisposition.Ready)
    expect(this.messages()).toEqual([Message.ClassifyFocusedCredentialField])
    this.send.mockClear()
  }
  messages() {
    return this.send.mock.calls.map(([message]) => message.type)
  }
}
beforeEach(() => {
  widgetState.dismissed = false
  const connected: Awaited<
    ReturnType<typeof workflowUi.loadPilotVaultConnection>
  > = { kind: PilotVaultConnectionKind.Connected }
  vi.spyOn(workflowUi, 'loadPilotVaultConnection').mockResolvedValue(connected)
  vi.spyOn(workflowUi, 'translatedMessage').mockReturnValue(
    'Translated fixture',
  )
})
afterEach(() => {
  workflowUi.removeWidget()
  widgetState.busy = false
  widgetState.credentialActuation = WidgetCredentialActuation.Idle
  interaction.clear()
  document.body.replaceChildren()
  vi.restoreAllMocks()
})

describe('retaining a focused presentation between unrelated changes', () => {
  test('checks the mounted field without messaging or inspecting its value', async () => {
    const scan = new PassiveScan()
    expect(interaction.canRetainPassiveSurface()).toBe(false)
    await scan.mount()
    scan.field.focus()
    const value = vi.spyOn(scan.field, 'value', 'get')
    document.body.append(document.createElement('button'))
    expect(interaction.canRetainPassiveSurface()).toBe(true)
    expect(interaction.canRetainPassiveSurface()).toBe(true)
    expect(value).not.toHaveBeenCalled()
    expect(scan.messages()).toEqual([])
    expect(workflowUi.loadPilotVaultConnection).toHaveBeenCalledOnce()
  })
  test.each([
    'blur',
    'new target',
    'new origin',
    'detached',
    'disabled',
    'readonly',
    'hidden ancestor',
    'metadata',
    'busy',
    'selection',
    'dismissed',
    'detached widget',
    'cleared',
  ])('rejects %s without messaging', async (change) => {
    const scan = new PassiveScan()
    await scan.mount()
    const container = document.createElement('section')
    document.body.append(container)
    container.append(scan.field)
    scan.field.focus()
    expect(interaction.canRetainPassiveSurface()).toBe(true)
    switch (change) {
      case 'blur':
        scan.field.blur()
        break
      case 'new target':
        sensor.retain(scan.field)
        break
      case 'new origin':
        vi.spyOn(location, 'origin', 'get').mockReturnValue(
          'https://other.example',
        )
        break
      case 'detached':
        scan.field.remove()
        break
      case 'disabled':
        scan.field.disabled = true
        break
      case 'readonly':
        scan.field.readOnly = true
        break
      case 'hidden ancestor':
        container.style.display = 'none'
        break
      case 'metadata':
        scan.field.autocomplete = 'one-time-code'
        break
      case 'busy':
        widgetState.busy = true
        break
      case 'selection':
        widgetState.credentialActuation =
          WidgetCredentialActuation.FocusedSelection
        break
      case 'dismissed':
        widgetState.dismissed = true
        break
      case 'detached widget':
        document.querySelector('aside')?.remove()
        break
      case 'cleared':
        interaction.clear()
        break
    }
    expect(interaction.canRetainPassiveSurface()).toBe(false)
    expect(scan.messages()).toEqual([])
  })
  test('a changed form owner needs a live scan even if the field metadata matches', async () => {
    const scan = new PassiveScan()
    await scan.mount()
    scan.field.focus()
    const form = document.createElement('form')
    form.id = 'other-login'
    document.body.append(form)
    scan.field.setAttribute('form', form.id)
    expect(scan.field.form).toBe(form)
    expect(interaction.canRetainPassiveSurface()).toBe(false)
    expect(await interaction.tryRender()).toBe(FocusedUiDisposition.Ready)
    expect(scan.messages()).toEqual([Message.RevalidateFocusedCredentialField])
    expect(interaction.canRetainPassiveSurface()).toBe(true)
  })
  test('opening the picker always revalidates and prevents passive reuse', async () => {
    const scan = new PassiveScan()
    await scan.mount()
    scan.field.focus()
    expect(interaction.canRetainPassiveSurface()).toBe(true)
    const response = Effect.runSync(Deferred.make<Delivery>())
    scan.send.mockReturnValueOnce(Effect.runPromise(Deferred.await(response)))
    const pending = interaction.choose()
    expect(interaction.canRetainPassiveSurface()).toBe(false)
    expect(scan.messages()).toEqual([Message.RevalidateFocusedCredentialField])
    Effect.runSync(Deferred.succeed(response, unavailable))
    await pending
    expect(interaction.canRetainPassiveSurface()).toBe(false)
  })
})

describe('passive focused credential scans', () => {
  test('typing on the retained field requires only fresh Rust revalidation', async () => {
    const scan = new PassiveScan()
    await scan.mount()
    scan.field.value = 'typed-value'
    expect(await interaction.tryRender()).toBe(FocusedUiDisposition.Ready)
    expect(scan.messages()).toEqual([Message.RevalidateFocusedCredentialField])
    expect(JSON.stringify(scan.send.mock.calls)).not.toContain(scan.field.value)
    expect(workflowUi.loadPilotVaultConnection).toHaveBeenCalledOnce()
  })
  test.each(['click', 'metadata'])(
    'refreshes the validated snapshot after a same-input %s',
    async (change) => {
      const scan = new PassiveScan()
      await scan.mount()
      switch (change) {
        case 'click':
          vi.spyOn(autofillActivity, 'selectionReleased').mockImplementation(
            () => {},
          )
          scan.field.addEventListener('click', sensor.observe.bind(sensor))
          scan.field.click()
          break
        case 'metadata':
          scan.field.maxLength = 80
          break
      }
      expect(await interaction.tryRender()).toBe(FocusedUiDisposition.Ready)
      expect(scan.messages()).toEqual([
        Message.ClassifyFocusedCredentialField,
        Message.RevalidateFocusedCredentialField,
      ])
      scan.send.mockClear()
      expect(await interaction.tryRender()).toBe(FocusedUiDisposition.Ready)
      expect(scan.messages()).toEqual([
        Message.RevalidateFocusedCredentialField,
      ])
      expect(workflowUi.loadPilotVaultConnection).toHaveBeenCalledOnce()
    },
  )
  test('a superseded reuse never advances the validated snapshot', async () => {
    const scan = new PassiveScan()
    await scan.mount()
    scan.field.maxLength = 80
    const recognize = scan.send.getMockImplementation()
    assert.isDefined(recognize)
    scan.send
      .mockImplementationOnce(recognize)
      .mockImplementationOnce((message) => {
        autofillActivity.invalidate()
        return recognize(message)
      })
    expect(await interaction.tryRender()).toBe(FocusedUiDisposition.Unavailable)
    scan.send.mockClear()
    expect(await interaction.tryRender()).toBe(FocusedUiDisposition.Ready)
    expect(scan.messages()).toEqual([
      Message.ClassifyFocusedCredentialField,
      Message.RevalidateFocusedCredentialField,
    ])
  })
  test('a different input needs its own classification before passive revalidation', async () => {
    const scan = new PassiveScan()
    await scan.mount()
    const other = document.createElement('input')
    other.autocomplete = scan.field.autocomplete
    document.body.append(other)
    sensor.retain(other)
    expect(await interaction.tryRender()).toBe(FocusedUiDisposition.Ready)
    expect(scan.messages()).toEqual([Message.ClassifyFocusedCredentialField])
    expect(workflowUi.loadPilotVaultConnection).toHaveBeenCalledTimes(2)
    scan.send.mockClear()
    expect(await interaction.tryRender()).toBe(FocusedUiDisposition.Ready)
    expect(scan.messages()).toEqual([Message.RevalidateFocusedCredentialField])
  })
  test('changed role uses ordinary classification and mounts a new opportunity', async () => {
    const scan = new PassiveScan()
    await scan.mount()
    scan.field.type = 'password'
    scan.field.autocomplete = 'current-password'
    expect(await interaction.tryRender()).toBe(FocusedUiDisposition.Ready)
    expect(scan.messages()).toEqual([Message.ClassifyFocusedCredentialField])
    expect(workflowUi.loadPilotVaultConnection).toHaveBeenCalledTimes(2)
  })
  test.each(['removed', 'disabled', 'readonly'])(
    'rejects a %s target before contacting the runtime',
    async (change) => {
      const scan = new PassiveScan()
      await scan.mount()
      switch (change) {
        case 'removed':
          scan.field.remove()
          break
        case 'disabled':
          scan.field.disabled = true
          break
        case 'readonly':
          scan.field.readOnly = true
          break
      }
      expect(await interaction.tryRender()).toBe(
        FocusedUiDisposition.Unavailable,
      )
      expect(scan.messages()).toEqual([])
      expect(interaction.hasSurface).toBe(FocusedSurfaceKind.Empty)
    },
  )
  test.each(['unavailable', 'failed', 'credential mismatch'])(
    'fails closed on %s without another approval',
    async (failure) => {
      const scan = new PassiveScan()
      await scan.mount()
      switch (failure) {
        case 'unavailable':
          scan.send.mockResolvedValueOnce(unavailable)
          break
        case 'failed':
          scan.send.mockRejectedValueOnce(new Error('transport failed'))
          break
        case 'credential mismatch':
          scan.send.mockResolvedValueOnce(mismatch)
          break
      }
      expect(await interaction.tryRender()).toBe(
        FocusedUiDisposition.Unavailable,
      )
      expect(scan.messages()).toEqual([
        Message.RevalidateFocusedCredentialField,
      ])
      expect(interaction.hasSurface).toBe(FocusedSurfaceKind.Empty)
    },
  )
  test('rejects metadata drift even after Rust approved the earlier observation', async () => {
    const scan = new PassiveScan()
    await scan.mount()
    const pending = interaction.tryRender()
    expect(scan.messages()).toEqual([Message.RevalidateFocusedCredentialField])
    scan.field.autocomplete = 'one-time-code'
    expect(await pending).toBe(FocusedUiDisposition.Unavailable)
    expect(interaction.hasSurface).toBe(FocusedSurfaceKind.Empty)
  })
  test.each(['refocus', 'new scan', 'replacement'])(
    'a late refusal cannot clear a %s',
    async (change) => {
      const scan = new PassiveScan()
      await scan.mount()
      const response = Effect.runSync(Deferred.make<Delivery>())
      scan.send.mockReturnValueOnce(Effect.runPromise(Deferred.await(response)))
      const pending = interaction.tryRender()
      expect(scan.messages()).toEqual([
        Message.RevalidateFocusedCredentialField,
      ])
      switch (change) {
        case 'refocus':
          sensor.retain(scan.field)
          break
        case 'new scan':
          autofillActivity.invalidate()
          break
        case 'replacement':
          scan.field.type = 'password'
          scan.field.autocomplete = 'current-password'
          expect(await interaction.tryRender()).toBe(FocusedUiDisposition.Ready)
          break
      }
      const retained = sensor.target
      Effect.runSync(Deferred.succeed(response, unavailable))
      expect(await pending).toBe(FocusedUiDisposition.Unavailable)
      expect(sensor.target).toBe(retained)
      expect(interaction.hasSurface).toBe(FocusedSurfaceKind.Visible)
    },
  )
})
