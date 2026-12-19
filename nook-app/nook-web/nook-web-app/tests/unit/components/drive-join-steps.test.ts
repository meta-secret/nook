import { fireEvent, render, waitFor } from '@testing-library/svelte'
import { afterEach, expect, test, vi } from 'vitest'
import { ok } from 'neverthrow'
import AddDeviceFlow from '$lib/components/add-device/AddDeviceFlow.svelte'
import { EnrollmentQrPresentation } from '$lib/enrollment/qr'
import { enrollmentBrowser } from '$lib/enrollment/code'
import {
  KeyringActionOutcome,
  KeyringControlViewKind,
} from '$lib/vault/keyring-control.svelte'
import { KeyringEnrollmentIssue } from '$lib/vault/password-enrollment-issue'
import { en, ru } from '../../fixtures/locales'
import { ProviderRowFixture } from '../provider-fixtures'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import { KEYRING, snapshot } from './add-device-fixture'

afterEach(() => {
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

function handoff(locale: typeof en, withVault: boolean) {
  const vault = VaultStateTestFixture.create()
  vault.translations = JSON.stringify(locale)
  vault.isInitializing = false
  const mount = ProviderRowFixture.googleDrive(
    ProviderRowFixture.unscoped('drive'),
  )
  const current = snapshot('member')
  vault.keyringControl.view = {
    kind: KeyringControlViewKind.Ready,
    snapshot: current,
  }
  vault.keyringControl.mounts = [mount]
  vi.spyOn(vault.keyringControl, 'followOpenVault').mockResolvedValue(
    ok(KeyringActionOutcome.Completed),
  )
  const issue = vi.spyOn(KeyringEnrollmentIssue.prototype, 'issueDriveInvite')
  if (withVault) vault.openActiveVault('store_vault')
  const onOpenVault = vi.fn()
  const onBack = vi.fn()
  const onBackToCloud = vi.fn()
  const view = render(AddDeviceFlow, {
    vault,
    keyringName: KEYRING,
    ...(withVault
      ? { vaultName: 'Work', onOpenVault, onBackToCloud }
      : { keyringId: current.keyringId }),
    preferredMountId: mount.id,
    onBack,
    onOpenSync: vi.fn(),
    onManageAccounts: vi.fn(),
  })
  const issued = {
    code: 'fixture-envelope',
    passphrase: 'first-second-third-fourth-fifth',
    driveAccount: 'owner@example.test',
    accounts: [],
    providerIds: [mount.id],
  }
  vault.issuedEnrollment = issued
  const revision = vault.enrollmentIssueRevision
  const writeText = vi.fn<(text: string) => Promise<void>>().mockResolvedValue()
  vi.stubGlobal('navigator', { languages: ['en'], clipboard: { writeText } })
  return {
    view,
    vault,
    issued,
    revision,
    issue,
    writeText,
    onOpenVault,
    onBackToCloud,
    onBack,
  }
}

test.each([en, ru])(
  'one Drive receipt shows the clean public QR, original code and account before returning to the vault',
  async (locale) => {
    const address = 'https://nook.example.test/app/join'
    const symbol = EnrollmentQrPresentation.inviteSymbol(address)
    const encode = vi.spyOn(EnrollmentQrPresentation, 'inviteSymbol')
    vi.spyOn(enrollmentBrowser, 'getJoinAddress').mockReturnValue(address)
    const {
      view,
      vault,
      issued,
      revision,
      issue,
      writeText,
      onOpenVault,
      onBack,
    } = handoff(locale, true)
    const copy = locale.add_device
    const heading = await view.findByTestId('drive-join-steps-title')
    expect(view.queryByTestId('drive-show-join-steps')).toBeFalsy()
    expect(view.queryByTestId('drive-join-back')).toBeFalsy()
    expect(view.getByTestId('add-device-done')).toBeTruthy()
    const qr = view.getByTestId('drive-join-qr')
    expect(view.getByRole('img', { name: copy.drive_address_qr })).toBe(qr)
    expect(
      view.getByRole('heading', { name: copy.drive_other_device }),
    ).toBeTruthy()
    expect(view.getByText(copy.drive_sign_in)).toBeTruthy()
    expect(encode.mock.calls.length).toBeGreaterThan(0)
    expect(encode.mock.calls.every(([value]) => value === address)).toBe(true)
    expect(qr.querySelector('path')?.getAttribute('d') === symbol.path).toBe(
      true,
    )
    await waitFor(() => expect(document.activeElement).toBe(heading))
    expect(view.getByTestId('onboard-passphrase-guidance').textContent).toBe(
      issued.driveAccount,
    )
    expect(view.getByText(copy.drive_ready)).toBeTruthy()
    expect(view.getByText(copy.drive_keep_open)).toBeTruthy()
    expect(view.getByText(copy.drive_enter_code)).toBeTruthy()
    const words = view.getByTestId('onboard-passphrase-display')
    expect(words.tagName).toBe('CODE')
    expect(view.queryByRole('list', { name: copy.drive_words })).toBeFalsy()
    expect(words.textContent === issued.passphrase).toBe(true)
    expect(view.getByTestId('drive-join-address').textContent).toBe(address)
    expect(view.queryByText(copy.drive_choose_join)).toBeFalsy()
    expect(view.getByTestId('drive-copy-join-address')).toBe(
      view.getByRole('button', { name: copy.drive_copy_address }),
    )
    expect(view.getByTestId('onboard-copy-passphrase-btn')).toBe(
      view.getByRole('button', { name: copy.copy_passphrase }),
    )
    expect(view.queryByTestId('onboarding-link-url')).toBeFalsy()
    expect(view.queryByTestId('enrollment-qr')).toBeFalsy()
    expect(view.queryByText(locale.first_run.guide.setup_complete)).toBeFalsy()
    const copyWords = view.getByTestId('onboard-copy-passphrase-btn')
    const copyAddress = view.getByTestId('drive-copy-join-address')
    for (const [index, trigger] of [
      copyWords,
      copyAddress,
      copyWords,
    ].entries()) {
      await fireEvent.click(trigger)
      await waitFor(() =>
        expect(view.getByRole('button', { name: copy.copied })).toBe(trigger),
      )
      const expected = trigger === copyWords ? issued.passphrase : address
      expect(writeText.mock.calls[index]?.[0] === expected).toBe(true)
    }
    expect(vault.enrollmentIssueRevision).toBe(revision)
    expect(vault.enrollmentCode === issued.code).toBe(true)
    expect(issue).not.toHaveBeenCalled()
    expect(onOpenVault).not.toHaveBeenCalled()
    await fireEvent.click(
      view.getByRole('button', { name: locale.workspace.back_to_vault }),
    )
    expect(onOpenVault).toHaveBeenCalledOnce()
    expect(onBack).not.toHaveBeenCalled()
    expect(vault.issuedEnrollment === false).toBe(true)
  },
)

test('a local keyring handoff gives manual directions without copying a loopback URL or promising a vault', async () => {
  vi.spyOn(enrollmentBrowser, 'getJoinAddress').mockReturnValue(false)
  const encode = vi.spyOn(EnrollmentQrPresentation, 'inviteSymbol')
  const { view, vault, onBack, writeText } = handoff(en, false)
  const steps = await view.findByTestId('drive-join-steps')
  expect(view.queryByTestId('drive-join-qr')).toBeFalsy()
  expect(steps.textContent).toContain(en.add_device.drive_choose_join)
  expect(encode).not.toHaveBeenCalled()
  expect(steps.textContent).not.toMatch(/localhost|127\.0\.0\.1/)
  expect(view.queryByTestId('drive-join-address')).toBeFalsy()
  expect(view.queryByTestId('drive-copy-join-address')).toBeFalsy()
  expect(writeText).not.toHaveBeenCalled()
  await fireEvent.click(view.getByRole('button', { name: en.add_device.done }))
  expect(onBack).toHaveBeenCalledOnce()
  expect(vault.issuedEnrollment === false).toBe(true)
})

test('failed address copy keeps the public address selectable and does not copy any invitation data', async () => {
  const address = 'https://nook.example.test/join'
  vi.spyOn(enrollmentBrowser, 'getJoinAddress').mockReturnValue(address)
  const { view, writeText, issue } = handoff(en, true)
  writeText.mockRejectedValueOnce(new Error('Clipboard unavailable'))
  const copy = await view.findByTestId('drive-copy-join-address')
  await fireEvent.click(copy)
  expect(
    await view.findByText(en.add_device.drive_copy_address_failed),
  ).toBeTruthy()
  expect(view.getByTestId('drive-join-address').textContent).toBe(address)
  expect(writeText.mock.calls.length).toBe(1)
  expect(writeText.mock.calls[0]?.[0] === address).toBe(true)
  await fireEvent.click(copy)
  await waitFor(() =>
    expect(
      view.queryByText(en.add_device.drive_copy_address_failed),
    ).toBeFalsy(),
  )
  expect(issue).not.toHaveBeenCalled()
})

test('Back to cloud keeps the same invitation for the embedded setup editor', async () => {
  vi.spyOn(enrollmentBrowser, 'getJoinAddress').mockReturnValue(false)
  const { view, vault, revision, issued, issue, onBackToCloud, onOpenVault } =
    handoff(en, true)
  await view.findByTestId('drive-join-steps')
  const back = view.getByTestId('setup-back-to-cloud')
  vault.isVerifying = true
  await waitFor(() => expect(back.matches(':disabled')).toBe(true))
  vault.isVerifying = false
  await waitFor(() => expect(back.matches(':disabled')).toBe(false))
  await fireEvent.click(back)
  expect(onBackToCloud).toHaveBeenCalledOnce()
  expect(onOpenVault).not.toHaveBeenCalled()
  expect(vault.enrollmentIssueRevision).toBe(revision)
  expect(vault.enrollmentCode === issued.code).toBe(true)
  expect(issue).not.toHaveBeenCalled()
})

test('a new invitation removes the old code and QR before another issue is requested', async () => {
  vi.spyOn(enrollmentBrowser, 'getJoinAddress').mockReturnValue(
    'https://nook.example.test/app/join',
  )
  const { view, vault, issue, onBack } = handoff(en, false)
  const more = await view.findByTestId('drive-invite-more')
  await fireEvent.click(more)
  expect(view.queryByTestId('enrollment-qr')).toBeFalsy()
  await fireEvent.click(view.getByTestId('issued-other-ways'))
  expect(view.getByTestId('enrollment-qr')).toBeTruthy()
  await fireEvent.click(more)
  expect(view.queryByTestId('enrollment-qr')).toBeFalsy()
  expect(view.queryByTestId('onboarding-link-url')).toBeFalsy()
  expect(view.getByTestId('drive-join-qr')).toBeTruthy()
  await fireEvent.click(more)
  expect(view.queryByTestId('enrollment-qr')).toBeFalsy()
  await fireEvent.click(view.getByTestId('onboard-clear-code-btn'))
  expect(vault.issuedEnrollment === false).toBe(true)
  expect(view.queryByTestId('onboard-passphrase-display')).toBeFalsy()
  expect(view.queryByTestId('drive-join-qr')).toBeFalsy()
  expect(view.getByTestId('drive-add-my-device')).toBeTruthy()
  expect(issue).not.toHaveBeenCalled()
  expect(onBack).not.toHaveBeenCalled()
})

test.each([en, ru])(
  'the private QR control hides the invite and resets link visibility when closed',
  async (locale) => {
    vi.spyOn(enrollmentBrowser, 'getJoinAddress').mockReturnValue(
      'https://nook.example.test/app/join',
    )
    const { view, writeText } = handoff(locale, false)
    await fireEvent.click(await view.findByTestId('drive-invite-more'))
    const toggle = view.getByRole('button', {
      name: locale.add_device.drive_qr_link,
      expanded: false,
    })
    expect(toggle).toBe(view.getByTestId('issued-other-ways'))
    await fireEvent.click(toggle)
    expect(toggle.getAttribute('aria-expanded')).toBe('true')
    expect(view.getByTestId('enrollment-qr')).toBeTruthy()
    await fireEvent.click(view.getByTestId('onboard-show-link'))
    expect(
      view.getByTestId('onboard-show-link').getAttribute('aria-expanded'),
    ).toBe('true')
    await fireEvent.click(toggle)
    expect(toggle.getAttribute('aria-expanded')).toBe('false')
    expect(view.queryByTestId('enrollment-qr')).toBeFalsy()
    expect(view.queryByTestId('onboarding-link-url')).toBeFalsy()
    expect(view.getByTestId('drive-join-qr')).toBeTruthy()
    await fireEvent.click(toggle)
    expect(
      view.getByTestId('onboard-show-link').getAttribute('aria-expanded'),
    ).toBe('false')
    expect(writeText).not.toHaveBeenCalled()
  },
)
