import { KeyringDetailsFixture } from '../keyring-details-fixture'
import {
  DeviceProtectionStatus,
  NookVaultManager,
  type NookFailure,
} from '$app-wasm'
import { err, ok } from 'neverthrow'
import { OAuthFailure, OAuthFailureKind } from '$lib/auth/oauth-failure'
import { VaultOAuthActions } from '$lib/vault/oauth'
import { ProviderInventoryDiagnostics } from '$lib/vault/first-run'
import { NookFailureFixture } from '../nook-failure-fixture'
import { KeyringDirectoryLoader } from '$lib/components/keyrings/keyring-directory-loader.svelte'
import { KeyringActionOutcome } from '$lib/vault/keyring-control.svelte'
import { KeyringRecoveryKind } from '$lib/vault/keyring-join-wait'
import { GuidedInventoryKind } from '$lib/vault/guided-cloud-inventory'
import { en, ru } from '../../fixtures/locales'
import { fireEvent, render, within } from '@testing-library/svelte'
import { afterEach, expect, test, vi } from 'vitest'
import {
  GuidedCloudInventory,
  type GuidedInventoryRead,
  type GuidedInventoryAction,
} from '$lib/vault/guided-cloud-inventory'
import { FirstRunStage } from '$lib/vault/state/ui.svelte'
import Inventory from '$lib/components/provider-vaults/GuidedCloudInventory.svelte'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import { ProviderDraftFixture } from '../provider-fixtures'
import { joinedSummary, summary } from '../provider-vault-summary-fixtures'
import { tick } from 'svelte'
import { KeyringControlViewKind } from '$lib/vault/keyring-control.svelte'

afterEach(() => vi.restoreAllMocks())

function localBackupName(locale: typeof en) {
  const hint = locale.cloud_inventory.local_vault.replace(
    '{vault}',
    'Travel documents',
  )
  return locale.cloud_inventory.connect_local + ' ' + hint
}

function show(draft = ProviderDraftFixture.googleDriveSignedIn()) {
  const vault = VaultStateTestFixture.create()
  vault.translations = JSON.stringify(en)
  vault.isAuthenticated = true
  vault.stageProviderDraft(draft)
  const onBackup = vi.fn()
  return {
    vault,
    onBackup,
    view: render(Inventory, {
      vault,
      draft,
      busy: false,
      vaultName: 'Travel documents',
      onBackup,
    }),
  }
}

test('an unexpected Drive event explains why the account cannot be used for backup', async () => {
  const failure: NookFailure = {
    kind: 'provider',
    detail: {
      request: { kind: 'googleDrive', detail: 'eventRead' },
      cause: { kind: 'protocol', detail: { kind: 'unexpectedEvent' } },
    },
  }
  const rejected = new OAuthFailure(
    OAuthFailureKind.GoogleVaultListing,
  ).because(new NookFailureFixture(failure))
  vi.spyOn(ProviderInventoryDiagnostics, 'record').mockImplementation(() => {})
  vi.spyOn(
    VaultOAuthActions.prototype,
    'listGoogleDriveVaults',
  ).mockResolvedValue(err(rejected))
  const { view, onBackup } = show()

  expect((await view.findByRole('alert')).textContent?.trim()).toBe(
    en.provider_setup.google_event_unverified,
  )
  expect(view.queryAllByTestId('guided-inventory-empty')).toHaveLength(0)
  expect(view.queryAllByTestId('guided-inventory-backup')).toHaveLength(0)
  expect(onBackup).not.toHaveBeenCalled()
})

test('failed and pending reads withhold backup; a successful retry enables an explicit write', async () => {
  let resolveRead: (result: GuidedInventoryRead) => void = () => {}
  const read = vi
    .spyOn(GuidedCloudInventory.prototype, 'read')
    .mockImplementation(
      () =>
        new Promise((resolve) => {
          resolveRead = resolve
        }),
    )
  const { view, onBackup } = show()
  function expectLoading() {
    const status = view.getByRole('status')
    expect(status.textContent?.trim()).toBe(en.cloud_inventory.loading)
    expect(status.querySelector('[aria-hidden="true"]')).toBeTruthy()
  }
  expectLoading()
  expect(view.queryByTestId('guided-inventory-backup')).toBeFalsy()
  resolveRead({ kind: GuidedInventoryKind.Failed, failure: 'Access denied' })
  expect((await view.findByRole('alert')).textContent).toBe('Access denied')
  expect(view.queryByTestId('guided-inventory-backup')).toBeFalsy()
  expect(view.queryByTestId('guided-inventory-loading')).toBeFalsy()
  await fireEvent.click(view.getByTestId('guided-inventory-refresh'))
  expectLoading()
  resolveRead({
    kind: GuidedInventoryKind.Loaded,
    listing: { vaults: [], keyrings: [] },
  })
  expect(await view.findByTestId('guided-inventory-empty')).toBeTruthy()
  expect(view.queryByTestId('guided-inventory-loading')).toBeFalsy()
  expect(view.queryByTestId('setup-keyring-list')).toBeFalsy()
  const backup = view.getByRole('button', { name: localBackupName(en) })
  expect(backup).toBe(view.getByTestId('guided-inventory-backup'))
  expect(backup.hasAttribute('disabled')).toBe(false)
  expect(view.queryByText(en.first_run.or)).toBeFalsy()
  expect(view.getByTestId('guided-inventory-empty').textContent).toBe(
    en.cloud_inventory.none_yet,
  )
  expect(read).toHaveBeenCalledTimes(2)
  expect(onBackup).not.toHaveBeenCalled()
  await fireEvent.click(backup)
  expect(onBackup).toHaveBeenCalledOnce()
})

