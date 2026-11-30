import { fireEvent, render, waitFor, within } from '@testing-library/svelte'
import { ok } from 'neverthrow'
import { tick } from 'svelte'
import { afterEach, expect, test, vi } from 'vitest'
import type { StorageProvider } from '$app-wasm'
import DeviceSetupHub from '$lib/components/login/DeviceSetupHub.svelte'
import {
  IdentityActionOutcome,
  IdentityControlViewKind,
} from '$lib/vault/identity-control.svelte'
import { ProviderRowFixture } from '../provider-fixtures'
import { VaultStateTestFixture } from '../vault-state-test-fixture'

afterEach(() => vi.restoreAllMocks())

const drive = ProviderRowFixture.googleDrive(
  ProviderRowFixture.unscoped('drive'),
)
const s3 = ProviderRowFixture.s3(ProviderRowFixture.unscoped('bucket'))

function show(mounts: StorageProvider[], deviceCount = 1) {
  const vault = VaultStateTestFixture.create()
  vault.isAuthenticated = true
  vault.providersLoaded = true
  vault.providers = mounts
  vi.spyOn(vault, 'syncProviders', 'get').mockImplementation(
    () => vault.providers,
  )
  vault.identityControl.mounts = mounts
  vault.identityControl.view = {
    kind: IdentityControlViewKind.Ready,
    snapshot: {
      identityId: 'idn_test',
      identityLabel: 'Personal',
      standing: 'member',
      members: [],
      devices: [],
      deviceCount,
      extensionOnThisDevice: 'joined',
      joinRequests: [],
      vaults: [],
      mounts: [],
      recoveryPassphrases: [],
    },
  }
  vi.spyOn(vault.identityControl, 'followOpenVault').mockResolvedValue(
    ok(IdentityActionOutcome.Completed),
  )
  const view = render(DeviceSetupHub, {
    vault,
    vaultName: 'Work',
    identityName: 'Personal',
    onOpenVault: vi.fn(),
    onManageAccounts: vi.fn(),
  })
  return { vault, view }
}

test('a local vault shows the cloud choices and opens the chosen service directly', async () => {
  const { view } = show([])
  const dock = view.getByTestId('setup-actions')
  expect(within(dock).getByTestId('provider-picker-list')).toBeTruthy()
  expect(
    within(dock)
      .getByTestId('setup-vault-footer')
      .contains(view.getByTestId('setup-device-count')),
  ).toBe(true)
  expect(view.getByTestId('setup-device-count').textContent).toContain(
    '1 device',
  )
  expect(view.queryByTestId('provider-option-local-folder')).toBeFalsy()
  await fireEvent.click(view.getByTestId('provider-option-s3'))
  expect(view.getByTestId('s3-setup')).toBeTruthy()
  await fireEvent.click(view.getByTestId('identity-page-back'))
  expect(view.queryByTestId('setup-cloud-form')).toBeFalsy()
  expect(document.activeElement).toBe(view.getByTestId('provider-option-s3'))
})

test('the current service is focused on return and survives cancelling another service', async () => {
  const { vault, view } = show([drive])
  const save = vi.spyOn(vault, 'connectAndSyncStagedProvider')
  const clear = vi.spyOn(vault, 'clearEnrollmentCode')
  await fireEvent.click(view.getByTestId('setup-back-to-cloud'))
  const current = view.getByTestId('provider-option-oauth-file')
  expect(current.getAttribute('aria-current')).toBe('true')
  expect(document.activeElement).toBe(current)
  await fireEvent.click(view.getByTestId('provider-option-s3'))
  await fireEvent.click(view.getByTestId('identity-page-back'))
  await fireEvent.click(view.getByTestId('provider-option-oauth-file'))
  const back = view.getByTestId('setup-back-to-cloud')
  await fireEvent.click(back)
  await fireEvent.keyDown(document.activeElement || window, { key: 'Escape' })
  await waitFor(() =>
    expect(document.activeElement).toBe(
      view.getByTestId('setup-back-to-cloud'),
    ),
  )
  expect(vault.providers.map((mount) => mount.id)).toEqual([drive.id])
  expect(save).not.toHaveBeenCalled()
  expect(clear).not.toHaveBeenCalled()
})

