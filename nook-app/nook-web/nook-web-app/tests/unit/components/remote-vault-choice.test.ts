import { KeyringDetailsFixture } from '../keyring-details-fixture'
import { fireEvent, render } from '@testing-library/svelte'
import type { ComponentProps } from 'svelte'
import { ok } from 'neverthrow'
import { afterEach, beforeAll, describe, expect, test, vi } from 'vitest'
import initNookWasm, {
  NookVaultManager,
  DeviceProtectionStatus,
  type CredentialCheckReport,
  type FilingKeyring,
  type NookKeyringAdded,
  type ProviderKeyringJoin,
  type ProviderVaultSummary,
} from '$app-wasm'
import { AccessCheckActions } from '$lib/vault/access-check'
import {
  DeviceProtectionActions,
  DeviceProtectionActionOutcome,
} from '$lib/vault/device-protection.svelte'
import {
  KeyringPlanActions,
  KeyringPlanOutcomeKind,
} from '$lib/vault/keyring-plan-actions'
import GuidedBackupBack from '$lib/components/login/GuidedBackupBack.svelte'
import { KeyringRunKind } from '$lib/components/provider-vaults/keyring-plan.svelte'
import {
  KeyringJoinWaitKind,
  KeyringRecoveryKind,
} from '$lib/vault/keyring-join-wait'
import { KeyringPages } from '$lib/vault/keyring-pages'
import { FirstRunActions, ProviderFolderBinding } from '$lib/vault/first-run'
import {
  RemoteVaultChoices,
  type RemoteVaultChoiceList,
} from '$lib/vault/state/provider.svelte'
import { ProviderDraftFixture } from '../provider-fixtures'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import RemoteVaultChoice from '../../../../nook-web-shared/src/vault-app/lib/components/login/RemoteVaultChoice.svelte'

beforeAll(async () => {
  await initNookWasm()
})

afterEach(() => vi.restoreAllMocks())

const family: FilingKeyring = {
  keyringId: 'idn_familyident',
  shortId: 'familyid',
  name: { state: 'unknown' },
  words: ['ripple', 'canvas', 'orbit'],
  log: { state: 'absent' },
}

const stranger: FilingKeyring = {
  keyringId: 'idn_strangerabc',
  shortId: 'stranger',
  name: { state: 'unknown' },
  words: ['amber', 'falcon', 'tide'],
  log: { state: 'absent' },
}

/** The stranger, with its log telling where this browser's join stands. */
function strangerWhoseJoinIs(join: ProviderKeyringJoin): FilingKeyring {
  return {
    ...stranger,
    log: {
      state: 'read',
      devices: 2,
      newestDevice: { state: 'unreported' },
      vaults: 1,
      recoveryPassphrases: 0,
      thisBrowser: false,
      join,
    },
  }
}

/** One recoverable vault filed under one keyring. */
type ChoiceRequest = { storeId: string; keyring: FilingKeyring }

function choice({ storeId, keyring }: ChoiceRequest): ProviderVaultSummary {
  return {
    storeId,
    shortId: storeId.slice('store_'.length, 'store_'.length + 8),
    name: { state: 'unknown' },
    keyring,
    created: { state: 'unreported' },
    lastActivity: { state: 'unreported' },
    eventCount: 3,
    access: { state: 'unchecked' },
  }
}

function renderChoice(
  vaults: ProviderVaultSummary[],
  keyrings: FilingKeyring[] = [],
) {
  const vault = VaultStateTestFixture.create()
  const choices: RemoteVaultChoiceList = {
    vaults,
    keyrings: keyrings.map((keyring) => ({
      keyring,
      details: KeyringDetailsFixture.unavailable(),
    })),
  }
  vault.remoteVaultChoices = new RemoteVaultChoices(choices)
  const onApplied = vi.fn()
  const props = { vault, busy: false, onApplied } satisfies ComponentProps<
    typeof RemoteVaultChoice
  >
  return { view: render(RemoteVaultChoice, props), vault, onApplied }
}

/** One card from a listing, which may be missing. */
type ListedCard = ReturnType<HTMLElement[]['at']>

/** The decisions a keyring card offers, in order. */
function decisionsOf(card: ListedCard): string[] {
  if (!card) throw new Error('no keyring card')
  return Array.from(
    card.querySelectorAll<HTMLElement>(
      '[data-testid="provider-keyring-decision"]',
    ),
  ).map((button) => String(button.dataset.decision))
}

