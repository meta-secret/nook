import { fireEvent, render, within } from '@testing-library/svelte'
import { createRawSnippet, tick } from 'svelte'
import { afterEach, beforeAll, describe, expect, test, vi } from 'vitest'
import initNookWasm from '$app-wasm'
import IssuedInvite from '$lib/components/onboard-device/IssuedInvite.svelte'
import JoinThisDevice from '$lib/components/join/JoinThisDevice.svelte'
import { IdentityJoinKind } from '$lib/vault/identity-control.svelte'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import enLocale from '../../../../../nook-platform/nook-app-common/locales/en.json' with { type: 'json' }

beforeAll(async () => {
  await initNookWasm()
})

afterEach(() => vi.unstubAllGlobals())

function receipt() {
  const vault = VaultStateTestFixture.create()
  vault.translations = JSON.stringify(enLocale)
  const issued = {
    code: 'e'.repeat(3000),
    passphrase: 'original invitation phrase',
    providerIds: ['chosen-cloud'],
    accounts: [
      { service: 'google-drive' as const, email: 'recipient@example.test' },
    ],
  }
  const props = {
    vault,
    issued,
    manualJoin: '',
    onNewInvite: vi.fn(),
    done: createRawSnippet(() => ({ render: () => '<span></span>' })),
  }
  const view = render(IssuedInvite, props)
  return { view, issued, vault, props }
}

function linkField(view: ReturnType<typeof receipt>['view']): HTMLInputElement {
  const field = view.getByTestId('onboarding-link-url')
  if (!(field instanceof HTMLInputElement))
    throw new Error('Expected join URL input')
  return field
}

describe('issued invitation', () => {
  test('copies the full URL for a link too long for a QR code', async () => {
    const writeText = vi.fn().mockResolvedValueOnce(true)
    vi.stubGlobal('navigator', { languages: ['en'], clipboard: { writeText } })
    const { view, issued } = receipt()
    expect(view.getByText(/recipient@example\.test/).textContent).toContain(
      'Google Drive',
    )
    expect(view.queryByTestId('enrollment-qr')).toBeFalsy()
    expect(view.getByTestId('onboard-qr-too-long')).toBeTruthy()
    const field = linkField(view)
    expect(field.value.endsWith(issued.code)).toBe(true)
    await fireEvent.click(view.getByTestId('copy-onboard-link-btn'))
    expect(writeText).toHaveBeenCalledWith(field.value)
    expect(
      view.getByTestId('onboard-show-link').getAttribute('aria-expanded'),
    ).toBe('false')
  })

  test.each([
    {},
    {
      clipboard: { writeText: vi.fn().mockRejectedValue(new Error('denied')) },
    },
  ])(
    'focuses and selects the complete emitted link when the clipboard cannot copy it',
    async (browser) => {
      vi.stubGlobal('navigator', { languages: ['en'], ...browser })
      const { view } = receipt()
      const field = linkField(view)
      await fireEvent.click(view.getByTestId('copy-onboard-link-btn'))
      expect(
        view.getByTestId('onboard-show-link').getAttribute('aria-expanded'),
      ).toBe('true')
      expect(document.activeElement).toBe(field)
      expect(field.selectionStart).toBe(0)
      expect(field.selectionEnd).toBe(field.value.length)
    },
  )

  test('keeps the issued code and passphrase together across a remount and clears both on lock', () => {
    const { view, issued, vault, props } = receipt()
    vault.issuedEnrollment = issued
    view.unmount()
    if (!vault.issuedEnrollment) throw new Error('missing invitation')
    const next = render(IssuedInvite, {
      ...props,
      issued: vault.issuedEnrollment,
    })
    expect(next.getByTestId('onboard-passphrase-display').textContent).toBe(
      issued.passphrase,
    )
    expect(linkField(next).value.endsWith(issued.code)).toBe(true)
    vault.clearUnlockedSession()
    expect(vault.enrollmentCode).toBe('')
    expect(vault.issuedEnrollment).toBe(false)
  })

  test('opening a link still requires its passphrase and admission before offline access', async () => {
    const vault = VaultStateTestFixture.create()
    vault.translations = JSON.stringify(enLocale)
    const onUseEnrollmentCode = vi.fn()
    const view = render(JoinThisDevice, {
      vault,
      code: 'invite',
      isVerifying: false,
      onUseEnrollmentCode,
    })
    expect(view.getByTestId('join-link-received').textContent).toBe(
      enLocale.add_device.receiver_opened,
    )
    expect(view.queryByTestId('join-admitted')).toBeFalsy()
    const form = within(view.getByTestId('join-form'))
    const submit = form.getByTestId<HTMLButtonElement>(
      'submit-enrollment-code-btn',
    )
    expect(submit.disabled).toBe(true)
    await fireEvent.input(form.getByTestId('enrollment-password-input'), {
      target: { value: 'separate phrase' },
    })
    await fireEvent.click(submit)
    expect(onUseEnrollmentCode).toHaveBeenCalledWith({
      code: 'invite',
      password: 'separate phrase',
      keys: [],
    })
    expect(view.queryByTestId('join-admitted')).toBeFalsy()
    vault.identityControl.join = {
      kind: IdentityJoinKind.Joined,
      identityLabel: 'Personal',
    }
    await tick()
    expect(view.getByTestId('join-admitted').textContent).toBe(
      enLocale.add_device.receiver_open_vault,
    )
    expect(view.queryByTestId('join-form')).toBeFalsy()
  })
})
