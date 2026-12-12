import { err, ok, type Result } from 'neverthrow'
import { NativeVaultStorageFailure } from '$lib/runtime/storage-failure'
import { describe, expect, test, vi } from 'vitest'
import { fireEvent, render, waitFor } from '@testing-library/svelte'
import type { ComponentProps } from 'svelte'
import {
  SentinelGenesisPhase,
  NookVaultManager,
  configured_vault_translation_catalog,
  type NookSentinelGenesisParticipantStatus,
  type NookSentinelGenesisStatus,
  type StartSentinelGenesisArgs,
} from '$app-wasm'
import type { SentinelGenesisParticipation } from '$lib/components/login/login-create-vault-chooser-contract'
import SentinelDashboardSurface from '$lib/components/login/SentinelDashboardSurface.svelte'
import { SentinelDashboard } from '$lib/components/login/sentinel-dashboard-state'
import { I18N_KEYS } from '../../../../nook-web-shared/src/generated/i18n-keys'
import type { VaultState } from '$lib/vault.svelte'
import {
  SentinelGenesisActions,
  SentinelGenesisDeliveryCompletionOutcome,
  SentinelGenesisFinalizationOutcome,
  SentinelGenesisParticipantResponseOutcome,
} from '$lib/vault/sentinel-genesis'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import { requireButtonElement, requireInputElement } from '../test-dom-helpers'

type GenesisDashboardProps = ComponentProps<typeof SentinelDashboardSurface>
type FieldInput = { target: { value: string } }

class GenesisFinalizationFixture {
  readonly previousParticipant = {
    deviceId: 'previous-participant',
    label: 'Previous participant',
    fingerprint: 'previous-fingerprint',
    free: vi.fn(),
    [Symbol.dispose]() {
      this.free()
    },
  } satisfies NookSentinelGenesisParticipantStatus
  readonly currentParticipant = {
    deviceId: 'current-participant',
    label: 'Current participant',
    fingerprint: 'current-fingerprint',
    free: vi.fn(),
    [Symbol.dispose]() {
      this.free()
    },
  } satisfies NookSentinelGenesisParticipantStatus
  readonly status: NookSentinelGenesisStatus = {
    phase: SentinelGenesisPhase.Inactive,
    participants: [],
    free: vi.fn(),
    [Symbol.dispose]() {
      this.free()
    },
  } satisfies NookSentinelGenesisStatus
  readonly failure = new Error('genesis finalization rejected')
  readonly manager = new NookVaultManager()
  readonly state: VaultState = VaultStateTestFixture.create()
  readonly prepare = vi.fn()
  readonly start = vi.fn<GenesisDashboardProps['onStart']>(async () => false)
  readonly finalizeAction = vi.fn(async () =>
    ok(SentinelGenesisFinalizationOutcome.Finalized),
  )

  constructor() {
    vi.spyOn(this.manager, 'finalize_sentinel_genesis').mockRejectedValue(
      this.failure,
    )
    vi.spyOn(this.manager, 'sentinel_genesis_status').mockImplementation(
      () => this.status,
    )
    vi.spyOn(this.manager, 'start_sentinel_genesis').mockRejectedValue(
      this.failure,
    )
    this.state.deviceId = 'initiator'
    this.state.isVerifying = false
    this.state.errorMsg = ''
    this.state.dismissSuccess = vi.fn()
    this.state.clearSentinelGenesisStore = vi.fn()
    this.state.initDeviceIdentity = vi.fn(async () =>
      ok({ deviceId: 'initiator', devicePublicKey: 'initiator-public-key' }),
    )
    this.state.sentinelGenesisPhase = SentinelGenesisPhase.ReadyToFinalize
    this.state.sentinelGenesisParticipantCount = 1
    this.state.sentinelGenesisParticipants = [this.previousParticipant]
    this.state.openManager(this.manager)
    const immediateStorage = async <Value, Failure = Error>(
      operation: () => Result<Value, Failure> | Promise<Result<Value, Failure>>,
    ): Promise<Result<Value, Failure>> => operation()
    this.state.enqueueStorage = immediateStorage
    this.state.t = (request: Parameters<VaultState['t']>[0]) =>
      typeof request === 'string' ? request : request.key
  }

  retain(phase: SentinelGenesisPhase): void {
    this.setStatusPhase(phase)
    Object.defineProperty(this.status, 'participants', {
      configurable: true,
      value: [this.currentParticipant],
    })
  }