const familyVault: ChoiceRequest = {
  storeId: 'store_familyvault',
  keyring: family,
}
const strangerVault: ChoiceRequest = {
  storeId: 'store_othervault1',
  keyring: stranger,
}

describe('Recovery vault choice', () => {
  test('vaults are grouped by keyring, and a found passkey opens its whole keyring', async () => {
    const report: CredentialCheckReport = {
      credential: { fingerprint: 'passkey_a1b2c3d4e5f60708' },
      keyrings: [
        {
          keyringId: family.keyringId,
          words: family.words,
          name: { state: 'named', name: 'Family' },
          devices: KeyringDetailsFixture.unlocked(),
          outcome: 'opens',
          vaults: [
            {
              storeId: 'store_familyvault',
              shortId: 'familyva',
              outcome: {
                state: 'opens',
                name: { state: 'named', name: 'Groceries' },
              },
            },
          ],
        },
        {
          keyringId: stranger.keyringId,
          words: stranger.words,
          name: { state: 'unknown' },
          devices: { state: 'Locked' },
          outcome: 'doesNotOpen',
          vaults: [
            {
              storeId: 'store_othervault1',
              shortId: 'othervau',
              outcome: { state: 'doesNotOpen' },
            },
          ],
        },
      ],
    }
    const check = vi
      .spyOn(AccessCheckActions.prototype, 'checkKeyring')
      .mockResolvedValue(ok(report))
    const listed = { ...family, log: strangerWhoseJoinIs('notAsked').log }
    const { view } = renderChoice(
      [{ ...choice(familyVault), keyring: listed }, choice(strangerVault)],
      [listed],
    )

    expect(
      view
        .getAllByTestId('provider-keyring')
        .map((card) => card.dataset.standing),
    ).toEqual(['unchecked', 'unchecked'])
    const [whichPasskey] = view.getAllByTestId('provider-keyring-find-passkey')
    if (!whichPasskey) throw new Error('no passkey check offered')
    await fireEvent.click(whichPasskey)

    await vi.waitFor(() =>
      expect(
        view
          .getAllByTestId('provider-keyring')
          .map((card) => card.dataset.standing),
      ).toEqual(['openedByPasskey', 'notOpened']),
    )
    // A staged provider is read through the session's manager.
    expect(check).toHaveBeenCalledWith({
      kind: 'currentProvider',
    })
    const [familyCard, strangerCard] = view.getAllByTestId('provider-keyring')
    expect(familyCard?.textContent).toContain('Family')
    expect(familyCard?.textContent).toContain('Office laptop')
    expect(strangerCard?.textContent).not.toContain('Office laptop')
    expect(decisionsOf(familyCard)).toEqual(['addToBrowser'])
    // The keyring no passkey opened can only be asked to let this browser in.
    expect(decisionsOf(strangerCard)).toEqual(['askToJoin'])

    // A second selection replaces the first match and its Open action.
    const neither: CredentialCheckReport = {
      credential: { fingerprint: 'passkey_ffffffffffffffff' },
      keyrings: report.keyrings.map((keyring) => ({
        ...keyring,
        name: { state: 'unknown' },
        devices: { state: 'Locked' },
        outcome: 'doesNotOpen',
        vaults: [],
      })),
    }
    check.mockResolvedValueOnce(ok(neither))
    await fireEvent.click(view.getByTestId('provider-keyring-find-passkey'))
    await vi.waitFor(() =>
      expect(familyCard?.dataset.standing).toBe('notOpened'),
    )
    expect(decisionsOf(familyCard)).toEqual(['askToJoin'])
    expect(familyCard?.textContent).not.toContain('Office laptop')
  })

  test('a late passkey result cannot restore members after the keyring locks', async () => {
    const listed = strangerWhoseJoinIs('notAsked')
    const { view, vault } = renderChoice([], [listed])
    const report: CredentialCheckReport = {
      credential: { fingerprint: 'passkey_a1b2c3d4e5f60708' },
      keyrings: [
        {
          keyringId: listed.keyringId,
          words: listed.words,
          name: listed.name,
          devices: KeyringDetailsFixture.unlocked(),
          outcome: 'opens',
          vaults: [],
        },
      ],
    }
    let complete = () => {}
    const paused = new Promise<void>((resume) => {
      complete = resume
    })
    const checking = vi
      .spyOn(AccessCheckActions.prototype, 'checkKeyring')
      .mockReturnValue(paused.then(() => ok(report)))
    const card = view.getByTestId('provider-keyring')
    await fireEvent.click(view.getByTestId('provider-keyring-find-passkey'))
    expect(checking).toHaveBeenCalledOnce()
    vault.keyringControl.forgetKeyring()
    complete()
    await vi.waitFor(() =>
      expect(
        view.getByTestId('provider-keyring-find-passkey').matches(':disabled'),
      ).toBe(false),
    )
    expect(card.textContent).not.toContain('Office laptop')
    expect(card.dataset.standing).toBe('unchecked')
  })

  test('guided backup Back leaves words for the same inventory before returning to service settings', async () => {
    const { vault, view } = renderChoice([], [strangerWhoseJoinIs('notAsked')])
    view.unmount()
    const listed = vault.remoteVaultChoices
    const draft = vault.providerDraft
    const join = {
      source: { kind: 'currentProvider' as const },
      keyringId: 'family',
      label: 'Family',
    }
    vault.keyringRecovery = { kind: KeyringRecoveryKind.Words, join }
    vault.keyringControl.recoveryDecision = {
      kind: KeyringRunKind.Running,
      pick: { keyringId: join.keyringId, decision: 'recoverWithPassphrase' },
    }
    const exit = vi.fn()
    const navigation = render(GuidedBackupBack, {
      vault,
      showSetup: true,
      localFolder: false,
      busy: false,
      onBack: exit,
    })
    const back = navigation.getByTestId('cancel-provider-setup')
    expect(back.matches(':disabled')).toBe(true)
    vault.keyringControl.recoveryDecision = { kind: KeyringRunKind.Idle }
    await vi.waitFor(() => expect(back.matches(':disabled')).toBe(false))
    await fireEvent.click(back)
    expect(vault.keyringRecovery.kind).toBe(KeyringRecoveryKind.None)
    expect(vault.remoteVaultChoices).toBe(listed)
    await fireEvent.click(back)
    expect(vault.remoteVaultChoices).toBe(RemoteVaultChoices.NONE)
    expect(vault.providerDraft).toBe(draft)
    expect(exit).not.toHaveBeenCalled()
    await fireEvent.click(back)
    expect(exit).toHaveBeenCalledTimes(1)
  })

  test('a keyring that owns no vault is listed with its ways in', () => {
    const { view } = renderChoice([], [strangerWhoseJoinIs('notAsked')])

    const [card] = view.getAllByTestId('provider-keyring')
    expect(card?.dataset.storeIds).toBe('')
    expect(decisionsOf(card)).toEqual(['addToBrowser', 'askToJoin'])
  })

  test.each(['inUse', 'besideKeyringInUse'] as const)(
    'a keyring opened after a single passkey selection keeps the provider (%s)',
    async (selection) => {
      const report: CredentialCheckReport = {
        credential: { fingerprint: 'passkey_a1b2c3d4e5f60708' },
        keyrings: [
          {
            keyringId: family.keyringId,
            words: family.words,
            name: { state: 'named', name: 'Family' },
            devices: { state: 'Locked' },
            outcome: 'opens',
            vaults: [
              {
                storeId: 'store_familyvault',
                shortId: 'familyva',
                outcome: { state: 'opens', name: { state: 'unknown' } },
              },
            ],
          },
        ],
      }
      const { view, vault, onApplied } = renderChoice([
        choice(familyVault),
        choice(strangerVault),
      ])
      const manager = new NookVaultManager()
      const addedFamily: NookKeyringAdded = {
        keyringId: family.keyringId,
        selection,
      }
      const beside = vi
        .spyOn(KeyringPages.prototype, 'keyringAddedBeside')
        .mockResolvedValue()
      const check = vi
        .spyOn(manager, 'check_keyring_passkey')
        .mockResolvedValue(report)
      const clear = vi
        .spyOn(manager, 'clear_keyring_passkey_check')
        .mockImplementation(() => {})
      const promptAgain = vi.spyOn(manager, 'add_keyring_with_passkey')
      vi.spyOn(manager, 'device_protection_status').mockResolvedValue(
        DeviceProtectionStatus.Unlocked,
      )
      const added = vi
        .spyOn(manager, 'open_keyring_with_checked_passkey')
        .mockResolvedValue(addedFamily)
      vi.spyOn(vault, 'admitManager').mockReturnValue(ok(manager))
      VaultStateTestFixture.runStorageImmediately(vault)
      const keep = vi
        .spyOn(FirstRunActions.prototype, 'connectRecoveredKeyring')
        .mockResolvedValue(true)
      const [whichPasskey] = view.getAllByTestId(
        'provider-keyring-find-passkey',
      )
      if (!whichPasskey) throw new Error('no passkey check offered')
      await fireEvent.click(whichPasskey)
      const recover = await vi.waitFor(() => {
        const button = view
          .getAllByTestId('provider-keyring-decision')
          .find((each) => each.dataset.decision === 'addToBrowser')
        if (!button) throw new Error('no recovery offered')
        return button
      })
      await fireEvent.click(recover)
      // The one click recovers it: there is no second button to apply it.
      expect(view.queryAllByTestId('remote-vault-choice-apply')).toHaveLength(0)

      // The keyring keeps this provider with its vaults, and the page lands
      // on the keyrings page: no vault is imported, and nothing is listed again.
      switch (selection) {
        case 'inUse':
          await vi.waitFor(() =>
            expect(keep).toHaveBeenCalledExactlyOnceWith(
              ProviderFolderBinding.Named,
            ),
          )
          expect(vault.deviceProtectionReady).toBe(true)
          break
        case 'besideKeyringInUse':
          await vi.waitFor(() =>
            expect(beside).toHaveBeenCalledWith({
              keyringId: family.keyringId,
              label: 'Family',
            }),
          )
          expect(keep).not.toHaveBeenCalled()
          expect(vault.deviceProtectionReady).toBe(false)
          break
      }
      expect(added).toHaveBeenCalledExactlyOnceWith(
        { kind: 'currentProvider' },
        family.keyringId,
      )
      expect(check).toHaveBeenCalledOnce()
      expect(promptAgain).not.toHaveBeenCalled()
      view.unmount()
      await vi.waitFor(() => expect(clear).toHaveBeenCalledOnce())
      expect(onApplied).not.toHaveBeenCalled()
    },
  )

  test('asking to join with no protected key queues the join for the device protection gate', async () => {
    const { view, vault, onApplied } = renderChoice([choice(strangerVault)])
    const ask = view
      .getAllByTestId('provider-keyring-decision')
      .find((button) => button.dataset.decision === 'askToJoin')
    if (!ask) throw new Error('no join offered')
    await fireEvent.click(ask)

    await vi.waitFor(() =>
      expect(vault.keyringJoin.kind).toBe(KeyringJoinWaitKind.Device),
    )
    expect(view.getByTestId('passkey-auth-overlay')).toBeTruthy()
    // Nothing is recovered yet: the join asks once a key exists.
    expect(onApplied).not.toHaveBeenCalled()
  })

  test.each([
    [ProviderDraftFixture.githubEntered, 'github'],
    [ProviderDraftFixture.icloudShared, 'iCloud'],
    [ProviderDraftFixture.s3Ready, 's3'],
  ] as const)(
    'keeps the selected provider for an additional key (%s)',
    async (makeDraft, kind) => {
      const { view, vault } = renderChoice([choice(strangerVault)])
      const draft = makeDraft()
      vault.stageProviderDraft(draft)
      const ask = view
        .getAllByTestId('provider-keyring-decision')
        .find((button) => button.dataset.decision === 'askToJoin')
      if (!ask) throw new Error('no join offered')
      await fireEvent.click(ask)
      await vi.waitFor(() =>
        expect(vault.keyringJoin).toMatchObject({
          join: {
            source: { kind: 'remote', source: { kind } },
            guidedDraft: draft,
          },
        }),
      )
    },
  )

  test('authorizing a join keeps the selected provider instead of loading the old session', async () => {
    const { view, vault } = renderChoice([choice(strangerVault)])
    vault.deviceProtectionStatus = DeviceProtectionStatus.Passkey
    const unlock = vi
      .spyOn(DeviceProtectionActions.prototype, 'unlockDeviceProtection')
      .mockResolvedValue(DeviceProtectionActionOutcome.Incomplete)
    const ask = view
      .getAllByTestId('provider-keyring-decision')
      .find((button) => button.dataset.decision === 'askToJoin')
    if (!ask) throw new Error('no join offered')
    await fireEvent.click(ask)
    await fireEvent.click(
      await view.findByTestId('device-protection-unlock-btn'),
    )
    expect(unlock).toHaveBeenCalledExactlyOnceWith({ initializeSession: false })
    expect(vault.keyringJoin.kind).toBe(KeyringJoinWaitKind.Device)
  })

  test.each([
    DeviceProtectionStatus.Unlocked,
    DeviceProtectionStatus.Passkey,
  ] as const)(
    'a known member opens using its existing device protection (%s)',
    async (protection) => {
      const keyring = strangerWhoseJoinIs('notAsked')
      if (keyring.log.state !== 'read') throw new Error('expected keyring log')
      const member = {
        ...keyring,
        log: { ...keyring.log, thisBrowser: true },
      }
      const { view, vault } = renderChoice([], [member])
      vault.deviceProtectionStatus = protection
      const run = vi
        .spyOn(KeyringPlanActions.prototype, 'run')
        .mockResolvedValue(ok({ kind: KeyringPlanOutcomeKind.Applied }))
      const keep = vi
        .spyOn(FirstRunActions.prototype, 'connectRecoveredKeyring')
        .mockResolvedValue(true)
      const unlock = () => {
        vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
        return Promise.resolve(DeviceProtectionActionOutcome.Ready)
      }
      const passkey = vi
        .spyOn(DeviceProtectionActions.prototype, 'unlockDeviceProtection')
        .mockImplementation(unlock)

      const open = view.getByTestId('provider-keyring-decision')
      await fireEvent.click(open)
      switch (protection) {
        case DeviceProtectionStatus.Passkey:
          expect(run).not.toHaveBeenCalled()
          await fireEvent.click(
            view.getByTestId('passkey-auth-overlay-dismiss'),
          )
          expect(run).not.toHaveBeenCalled()
          await fireEvent.click(open)
          await fireEvent.click(
            view.getByTestId('device-protection-unlock-btn'),
          )
          expect(passkey).toHaveBeenCalledWith({ initializeSession: false })
          break
        case DeviceProtectionStatus.Unlocked:
          expect(view.queryAllByTestId('passkey-auth-overlay')).toHaveLength(0)
          expect(passkey).not.toHaveBeenCalled()
      }
      await vi.waitFor(() =>
        expect(keep).toHaveBeenCalledWith(ProviderFolderBinding.Named),
      )
      expect(run).toHaveBeenCalledOnce()
    },
  )

  test.each([true, false])(
    'vault actions remain busy through saving the joined provider and release on outcome %s',
    async (saved) => {
      const { view, vault } = renderChoice([
        choice({
          storeId: 'store_othervault1',
          keyring: strangerWhoseJoinIs('approved'),
        }),
      ])
      vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
      vi.spyOn(KeyringPlanActions.prototype, 'run').mockResolvedValue(
        ok({ kind: KeyringPlanOutcomeKind.Applied }),
      )
      let finishSave: (result: boolean) => void = () => {}
      const keep = vi
        .spyOn(FirstRunActions.prototype, 'connectRecoveredKeyring')
        .mockImplementation(
          () =>
            new Promise<boolean>((resolve) => {
              finishSave = resolve
            }),
        )
      await fireEvent.click(view.getByTestId('provider-keyring-decision'))
      await vi.waitFor(() => expect(keep).toHaveBeenCalledOnce())
      expect(vault.keyringControl.busy).toBe(true)
      finishSave(saved)
      await vi.waitFor(() => expect(vault.keyringControl.busy).toBe(false))
    },
  )

  test('the log tells a requested, denied, or approved join apart', () => {
    const { view } = renderChoice([
      choice({
        storeId: 'store_othervault1',
        keyring: strangerWhoseJoinIs('requested'),
      }),
    ])
    const [requested] = view.getAllByTestId('provider-keyring')
    expect(requested?.dataset.standing).toBe('joinRequested')
    expect(decisionsOf(requested)).toEqual([])

    const denied = renderChoice([
      choice({
        storeId: 'store_othervault1',
        keyring: strangerWhoseJoinIs('denied'),
      }),
    ])
    const deniedCard = denied.view.getAllByTestId('provider-keyring').at(-1)
    expect(deniedCard?.dataset.standing).toBe('joinDenied')
    expect(decisionsOf(deniedCard)).toEqual(['askToJoin'])

    const approved = renderChoice([
      choice({
        storeId: 'store_othervault1',
        keyring: strangerWhoseJoinIs('approved'),
      }),
    ])
    const approvedCard = approved.view.getAllByTestId('provider-keyring').at(-1)
    expect(approvedCard?.dataset.standing).toBe('joinApproved')
    expect(decisionsOf(approvedCard)).toEqual(['finishJoining'])
  })
})
