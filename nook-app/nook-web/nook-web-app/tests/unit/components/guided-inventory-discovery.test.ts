import { DeviceProtectionStatus } from '$app-wasm'
import DeviceSetupHub from '$lib/components/login/DeviceSetupHub.svelte'
import { AccessCheckActions } from '$lib/vault/access-check'
import {
  GuidedCloudInventory,
  GuidedInventoryKind,
} from '$lib/vault/guided-cloud-inventory'
import { FirstRunStage } from '$lib/vault/state/ui.svelte'
import { fireEvent, render, within } from '@testing-library/svelte'
import { afterEach, expect, test, vi } from 'vitest'
import { en, ru } from '../../fixtures/locales'
import { ProviderDraftFixture } from '../provider-fixtures'
import { joinedSummary } from '../provider-vault-summary-fixtures'
import { VaultStateTestFixture } from '../vault-state-test-fixture'

afterEach(() => vi.restoreAllMocks())

async function discover(
  locale: typeof en,
  ...vaults: ReturnType<typeof joinedSummary>[]
) {
  const vault = VaultStateTestFixture.create()
  vault.translations = JSON.stringify(locale)
  vault.isInitializing = false
  vault.firstRun = FirstRunStage.Discover
  vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
  const source = GuidedCloudInventory.prototype
  const read = vi.spyOn(source, 'read').mockResolvedValue({
    kind: GuidedInventoryKind.Loaded,
    listing: { vaults, keyrings: [] },
  })
  const act = vi
    .spyOn(source, 'act')
    .mockResolvedValue({ kind: GuidedInventoryKind.Refresh })
  const use = vi
    .spyOn(source, 'use')
    .mockResolvedValue({ kind: GuidedInventoryKind.Waiting })
  const check = vi.spyOn(source, 'check')
  const auth = vi.spyOn(AccessCheckActions.prototype, 'checkKeyring')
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
  await fireEvent.click(view.getByTestId('provider-option-github'))
  vault.stageProviderDraft(ProviderDraftFixture.githubEntered())
  await fireEvent.click(await view.findByTestId('guided-inventory-read'))
  const cards = await view.findAllByTestId('setup-keyring')
  expect(read).toHaveBeenCalledOnce()
  function idle() {
    for (const action of [act, use, check, auth])
      expect(action).not.toHaveBeenCalled()
    expect(vault.isAuthenticated).toBe(false)
  }
  idle()
  function group(row: (typeof vaults)[number]) {
    const card = cards.find(
      (item) => item.dataset.keyringId === row.keyring.keyringId,
    )
    if (!card) throw new Error('Expected a discovered keyring')
    return within(card)
  }
  return { view, group, idle, use, act, onBackToStorage }
}

test.each([en, ru])(
  'discovery shares one access notice and keeps recovery specific to the keyring',
  async (locale) => {
    const missing = joinedSummary('idn_strangerabc', 'deviceKeyNotMember')
    const recoverable = joinedSummary(
      'idn_sharedvault',
      'deviceKeyNotMember',
      1,
    )
    const { view, group, idle, onBackToStorage } = await discover(
      locale,
      missing,
      recoverable,
    )
    const labels = locale.cloud_inventory
    expect(
      view.getByTestId('guided-inventory-access-notice').textContent?.trim(),
    ).toBe(labels.device_recovery_notice)
    for (const row of [missing, recoverable]) {
      const card = group(row)
      expect(card.getByText(labels.status_not_joined)).toBeTruthy()
      expect(card.queryByTestId('setup-keyring-continue')).toBeFalsy()
      expect(
        card.getByRole('button', {
          name: labels.request_join,
          description: labels.device_recovery_notice,
        }),
      ).toBe(card.getByTestId('setup-keyring-join'))
    }
    expect(group(missing).queryByTestId('setup-keyring-recover')).toBeFalsy()
    expect(
      group(recoverable)
        .getByTestId('setup-keyring-recover')
        .closest('details'),
    ).toBeFalsy()
    await fireEvent.click(view.getByTestId('keyring-page-back'))
    expect(view.queryByTestId('guided-inventory-access-notice')).toBeFalsy()
    await fireEvent.click(view.getByTestId('setup-back-to-ready'))
    expect(onBackToStorage).toHaveBeenCalledOnce()
    idle()
  },
)