test('a later account result wins even if the previous account resolves last', async () => {
  let resolveRead: (result: GuidedInventoryRead) => void = () => {}
  vi.spyOn(GuidedCloudInventory.prototype, 'read')
    .mockReturnValueOnce(
      new Promise((resolve) => {
        resolveRead = resolve
      }),
    )
    .mockResolvedValue({
      kind: GuidedInventoryKind.Failed,
      failure: 'Different account',
    })
  const { view, vault } = show()
  const draft = ProviderDraftFixture.googleDriveSignedIn()
  vault.stageProviderDraft(draft)
  await view.rerender({ draft })
  expect((await view.findByRole('alert')).textContent).toBe('Different account')
  resolveRead({
    kind: GuidedInventoryKind.Loaded,
    listing: { vaults: [], keyrings: [] },
  })
  await tick()
  expect(view.queryByTestId('guided-inventory-backup')).toBeFalsy()
  expect(view.getByRole('alert').textContent).toBe('Different account')
})

test.each([en, ru])(
  'shows the read-only listed and linked vaults on a single keyring expansion',
  async (locale) => {
    const first = summary('store_othervault1', { state: 'locked' })
    const second = {
      ...summary('store_othervault2', { state: 'locked' }),
      name: { state: 'named', name: 'Work' } as const,
    }
    vi.spyOn(GuidedCloudInventory.prototype, 'read').mockResolvedValue({
      kind: GuidedInventoryKind.Loaded,
      listing: {
        vaults: [first, second],
        keyrings: [
          {
            keyring: first.keyring,
            details: {
              created_at: first.created,
              site: {
                state: 'RecordedWithPasskey',
                origin: 'https://app.nokey.sh',
                rp_id: 'nokey.sh',
              },
              devices: { state: 'Locked' },
              vaults: [
                first.storeId,
                'store_linkedonly1',
                'store_linkedonly1',
              ].map((store_id) => ({
                store_id,
                site: { state: 'Recorded', origin: 'https://meta-secret.io' },
                name: { state: 'unknown' },
              })),
            },
          },
        ],
      },
    })
    const plan = vi
      .spyOn(GuidedCloudInventory.prototype, 'act')
      .mockResolvedValue({ kind: GuidedInventoryKind.Refresh })
    const { view, vault, onBackup } = show()
    vault.translations = JSON.stringify(locale)
    const group = await view.findByTestId('setup-keyring')
    const groups = view.getByTestId('setup-keyring-list')
    const backup = within(groups).getByTestId('guided-inventory-backup')
    expect(groups.lastElementChild).toBe(backup)
    expect(
      group.compareDocumentPosition(backup) & Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy()
    const membership = within(group)
    const origin = membership.getByTestId('keyring-origin')
    expect(origin.textContent).toContain(locale.provider_vaults.passkey_domain)
    expect(origin.textContent).toContain('2024')
    expect(within(origin).getByText('https://app.nokey.sh')).toBeTruthy()
    expect(within(origin).getByText('nokey.sh')).toBeTruthy()
    const toggle = membership.getByTestId('inventory-keyring-toggle')
    expect(toggle.getAttribute('aria-expanded')).toBe('false')
    expect(
      membership.getByTestId('inventory-keyring-id').textContent,
    ).toContain(first.keyring.words.join('-'))
    await fireEvent.click(toggle)
    expect(toggle.getAttribute('aria-expanded')).toBe('true')
    expect(plan).not.toHaveBeenCalled()
    expect(onBackup).not.toHaveBeenCalled()
    const listed = membership.getByRole('list', {
      name: locale.workspace.stats_vaults + ' 3',
    })
    expect(
      membership.getByRole('button', {
        name: locale.workspace.stats_vaults + ' 3',
      }),
    ).toBe(toggle)
    expect(within(listed).getAllByRole('listitem')).toHaveLength(3)
    expect(within(listed).getAllByText('https://meta-secret.io')).toHaveLength(
      2,
    )
    expect(
      membership
        .getByTestId('inventory-keyring-toggle')
        .contains(membership.getByTestId('inventory-vault-count')),
    ).toBe(true)
    expect(
      listed.compareDocumentPosition(
        membership.getByTestId('setup-keyring-join'),
      ) & Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy()
    expect(listed.querySelector('a, button, [tabindex]')).toBeFalsy()
    const shortLinked = within(listed).getByTitle('store_linkedonly1')
    expect(shortLinked.textContent).toBe('linkedon')
    expect(shortLinked.parentElement?.textContent).toContain(
      locale.workspace.vault_fallback,
    )
    const listedLabel = within(listed).getByTitle(first.storeId)
    expect(listedLabel.textContent).toBe(first.shortId)
    expect(listedLabel.parentElement?.textContent).toContain(
      locale.workspace.vault_fallback,
    )
    expect(
      within(listed).getByText(locale.cloud_inventory.linked_only),
    ).toBeTruthy()
    expect(plan).not.toHaveBeenCalled()
    expect(membership.getAllByTestId('inventory-vault')).toHaveLength(2)
    expect(membership.getByText('Work')).toBeTruthy()
    expect(membership.queryByTestId('provider-keyring-standing')).toBeFalsy()
    expect(
      membership.getByTestId('inventory-check-access').closest('details')?.open,
    ).toBe(false)
    expect(membership.queryByTestId('inventory-open-vault')).toBeFalsy()
    await fireEvent.click(
      membership.getByRole('button', {
        name: locale.cloud_inventory.request_join,
      }),
    )
    expect(plan.mock.calls).toMatchObject([
      [{ choice: { keyring: first.keyring }, decision: 'askToJoin' }],
    ])
    expect(onBackup).not.toHaveBeenCalled()
  },
)

test('a keyring with granted and locked vaults offers enrollment directly without opening either store', async () => {
  const keyring = joinedSummary('idn_sharedvault', 'keyInUse')
  const granted = { ...keyring, access: { state: 'granted' } as const }
  const locked = { ...keyring, storeId: 'store_othersecret' }
  vi.spyOn(GuidedCloudInventory.prototype, 'read').mockResolvedValue({
    kind: GuidedInventoryKind.Loaded,
    listing: { keyrings: [], vaults: [granted, locked] },
  })
  const use = vi
    .spyOn(GuidedCloudInventory.prototype, 'use')
    .mockResolvedValue({ kind: GuidedInventoryKind.Waiting })
  const { view, onBackup } = show()
  await fireEvent.click(await view.findByTestId('inventory-keyring-toggle'))
  expect(view.queryByTestId('provider-keyring-standing')).toBeFalsy()
  expect(view.getByRole('list', { name: 'Vaults 2' })).toBeTruthy()
  expect(view.getByText(en.cloud_inventory.granted)).toBeTruthy()
  expect(view.getByText(en.workspace.status_locked)).toBeTruthy()
  expect(view.queryByTestId('setup-keyring-join')).toBeFalsy()
  expect(view.getAllByTestId('inventory-vault')).toHaveLength(2)
  for (const row of view.getAllByTestId('inventory-vault'))
    expect(within(row).queryByRole('button')).toBeFalsy()
  expect(view.queryByTestId('inventory-keyring-options')).toBeFalsy()
  expect(use).not.toHaveBeenCalled()
  const enrollment = view.getByRole('button', {
    name: en.cloud_inventory.add_keyring,
  })
  await fireEvent.click(enrollment)
  expect(use).toHaveBeenCalledWith(
    expect.objectContaining({ keyring: keyring.keyring }),
  )
  expect(onBackup).not.toHaveBeenCalled()
})

test('the keyring already in use can continue independently of vault selection', async () => {
  const row = summary('store_activevault', { state: 'syncs' })
  vi.spyOn(GuidedCloudInventory.prototype, 'read').mockResolvedValue({
    kind: GuidedInventoryKind.Loaded,
    listing: { keyrings: [], vaults: [row] },
  })
  const use = vi
    .spyOn(GuidedCloudInventory.prototype, 'use')
    .mockResolvedValue({ kind: GuidedInventoryKind.Connected })
  const { view, onBackup } = show()
  await fireEvent.click(await view.findByTestId('inventory-keyring-toggle'))
  const action = view.getByRole('button', {
    name: en.cloud_inventory.add_keyring,
  })
  expect(view.queryByTestId('setup-keyring-join')).toBeFalsy()
  const list = view.getByRole('list', { name: 'Vaults 1' })
  expect(
    view.getByTestId('inventory-vault-count').classList.contains('sr-only'),
  ).toBe(false)
  expect(within(list).getAllByRole('listitem')).toHaveLength(1)
  expect(
    list.compareDocumentPosition(action) & Node.DOCUMENT_POSITION_FOLLOWING,
  ).toBeTruthy()
  expect(list.hasAttribute('tabindex')).toBe(false)
  expect(list.querySelector('button, a, [tabindex]')).toBeFalsy()
  await fireEvent.click(action)
  expect(use).toHaveBeenCalledWith(
    expect.objectContaining({ keyring: row.keyring }),
  )
  expect(onBackup).not.toHaveBeenCalled()
})

test('a long keyring has one keyboard scroll stop before its shared action', async () => {
  const vaults = Array.from({ length: 8 }, (_, index) =>
    summary(`store_${index}vaultentry`, { state: 'syncs' }),
  )
  vi.spyOn(GuidedCloudInventory.prototype, 'read').mockResolvedValue({
    kind: GuidedInventoryKind.Loaded,
    listing: { keyrings: [], vaults },
  })
  const { view } = show()
  await fireEvent.click(await view.findByTestId('inventory-keyring-toggle'))
  const list = view.getByRole('list', { name: 'Vaults 8' })
  expect(list.tabIndex).toBe(0)
  expect(within(list).getAllByRole('listitem')).toHaveLength(8)
  expect(list.querySelector('a, button, [tabindex]')).toBeFalsy()
  const action = view.getByRole('button', {
    name: en.cloud_inventory.add_keyring,
  })
  expect(
    list.compareDocumentPosition(action) & Node.DOCUMENT_POSITION_FOLLOWING,
  ).toBeTruthy()
})

test('an admitted keyring offers only the remaining connection retry after a failed save', async () => {
  const row = joinedSummary('idn_sharedvault', 'keyInUse')
  vi.spyOn(GuidedCloudInventory.prototype, 'read').mockResolvedValue({
    kind: GuidedInventoryKind.Loaded,
    listing: { keyrings: [], vaults: [row] },
  })
  const use = vi
    .spyOn(GuidedCloudInventory.prototype, 'use')
    .mockResolvedValue({
      kind: GuidedInventoryKind.ConnectionFailed,
      failure: 'Cloud is unavailable',
    })
  const retry = vi
    .spyOn(GuidedCloudInventory.prototype, 'retryConnection')
    .mockResolvedValue({ kind: GuidedInventoryKind.Connected })
  const { view, onBackup } = show()
  await fireEvent.click(await view.findByTestId('inventory-keyring-toggle'))
  await fireEvent.click(
    view.getByRole('button', { name: en.cloud_inventory.add_keyring }),
  )
  expect(view.getByRole('alert').textContent).toBe('Cloud is unavailable')
  expect(view.getByText(en.cloud_inventory.admitted)).toBeTruthy()
  expect(view.queryByTestId('guided-inventory-backup')).toBeFalsy()
  expect(view.queryByTestId('setup-keyring-continue')).toBeFalsy()
  expect(view.queryByTestId('guided-inventory-refresh')).toBeFalsy()
  await fireEvent.click(
    view.getByRole('button', { name: en.cloud_inventory.retry_connection }),
  )
  expect(retry).toHaveBeenCalledOnce()
  expect(use).toHaveBeenCalledOnce()
  expect(onBackup).not.toHaveBeenCalled()
})

test('a pending join checks its existing request and never offers a second request', async () => {
  const row = {
    ...joinedSummary('idn_waitinghere', 'requested'),
    access: { state: 'requested' } as const,
  }
  vi.spyOn(GuidedCloudInventory.prototype, 'read').mockResolvedValue({
    kind: GuidedInventoryKind.Loaded,
    listing: { keyrings: [], vaults: [row] },
  })
  const act = vi
    .spyOn(GuidedCloudInventory.prototype, 'act')
    .mockResolvedValue({ kind: GuidedInventoryKind.Refresh })
  const { view } = show()
  await fireEvent.click(await view.findByTestId('inventory-keyring-toggle'))
  expect(view.getByTestId('provider-keyring-standing').textContent).toBe(
    en.access_check.identity_requested,
  )
  expect(view.getAllByText(en.access_check.identity_requested)).toHaveLength(1)
  expect(view.queryByTestId('setup-keyring-join')).toBeFalsy()
  expect(view.queryByTestId('inventory-open-vault')).toBeFalsy()
  await fireEvent.click(
    view.getByRole('button', { name: en.cloud_inventory.check_join }),
  )
  expect(act.mock.calls).toMatchObject([
    [{ choice: { keyring: row.keyring }, decision: 'finishJoining' }],
  ])
  expect(
    (await view.findByTestId('guided-inventory-backup')).hasAttribute(
      'disabled',
    ),
  ).toBe(false)
})

test('duplicate, unique and unnamed keyrings use distinct readable headings without repeating identifiers', async () => {
  const row = summary('store_othervault1', { state: 'locked' })
  const name = { state: 'named', name: 'Personal' } as const
  const first = { ...row, keyring: { ...row.keyring, name } }
  const empty: typeof row.keyring = {
    ...row.keyring,
    keyringId: 'idn_approvedabc',
    name,
    shortId: 'approved',
    words: ['birch', 'harbor', 'maple'],
  }
  const unique: typeof row.keyring = {
    ...empty,
    keyringId: 'idn_gardenparty',
    shortId: 'gardenpa',
    name: { state: 'named', name: 'Garden' },
    words: ['moss', 'cherry', 'dune'],
  }
  const unnamed: typeof row.keyring = {
    ...empty,
    keyringId: 'idn_legacyentry',
    shortId: 'legacyen',
    name: { state: 'unknown' },
    words: [],
  }
  vi.spyOn(GuidedCloudInventory.prototype, 'read').mockResolvedValue({
    kind: GuidedInventoryKind.Loaded,
    listing: {
      vaults: [first],
      keyrings: [empty, unique, unnamed].map((keyring) => ({
        keyring,
        details: KeyringDetailsFixture.unavailable(),
      })),
    },
  })
  const { view, onBackup } = show()
  const groups = await view.findAllByTestId('setup-keyring')
  expect(groups).toHaveLength(4)
  expect(view.getByTestId('guided-inventory-title').textContent).toContain('4')
  function groupFor(keyringId: string) {
    const group = groups.find((row) => row.dataset.keyringId === keyringId)
    if (!group) throw new Error('Expected keyring disclosure')
    return group
  }
  const family = groupFor(first.keyring.keyringId)
  const guest = groupFor(empty.keyringId)
  for (const keyring of [first.keyring, empty, unique, unnamed]) {
    const group = groupFor(keyring.keyringId)
    const toggle = within(group).getByTestId('inventory-keyring-toggle')
    const id = within(group).getByTestId('inventory-keyring-id')
    const name = within(group).queryByTestId('provider-vault-keyring')
    expect(id.textContent).toContain(keyring.words.join('-') || keyring.shortId)
    expect(toggle.getAttribute('aria-expanded')).toBe('false')
    if (keyring.name.state === 'unknown') {
      expect(name).toBeFalsy()
      expect(id.parentElement?.children.length).toBe(1)
    } else {
      expect(name?.textContent).toBe(keyring.name.name)
      expect(id.parentElement?.children.length).toBe(2)
    }
    const primary = keyring === unique ? name : id
    expect(group.querySelector('.keyring .primary')).toBe(primary)
    expect(id.parentElement?.firstElementChild).toBe(primary)
  }
  await fireEvent.click(within(guest).getByTestId('inventory-keyring-toggle'))
  expect(
    within(guest).getByTestId('inventory-vault-count').textContent,
  ).toContain('Vaults 0')
  expect(within(guest).queryByTestId('provider-keyring-vaults')).toBeFalsy()
  expect(
    within(family)
      .getByTestId('inventory-keyring-toggle')
      .getAttribute('aria-expanded'),
  ).toBe('false')
  expect(onBackup).not.toHaveBeenCalled()
})

test('unavailable repository must be created and read successfully before backup', async () => {
  const read = vi
    .spyOn(GuidedCloudInventory.prototype, 'read')
    .mockResolvedValueOnce({ kind: GuidedInventoryKind.RepositoryUnavailable })
    .mockResolvedValueOnce({ kind: GuidedInventoryKind.RepositoryUnavailable })
    .mockResolvedValue({
      kind: GuidedInventoryKind.Loaded,
      listing: { vaults: [], keyrings: [] },
    })
  const create = vi
    .spyOn(GuidedCloudInventory.prototype, 'createRepository')
    .mockResolvedValueOnce({
      kind: GuidedInventoryKind.Failed,
      failure: 'Repository already exists',
    })
    .mockResolvedValue({ kind: GuidedInventoryKind.Refresh })
  const { view, onBackup } = show(ProviderDraftFixture.githubEntered())
  const button = await view.findByTestId('guided-inventory-create-repository')
  expect(view.queryByTestId('guided-inventory-backup')).toBeFalsy()
  await fireEvent.click(button)
  expect((await view.findByRole('alert')).textContent).toBe(
    'Repository already exists',
  )
  expect(read).toHaveBeenCalledOnce()
  expect(view.queryByTestId('guided-inventory-backup')).toBeFalsy()
  expect(view.queryByTestId('guided-inventory-create-repository')).toBeFalsy()
  await fireEvent.click(view.getByTestId('guided-inventory-refresh'))
  await fireEvent.click(
    await view.findByTestId('guided-inventory-create-repository'),
  )
  expect(create).toHaveBeenCalledTimes(2)
  expect(await view.findByTestId('guided-inventory-empty')).toBeTruthy()
  expect(view.getByTestId('guided-inventory-backup')).toBeTruthy()
  expect(onBackup).not.toHaveBeenCalled()
})

test('unaddressed iCloud offers creation without claiming that its account is empty', async () => {
  vi.spyOn(GuidedCloudInventory.prototype, 'read').mockResolvedValue({
    kind: GuidedInventoryKind.Unaddressed,
  })
  const { view, vault, onBackup } = show(ProviderDraftFixture.icloudSignedIn())
  expect(await view.findByTestId('guided-inventory-unaddressed')).toBeTruthy()
  expect(view.queryByTestId('guided-inventory-empty')).toBeFalsy()
  expect(view.queryByText(en.first_run.or)).toBeFalsy()
  await view.rerender({ vaultName: '  ' })
  expect(
    view.getByRole('button', { name: en.cloud_inventory.create_icloud_share }),
  ).toBeTruthy()
  vault.translations = JSON.stringify(ru)
  await tick()
  expect(
    view.getByRole('button', { name: ru.cloud_inventory.create_icloud_share }),
  ).toBeTruthy()
  await view.rerender({ vaultName: 'Путешествия' })
  expect(onBackup).not.toHaveBeenCalled()
  await fireEvent.click(
    view.getByRole('button', {
      name:
        ru.cloud_inventory.create_icloud_share +
        ' ' +
        ru.cloud_inventory.local_vault.replace('{vault}', 'Путешествия'),
    }),
  )
  expect(onBackup).toHaveBeenCalledOnce()
})

test.each([en, ru])(
  'separates the listed keyrings from the local sync action using the signed keyring ID',
  async (locale) => {
    const row = joinedSummary('idn_sharedvault', 'keyInUse')
    row.keyring.name = { state: 'named', name: 'Personal' }
    vi.spyOn(GuidedCloudInventory.prototype, 'read').mockResolvedValue({
      kind: GuidedInventoryKind.Loaded,
      listing: { keyrings: [], vaults: [row] },
    })
    const { view, vault, onBackup } = show()
    vault.translations = JSON.stringify(locale)
    const groups = await view.findByTestId('setup-keyring-list')
    expect(
      view.getByRole('heading', {
        name: locale.cloud_inventory.in_drive + ' 1',
      }),
    ).toBeTruthy()
    const action = view.getByTestId('guided-inventory-backup')
    expect(view.queryByText(locale.first_run.or)).toBeFalsy()
    expect(groups.lastElementChild).toBe(action)
    expect(action.textContent).toContain(locale.cloud_inventory.connect_local)
    expect(action.textContent).toContain('Travel documents')
    expect(action.textContent).not.toContain(
      locale.cloud_inventory.set_up_keyring,
    )
    vault.keyringControl.view = {
      kind: KeyringControlViewKind.Ready,
      snapshot: {
        keyringId: 'idn_independent',
        keyringLabel: 'Personal',
        standing: 'member',
        members: [],
        devices: [],
        deviceCount: 1,
        creation: { state: 'Unavailable' },
        extensionOnThisDevice: 'joined',
        joinRequests: [],
        vaults: [],
        mounts: [],
        recoveryPassphrases: [],
      },
    }
    await tick()
    expect(
      view.getByRole('button', {
        name: localBackupName(locale),
      }),
    ).toBe(action)
    // Beside listed keyrings the create row is a slim row: its icon only.
    expect(action.querySelectorAll('svg')).toHaveLength(1)
    const active = vault.keyringControl.view.snapshot
    vault.keyringControl.view = {
      kind: KeyringControlViewKind.Ready,
      snapshot: { ...active, keyringId: row.keyring.keyringId },
    }
    await tick()
    expect(
      view.getByRole('button', {
        name: locale.cloud_inventory.sync_keyring_named.replace(
          '{vault}',
          'Travel documents',
        ),
      }),
    ).toBeTruthy()
    expect(action.textContent).not.toContain(
      locale.cloud_inventory.set_up_keyring,
    )
    await view.rerender({ vaultName: '  ' })
    const unnamed = view.getByRole('button', {
      name: locale.cloud_inventory.sync_keyring,
    })
    expect(onBackup).not.toHaveBeenCalled()
    await fireEvent.click(unnamed)
    expect(onBackup).toHaveBeenCalledOnce()
  },
)

test.each([en, ru])(
  'only the chosen keyring announces opening and a failed attempt permits retry',
  async (locale) => {
    const first = joinedSummary('idn_sharedvault', 'keyInUse')
    const second = joinedSummary('idn_secondvault', 'keyInUse')
    vi.spyOn(GuidedCloudInventory.prototype, 'read').mockResolvedValue({
      kind: GuidedInventoryKind.Loaded,
      listing: { keyrings: [], vaults: [first, second] },
    })
    let finish: (outcome: GuidedInventoryAction) => void = () => {}
    const use = vi
      .spyOn(GuidedCloudInventory.prototype, 'use')
      .mockImplementation(
        () =>
          new Promise((resolve) => {
            finish = resolve
          }),
      )
    const { view, vault } = show()
    vault.translations = JSON.stringify(locale)
    const cards = await view.findAllByTestId('setup-keyring')
    const selected = cards.find(
      (card) => card.dataset.keyringId === first.keyring.keyringId,
    )
    const other = cards.find(
      (card) => card.dataset.keyringId === second.keyring.keyringId,
    )
    if (!selected || !other) throw new Error('Expected two keyring choices')
    for (const card of cards)
      await fireEvent.click(
        within(card).getByTestId('inventory-keyring-toggle'),
      )
    const action = within(selected).getByRole('button', {
      name: locale.cloud_inventory.add_keyring,
    })
    await fireEvent.click(action)
    const pending = within(selected).getByRole('button', {
      name: locale.cloud_inventory.opening_keyring,
    })
    expect(pending.hasAttribute('disabled')).toBe(true)
    expect(pending.getAttribute('aria-busy')).toBe('true')
    expect(within(selected).getByRole('status').textContent).toBe(
      locale.cloud_inventory.opening_keyring,
    )
    expect(
      within(other)
        .getByRole('button', { name: locale.cloud_inventory.add_keyring })
        .getAttribute('aria-busy'),
    ).toBe('false')
    await fireEvent.click(pending)
    expect(use).toHaveBeenCalledOnce()
    finish({
      kind: GuidedInventoryKind.Failed,
      failure: 'Access could not be confirmed',
    })
    expect((await view.findByRole('alert')).textContent).toBe(
      'Access could not be confirmed',
    )
    const retry = within(selected).getByRole('button', {
      name: locale.cloud_inventory.add_keyring,
    })
    expect(retry.hasAttribute('disabled')).toBe(false)
    expect(retry.getAttribute('aria-busy')).toBe('false')
    use.mockResolvedValueOnce({ kind: GuidedInventoryKind.Waiting })
    await fireEvent.click(retry)
    expect(use).toHaveBeenCalledTimes(2)
  },
)

test('a legacy vault reference can connect the local keyring without claiming an existing keyring log', async () => {
  const row = summary('store_othervault1', { state: 'locked' })
  row.keyring.log = { state: 'absent' }
  const read = vi
    .spyOn(GuidedCloudInventory.prototype, 'read')
    .mockResolvedValue({
      kind: GuidedInventoryKind.Loaded,
      listing: { keyrings: [], vaults: [row] },
    })
  const { vault, view, onBackup } = show()
  vault.keyringControl.view = {
    kind: KeyringControlViewKind.Ready,
    snapshot: {
      keyringId: row.keyring.keyringId,
      keyringLabel: 'Personal',
      standing: 'member',
      members: [],
      devices: [],
      deviceCount: 1,
      creation: { state: 'Unavailable' },
      extensionOnThisDevice: 'notJoined',
      joinRequests: [],
      vaults: [],
      mounts: [],
      recoveryPassphrases: [],
    },
  }
  const action = await view.findByTestId('guided-inventory-backup')
  expect(action.textContent).toContain(en.cloud_inventory.connect_keyring)
  expect(action.textContent).not.toContain(
    en.cloud_inventory.sync_keyring_named.replace(
      '{vault}',
      'Travel documents',
    ),
  )
  expect(action.textContent).not.toContain(en.cloud_inventory.set_up_keyring)
  expect(onBackup).not.toHaveBeenCalled()
  await fireEvent.click(action)
  expect(onBackup).toHaveBeenCalledOnce()
  read.mockResolvedValue({
    kind: GuidedInventoryKind.Loaded,
    listing: {
      keyrings: [
        {
          keyring: row.keyring,
          details: KeyringDetailsFixture.unavailable(),
        },
      ],
      vaults: [],
    },
  })
  await fireEvent.click(view.getByTestId('guided-inventory-refresh'))
  expect(
    (await view.findByTestId('guided-inventory-backup')).textContent,
  ).toContain(en.cloud_inventory.connect_keyring)
  const keyring = joinedSummary(row.keyring.keyringId, 'keyInUse')
  read.mockResolvedValue({
    kind: GuidedInventoryKind.Loaded,
    listing: {
      keyrings: [
        {
          keyring: keyring.keyring,
          details: KeyringDetailsFixture.unavailable(),
        },
      ],
      vaults: [row],
    },
  })
  await fireEvent.click(view.getByTestId('guided-inventory-refresh'))
  expect(
    await view.findByRole('button', {
      name: en.cloud_inventory.sync_keyring_named.replace(
        '{vault}',
        'Travel documents',
      ),
    }),
  ).toBeTruthy()
  expect(onBackup).toHaveBeenCalledOnce()
})

test.each(['requested', 'notAsked'] as const)(
  'fresh setup can create a separate keyring without repeating a join while the provider reports %s',
  async (state) => {
    const row = joinedSummary('idn_waitinghere', state)
    const read = vi
      .spyOn(GuidedCloudInventory.prototype, 'read')
      .mockResolvedValue({
        kind: GuidedInventoryKind.Loaded,
        listing: { keyrings: [], vaults: [row] },
      })
    vi.spyOn(GuidedCloudInventory.prototype, 'act').mockResolvedValue({
      kind: GuidedInventoryKind.Refresh,
    })
    const { vault, view } = show()
    vault.firstRun = FirstRunStage.Discover
    vault.isAuthenticated = false
    await fireEvent.click(await view.findByTestId('inventory-keyring-toggle'))
    if (state === 'notAsked') {
      expect(view.getByTestId('guided-inventory-backup')).toBeTruthy()
      await fireEvent.click(view.getByTestId('setup-keyring-join'))
    }
    expect(await view.findByTestId('setup-keyring-check')).toBeTruthy()
    expect(view.queryByTestId('setup-keyring-join')).toBeFalsy()
    const create = view.getByTestId('guided-inventory-backup')
    expect(
      view.getByRole('button', { name: en.cloud_inventory.set_up_keyring }),
    ).toBe(create)
    expect(create.hasAttribute('disabled')).toBe(false)
    expect(view.getByTestId('setup-keyring-list').contains(create)).toBe(true)
    read.mockResolvedValue({
      kind: GuidedInventoryKind.Loaded,
      listing: {
        keyrings: [],
        vaults: [joinedSummary('idn_waitinghere', 'denied')],
      },
    })
    await fireEvent.click(view.getByTestId('guided-inventory-refresh'))
    expect(await view.findByTestId('guided-inventory-backup')).toBeTruthy()
  },
)

test.each(['never', 'words', 'directory'] as const)(
  'recovery connects only while the original discovery account is active (switched %s)',
  async (switched) => {
    const row = joinedSummary('idn_waitinghere', 'notAsked')
    vi.spyOn(GuidedCloudInventory.prototype, 'read').mockResolvedValue({
      kind: GuidedInventoryKind.Loaded,
      listing: { keyrings: [], vaults: [row] },
    })
    const admitted = vi
      .spyOn(GuidedCloudInventory.prototype, 'connectAdmitted')
      .mockResolvedValue({ kind: GuidedInventoryKind.Connected })
    const { vault, view } = show()
    const manager = new NookVaultManager()
    try {
      vi.spyOn(vault, 'admitManager').mockReturnValue(ok(manager))
      VaultStateTestFixture.runStorageImmediately(vault)
      vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
      vault.firstRun = FirstRunStage.Discover
      vault.isAuthenticated = false
      await view.findByTestId('inventory-keyring-toggle')
      vi.spyOn(manager, 'recovery_passphrases_at_source').mockResolvedValue({
        passphrases: [
          { id: 'app_recoverysafe', label: 'Safe', strength: 'standard' },
        ],
      })
      vi.spyOn(manager, 'begin_keyring_join').mockResolvedValue('current-key')
      vi.spyOn(manager, 'recover_keyring_with_passphrase').mockImplementation(
        async () => {
          if (switched === 'words')
            vault.stageProviderDraft(ProviderDraftFixture.googleDriveSignedIn())
          return { state: 'accepted' }
        },
      )
      vi.spyOn(KeyringDirectoryLoader.prototype, 'reload').mockImplementation(
        async () => {
          if (switched === 'directory')
            vault.stageProviderDraft(ProviderDraftFixture.googleDriveSignedIn())
        },
      )
      const follow = vi
        .spyOn(vault.keyringControl, 'followInviteJoin')
        .mockResolvedValue(ok(KeyringActionOutcome.Completed))
      vault.keyringRecovery = {
        kind: KeyringRecoveryKind.Words,
        join: {
          keyringId: row.keyring.keyringId,
          label: 'Test family',
          guidedDraft: vault.providerDraft,
          source: {
            kind: 'remote',
            source: { kind: 'googleDrive', accessToken: 'fixture' },
          },
        },
      }
      await fireEvent.input(
        await view.findByTestId('first-run-recover-words'),
        { target: { value: 'example words' } },
      )
      const submit = view.getByTestId('first-run-recover-submit')
      await fireEvent.click(submit)
      if (switched !== 'never') {
        await vi.waitFor(() =>
          expect(submit.hasAttribute('disabled')).toBe(false),
        )
        expect(follow).not.toHaveBeenCalled()
        expect(admitted).not.toHaveBeenCalled()
      } else {
        await vi.waitFor(() =>
          expect(admitted).toHaveBeenCalledWith(row.keyring.keyringId),
        )
        expect(follow).toHaveBeenCalledOnce()
      }
    } finally {
      manager.free()
    }
  },
)
