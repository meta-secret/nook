import en from '../../../../../nook-platform/nook-app-common/locales/en.json' with { type: 'json' }
import { fireEvent, render, within } from '@testing-library/svelte'
import { afterEach, expect, test, vi } from 'vitest'
import {
  GuidedCloudInventory,
  type GuidedInventoryRead,
} from '$lib/vault/guided-cloud-inventory'
import Inventory from '$lib/components/provider-vaults/GuidedCloudInventory.svelte'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import { ProviderDraftFixture } from '../provider-fixtures'
import { summary } from '../provider-vault-summary-fixtures'
import { tick } from 'svelte'

afterEach(() => vi.restoreAllMocks())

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
  resolveRead({ kind: 'failed', failure: 'Access denied' })
  expect((await view.findByRole('alert')).textContent).toBe('Access denied')
  expect(view.queryByTestId('guided-inventory-backup')).toBeFalsy()
  expect(view.queryByTestId('guided-inventory-loading')).toBeFalsy()
  await fireEvent.click(view.getByTestId('guided-inventory-refresh'))
  expectLoading()
  resolveRead({ kind: 'loaded', listing: { vaults: [], identities: [] } })
  expect(await view.findByTestId('guided-inventory-empty')).toBeTruthy()
  expect(view.queryByTestId('guided-inventory-loading')).toBeFalsy()
  expect(
    view
      .getByTestId('guided-inventory-backup')
      .classList.contains('device-setup-primary'),
  ).toBe(true)
  expect(read).toHaveBeenCalledTimes(2)
  expect(onBackup).not.toHaveBeenCalled()
  await fireEvent.click(
    view.getByRole('button', { name: 'Back up Travel documents' }),
  )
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
    .mockResolvedValue({ kind: 'failed', failure: 'Different account' })
  const { view, vault } = show()
  const draft = ProviderDraftFixture.googleDriveSignedIn()
  vault.stageProviderDraft(draft)
  await view.rerender({ draft })
  expect((await view.findByRole('alert')).textContent).toBe('Different account')
  resolveRead({ kind: 'loaded', listing: { vaults: [], identities: [] } })
  await tick()
  expect(view.queryByTestId('guided-inventory-backup')).toBeFalsy()
  expect(view.getByRole('alert').textContent).toBe('Different account')
})

test('groups real native summaries by identity and offers only its allowed actions', async () => {
  const first = summary('store_othervault1', { state: 'locked' })
  const second = {
    ...summary('store_othervault2', { state: 'locked' }),
    name: { state: 'named', name: 'Work' } as const,
  }
  vi.spyOn(GuidedCloudInventory.prototype, 'read').mockResolvedValue({
    kind: 'loaded',
    listing: { vaults: [first, second], identities: [] },
  })
  const plan = vi
    .spyOn(GuidedCloudInventory.prototype, 'act')
    .mockResolvedValue({ kind: 'refresh' })
  const { view, onBackup } = show()
  const group = await view.findByTestId('setup-identity')
  expect(
    view
      .getByTestId('guided-inventory-backup')
      .classList.contains('device-setup-secondary'),
  ).toBe(true)
  const membership = within(group)
  expect(group.hasAttribute('open')).toBe(false)
  expect(membership.getByTestId('inventory-keyring-id').textContent).toContain(
    first.identity.words.join('-'),
  )
  await fireEvent.click(membership.getByTestId('inventory-keyring-toggle'))
  expect(group.hasAttribute('open')).toBe(true)
  expect(plan).not.toHaveBeenCalled()
  expect(onBackup).not.toHaveBeenCalled()
  expect(membership.getAllByTestId('inventory-vault')).toHaveLength(2)
  expect(membership.getByText('Work')).toBeTruthy()
  expect(membership.queryByTestId('inventory-open-vault')).toBeFalsy()
  await fireEvent.click(membership.getByTestId('setup-identity-join'))
  expect(plan).toHaveBeenCalledWith(
    expect.objectContaining({ identity: first.identity }),
    'askToJoin',
  )
  expect(onBackup).not.toHaveBeenCalled()
})

test('same-named keyrings have distinct public IDs even when one has no vaults', async () => {
  const row = summary('store_othervault1', { state: 'locked' })
  const name = { state: 'named', name: 'Personal' } as const
  const first = { ...row, identity: { ...row.identity, name } }
  const empty: typeof row.identity = {
    ...row.identity,
    identityId: 'idn_approvedabc',
    name,
    shortId: 'approved',
    words: ['birch', 'harbor', 'maple'],
  }
  vi.spyOn(GuidedCloudInventory.prototype, 'read').mockResolvedValue({
    kind: 'loaded',
    listing: {
      vaults: [first],
      identities: [
        {
          identity: empty,
          details: { devices: { state: 'Unavailable' }, vaults: [] },
        },
      ],
    },
  })
  const { view, onBackup } = show()
  const [family, guest] = await view.findAllByTestId('setup-identity')
  if (!family || !guest) throw new Error('Expected both listed keyrings')
  for (const group of [family, guest]) {
    expect(
      within(group).getByTestId('provider-vault-identity').textContent,
    ).toBe('Personal')
    expect(group.hasAttribute('open')).toBe(false)
  }
  expect(
    within(family).getByTestId('inventory-keyring-id').textContent,
  ).toContain(first.identity.words.join('-'))
  expect(
    within(guest).getByTestId('inventory-keyring-id').textContent,
  ).toContain(empty.words.join('-'))
  await fireEvent.click(within(guest).getByTestId('inventory-keyring-toggle'))
  expect(
    within(guest).getByText(en.provider_vaults.no_linked_vaults),
  ).toBeTruthy()
  expect(family.hasAttribute('open')).toBe(false)
  expect(onBackup).not.toHaveBeenCalled()
})

test('unavailable repository must be created and read successfully before backup', async () => {
  const read = vi
    .spyOn(GuidedCloudInventory.prototype, 'read')
    .mockResolvedValueOnce({ kind: 'repositoryUnavailable' })
    .mockResolvedValueOnce({ kind: 'repositoryUnavailable' })
    .mockResolvedValue({
      kind: 'loaded',
      listing: { vaults: [], identities: [] },
    })
  const create = vi
    .spyOn(GuidedCloudInventory.prototype, 'createRepository')
    .mockResolvedValueOnce({
      kind: 'failed',
      failure: 'Repository already exists',
    })
    .mockResolvedValue({ kind: 'refresh' })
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
    kind: 'unaddressed',
  })
  const { view, onBackup } = show(ProviderDraftFixture.icloudSignedIn())
  expect(await view.findByTestId('guided-inventory-unaddressed')).toBeTruthy()
  expect(view.queryByTestId('guided-inventory-empty')).toBeFalsy()
  expect(onBackup).not.toHaveBeenCalled()
  await fireEvent.click(view.getByTestId('guided-inventory-backup'))
  expect(onBackup).toHaveBeenCalledOnce()
})