  setStatusPhase(phase: SentinelGenesisPhase): void {
    Object.defineProperty(this.status, 'phase', {
      configurable: true,
      value: phase,
    })
  }

  async reject(): Promise<void> {
    await expect(
      new SentinelGenesisActions(this.state).finalize(),
    ).resolves.toEqual(err(new NativeVaultStorageFailure(this.failure)))
    expect(this.manager.sentinel_genesis_status).toHaveBeenCalledOnce()
    expect(this.previousParticipant.free).toHaveBeenCalledOnce()
    expect(this.status.free).toHaveBeenCalledOnce()
    expect(this.currentParticipant.free).not.toHaveBeenCalled()
    expect(this.state.sentinelGenesisPhase).toBe(this.status.phase)
    expect(this.state.sentinelGenesisParticipants).toStrictEqual(
      this.status.participants,
    )
    expect(this.state.sentinelGenesisParticipantCount).toBe(
      this.status.participants.length,
    )
    expect(this.state.errorMsg).toBe('')
    expect(this.state.isVerifying).toBe(false)
    expect(this.manager.start_sentinel_genesis).not.toHaveBeenCalled()
    expect(this.manager.finalize_sentinel_genesis).toHaveBeenCalledOnce()
  }

  dashboardProps(dashboard: SentinelDashboard): GenesisDashboardProps {
    const props: GenesisDashboardProps = {
      vault: this.state,
      dashboard,
      participantResponse: '',
      name: 'Genesis fixture',
      participantCount: 3,
      threshold: 2,
      status: this.state.sentinelGenesisPhase,
      request: '',
      participants: this.state.sentinelGenesisParticipants,
      deliveries: [],
      isBusy: this.state.isVerifying,
      initiatorFingerprint: 'initiator-fingerprint',
      initiatorKeyLoading: false,
      onPrepareInitiator: this.prepare,
      onBack: vi.fn(),
      onStart: this.start,
      onAddParticipant: vi.fn(async () =>
        ok(SentinelGenesisParticipantResponseOutcome.Added),
      ),
      onFinalizeSentinelGenesis: this.finalizeAction,
      onCompleteSentinelGenesisDelivery: vi.fn(async () =>
        ok(SentinelGenesisDeliveryCompletionOutcome.Completed),
      ),
    }
    return props
  }

  renderDashboard(surface: SentinelDashboard) {
    return render(SentinelDashboardSurface, this.dashboardProps(surface))
  }

  expectNoAutomaticAction(): void {
    expect(this.start).not.toHaveBeenCalled()
    expect(this.prepare).not.toHaveBeenCalled()
    expect(this.finalizeAction).not.toHaveBeenCalled()
  }
}