test('confirmed nonmembership only requests access after the user asks', async () => {
  const row = joinedSummary('idn_strangerabc', 'deviceKeyNotMember')
  const { view, act } = await discover(en, row)
  expect(
    view.getByTestId('guided-inventory-access-notice').textContent?.trim(),
  ).toBe(en.cloud_inventory.device_access_notice)
  await fireEvent.click(view.getByTestId('setup-keyring-join'))
  expect(act.mock.calls).toMatchObject([
    [{ choice: { keyring: row.keyring }, decision: 'askToJoin' }],
  ])
})

test.each([en, ru])(
  'unchecked access is distinct from an approved keyring that can open immediately',
  async (locale) => {
    const unchecked = joinedSummary('idn_strangerabc', 'notAsked')
    const approved = joinedSummary('idn_approvedabc', 'approved')
    const { view, group, use, act } = await discover(
      locale,
      unchecked,
      approved,
    )
    const labels = locale.cloud_inventory
    expect(view.queryByTestId('guided-inventory-access-notice')).toBeFalsy()
    expect(view.queryByText(labels.status_not_joined)).toBeFalsy()
    expect(group(unchecked).getByText(labels.unchecked)).toBeTruthy()
    expect(group(unchecked).queryByTestId('setup-keyring-continue')).toBeFalsy()
    expect(group(approved).queryByTestId('setup-keyring-join')).toBeFalsy()
    await fireEvent.click(
      group(approved).getByRole('button', { name: labels.open }),
    )
    expect(use).toHaveBeenCalledWith(
      expect.objectContaining({
        keyring: approved.keyring,
        setup: { kind: 'continue', decision: 'finishJoining' },
      }),
    )
    expect(act).not.toHaveBeenCalled()
  },
)

test('recovery selects only the keyring offering a phrase without requesting membership', async () => {
  const missing = joinedSummary('idn_strangerabc', 'deviceKeyNotMember')
  const recoverable = joinedSummary('idn_sharedvault', 'deviceKeyNotMember', 1)
  const { group, act, use } = await discover(en, missing, recoverable)
  await fireEvent.click(group(recoverable).getByTestId('setup-keyring-recover'))
  expect(act.mock.calls).toMatchObject([
    [
      {
        choice: { keyring: recoverable.keyring },
        decision: 'recoverWithPassphrase',
      },
    ],
  ])
  expect(use).not.toHaveBeenCalled()
})

test.each(['requested', 'denied'] as const)(
  'a %s join explains approval without assuming browser data was cleared',
  async (state) => {
    const row = joinedSummary('idn_waitinghere', state)
    const { view, idle } = await discover(en, row)
    expect(view.queryByTestId('guided-inventory-access-notice')).toBeFalsy()
    expect(
      view.getByTestId('guided-inventory-request-guidance').textContent?.trim(),
    ).toBe(en.cloud_inventory.request_guidance)
    if (state === 'requested') {
      expect(view.queryByTestId('setup-keyring-join')).toBeFalsy()
      expect(view.getByTestId('setup-keyring-check')).toBeTruthy()
    }
    idle()
  },
)

test.each([en, ru])(
  'only confirmed missing keys describe browser data loss in a mixed inventory',
  async (locale) => {
    const missing = joinedSummary('idn_strangerabc', 'deviceKeyNotMember')
    const unchecked = joinedSummary('idn_sharedvault', 'notAsked')
    const denied = joinedSummary('idn_waitinghere', 'denied')
    const { view, group, idle } = await discover(
      locale,
      missing,
      unchecked,
      denied,
    )
    const labels = locale.cloud_inventory
    expect(
      view.getByTestId('guided-inventory-access-notice').textContent?.trim(),
    ).toBe(labels.device_access_notice)
    expect(view.queryByTestId('guided-inventory-request-guidance')).toBeFalsy()
    for (const row of [missing, unchecked, denied]) {
      const card = group(row)
      expect(
        card.getByRole('button', {
          name: labels.request_join,
          description:
            row === missing
              ? labels.device_access_notice
              : labels.request_guidance,
        }),
      ).toBe(card.getByTestId('setup-keyring-join'))
    }
    idle()
  },
)
