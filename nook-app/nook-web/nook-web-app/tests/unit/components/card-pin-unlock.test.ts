import { fireEvent, render } from '@testing-library/svelte'
import { flushSync, type ComponentProps } from 'svelte'
import { describe, expect, test, vi } from 'vitest'
import { DeviceProtectionStatus } from '$app-wasm'
import { I18N_KEYS } from '../../../../nook-web-shared/src/generated/i18n-keys'
import { DeviceRecoveryKind } from '$lib/components/device-recovery'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import CardPinUnlock from '../../../../nook-web-shared/src/vault-app/lib/components/identities/CardPinUnlock.svelte'

class CardPinUnlockScenario {
  static render(isVerifying = false) {
    const vault = VaultStateTestFixture.create()
    vi.spyOn(vault, 't').mockImplementation((request) =>
      typeof request === 'string' ? request : request.key,
    )
    vault.deviceProtectionStatus = DeviceProtectionStatus.Pin
    const props: ComponentProps<typeof CardPinUnlock> = {
      vault,
      isVerifying,
      onUnlock: vi.fn(),
      onCancel: vi.fn(),
    }
    return { vault, props, view: render(CardPinUnlock, props) }
  }
}

describe('PIN unlock on an identity card', () => {
  test('only submission sends the entered PIN and cancel never submits', async () => {
    const { props, view } = CardPinUnlockScenario.render()
    const pin = view.getByLabelText(I18N_KEYS.DeviceProtectionPinLabel)
    const submit = view.getByTestId('card-pin-submit')
    expect(pin.getAttribute('type')).toBe('password')
    expect(pin.getAttribute('autocomplete')).toBe('current-password')
    expect(submit.hasAttribute('disabled')).toBe(true)
    const input: Parameters<typeof fireEvent.input>[1] = {
      target: { value: '0123' },
    }
    await fireEvent.input(pin, input)
    expect(submit.hasAttribute('disabled')).toBe(false)
    const cancel: Parameters<typeof view.getByRole>[1] = {
      name: I18N_KEYS.CommonCancel,
    }
    await fireEvent.click(view.getByRole('button', cancel))
    expect(props.onCancel).toHaveBeenCalledOnce()
    expect(props.onUnlock).not.toHaveBeenCalled()
    await fireEvent.click(submit)
    expect(props.onUnlock).toHaveBeenCalledExactlyOnceWith('0123')
  })

  test('a wrong PIN shows why and offers PIN recovery in the prompt', () => {
    const { vault, view } = CardPinUnlockScenario.render()
    expect(view.queryAllByTestId('card-pin-error')).toHaveLength(0)
    expect(view.queryAllByTestId('device-recovery')).toHaveLength(0)

    vault.errorMsg = 'The PIN did not unlock this browser.'
    flushSync()

    expect(view.getByTestId('card-pin-error').textContent).toContain(
      'The PIN did not unlock this browser.',
    )
    expect(view.getByTestId('device-recovery').dataset.kind).toBe(
      DeviceRecoveryKind.Pin,
    )
  })

  test('an unlock in progress hides the last failure', () => {
    const { vault, view } = CardPinUnlockScenario.render(true)
    vault.errorMsg = 'The PIN did not unlock this browser.'
    flushSync()

    expect(view.queryAllByTestId('card-pin-error')).toHaveLength(0)
    expect(view.queryAllByTestId('device-recovery')).toHaveLength(0)
  })
})