describe('Sentinel participant admission', () => {
  for (const surface of [
    SentinelDashboard.CardStack,
    SentinelDashboard.Terminal,
  ]) {
    test(`${surface} copies the selected oversized delivery in full`, async () => {
      const fixture = new GenesisFinalizationFixture()
      const writeText = vi.fn<Clipboard['writeText']>().mockResolvedValue()
      vi.stubGlobal('navigator', {
        languages: ['en'],
        clipboard: { writeText },
      })
      try {
        const props: GenesisDashboardProps = {
          ...fixture.dashboardProps(surface),
          status: SentinelGenesisPhase.DeliveringShares,
          deliveries: ['initiator', 'first', 'second'].map((deviceId) => ({
            deviceId,
            fingerprint: deviceId,
            payload: deviceId.repeat(700),
            free: vi.fn(),
            [Symbol.dispose]() {
              this.free()
            },
          })),
        }
        const view = render(SentinelDashboardSurface, props)
        const buttons = view.getAllByTestId('sentinel-genesis-copy-delivery')
        expect(buttons).toHaveLength(2)
        const [first, second] = buttons
        if (!first || !second) throw new Error('Missing delivery copy buttons')
        await fireEvent.click(second)
        expect(writeText).toHaveBeenCalledExactlyOnceWith('second'.repeat(700))
        expect(second.textContent).toContain(I18N_KEYS.CommonCopied)
        expect(first.textContent).toContain(I18N_KEYS.CommonCopy)
      } finally {
        vi.unstubAllGlobals()
      }
    })

    test(`${surface} retains the next response arriving during admission`, async () => {
      const fixture = new GenesisFinalizationFixture()
      let finish = () => {}
      const saving = new Promise<void>((resolve) => {
        finish = resolve
      })
      const onAddParticipant = vi.fn<
        NonNullable<GenesisDashboardProps['onAddParticipant']>
      >(async () => {
        await saving
        return ok(SentinelGenesisParticipantResponseOutcome.Added)
      })
      const props: GenesisDashboardProps = {
        ...fixture.dashboardProps(surface),
        status: SentinelGenesisPhase.CollectingParticipants,
        participantResponse: 'first response',
        onAddParticipant,
      }
      const view = render(SentinelDashboardSurface, props)
      const response = view.getByTestId('sentinel-genesis-response-input')
      const add = requireButtonElement(
        view.getByTestId('sentinel-genesis-add-participant'),
      )
      const first: SentinelGenesisParticipation = {
        payload: 'first response',
        ...(surface === SentinelDashboard.CardStack && {
          participantLabel: 'Member B',
        }),
      }
      const second: SentinelGenesisParticipation = {
        payload: 'second response',
        ...(surface === SentinelDashboard.CardStack && {
          participantLabel: 'Member C',
        }),
      }
      switch (surface) {
        case SentinelDashboard.CardStack: {
          const member: FieldInput = { target: { value: 'Member B' } }
          await fireEvent.input(
            view.getByTestId('sentinel-genesis-participant-name'),
            member,
          )
          break
        }
        case SentinelDashboard.Terminal: {
          const input: FieldInput = { target: { value: first.payload } }
          await fireEvent.input(response, input)
          break
        }
      }
      await fireEvent.click(add)
      expect(onAddParticipant).toHaveBeenCalledExactlyOnceWith(first)
      expect(add.disabled).toBe(true)
      switch (surface) {
        case SentinelDashboard.CardStack: {
          const updated: GenesisDashboardProps = {
            ...props,
            participantResponse: second.payload,
          }
          await view.rerender(updated)
          const label = requireInputElement(
            view.getByTestId('sentinel-genesis-participant-name'),
          )
          expect(label.value).toBe('')
          const member: FieldInput = { target: { value: 'Member C' } }
          await fireEvent.input(label, member)
          break
        }
        case SentinelDashboard.Terminal: {
          const input: FieldInput = { target: { value: second.payload } }
          await fireEvent.input(response, input)
          break
        }
      }
      finish()
      await waitFor(() => expect(add.disabled).toBe(false))
      expect(onAddParticipant).toHaveBeenCalledTimes(1)
      await fireEvent.click(add)
      expect(onAddParticipant).toHaveBeenLastCalledWith(second)
    })
  }
})

