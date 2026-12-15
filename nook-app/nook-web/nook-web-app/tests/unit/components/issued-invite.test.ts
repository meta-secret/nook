import { fireEvent, render } from '@testing-library/svelte'
import { createRawSnippet } from 'svelte'
import { afterEach, beforeAll, describe, expect, test, vi } from 'vitest'
import initNookWasm from '$app-wasm'
import IssuedInvite from '$lib/components/onboard-device/IssuedInvite.svelte'
import JoinThisDevice from '$lib/components/join/JoinThisDevice.svelte'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import { en as enLocale } from '../../fixtures/locales'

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

  test('a private handoff shows five ordered words and copies the exact phrase before revealing a link', async () => {
    const { view, props, issued } = receipt('example-invite')
    const writeText = vi.fn<(text: string) => Promise<void>>(() =>
      Promise.resolve(),
    )
    vi.stubGlobal('navigator', { languages: ['en'], clipboard: { writeText } })
    const words = ['maple', 'frost', 'pebble', 'river', 'moon']
    const passphrase = words.join('-')
    const driveAccount = 'recipient@example.test'
    await view.rerender({
      ...props,
      issued: { ...issued, driveAccount, passphrase },
    })
    expect(view.getByText(enLocale.add_device.drive_continue)).toBeTruthy()
    expect(view.getByText(driveAccount)).toBeTruthy()
    expect(view.getByText(enLocale.add_device.drive_words)).toBeTruthy()
    const display = view.getByTestId('onboard-passphrase-display')
    expect(display.tagName).toBe('OL')
    expect(
      Array.from(display.querySelectorAll('li'), (item) =>
        item.textContent?.trim(),
      ),
    ).toEqual(words)
    expect(view.queryByText(passphrase)).toBeFalsy()
    expect(
      view.queryByText(enLocale.identity_control.onboard_passphrase_hint),
    ).toBeFalsy()
    expect(view.getByTestId('issued-other-ways').textContent).toContain(
      enLocale.add_device.drive_qr_link,
    )
    expect(writeText).not.toHaveBeenCalled()
    await fireEvent.click(view.getByTestId('onboard-copy-passphrase-btn'))
    expect(writeText).toHaveBeenCalledTimes(1)
    expect(writeText).toHaveBeenCalledWith(passphrase)
    expect(view.queryByTestId('invite-row-link')).toBeFalsy()
    await fireEvent.click(view.getByTestId('issued-other-ways'))
    expect(view.getByTestId('invite-row-link')).toBeTruthy()
  })

  test('native copy restores separators only for the entire private word list', async () => {
    const { view, props, issued } = receipt('example-invite')
    const passphrase = 'maple-frost-pebble-river-moon'
    await view.rerender({
      ...props,
      issued: { ...issued, driveAccount: 'recipient@example.test', passphrase },
    })
    const list = view.getByTestId('onboard-passphrase-display')
    const first = list.querySelector('li')
    const selection = window.getSelection()
    if (!selection || !first)
      throw new Error('Missing selectable invitation words')
    const setData = vi.fn()
    function copy(contents: Element) {
      const range = document.createRange()
      range.selectNodeContents(contents)
      selection?.removeAllRanges()
      selection?.addRange(range)
      const event = new Event('copy', { bubbles: true, cancelable: true })
      Object.defineProperty(event, 'clipboardData', { value: { setData } })
      contents.dispatchEvent(event)
      return event.defaultPrevented
    }
    try {
      expect(copy(first)).toBe(false)
      expect(setData).not.toHaveBeenCalled()
      expect(copy(list)).toBe(true)
      expect(setData).toHaveBeenCalledTimes(1)
      expect(setData).toHaveBeenCalledWith('text/plain', passphrase)
    } finally {
      selection.removeAllRanges()
    }
  })

  test('keeps the link as the first step when no recipient is required', async () => {
    const { view, props, issued } = receipt('example-invite')
    await view.rerender({ ...props, issued: { ...issued, accounts: [] } })
    const progress = view.getByRole('list', {
      name: enLocale.add_device.invite_title,
    })
    expect(progress.children).toHaveLength(2)
    expect(view.queryByTestId('invite-row-recipient')).toBeFalsy()
    expect(view.getByTestId('invite-row-passphrase').dataset.state).toBe(
      'ready',
    )
    expect(progress.querySelectorAll('[aria-current="step"]')).toHaveLength(1)
    expect(
      view.getByTestId('invite-row-link').querySelector('.marker')?.textContent,
    ).toBe('1')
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
    expect(field.hasAttribute('value')).toBe(false)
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

  test('the newest copy action owns feedback even if a previous attempt fails later', async () => {
    const writeText = vi.fn().mockResolvedValue(true)
    vi.stubGlobal('navigator', { languages: ['en'], clipboard: { writeText } })
    const { view, issued } = receipt()
    const copy = view.getByTestId('onboard-copy-passphrase-btn')
    const link = view.getByTestId('copy-onboard-link-btn')
    expect(view.getByText(issued.passphrase)).toBeTruthy()
    expect(
      view.getByText(enLocale.identity_control.onboard_passphrase_hint),
    ).toBeTruthy()
    let fail = () => {}
    writeText.mockReturnValueOnce(
      new Promise<void>((_, reject) => {
        fail = () => reject(new Error('clipboard unavailable'))
      }),
    )
    await fireEvent.click(link)
    await fireEvent.click(copy)
    expect(writeText).toHaveBeenLastCalledWith(issued.passphrase)
    fail()
    await Promise.resolve()
    expect(
      view.getByTestId('onboard-show-link').getAttribute('aria-expanded'),
    ).toBe('false')
    expect(copy.textContent).toContain(enLocale.add_device.copied)
    await fireEvent.click(link)
    expect(copy.textContent).toContain(enLocale.add_device.copy)
    expect(link.textContent).toContain(enLocale.onboard_device.copied_link)
    await fireEvent.click(copy)
    expect(link.textContent).toContain(enLocale.onboard_device.copy_link)
    expect(
      view.getByTestId('invite-row-link').getAttribute('aria-current'),
    ).toBe('step')
  })

  test('selects only the visible phrase if copying the phrase fails', async () => {
    vi.stubGlobal('navigator', {
      languages: ['en'],
      clipboard: { writeText: vi.fn().mockRejectedValue(new Error('denied')) },
    })
    const { view, issued } = receipt()
    await fireEvent.click(view.getByTestId('onboard-copy-passphrase-btn'))
    expect(window.getSelection()?.toString()).toBe(issued.passphrase)
    expect(
      view.getByTestId('onboard-show-link').getAttribute('aria-expanded'),
    ).toBe('false')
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
