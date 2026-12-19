import { expectDiagramTitle } from './setup-diagram-title'
import {
  authorizedAccountsClient,
  AuthorizedAccountsSource,
} from '$lib/vault/authorized-accounts'
import { GuidedInventoryKind } from '$lib/vault/guided-cloud-inventory'
import { fireEvent, render, waitFor, within } from '@testing-library/svelte'
import { err, ok } from 'neverthrow'
import { tick } from 'svelte'
import { afterEach, beforeEach, expect, test, vi } from 'vitest'
import {
  DeviceProtectionStatus,
  NookDriveRootOrigin,
  NookLocalVaultUnlockState,
  type StorageProvider,
} from '$app-wasm'
import {
  GoogleOAuthInitializationOutcome,
  GoogleAccountIdentityKind,
  googleOAuthSession,
} from '$lib/auth/google/oauth'
import { OAuthFailure, OAuthFailureKind } from '$lib/auth/oauth-failure'
import * as oauthOrigin from '$lib/auth/oauth-origin'
import {
  GuidedCloudInventory,
  type GuidedInventoryAction,
} from '$lib/vault/guided-cloud-inventory'
import { FirstRunStage, WorkspaceSection } from '$lib/vault/state/ui.svelte'
import { FirstRunActions } from '$lib/vault/first-run'
import { OAuthOperationOutcome, VaultOAuthActions } from '$lib/vault/oauth'
import { en, ru } from '../../fixtures/locales'
import DeviceSetupHub from '$lib/components/login/DeviceSetupHub.svelte'
import {
  KeyringActionOutcome,
  KeyringControlViewKind,
} from '$lib/vault/keyring-control.svelte'
import {
  ProviderDraftFixture,
  ProviderFixtureCredentials,
  ProviderRowFixture,
} from '../provider-fixtures'
import { summary } from '../provider-vault-summary-fixtures'
import { S3ConnectionFixture } from '../s3-connection-fixture'
import { VaultStateTestFixture } from '../vault-state-test-fixture'

beforeEach(() => {
  // Entering the invite panel loads its account picker immediately.
  vi.spyOn(authorizedAccountsClient, 'access').mockResolvedValue(
    ok({
      source: AuthorizedAccountsSource.GoogleDrive,
      folderId: 'test-folder',
      accessToken: 'test-token',
      accountHint: 'owner@example.test',
    }),
  )
  vi.spyOn(authorizedAccountsClient, 'list').mockResolvedValue(
    ok({ accounts: [] }),
  )
  vi.spyOn(
    googleOAuthSession,
    'prepareGoogleVaultFolderAuth',
  ).mockResolvedValue(ok(GoogleOAuthInitializationOutcome.Initialized))
})

afterEach(() => {
  window.history.replaceState({}, '', '/setup')
  vi.restoreAllMocks()
})

function synced(provider: StorageProvider): StorageProvider {
  return {
    ...provider,
    syncCheckpoint: {
      state: 'synced',
      version: { state: 'unknown' },
      synced_at: '2025-01-01T00:00:00Z',
      revision: { state: 'unknown' },
      common_content_hash: 'fixture',
    },
  }
}

const drive = synced(
  ProviderRowFixture.googleDrive(ProviderRowFixture.unscoped('drive')),
)
const s3 = synced(ProviderRowFixture.s3(ProviderRowFixture.unscoped('bucket')))

function show(mounts: StorageProvider[], deviceCount = 1, locale = en) {
  const vault = VaultStateTestFixture.create()
  vault.translations = JSON.stringify(locale)
  vault.isInitializing = false
  vault.isAuthenticated = true
  vault.openActiveVault('store_local')
  vault.providersLoaded = true
  vault.providers = mounts
  vi.spyOn(vault, 'syncProviders', 'get').mockImplementation(
    () => vault.providers,
  )
  vault.keyringControl.mounts = mounts
  vault.keyringControl.view = {
    kind: KeyringControlViewKind.Ready,
    snapshot: {
      keyringId: 'idn_test',
      keyringLabel: 'Personal',
      standing: 'member',
      members: [],
      devices: [],
      deviceCount,
      creation: { state: 'Unavailable' },
      extensionOnThisDevice: 'joined',
      joinRequests: [],
      vaults: [],
      mounts: [],
      recoveryPassphrases: [],
    },
  }
  vi.spyOn(vault.keyringControl, 'followOpenVault').mockResolvedValue(
    ok(KeyringActionOutcome.Completed),
  )
  const onOpenVault = vi.fn()
  const view = render(DeviceSetupHub, {
    vault,
    vaultName: 'Work',
    keyringName: 'Personal',
    onOpenVault,
    onManageAccounts: vi.fn(),
  })
  const guide = locale.first_run.guide
  function cloudPreview(
    caption = guide.my_own_cloud + ' ' + guide.cloud_examples,
  ) {
    return view.getByRole('switch', {
      name: guide.detail_cloud,
      description: caption + ' ' + guide.detail_sync,
    })
  }
  return { vault, view, onOpenVault, guide, cloudPreview }
}

