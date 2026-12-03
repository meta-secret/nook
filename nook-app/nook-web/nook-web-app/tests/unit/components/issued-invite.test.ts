import { fireEvent, render } from '@testing-library/svelte'
import { createRawSnippet } from 'svelte'
import { afterEach, beforeAll, describe, expect, test, vi } from 'vitest'
import initNookWasm from '$app-wasm'
import IssuedInvite from '$lib/components/onboard-device/IssuedInvite.svelte'
import JoinThisDevice from '$lib/components/join/JoinThisDevice.svelte'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import enLocale from '../../../../../nook-platform/nook-app-common/locales/en.json' with { type: 'json' }

beforeAll(async () => {
  await initNookWasm()
})

afterEach(() => vi.unstubAllGlobals())

function receipt(code = 'e'.repeat(3000)) {
  const vault = VaultStateTestFixture.create()
  vault.translations = JSON.stringify(enLocale)
  const issued = {
    code,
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
  test('shows the scan instruction and one square symbol for a fitting link', () => {
    const { view } = receipt('example-invite')
    const qr = view.getByRole('img', { name: enLocale.add_device.qr_label })
    expect(qr.querySelector('svg')?.getAttribute('shape-rendering')).toBe(
      'crispEdges',
    )
    expect(
      view.getByRole('heading', { name: enLocale.add_device.open_title }),
    ).toBe(document.activeElement)
    expect(view.getByTestId('onboard-handoff-method').textContent?.trim()).toBe(
      enLocale.add_device.open_scan,
    )
    expect(view.queryByTestId('onboard-qr-too-long')).toBeFalsy()
  })

  test('keeps the link as the second step when no recipient is required', async () => {
    const { view, props, issued } = receipt('example-invite')
    await view.rerender({ ...props, issued: { ...issued, accounts: [] } })
    const progress = view.getByRole('list', {
      name: enLocale.add_device.invite_title,
    })
    expect(progress.children).toHaveLength(2)
    expect(view.queryByTestId('invite-row-recipient')).toBeFalsy()
    expect(view.getByTestId('invite-row-passphrase').dataset.state).toBe(
      'complete',
    )
    expect(progress.querySelectorAll('[aria-current="step"]')).toHaveLength(1)
    expect(
      view.getByTestId('invite-row-link').querySelector('.marker')?.textContent,
    ).toBe('2')
  })

  test('copies the full URL for a link too long for a QR code', async () => {
    const writeText = vi.fn().mockResolvedValueOnce(true)
    vi.stubGlobal('navigator', { languages: ['en'], clipboard: { writeText } })
    const { view, issued } = receipt()
    expect(view.getByTestId('onboard-handoff-method').textContent?.trim()).toBe(
      enLocale.add_device.qr_too_long,
    )
    expect(
      view.getByRole('heading', { name: enLocale.add_device.open_title }),
    ).toBe(document.activeElement)
    expect(view.getByText(/recipient@example\.test/).textContent).toContain(
      'Google Drive',
    )
    expect(view.getByText(enLocale.add_device.open_title)).toBeTruthy()
    expect(view.queryByText(enLocale.add_device.open_scan)).toBeFalsy()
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

  test('reveals and copies the signed passphrase independently of the active link', async () => {
    const writeText = vi.fn().mockResolvedValue(true)
    vi.stubGlobal('navigator', { languages: ['en'], clipboard: { writeText } })
    const { view, issued } = receipt()
    const toggle = view.getByTestId('onboard-show-passphrase')
    expect(view.queryByText(issued.passphrase)).toBeFalsy()
    await fireEvent.click(toggle)
    let fail = () => {}
    writeText.mockReturnValueOnce(
      new Promise<void>((_, reject) => {
        fail = () => reject(new Error('clipboard unavailable'))
      }),
    )
    await fireEvent.click(view.getByTestId('onboard-copy-passphrase-btn'))
    await fireEvent.click(toggle)
    expect(view.queryByText(issued.passphrase)).toBeFalsy()
    await fireEvent.click(toggle)
    const copy = view.getByTestId('onboard-copy-passphrase-btn')
    await fireEvent.click(copy)
    expect(writeText).toHaveBeenCalledWith(issued.passphrase)
    fail()
    await Promise.resolve()
    expect(copy.textContent).toContain(enLocale.add_device.copied)
    expect(
      view.getByTestId('invite-row-link').getAttribute('aria-current'),
    ).toBe('step')
  })

  test('keeps the issued code and passphrase together across a remount and clears both on lock', async () => {
    const { view, issued, vault, props } = receipt()
    vault.issuedEnrollment = issued
    view.unmount()
    if (!vault.issuedEnrollment) throw new Error('missing invitation')
    const next = render(IssuedInvite, {
      ...props,
      issued: vault.issuedEnrollment,
    })
    expect(next.queryByTestId('onboard-passphrase-display')).toBeFalsy()
    const disclosure = next.getByTestId('onboard-show-passphrase')
    expect(disclosure.getAttribute('aria-expanded')).toBe('false')
    await fireEvent.click(disclosure)
    expect(next.getByTestId('onboard-passphrase-display').textContent).toBe(
      issued.passphrase,
    )
    expect(linkField(next).value.endsWith(issued.code)).toBe(true)
    vault.clearUnlockedSession()
    expect(vault.enrollmentCode).toBe('')
    expect(vault.issuedEnrollment).toBe(false)
  })

  test('a malformed direct link cannot start device admission or save a vault', () => {
    const vault = VaultStateTestFixture.create()
    vault.translations = JSON.stringify(enLocale)
    const onUseEnrollmentCode = vi.fn()
    const view = render(JoinThisDevice, {
      vault,
      code: 'malformed',
      fromLink: true,
      isVerifying: false,
      onUseEnrollmentCode,
    })
    expect(
      view.getByRole('heading', { name: enLocale.receiver.unavailable }),
    ).toBeTruthy()
    expect(view.queryByTestId('enrollment-password-input')).toBeFalsy()
    expect(view.queryByTestId('receiver-save-offline')).toBeFalsy()
    expect(onUseEnrollmentCode).not.toHaveBeenCalled()
  })
})