describe('Sentinel genesis finalization projection', () => {
  test.each([
    ['en', 'This device · Participant 01'],
    ['ru', 'Это устройство · Участник 01'],
  ] as const)(
    'localizes the current participant heading in %s',
    (locale, heading) => {
      const vault = VaultStateTestFixture.create()
      vault.locale = locale
      vault.translations = configured_vault_translation_catalog(locale)
      const fixture = new GenesisFinalizationFixture()
      const props: GenesisDashboardProps = {
        ...fixture.dashboardProps(SentinelDashboard.CardStack),
        vault,
      }
      const view = render(SentinelDashboardSurface, props)
      expect(view.getByText(heading)).toBeTruthy()
    },
  )

  test('a fresh terminal needs a name before starting with its selected policy', async () => {
    const fixture = new GenesisFinalizationFixture()
    const props: GenesisDashboardProps = {
      ...fixture.dashboardProps(SentinelDashboard.Terminal),
      status: SentinelGenesisPhase.Inactive,
      participants: [],
      initiatorFingerprint: '',
      name: '',
    }
    const view = render(SentinelDashboardSurface, props)
    const name = requireInputElement(
      view.getByTestId('sentinel-genesis-name-input'),
    )
    expect(name.value).toBe('')
    await fireEvent.click(
      view.getByTestId('sentinel-genesis-participant-count'),
    )
    await fireEvent.click(view.getByTestId('sentinel-genesis-threshold'))
    const begin = requireButtonElement(
      view.getByTestId('sentinel-genesis-start'),
    )
    expect(begin.disabled).toBe(true)
    const blank: FieldInput = { target: { value: '   ' } }
    await fireEvent.input(name, blank)
    expect(begin.disabled).toBe(true)
    expect(fixture.start).not.toHaveBeenCalled()
    const draft: FieldInput = { target: { value: '  Terminal quorum  ' } }
    await fireEvent.input(name, draft)
    expect(begin.disabled).toBe(false)
    await fireEvent.click(begin)
    const request: StartSentinelGenesisArgs = {
      label: 'Terminal quorum',
      participantCount: 3,
      threshold: 2,
    }
    expect(fixture.start).toHaveBeenCalledExactlyOnceWith(request)
    const collecting: GenesisDashboardProps = {
      ...props,
      status: SentinelGenesisPhase.CollectingParticipants,
    }
    await view.rerender(collecting)
    expect(view.queryByTestId('sentinel-genesis-name-input')).toBeFalsy()
  })

  test('a pending Start leaves the card policy visible until the ceremony phase changes', async () => {
    const fixture = new GenesisFinalizationFixture()
    const props: GenesisDashboardProps = {
      ...fixture.dashboardProps(SentinelDashboard.CardStack),
      status: SentinelGenesisPhase.Inactive,
      name: '  Genesis fixture  ',
    }
    let finish = () => {}
    const start = new Promise<boolean>((resolve) => {
      finish = () => resolve(true)
    })
    fixture.start.mockReturnValueOnce(start)
    const view = render(SentinelDashboardSurface, props)
    await fireEvent.click(
      view.getByTestId('sentinel-onboarding-continue-policy'),
    )
    const begin = requireButtonElement(
      view.getByTestId('sentinel-onboarding-continue-devices'),
    )
    await fireEvent.click(begin)
    expect(begin.disabled).toBe(true)
    const request: StartSentinelGenesisArgs = {
      label: 'Genesis fixture',
      participantCount: 3,
      threshold: 2,
    }
    expect(fixture.start).toHaveBeenCalledExactlyOnceWith(request)
    finish()
    await waitFor(() => expect(begin.disabled).toBe(false))
    expect(view.getByTestId('sentinel-genesis-policy-step')).toBeTruthy()
    const collecting: GenesisDashboardProps = {
      ...props,
      status: SentinelGenesisPhase.CollectingParticipants,
    }
    await view.rerender(collecting)
    expect(view.getByTestId('sentinel-genesis-participant-fields')).toBeTruthy()
    const inactive: GenesisDashboardProps = {
      ...props,
      status: SentinelGenesisPhase.Inactive,
    }
    await view.rerender(inactive)
    expect(view.getByTestId('sentinel-genesis-name-step')).toBeTruthy()
    expect(fixture.start).toHaveBeenCalledTimes(1)
  })

  test('retains collecting admission state with Finalize disabled', async () => {
    const fixture = new GenesisFinalizationFixture()
    fixture.retain(SentinelGenesisPhase.CollectingParticipants)
    await fixture.reject()
    const view = fixture.renderDashboard(SentinelDashboard.CardStack)
    const button = requireButtonElement(
      view.getByTestId('sentinel-genesis-finalize'),
    )
    expect(button.disabled).toBe(true)
    expect(view.getByTestId('sentinel-genesis-participant-fields')).toBeTruthy()
    fixture.expectNoAutomaticAction()
    view.unmount()
  })

  test('retains ready admission state and finalizes only after an explicit click', async () => {
    const fixture = new GenesisFinalizationFixture()
    fixture.retain(SentinelGenesisPhase.ReadyToFinalize)
    await fixture.reject()
    const view = fixture.renderDashboard(SentinelDashboard.CardStack)
    const button = requireButtonElement(
      view.getByTestId('sentinel-genesis-finalize'),
    )
    expect(button.disabled).toBe(false)
    fixture.expectNoAutomaticAction()
    await fireEvent.click(button)
    expect(fixture.finalizeAction).toHaveBeenCalledOnce()
    view.unmount()
  })

  test('removes stale readiness after issuance failure and waits for explicit setup navigation', async () => {
    const fixture = new GenesisFinalizationFixture()
    await fixture.reject()
    const view = fixture.renderDashboard(SentinelDashboard.CardStack)
    expect(view.queryAllByTestId('sentinel-genesis-finalize')).toHaveLength(0)
    expect(
      view.queryAllByTestId('sentinel-genesis-ceremony-step'),
    ).toHaveLength(0)
    fixture.expectNoAutomaticAction()
    await fireEvent.click(
      view.getByTestId('sentinel-onboarding-continue-policy'),
    )
    expect(fixture.start).not.toHaveBeenCalled()
    await fireEvent.click(
      view.getByTestId('sentinel-onboarding-continue-devices'),
    )
    expect(fixture.start).toHaveBeenCalledOnce()
    expect(fixture.finalizeAction).not.toHaveBeenCalled()
    view.unmount()
  })

  for (const surface of [
    SentinelDashboard.CardStack,
    SentinelDashboard.Terminal,
  ]) {
    test(`${surface} preserves explicit completion after read failure and removes it after confirmed absence`, async () => {
      const fixture = new GenesisFinalizationFixture()
      fixture.setStatusPhase(SentinelGenesisPhase.AwaitingCompletionCheck)
      await fixture.reject()
      const view = fixture.renderDashboard(surface)
      const button = requireButtonElement(
        view.getByTestId('sentinel-genesis-finalize'),
      )
      expect(button.disabled).toBe(false)
      expect(button.textContent).toContain(
        I18N_KEYS.LoginSentinelGenesisPhaseAwaitingCompletionCheck,
      )
      expect(
        view.queryAllByTestId('sentinel-genesis-request-output'),
      ).toHaveLength(0)
      expect(
        view.queryAllByTestId('sentinel-genesis-copy-request'),
      ).toHaveLength(0)
      fixture.expectNoAutomaticAction()
      await fireEvent.click(button)
      expect(fixture.finalizeAction).toHaveBeenCalledOnce()
      await expect(
        new SentinelGenesisActions(fixture.state).finalize(),
      ).resolves.toEqual(err(new NativeVaultStorageFailure(fixture.failure)))
      await view.rerender(fixture.dashboardProps(surface))
      expect(
        requireButtonElement(view.getByTestId('sentinel-genesis-finalize'))
          .disabled,
      ).toBe(false)
      expect(fixture.state.sentinelGenesisPhase).toBe(
        SentinelGenesisPhase.AwaitingCompletionCheck,
      )
      fixture.setStatusPhase(SentinelGenesisPhase.Inactive)
      await expect(
        new SentinelGenesisActions(fixture.state).finalize(),
      ).resolves.toEqual(err(new NativeVaultStorageFailure(fixture.failure)))
      await view.rerender(fixture.dashboardProps(surface))
      expect(view.queryAllByTestId('sentinel-genesis-finalize')).toHaveLength(0)
      expect(fixture.manager.start_sentinel_genesis).not.toHaveBeenCalled()
      expect(fixture.manager.finalize_sentinel_genesis).toHaveBeenCalledTimes(3)
      if (surface === SentinelDashboard.CardStack) {
        expect(
          view.getByTestId('sentinel-onboarding-continue-policy'),
        ).toBeTruthy()
      } else {
        expect(
          view.getByTestId('sentinel-genesis-participant-count'),
        ).toBeTruthy()
      }
      view.unmount()
    })

    test(`${surface} exposes discovered pending output after an explicit Start rejection`, async () => {
      const fixture = new GenesisFinalizationFixture()
      fixture.state.sentinelGenesisPhase = SentinelGenesisPhase.Inactive
      fixture.setStatusPhase(SentinelGenesisPhase.AwaitingCompletionCheck)
      const request: Parameters<SentinelGenesisActions['start']>[0] = {
        args: { label: 'Genesis fixture', participantCount: 3, threshold: 2 },
      }
      await expect(
        new SentinelGenesisActions(fixture.state).start(request),
      ).resolves.toEqual(err(new NativeVaultStorageFailure(fixture.failure)))
      expect(fixture.manager.sentinel_genesis_status).toHaveBeenCalledOnce()
      expect(fixture.state.sentinelGenesisPhase).toBe(
        SentinelGenesisPhase.AwaitingCompletionCheck,
      )
      expect(fixture.state.isVerifying).toBe(false)
      const view = fixture.renderDashboard(surface)
      const button = requireButtonElement(
        view.getByTestId('sentinel-genesis-finalize'),
      )
      expect(button.disabled).toBe(false)
      fixture.expectNoAutomaticAction()
      expect(fixture.manager.finalize_sentinel_genesis).not.toHaveBeenCalled()
      await fireEvent.click(button)
      expect(fixture.finalizeAction).toHaveBeenCalledOnce()
      expect(fixture.manager.start_sentinel_genesis).toHaveBeenCalledOnce()
      view.unmount()
    })
  }
})