test('cloud entry waits for post-login verification before focusing the picker', async () => {
  const { vault, view } = show([])
  vault.isVerifying = true
  await fireEvent.click(view.getByTestId('setup-start-cloud'))
  const first = view.getByTestId('provider-option-oauth-file')
  expect(
    view.getByTestId('provider-picker-list').hasAttribute('disabled'),
  ).toBe(true)
  expect(document.activeElement).not.toBe(first)
  vault.isVerifying = false
  await tick()
  expect(document.activeElement).toBe(first)
})

test('deferred picker focus respects a user who moved to another control', async () => {
  const { vault, view } = show([])
  vault.isVerifying = true
  await fireEvent.click(view.getByTestId('setup-start-cloud'))
  const menu = view.getByTestId('keyring-more-options')
  menu.focus()
  expect(document.activeElement).toBe(menu)
  vault.isVerifying = false
  await tick()
  expect(document.activeElement).toBe(menu)
})

test.each([en, ru])(
  'the ready step offers cloud sync first and keeps local access available',
  async (locale) => {
    const { view, onOpenVault, guide } = show([], 1, locale)
    expectDiagramTitle(
      view.getByTestId('setup-diagram'),
      locale.first_run.title,
    )
    const dock = view.getByTestId('setup-actions')
    expect(
      within(view.getByRole('list', { name: guide.progress })).getByRole(
        'listitem',
        { current: 'step' },
      ).textContent,
    ).toContain(guide.device_ready)
    const meter = view.getByTestId('setup-step-meter')
    expect(meter.querySelectorAll('.done')).toHaveLength(2)
    expect(meter.querySelector('.active')).toBeFalsy()
    const progress = within(view.getByTestId('local-setup-progress'))
    const steps = progress.getAllByRole('listitem')
    expect(progress.queryByRole('listitem', { current: 'step' })).toBeFalsy()
    expect(steps[1]?.textContent).toContain(guide.choose_storage)
    for (const step of steps) expect(step.textContent).toContain(guide.complete)
    const cloud = view.getByRole('button', {
      name: guide.connect_cloud,
    })
    const local = view.getByRole('button', {
      name: guide.open_local,
    })
    // The step's Back leads the dock, then the cloud action, then local.
    expect(within(dock).getAllByRole('button')).toEqual([
      view.getByTestId('setup-local-back'),
      cloud,
      local,
    ])
    expect(cloud.classList.contains('device-setup-primary')).toBe(true)
    expect(local.classList.contains('device-setup-secondary')).toBe(true)
    expect(within(dock).getByText(guide.cloud_benefit)).toBeTruthy()
    expect(view.getByTestId('setup-local-status').textContent).toBe(
      guide.local_status,
    )
    expect(view.queryByTestId('setup-device-count')).toBeFalsy()
    await fireEvent.click(local)
    expect(onOpenVault).toHaveBeenCalledOnce()
    await fireEvent.click(cloud)
    expect(document.activeElement).toBe(
      view.getByTestId('provider-option-oauth-file'),
    )
    expect(view.getByTestId('provider-picker-list')).toBeTruthy()
    expect(view.queryByTestId('local-setup-progress')).toBeFalsy()
    expect(view.getByTestId('setup-local-status').textContent).toBe(
      guide.local_status,
    )
    expect(view.queryByTestId('setup-device-count')).toBeFalsy()
    expect(view.queryByTestId('provider-option-local-folder')).toBeFalsy()
    await fireEvent.click(view.getByTestId('provider-option-s3'))
    expect(view.getByTestId('s3-setup')).toBeTruthy()
    expectDiagramTitle(
      view.getByTestId('setup-diagram'),
      locale.first_run.title,
    )
    expect(
      view.getByRole('heading', { level: 2, name: guide.cloud_sync }),
    ).toBeTruthy()
    await fireEvent.click(view.getByTestId('keyring-page-back'))
    expect(view.queryByTestId('setup-cloud-form')).toBeFalsy()
    expect(document.activeElement).toBe(view.getByTestId('provider-option-s3'))
    await fireEvent.click(view.getByTestId('setup-back-to-ready'))
    expect(document.activeElement).toBe(view.getByTestId('setup-start-cloud'))
  },
)

test.each([
  ['keyring', '/identities'],
  ['overview', '/identity'],
])(
  'the %s picker restores its entry page without creating another vault',
  async (from, path) => {
    window.history.replaceState({}, '', '/setup?step=cloud&from=' + from)
    const { vault, view, onOpenVault } = show([])
    const create = vi.spyOn(vault, 'createLocalVaultWithDeviceKeys')
    const original = vault.activeVault
    expect(view.getByTestId('provider-picker-list')).toBeTruthy()
    expect(view.queryByTestId('setup-start-cloud')).toBeFalsy()
    await fireEvent.click(view.getByTestId('provider-option-s3'))
    await fireEvent.click(view.getByTestId('keyring-page-back'))
    expect(view.getByTestId('provider-picker-list')).toBeTruthy()
    await fireEvent.click(view.getByTestId('setup-back-to-ready'))
    expect(window.location.pathname).toBe(path)
    expect(window.location.search).toBe('')
    expect(vault.activeVault).toEqual(original)
    expect(create).not.toHaveBeenCalled()
    expect(onOpenVault).not.toHaveBeenCalled()
  },
)