test('multiple connected services require an explicit choice and keep every connection', async () => {
  const { vault, view } = show([drive, s3])
  await fireEvent.click(view.getByTestId('provider-option-s3'))
  await waitFor(() =>
    expect(view.getByTestId('setup-back-to-cloud')).toBeTruthy(),
  )
  await fireEvent.click(view.getByTestId('setup-back-to-cloud'))
  expect(
    view.getByTestId('provider-option-s3').getAttribute('aria-current'),
  ).toBe('true')
  expect(vault.providers.map((mount) => mount.id)).toEqual([drive.id, s3.id])
})

test('one service tile offers explicit keyboard-accessible choices when two accounts are connected', async () => {
  const other = ProviderRowFixture.googleDrive(
    ProviderRowFixture.unscoped('team-drive'),
  )
  const { view, vault } = show([drive, other])
  const picker = within(view.getByTestId('provider-picker-list'))
  expect(picker.getAllByRole('button')).toHaveLength(4)
  const service = picker.getByTestId('provider-option-oauth-file')
  await fireEvent.click(service)
  expect(service.getAttribute('aria-expanded')).toBe('true')
  const account = picker.getByRole('button', { name: /team-drive/ })
  expect(picker.getByRole('button', { name: /^Use drive/ })).toBe(
    document.activeElement,
  )
  await fireEvent.keyDown(account, { key: 'Escape' })
  expect(document.activeElement).toBe(service)
  expect(service.getAttribute('aria-expanded')).toBe('false')
  await fireEvent.click(service)
  service.focus()
  await fireEvent.keyDown(service, { key: 'Escape' })
  expect(service.getAttribute('aria-expanded')).toBe('false')
  await fireEvent.click(service)
  const help = view.getByRole('button', { name: 'How Nook works' })
  help.focus()
  await tick()
  expect(service.getAttribute('aria-expanded')).toBe('false')
  expect(document.activeElement).toBe(help)
  await fireEvent.click(service)
  await fireEvent.pointerDown(help)
  expect(service.getAttribute('aria-expanded')).toBe('false')
  await fireEvent.click(service)
  await fireEvent.click(picker.getByRole('button', { name: /team-drive/ }))
  await fireEvent.click(await view.findByTestId('setup-back-to-cloud'))
  await fireEvent.click(view.getByTestId('provider-option-oauth-file'))
  expect(view.getByRole('button', { name: /Keep team-drive/ })).toBe(
    document.activeElement,
  )
  expect(vault.providers.map((mount) => mount.id)).toEqual([drive.id, other.id])
})

test.each(['leave', 'joined'])(
  'keeps the issued handoff while revisiting its service and clears it on %s',
  async (exit) => {
    const { vault, view } = show([drive])
    vi.spyOn(vault.identityControl, 'syncWithMounts').mockResolvedValue(
      ok(IdentityActionOutcome.Completed),
    )
    const issued = {
      code: 'e'.repeat(3000),
      passphrase: 'one-time test invitation',
      providerIds: [drive.id],
      accounts: [],
    }
    vault.issuedEnrollment = issued
    await tick()
    await fireEvent.click(view.getByTestId('setup-back-to-cloud'))
    await fireEvent.click(view.getByTestId('provider-option-oauth-file'))
    expect(view.getByTestId('onboard-passphrase-display').textContent).toBe(
      issued.passphrase,
    )
    expect(vault.enrollmentCode).toBe(issued.code)
    if (exit === 'leave') {
      view.unmount()
    } else {
      const signed = vault.identityControl.snapshot
      if (!signed) throw new Error('Missing signed membership')
      vault.identityControl.view = {
        kind: IdentityControlViewKind.Ready,
        snapshot: { ...signed, deviceCount: 2 },
      }
      await view.findByRole('heading', { name: 'Setup complete' })
      expect(view.getByTestId('setup-device-count').textContent).toContain(
        '2 devices',
      )
      expect(view.queryByTestId('onboarding-link-url')).toBeFalsy()
      expect(view.queryByTestId('onboard-passphrase-display')).toBeFalsy()
    }
    expect(vault.issuedEnrollment).toBe(false)
  },
)

test('signed physical device membership completes the setup', () => {
  const { view } = show([drive], 2)
  expect(view.getByRole('heading', { name: 'Setup complete' })).toBeTruthy()
  expect(view.getByTestId('setup-device-count').textContent).toContain(
    '2 devices',
  )
  expect(view.queryByTestId('onboard-device-submit')).toBeFalsy()
})
