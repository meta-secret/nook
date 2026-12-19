import { fireEvent, render, waitFor } from '@testing-library/svelte'
import { afterEach, expect, test, vi } from 'vitest'
import { ok } from 'neverthrow'
import AddDeviceFlow from '$lib/components/add-device/AddDeviceFlow.svelte'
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
  const view = render(AddDeviceFlow, {
    vault,
    keyringName: KEYRING,
    ...(withVault
      ? { vaultName: 'Work', onOpenVault, onBackToCloud: vi.fn() }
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
    onBack,
  }
}

test.each([en, ru])(
  'Drive steps preserve the invitation, focus, and the original account before returning to the vault',
  async (locale) => {
    const address = 'https://nook.example.test/join'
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
    const next = await view.findByRole('button', {
      name: copy.drive_show_steps,
    })
    expect(view.queryByTestId('add-device-done')).toBeFalsy()
    await fireEvent.click(next)
    const heading = view.getByRole('heading', { name: copy.drive_other_device })
    await waitFor(() => expect(document.activeElement).toBe(heading))
    expect(view.getByTestId('onboard-passphrase-guidance').textContent).toBe(
      issued.driveAccount,
    )
    expect(view.getByRole('heading', { name: copy.drive_words })).toBeTruthy()
    const words = view.getByRole('list', { name: copy.drive_words })
    const finish = view.getByText(copy.drive_accept)
    expect(finish.tagName).toBe('P')
    expect(
      words.compareDocumentPosition(finish) & Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy()
    expect(
      Array.from(words.querySelectorAll('li'), (item) =>
        item.textContent?.trim(),
      ).join('-') === issued.passphrase,
    ).toBe(true)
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
    await fireEvent.click(view.getByTestId('drive-join-back'))
    await waitFor(() =>
      expect(document.activeElement).toBe(
        view.getByTestId('drive-show-join-steps'),
      ),
    )
    expect(view.queryByTestId('drive-join-steps')).toBeFalsy()
    expect(vault.enrollmentIssueRevision).toBe(revision)
    expect(vault.enrollmentCode === issued.code).toBe(true)
    expect(issue).not.toHaveBeenCalled()
    expect(onOpenVault).not.toHaveBeenCalled()
    await fireEvent.click(view.getByTestId('drive-show-join-steps'))
    await fireEvent.click(
      view.getByRole('button', { name: copy.drive_open_vault }),
    )
    expect(onOpenVault).toHaveBeenCalledOnce()
    expect(onBack).not.toHaveBeenCalled()
    expect(vault.issuedEnrollment === false).toBe(true)
  },
)

test('a local keyring handoff gives manual directions without copying a loopback URL or promising a vault', async () => {
  vi.spyOn(enrollmentBrowser, 'getJoinAddress').mockReturnValue(false)
  const { view, vault, onBack, writeText } = handoff(en, false)
  await fireEvent.click(await view.findByTestId('drive-show-join-steps'))
  const steps = view.getByTestId('drive-join-steps')
  expect(steps.textContent?.includes(en.add_device.drive_choose_join)).toBe(
    true,
  )
  expect(/localhost|127\.0\.0\.1/.test(steps.textContent ?? '')).toBe(false)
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
  await fireEvent.click(await view.findByTestId('drive-show-join-steps'))
  const copy = view.getByTestId('drive-copy-join-address')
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