test.each([en, ru])(
  'a synced S3 bucket replaces the example providers',
  (locale) => {
    const { cloudPreview, guide } = show([s3], 1, locale)
    const caption = guide.cloud_connected.replace('{cloud}', guide.s3_brand)
    expect(cloudPreview(caption)).toBeTruthy()
  },
)

test('a saved but unsynced mount resumes by its own ID before an invitation is offered', async () => {
  const pending = ProviderRowFixture.s3(
    ProviderRowFixture.unscoped('unfinished'),
  )
  const { vault, view, cloudPreview, guide } = show([pending])
  expect(cloudPreview()).toBeTruthy()
  expect(view.getByTestId('setup-local-status').textContent).toBe(
    guide.local_status,
  )
  await fireEvent.click(view.getByTestId('setup-back-to-ready'))
  await fireEvent.click(view.getByTestId('setup-start-cloud'))
  const connect = vi
    .spyOn(vault, 'connectAndSyncStagedProvider')
    .mockImplementation(async (attempt) => {
      if (!attempt) throw new Error('Missing guided connection')
      expect(attempt.saved).toBe(true)
      expect(attempt.mountId).toBe(pending.id)
      vault.providers = [synced(pending)]
      attempt.complete = true
    })
  expect(view.queryByTestId('setup-prepare-invite')).toBeFalsy()
  await fireEvent.click(view.getByTestId('provider-option-s3'))
  await waitFor(() =>
    expect(view.getByTestId('setup-prepare-invite')).toBeTruthy(),
  )
  expect(connect).toHaveBeenCalledOnce()
  expect(view.queryByTestId('setup-local-status')).toBeFalsy()
  expect(view.queryByTestId('setup-device-count')).toBeFalsy()
})

test('signed members alone do not imply the local vault has synced', () => {
  const { view } = show([], 2)
  expect(view.getByTestId('setup-local-status').textContent).toBe(
    en.first_run.guide.local_status,
  )
  expect(view.queryByTestId('setup-device-count')).toBeFalsy()
  expect(view.queryByRole('heading', { name: 'Setup complete' })).toBeFalsy()
})

test.each([en, ru])(
  'step 03 skips to the keyrings without a recipient, invitation or cloud rewrite',
  async (locale) => {
    const { vault, view, onOpenVault, cloudPreview, guide } = show(
      [drive],
      1,
      locale,
    )
    const caption = guide.cloud_connected.replace(
      '{cloud}',
      locale.provider_picker.google_drive,
    )
    const preview = cloudPreview(caption)
    await fireEvent.click(preview)
    await fireEvent.click(preview)
    expect(preview.textContent?.trim()).toBe(caption)
    const issue = vi.spyOn(vault, 'issueEnrollmentCode')
    const connect = vi.spyOn(vault, 'connectAndSyncStagedProvider')
    const openSection = vi.spyOn(vault, 'openSection')
    const skip = within(view.getByTestId('setup-navigation')).getByRole(
      'button',
      { name: locale.add_device.skip_to_keyrings },
    )
    expect(view.getByTestId('setup-back-to-cloud')).toBeTruthy()
    vault.isInviteBusy = true
    await tick()
    expect(skip.hasAttribute('disabled')).toBe(true)
    vault.isInviteBusy = false
    await tick()
    await fireEvent.click(skip)
    expect(openSection).toHaveBeenCalledExactlyOnceWith(
      WorkspaceSection.Keyrings,
    )
    expect(onOpenVault).not.toHaveBeenCalled()
    expect(issue).not.toHaveBeenCalled()
    expect(connect).not.toHaveBeenCalled()
    expect(vault.providers.map((mount) => mount.id)).toEqual([drive.id])
  },
)

test('the current service is focused on return and survives cancelling another service', async () => {
  const { vault, view } = show([drive])
  const save = vi.spyOn(vault, 'connectAndSyncStagedProvider')
  const clear = vi.spyOn(vault, 'clearEnrollmentCode')
  await fireEvent.click(view.getByTestId('setup-back-to-cloud'))
  const current = view.getByTestId('provider-option-oauth-file')
  expect(current.getAttribute('aria-current')).toBe('true')
  expect(document.activeElement).toBe(current)
  await fireEvent.click(view.getByTestId('provider-option-s3'))
  await fireEvent.click(view.getByTestId('keyring-page-back'))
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
  const { view, vault } = show([drive, synced(other)])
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
  const outside = view.getByTestId('keyring-more-options')
  outside.focus()
  await tick()
  expect(service.getAttribute('aria-expanded')).toBe('false')
  expect(document.activeElement).toBe(outside)
  await fireEvent.click(service)
  await fireEvent.pointerDown(outside)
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
    vi.spyOn(vault.keyringControl, 'syncWithMounts').mockResolvedValue(
      ok(KeyringActionOutcome.Completed),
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
      const signed = vault.keyringControl.snapshot
      if (!signed) throw new Error('Missing signed membership')
      vault.keyringControl.view = {
        kind: KeyringControlViewKind.Ready,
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

test('Back reviews the saved vault and renames only its original store after an edit', async () => {
  const { vault, view } = show([])
  vault.localVaults = [
    {
      storeId: 'store_local',
      label: 'Work',
      lastUnlockedAt: '',
      unlockState: NookLocalVaultUnlockState.Unlocked,
      display_label: () => 'Work',
      free: vi.fn(),
      [Symbol.dispose]: vi.fn(),
    },
  ]
  const rename = vi
    .spyOn(vault, 'renameLocalVault')
    .mockImplementationOnce(async () => {
      vault.errorMsg = 'Rename failed'
    })
    .mockImplementationOnce(async () => {
      vault.dismissError()
    })
  const back = () => fireEvent.click(view.getByTestId('setup-local-back'))
  const next = () => fireEvent.click(view.getByTestId('setup-local-continue'))
  await back()
  expect(view.getByDisplayValue('Work')).toBeTruthy()
  await next()
  expect(rename).not.toHaveBeenCalled()
  expect(document.activeElement).toBe(view.getByTestId('setup-start-cloud'))
  await back()
  await fireEvent.input(view.getByRole('textbox'), {
    target: { value: 'Edited name' },
  })
  await next()
  expect(view.getByDisplayValue('Edited name')).toBeTruthy()
  expect(vault.errorMsg).toBe('Rename failed')
  await next()
  expect(rename).toHaveBeenCalledTimes(2)
  expect(rename.mock.calls.map(([request]) => request)).toEqual([
    { storeId: 'store_local', label: 'Edited name' },
    { storeId: 'store_local', label: 'Edited name' },
  ])
  expect(document.activeElement).toBe(view.getByTestId('setup-start-cloud'))
  await back()
  expect(view.getByRole('textbox')).toBeTruthy()
  await back()
  expect(window.location.pathname).toBe('/identities')
  expect(vault.workspaceSection).toBe(WorkspaceSection.Keyrings)
  expect(view.queryByTestId('device-protection-setup-btn')).toBeFalsy()
  expect(rename).toHaveBeenCalledTimes(2)
})

test('a synced picker without a current mount can return to the active vault', async () => {
  const { view, onOpenVault } = show([drive, s3])
  const back = within(view.getByTestId('setup-navigation')).getByTestId(
    'setup-back-to-vault',
  )
  await fireEvent.click(back)
  expect(onOpenVault).toHaveBeenCalledOnce()
  expect(view.queryByTestId('add-device-page')).toBeFalsy()
})

test('signed physical device membership completes the setup', async () => {
  const { view } = show([drive], 2)
  expect(view.getByRole('heading', { name: 'Setup complete' })).toBeTruthy()
  expect(view.getAllByTestId('setup-open-vault')).toHaveLength(1)
  expect(view.getByTestId('setup-device-count').textContent).toContain(
    '2 devices',
  )
  expect(view.queryByTestId('onboard-device-submit')).toBeFalsy()
  await fireEvent.click(view.getByTestId('setup-back-to-cloud'))
  expect(view.getByTestId('setup-cloud-overview')).toBeTruthy()
  await fireEvent.click(view.getByTestId('setup-back-to-invite'))
  expect(view.getByRole('heading', { name: 'Setup complete' })).toBeTruthy()
  expect(view.queryByTestId('onboard-device-submit')).toBeFalsy()
})

test.each([en, ru])(
  'Drive offers sign-in directly, gives a retry after cancellation, and returns to the chosen service',
  async (locale) => {
    vi.spyOn(oauthOrigin, 'resolveCurrentOAuthOriginSupport').mockReturnValue({
      supported: true,
      origin: 'http://localhost:5173',
    })
    vi.spyOn(googleOAuthSession, 'isGoogleOAuthConfigured').mockReturnValue(
      true,
    )
    const request = vi
      .spyOn(googleOAuthSession, 'requestGoogleAccessToken')
      .mockResolvedValue(
        err(new OAuthFailure(OAuthFailureKind.GoogleCancelled)),
      )
    const { view, vault } = show([])
    vault.translations = JSON.stringify(locale)
    await fireEvent.click(view.getByTestId('setup-start-cloud'))
    await fireEvent.click(view.getByTestId('provider-option-oauth-file'))
    const panel = within(view.getByTestId('google-oauth-setup'))
    const signIn = panel.getByRole('button', {
      name: locale.provider_setup.sign_in_with_google,
    })
    expect(panel.getAllByRole('button')).toEqual([signIn])
    expect(view.queryByTestId('connect-provider-btn')).toBeFalsy()
    expect(view.queryByTestId('google-setup-connection-step')).toBeFalsy()
    expect(request).toHaveBeenCalledOnce()
    expect((await panel.findByRole('alert')).textContent).toContain(
      locale.join.google_cancelled,
    )
    expect(signIn.hasAttribute('disabled')).toBe(false)
    await fireEvent.click(signIn)
    expect(request).toHaveBeenCalledTimes(2)
    await fireEvent.click(view.getByTestId('keyring-page-back'))
    expect(document.activeElement).toBe(
      view.getByTestId('provider-option-oauth-file'),
    )
  },
)

test('slow Google preparation preserves focus and waits for the first accepted tile activation', async () => {
  vi.spyOn(oauthOrigin, 'resolveCurrentOAuthOriginSupport').mockReturnValue({
    supported: true,
    origin: location.origin,
  })
  vi.spyOn(googleOAuthSession, 'isGoogleOAuthConfigured').mockReturnValue(true)
  let ready = () => {}
  vi.mocked(
    googleOAuthSession.prepareGoogleVaultFolderAuth,
  ).mockImplementationOnce(async () => {
    await new Promise<void>((resolve) => {
      ready = resolve
    })
    return ok(GoogleOAuthInitializationOutcome.Initialized)
  })
  const request = vi
    .spyOn(googleOAuthSession, 'requestGoogleAccessToken')
    .mockResolvedValue(
      err(new OAuthFailure(OAuthFailureKind.GooglePopupBlocked)),
    )
  const { view, vault } = show([])
  vault.keyringControl.view = { kind: KeyringControlViewKind.Loading }
  await fireEvent.click(view.getByTestId('setup-start-cloud'))
  const drive = view.getByTestId('provider-option-oauth-file')
  expect(drive.getAttribute('aria-disabled')).toBe('true')
  expect(document.activeElement).toBe(drive)
  expect(
    view.getByTestId('provider-option-s3').getAttribute('aria-disabled'),
  ).toBe('false')
  await fireEvent.click(drive)
  expect(request).not.toHaveBeenCalled()
  ready()
  await waitFor(() => expect(drive.getAttribute('aria-disabled')).toBe('false'))
  expect(request).not.toHaveBeenCalled()
  drive.click()
  expect(request).toHaveBeenCalledOnce()
  expect((await view.findByRole('alert')).textContent).toContain(
    en.join.google_popup_blocked,
  )
})

test('browser Back abandons a pending account lookup and permits a new Drive attempt', async () => {
  vi.spyOn(oauthOrigin, 'resolveCurrentOAuthOriginSupport').mockReturnValue({
    supported: true,
    origin: location.origin,
  })
  vi.spyOn(googleOAuthSession, 'isGoogleOAuthConfigured').mockReturnValue(true)
  const request = vi
    .spyOn(googleOAuthSession, 'requestGoogleAccessToken')
    .mockResolvedValueOnce(
      ok({
        accessToken: ProviderFixtureCredentials.DRIVE_TOKEN,
        expiresAt: ProviderFixtureCredentials.EXPIRES_AT,
      }),
    )
    .mockResolvedValueOnce(
      err(new OAuthFailure(OAuthFailureKind.GoogleCancelled)),
    )
  let release = () => {}
  const lookup = vi
    .spyOn(googleOAuthSession, 'fetchGoogleAccountEmail')
    .mockImplementationOnce(async () => {
      await new Promise<void>((resolve) => {
        release = resolve
      })
      return ok({
        kind: GoogleAccountIdentityKind.Available,
        label: ProviderFixtureCredentials.ACCOUNT,
      })
    })
  const { view, vault } = show([])
  await fireEvent.click(view.getByTestId('setup-start-cloud'))
  await fireEvent.click(view.getByTestId('provider-option-oauth-file'))
  await waitFor(() => expect(lookup).toHaveBeenCalledOnce())
  window.history.replaceState({}, '', '/setup')
  window.dispatchEvent(new PopStateEvent('popstate'))
  const start = await view.findByTestId('setup-start-cloud')
  expect(document.activeElement).toBe(start)
  await fireEvent.click(start)
  const drive = view.getByTestId('provider-option-oauth-file')
  expect(drive.getAttribute('aria-disabled')).toBe('true')
  const s3 = view.getByTestId('provider-option-s3')
  await fireEvent.click(s3)
  expect(vault.providerDraft.type).toBe('s3')
  release()
  await waitFor(() => expect(vault.googleOAuthBusy).toBe(false))
  expect(vault.providerDraft.type).toBe('s3')
  await fireEvent.click(view.getByTestId('keyring-page-back'))
  await fireEvent.click(view.getByTestId('provider-option-oauth-file'))
  expect(request).toHaveBeenCalledTimes(2)
  expect((await view.findByRole('alert')).textContent).toContain(
    en.join.google_cancelled,
  )
})

test('returning to Drive reuses only the current account grant, leaving folder binding and backup explicit', async () => {
  vi.spyOn(oauthOrigin, 'resolveCurrentOAuthOriginSupport').mockReturnValue({
    supported: true,
    origin: location.origin,
  })
  vi.spyOn(googleOAuthSession, 'isGoogleOAuthConfigured').mockReturnValue(true)
  const request = vi
    .spyOn(googleOAuthSession, 'requestGoogleAccessToken')
    .mockResolvedValue(
      ok({
        accessToken: ProviderFixtureCredentials.DRIVE_TOKEN,
        expiresAt: ProviderFixtureCredentials.EXPIRES_AT,
      }),
    )
  vi.spyOn(googleOAuthSession, 'fetchGoogleAccountEmail').mockResolvedValue(
    ok({
      kind: GoogleAccountIdentityKind.Available,
      label: ProviderFixtureCredentials.ACCOUNT,
    }),
  )
  vi.spyOn(GuidedCloudInventory.prototype, 'read').mockResolvedValue({
    kind: GuidedInventoryKind.Loaded,
    listing: { keyrings: [], vaults: [] },
  })
  const { view, vault } = show([])
  const connect = vi.spyOn(
    VaultOAuthActions.prototype,
    'connectGoogleVaultFolder',
  )
  await fireEvent.click(view.getByTestId('setup-start-cloud'))
  await fireEvent.click(view.getByTestId('provider-option-oauth-file'))
  await view.findByTestId('guided-inventory-empty')
  vault.stageProviderDraft(ProviderDraftFixture.googleDriveConnected())
  await fireEvent.click(view.getByTestId('keyring-page-back'))
  await fireEvent.click(view.getByTestId('provider-option-oauth-file'))
  expect(
    (await view.findByTestId('google-account-status')).textContent,
  ).toContain(ProviderFixtureCredentials.ACCOUNT)
  expect(vault.providerDraft).toEqual(
    ProviderDraftFixture.googleDriveSignedIn(),
  )
  expect(request).toHaveBeenCalledOnce()
  expect(connect).not.toHaveBeenCalled()
  await fireEvent.click(view.getByTestId('keyring-page-back'))
  vault.sessionEpoch++
  await fireEvent.click(view.getByTestId('provider-option-oauth-file'))
  expect(request).toHaveBeenCalledTimes(2)
})

test.each([true, false])(
  'Drive explains unavailable sign-in and never launches consent when configuration or origin is unsupported',
  async (hasClient) => {
    vi.spyOn(googleOAuthSession, 'isGoogleOAuthConfigured').mockReturnValue(
      hasClient,
    )
    vi.spyOn(oauthOrigin, 'resolveCurrentOAuthOriginSupport').mockReturnValue(
      hasClient
        ? {
            supported: false,
            origin: 'https://preview.invalid',
            reason: oauthOrigin.OAuthOriginUnsupportedReason.UnregisteredOrigin,
          }
        : { supported: true, origin: 'http://localhost:5173' },
    )
    const request = vi.spyOn(googleOAuthSession, 'requestGoogleAccessToken')
    const { view } = show([])
    await fireEvent.click(view.getByTestId('setup-start-cloud'))
    await fireEvent.click(view.getByTestId('provider-option-oauth-file'))
    expect(view.getByTestId('google-origin-unsupported').textContent).toContain(
      en.provider_setup.google_sign_in_unavailable,
    )
    expect(
      view.getByTestId('google-sign-in-btn').hasAttribute('disabled'),
    ).toBe(true)
    expect(view.queryByTestId('connect-provider-btn')).toBeFalsy()
    expect(request).not.toHaveBeenCalled()
  },
)

test('Drive shows the signed-in account, prevents abandoning pending folder binding and runs the existing connection', async () => {
  vi.spyOn(oauthOrigin, 'resolveCurrentOAuthOriginSupport').mockReturnValue({
    supported: true,
    origin: 'http://localhost:5173',
  })
  vi.spyOn(googleOAuthSession, 'isGoogleOAuthConfigured').mockReturnValue(true)
  vi.spyOn(GuidedCloudInventory.prototype, 'read').mockResolvedValue({
    kind: GuidedInventoryKind.Loaded,
    listing: { vaults: [], keyrings: [] },
  })
  vi.spyOn(VaultOAuthActions.prototype, 'signInWithGoogle').mockResolvedValue()
  const { view, vault } = show([])
  await fireEvent.click(view.getByTestId('setup-start-cloud'))
  await fireEvent.click(view.getByTestId('provider-option-oauth-file'))
  vault.stageProviderDraft(ProviderDraftFixture.googleDriveSignedIn())
  await tick()
  expect(view.getByTestId('google-account-status').textContent).toContain(
    ProviderFixtureCredentials.ACCOUNT,
  )
  const change = view.getByRole('button', {
    name: en.provider_setup.google_change_account,
  })
  const back = view.getByTestId('keyring-page-back')
  const connect = await view.findByTestId('guided-inventory-backup')
  vault.googleOAuthBusy = true
  await tick()
  expect(connect.hasAttribute('disabled')).toBe(true)
  expect(back.hasAttribute('disabled')).toBe(true)
  vault.googleOAuthBusy = false
  await tick()
  let finish = () => {}
  const binding = vi
    .spyOn(VaultOAuthActions.prototype, 'connectGoogleVaultFolder')
    .mockImplementation(async () => {
      await new Promise<void>((resolve) => {
        finish = resolve
      })
      return ok({ name: 'Nook', origin: NookDriveRootOrigin.Created })
    })
  const sync = vi
    .spyOn(vault, 'connectAndSyncStagedProvider')
    .mockResolvedValue()
  await fireEvent.click(connect)
  expect(binding).toHaveBeenCalledOnce()
  expect(change.hasAttribute('disabled')).toBe(true)
  expect(connect.hasAttribute('disabled')).toBe(true)
  expect(back.hasAttribute('disabled')).toBe(true)
  await fireEvent.keyDown(connect, { key: 'Escape' })
  expect(view.getByTestId('setup-cloud-form')).toBeTruthy()
  expect(sync).not.toHaveBeenCalled()
  finish()
  await waitFor(() => expect(sync).toHaveBeenCalledOnce())
})

test('the guided cloud cannot change accounts or leave while an inventory decision commits', async () => {
  vi.spyOn(oauthOrigin, 'resolveCurrentOAuthOriginSupport').mockReturnValue({
    supported: true,
    origin: 'http://localhost:5173',
  })
  vi.spyOn(googleOAuthSession, 'isGoogleOAuthConfigured').mockReturnValue(true)
  const record = summary('store_othervault1', { state: 'locked' })
  vi.spyOn(GuidedCloudInventory.prototype, 'read').mockResolvedValue({
    kind: GuidedInventoryKind.Loaded,
    listing: { vaults: [record], keyrings: [] },
  })
  let finish: (result: GuidedInventoryAction) => void = () => {}
  vi.spyOn(GuidedCloudInventory.prototype, 'act').mockReturnValue(
    new Promise((resolve) => {
      finish = resolve
    }),
  )
  vi.spyOn(VaultOAuthActions.prototype, 'signInWithGoogle').mockResolvedValue()
  const { vault, view } = show([])
  await fireEvent.click(view.getByTestId('setup-start-cloud'))
  await fireEvent.click(view.getByTestId('provider-option-oauth-file'))
  vault.stageProviderDraft(ProviderDraftFixture.googleDriveSignedIn())
  await fireEvent.click(await view.findByTestId('setup-keyring-join'))
  const back = view.getByTestId('keyring-page-back')
  const switchAccount = view.getByTestId('google-sign-in-btn')
  expect(back.hasAttribute('disabled')).toBe(true)
  expect(switchAccount.hasAttribute('disabled')).toBe(true)
  await fireEvent.keyDown(window, { key: 'Escape' })
  expect(view.getByTestId('guided-cloud-inventory')).toBeTruthy()
  finish({ kind: GuidedInventoryKind.Refresh })
  await waitFor(() => expect(back.hasAttribute('disabled')).toBe(false))
  expect(switchAccount.hasAttribute('disabled')).toBe(false)
})

test.each(['oauth-file', 'github', 's3', 'icloud'])(
  'fresh %s setup discovers first and connects only after submitting a new vault name',
  async (provider) => {
    vi.spyOn(oauthOrigin, 'resolveCurrentOAuthOriginSupport').mockReturnValue({
      supported: true,
      origin: 'http://localhost:5173',
    })
    vi.spyOn(googleOAuthSession, 'isGoogleOAuthConfigured').mockReturnValue(
      true,
    )
    const read = vi
      .spyOn(GuidedCloudInventory.prototype, 'read')
      .mockResolvedValue({
        kind: GuidedInventoryKind.Loaded,
        listing: {
          vaults: [summary('store_familyvault', { state: 'locked' })],
          keyrings: [],
        },
      })
    if (provider === 'icloud')
      read.mockResolvedValue({ kind: GuidedInventoryKind.Unaddressed })
    vi.spyOn(
      VaultOAuthActions.prototype,
      'prepareICloudSignIn',
    ).mockResolvedValue()
    const share = vi
      .spyOn(VaultOAuthActions.prototype, 'createICloudSharedProvider')
      .mockResolvedValue(ok(OAuthOperationOutcome.ICloudSharedProviderCreated))
    const vault = VaultStateTestFixture.create()
    vault.translations = JSON.stringify(en)
    vault.isInitializing = false
    vault.firstRun = FirstRunStage.Discover
    vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
    const signin = vi
      .spyOn(VaultOAuthActions.prototype, 'signInWithGoogle')
      .mockImplementation(async () => {
        vault.stageProviderDraft(ProviderDraftFixture.googleDriveSignedIn())
      })
    const bind = vi
      .spyOn(VaultOAuthActions.prototype, 'connectGoogleVaultFolder')
      .mockResolvedValue(
        ok({ name: 'Nook', origin: NookDriveRootOrigin.Existing }),
      )
    const create = vi
      .spyOn(FirstRunActions.prototype, 'createCloudVault')
      .mockImplementation(async () => {
        vault.isAuthenticated = true
        return true
      })
    if (provider === 'oauth-file') {
      bind.mockImplementationOnce(async () => {
        vault.stageProviderDraft(ProviderDraftFixture.googleDriveConnected())
        return ok({ name: 'Nook', origin: NookDriveRootOrigin.Existing })
      })
      create.mockImplementationOnce(async () => {
        vault.sessionEpoch += 1
        vault.errorMsg = en.first_run.name_failed
        return false
      })
    }
    const sync = vi
      .spyOn(vault, 'connectAndSyncStagedProvider')
      .mockResolvedValue()
    const onBackToStorage = vi.fn()
    const view = render(DeviceSetupHub, {
      vault,
      vaultName: '',
      keyringName: '',
      freshDiscovery: true,
      onOpenVault: vi.fn(),
      onManageAccounts: vi.fn(),
      onBackToStorage,
    })
    await tick()
    expect(view.queryByTestId('setup-local-status')).toBeFalsy()
    await fireEvent.click(view.getByTestId('setup-back-to-ready'))
    expect(onBackToStorage).toHaveBeenCalledOnce()
    await fireEvent.click(view.getByTestId('provider-option-' + provider))
    if (provider === 'icloud') {
      vault.stageProviderDraft(ProviderDraftFixture.icloudSignedIn())
      await tick()
    } else if (provider === 'github') {
      vault.stageProviderDraft(ProviderDraftFixture.githubEntered())
      await tick()
    } else if (provider === 's3') {
      const draft = S3ConnectionFixture.draft()
      for (const [field, value] of Object.entries({ ...draft })) {
        const slug = field.replace(
          /[A-Z]/g,
          (letter) => '-' + letter.toLowerCase(),
        )
        await fireEvent.input(view.getByTestId('s3-' + slug + '-input'), {
          target: { value },
        })
      }
    }
    if (provider === 'github' || provider === 's3') {
      expect(read).not.toHaveBeenCalled()
      await fireEvent.click(view.getByTestId('guided-inventory-read'))
    }
    await view.findByTestId('guided-inventory-backup')
    expect(signin).toHaveBeenCalledTimes(provider === 'oauth-file' ? 1 : 0)
    expect(read).toHaveBeenCalledOnce()
    if (provider === 'icloud')
      expect(view.getByTestId('guided-inventory-unaddressed')).toBeTruthy()
    else expect(view.getByTestId('setup-keyring-join')).toBeTruthy()
    expect(view.queryByTestId('inventory-check-access')).toBeFalsy()
    expect(view.queryByTestId('login-vault-name-input')).toBeFalsy()
    await fireEvent.click(view.getByTestId('guided-inventory-backup'))
    expect(view.getByTestId('login-vault-name-input')).toHaveProperty(
      'value',
      en.first_run.guide.personal_vault,
    )
    await fireEvent.input(view.getByTestId('login-vault-name-input'), {
      target: { value: 'Team' },
    })
    await fireEvent.click(view.getByTestId('keyring-page-back'))
    expect(view.queryByTestId('login-vault-name-input')).toBeFalsy()
    expect(read).toHaveBeenCalledOnce()
    expect(bind).not.toHaveBeenCalled()
    expect(share).not.toHaveBeenCalled()
    expect(create).not.toHaveBeenCalled()
    await fireEvent.click(view.getByTestId('guided-inventory-backup'))
    expect(view.getByTestId('login-vault-name-input')).toHaveProperty(
      'value',
      'Team',
    )
    if (provider === 'oauth-file') {
      await fireEvent.click(view.getByTestId('keyring-page-back'))
      await fireEvent.click(view.getByTestId('google-sign-in-btn'))
      await fireEvent.click(await view.findByTestId('guided-inventory-backup'))
      expect(view.getByTestId('login-vault-name-input')).toHaveProperty(
        'value',
        en.first_run.guide.personal_vault,
      )
    }
    await fireEvent.input(view.getByTestId('login-vault-name-input'), {
      target: { value: 'Shared' },
    })
    await fireEvent.click(view.getByTestId('guided-create-cloud-vault'))
    if (provider === 'oauth-file') {
      await fireEvent.click(await view.findByTestId('guided-cloud-retry'))
      expect(view.getByTestId('login-vault-name-input')).toHaveProperty(
        'value',
        'Shared',
      )
      expect(sync).not.toHaveBeenCalled()
      await fireEvent.click(view.getByTestId('guided-create-cloud-vault'))
    }
    await waitFor(() => expect(sync).toHaveBeenCalledOnce())
    expect(bind).toHaveBeenCalledTimes(provider === 'oauth-file' ? 1 : 0)
    expect(share).toHaveBeenCalledTimes(provider === 'icloud' ? 1 : 0)
    expect(create).toHaveBeenCalledWith('Shared')
    if (provider === 'oauth-file') {
      await fireEvent.click(await view.findByTestId('guided-cloud-retry'))
      await fireEvent.click(await view.findByTestId('google-sign-in-btn'))
      expect(signin).toHaveBeenCalledTimes(3)
      expect(view.getByTestId('guided-cloud-provider').textContent).toContain(
        'Shared',
      )
      expect(create).toHaveBeenCalledTimes(2)
    }
  },
)
