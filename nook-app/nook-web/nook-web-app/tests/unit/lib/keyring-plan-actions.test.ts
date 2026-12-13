import { KeyringDetailsFixture } from '../keyring-details-fixture'
import { NookFailureFixture } from '../nook-failure-fixture'
import type { NookFailure } from '$app-wasm'
import { afterEach, beforeAll, describe, expect, test, vi } from 'vitest'
import { ok } from 'neverthrow'
import initNookWasm, {
  DeviceProtectionStatus,
  NookVaultManager,
  type KeyringDecision,
  type NookKeyringConnectionStart,
  type NookKeyringJoinCompletion,
  type NookKeyringJoinRequested,
  type NookProviderSource,
  type ProviderKeyringChoice,
} from '$app-wasm'
import { I18N_KEYS } from '../../../../nook-web-shared/src/generated/i18n-keys'
import type { PlannedDecision } from '$lib/components/provider-vaults/keyring-plan.svelte'
import { KeyringDirectoryLoader } from '$lib/components/keyrings/keyring-directory-loader.svelte'
import {
  KeyringJoinPurpose,
  KeyringJoinWaitKind,
  KeyringRecoveryKind,
  type WaitingKeyringJoin,
} from '$lib/vault/keyring-join-wait'
import {
  localKeyringAction,
  KeyringJoinActions,
  KeyringJoinAsked,
  KeyringPlanActions,
  KeyringPlanFailureKind,
  KeyringPlanOutcomeKind,
  type KeyringPlanRun,
} from '$lib/vault/keyring-plan-actions'
import { KeyringActionOutcome } from '$lib/vault/keyring-control.svelte'
import { StagedKeyringDiscovery } from '$lib/vault/provider-connection'
import { NewKeyringStage } from '$lib/vault/state/ui.svelte'
import type { VaultState } from '$lib/vault.svelte'
import { VaultStateTestFixture } from '../vault-state-test-fixture'

beforeAll(async () => {
  await initNookWasm()
})

afterEach(() => vi.restoreAllMocks())

const KEYRING = 'idn_familyident'
const SOURCE: NookProviderSource = {
  kind: 'remote',
  source: { kind: 'googleDrive', accessToken: 'drive-token' },
}
/** The keyring has no known name: it is called by its three words. */
const LABEL = 'ripple-canvas-orbit'

function family(decisions: KeyringDecision[]): ProviderKeyringChoice {
  return {
    keyring: {
      keyringId: KEYRING,
      shortId: 'familyid',
      name: { state: 'unknown' },
      words: ['ripple', 'canvas', 'orbit'],
      log: { state: 'absent' },
    },
    standing: { kind: 'unchecked' },
    decisions,
    setup: { kind: 'requestToJoin' },
    recovery: 'notOffered',
    details: KeyringDetailsFixture.unavailable(),
    passkey_check: 'Available',
    vaults: [],
  }
}

function plan(decision: KeyringDecision): KeyringPlanRun {
  const planned: PlannedDecision = {
    choice: family([decision]),
    decision,
  }
  return { source: SOURCE, planned: [planned] }
}

/** A session whose manager answers the join calls, and what they saw. */
class JoinSession {
  readonly vault: VaultState = VaultStateTestFixture.create()
  readonly scope = localKeyringAction(this.vault)
  readonly manager = new NookVaultManager()
  readonly requested: string[] = []
  readonly cancelled: string[] = []

  constructor(start: NookKeyringConnectionStart) {
    vi.spyOn(this.vault, 'admitManager').mockReturnValue(ok(this.manager))
    VaultStateTestFixture.runStorageImmediately(this.vault)
    vi.spyOn(this.manager, 'begin_keyring_join').mockResolvedValue(start)
    vi.spyOn(this.manager, 'request_keyring_join').mockImplementation(
      (source, keyringId) => {
        this.requested.push(`${source.kind}:${keyringId}`)
        const requested: NookKeyringJoinRequested = {
          keyringId,
          appId: 'app_fresh',
          requestedAt: '2026-10-28T08:00:00Z',
        }
        return Promise.resolve(requested)
      },
    )
    vi.spyOn(this.manager, 'cancel_local_keyring_creation').mockImplementation(
      () => {
        this.cancelled.push('staged')
      },
    )
  }

  unlocked(): this {
    this.vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
    return this
  }

  completes(state: NookKeyringJoinCompletion['state']): void {
    const completion: NookKeyringJoinCompletion = { state }
    vi.spyOn(this.manager, 'complete_keyring_join').mockResolvedValue(
      completion,
    )
  }
}

describe('asking to join from a keyring plan', () => {
  test('a browser with no protected key hands the join to the device protection gate', async () => {
    const session = new JoinSession('current-key')

    const ran = await new KeyringPlanActions(session.scope).run(
      plan('askToJoin'),
    )

    const wait: WaitingKeyringJoin = {
      kind: KeyringJoinWaitKind.Device,
      join: { source: SOURCE, keyringId: KEYRING, label: LABEL },
      purpose: KeyringJoinPurpose.Ask,
    }
    expect(ran._unsafeUnwrap()).toEqual({
      kind: KeyringPlanOutcomeKind.WaitsForKey,
      wait,
    })
    expect(session.vault.keyringJoin).toEqual(wait)
    expect(session.requested).toEqual([])
  })

  test('a fresh unlocked key asks at once', async () => {
    const session = new JoinSession('current-key').unlocked()

    const ran = await new KeyringPlanActions(session.scope).run(
      plan('askToJoin'),
    )

    expect(ran._unsafeUnwrap().kind).toBe(KeyringPlanOutcomeKind.Applied)
    expect(session.requested).toEqual([`remote:${KEYRING}`])
    expect(session.vault.successMsg).toBe(
      session.vault.t(I18N_KEYS.AccessCheckJoinRequested),
    )
    expect(session.vault.keyringJoin.kind).toBe(KeyringJoinWaitKind.Idle)
  })

  test('a key that belongs to a keyring waits for a new keyring of its own', async () => {
    const session = new JoinSession('new-key-staged').unlocked()

    const ran = await new KeyringPlanActions(session.scope).run(
      plan('askToJoin'),
    )

    expect(ran._unsafeUnwrap().kind).toBe(KeyringPlanOutcomeKind.WaitsForKey)
    expect(session.vault.keyringJoin.kind).toBe(KeyringJoinWaitKind.NewKey)
    // The new keyring's key ceremony opens, named after the keyring.
    expect(session.vault.newKeyring).toBe(NewKeyringStage.Key)
    expect(session.vault.newKeyringName).toBe(LABEL)
    expect(session.requested).toEqual([])
  })

  test('the gate made a key: the join asks with it', async () => {
    const session = new JoinSession('current-key').unlocked()
    const wait: WaitingKeyringJoin = {
      kind: KeyringJoinWaitKind.Device,
      join: { source: SOURCE, keyringId: KEYRING, label: LABEL },
      purpose: KeyringJoinPurpose.Ask,
    }
    session.vault.keyringJoin = wait

    const resumed = await new KeyringJoinActions(session.scope).resume(wait)

    expect(resumed._unsafeUnwrap()).toBe(KeyringJoinAsked.Requested)
    expect(session.requested).toEqual([`remote:${KEYRING}`])
    expect(session.vault.keyringJoin.kind).toBe(KeyringJoinWaitKind.Idle)
  })

  test('a new key that still cannot ask stops the join instead of another ceremony', async () => {
    const session = new JoinSession('new-key-staged').unlocked()
    const wait: WaitingKeyringJoin = {
      kind: KeyringJoinWaitKind.NewKey,
      join: { source: SOURCE, keyringId: KEYRING, label: LABEL },
      purpose: KeyringJoinPurpose.Ask,
    }
    session.vault.keyringJoin = wait

    const resumed = await new KeyringJoinActions(session.scope).resume(wait)

    expect(resumed._unsafeUnwrapErr().kind).toBe(KeyringPlanFailureKind.Join)
    expect(session.cancelled).toEqual(['staged'])
    expect(session.requested).toEqual([])
    expect(session.vault.keyringJoin.kind).toBe(KeyringJoinWaitKind.Idle)
  })

  test('a refused request stops the plan with the join failure', async () => {
    const session = new JoinSession('current-key').unlocked()
    vi.spyOn(session.manager, 'request_keyring_join').mockRejectedValue(
      new Error('already a member'),
    )

    const ran = await new KeyringPlanActions(session.scope).run(
      plan('askToJoin'),
    )

    expect(ran._unsafeUnwrapErr().translationKey).toBe(
      I18N_KEYS.ProviderIdentitiesJoinFailed,
    )
  })
})

describe('recovering a keyring with a passphrase from a keyring plan', () => {
  const join = { source: SOURCE, keyringId: KEYRING, label: LABEL }

  test('a browser with no protected key makes one before the words', async () => {
    const session = new JoinSession('current-key')

    const ran = await new KeyringPlanActions(session.scope).run(
      plan('recoverWithPassphrase'),
    )

    const wait: WaitingKeyringJoin = {
      kind: KeyringJoinWaitKind.Device,
      join,
      purpose: KeyringJoinPurpose.Recover,
    }
    expect(ran._unsafeUnwrap()).toEqual({
      kind: KeyringPlanOutcomeKind.WaitsForKey,
      wait,
    })
    expect(session.vault.keyringJoin).toEqual(wait)
    expect(session.vault.keyringRecovery.kind).toBe(KeyringRecoveryKind.None)
  })

  test('a fresh unlocked key goes to the words, asking no device', async () => {
    const session = new JoinSession('current-key').unlocked()

    const ran = await new KeyringPlanActions(session.scope).run(
      plan('recoverWithPassphrase'),
    )

    expect(ran._unsafeUnwrap().kind).toBe(
      KeyringPlanOutcomeKind.RecoveryWordsNext,
    )
    expect(session.vault.keyringRecovery).toEqual({
      kind: KeyringRecoveryKind.Words,
      join,
    })
    expect(session.requested).toEqual([])
    expect(session.vault.keyringJoin.kind).toBe(KeyringJoinWaitKind.Idle)
  })

  test('the gate made a key: the words come next, and no device is asked', async () => {
    const session = new JoinSession('current-key').unlocked()
    const wait: WaitingKeyringJoin = {
      kind: KeyringJoinWaitKind.Device,
      join,
      purpose: KeyringJoinPurpose.Recover,
    }
    session.vault.keyringJoin = wait

    const resumed = await new KeyringJoinActions(session.scope).resume(wait)

    expect(resumed._unsafeUnwrap()).toBe(KeyringJoinAsked.RecoveryWordsNext)
    expect(session.vault.keyringRecovery).toEqual({
      kind: KeyringRecoveryKind.Words,
      join,
    })
    expect(session.requested).toEqual([])
    expect(session.vault.keyringJoin.kind).toBe(KeyringJoinWaitKind.Idle)
  })

  test('a key made on the recovery screen stages its provider again before the words', async () => {
    const session = new JoinSession('current-key').unlocked()
    const staged = vi
      .spyOn(session.vault, 'discoverStagedKeyrings')
      .mockResolvedValue(ok(StagedKeyringDiscovery.Listed))
    const current = {
      source: { kind: 'currentProvider' },
      keyringId: KEYRING,
      label: LABEL,
    } satisfies WaitingKeyringJoin['join']
    const wait: WaitingKeyringJoin = {
      kind: KeyringJoinWaitKind.Device,
      join: current,
      purpose: KeyringJoinPurpose.Recover,
    }

    const resumed = await new KeyringJoinActions(session.scope).resume(wait)

    expect(resumed._unsafeUnwrap()).toBe(KeyringJoinAsked.RecoveryWordsNext)
    expect(staged).toHaveBeenCalledOnce()
    expect(session.vault.keyringRecovery).toEqual({
      kind: KeyringRecoveryKind.Words,
      join: current,
    })
  })

  test('a join whose provider is no longer staged stops and says so, asking nothing', async () => {
    const session = new JoinSession('current-key').unlocked()
    vi.spyOn(session.vault, 'discoverStagedKeyrings').mockResolvedValue(
      ok(StagedKeyringDiscovery.NotFound),
    )
    const wait: WaitingKeyringJoin = {
      kind: KeyringJoinWaitKind.NewKey,
      join: {
        source: { kind: 'currentProvider' },
        keyringId: KEYRING,
        label: LABEL,
      },
      purpose: KeyringJoinPurpose.Ask,
    }

    const resumed = await new KeyringJoinActions(session.scope).resume(wait)

    expect(resumed.isErr()).toBe(true)
    expect(session.requested).toEqual([])
  })

  test('a key that belongs to a keyring waits for a new keyring of its own first', async () => {
    const session = new JoinSession('new-key-staged').unlocked()

    const ran = await new KeyringPlanActions(session.scope).run(
      plan('recoverWithPassphrase'),
    )

    expect(ran._unsafeUnwrap().kind).toBe(KeyringPlanOutcomeKind.WaitsForKey)
    expect(session.vault.keyringJoin).toEqual({
      kind: KeyringJoinWaitKind.NewKey,
      join,
      purpose: KeyringJoinPurpose.Recover,
    })
    expect(session.vault.newKeyring).toBe(NewKeyringStage.Key)
    expect(session.vault.keyringRecovery.kind).toBe(KeyringRecoveryKind.None)
  })
})

describe('adding a keyring the passkey in use is a member of', () => {
  test('the passkey in use adds it here without a new passkey or a request', async () => {
    const session = new JoinSession('new-key-staged').unlocked()
    const added = vi
      .spyOn(session.manager, 'add_keyring_with_passkey_in_use')
      .mockResolvedValue({
        keyringId: KEYRING,
        selection: 'besideKeyringInUse',
      })
    const reload = vi
      .spyOn(KeyringDirectoryLoader.prototype, 'reload')
      .mockResolvedValue()

    const ran = await new KeyringPlanActions(session.scope).run(
      plan('addWithPasskeyInUse'),
    )

    expect(ran._unsafeUnwrap().kind).toBe(KeyringPlanOutcomeKind.AddedBeside)
    expect(added).toHaveBeenCalledWith(SOURCE, KEYRING, location.hostname)
    expect(reload).toHaveBeenCalledOnce()
    // No key ceremony opens and no device is asked.
    expect(session.manager.begin_keyring_join).not.toHaveBeenCalled()
    expect(session.requested).toEqual([])
    expect(session.vault.newKeyring).not.toBe(NewKeyringStage.Key)
  })
})

describe('finishing a join a device approved', () => {
  test('an approved join adds the keyring and follows it like an invite join', async () => {
    const session = new JoinSession('current-key').unlocked()
    session.completes('approved')
    const reload = vi
      .spyOn(KeyringDirectoryLoader.prototype, 'reload')
      .mockResolvedValue()
    const follow = vi
      .spyOn(session.vault.keyringControl, 'followInviteJoin')
      .mockResolvedValue(ok(KeyringActionOutcome.Completed))

    const ran = await new KeyringPlanActions(session.scope).run(
      plan('finishJoining'),
    )

    expect(ran._unsafeUnwrap().kind).toBe(KeyringPlanOutcomeKind.Applied)
    expect(session.manager.complete_keyring_join).toHaveBeenCalledWith(
      SOURCE,
      KEYRING,
    )
    expect(reload).toHaveBeenCalledOnce()
    expect(follow).toHaveBeenCalledWith(LABEL)
  })

  test('a pending or denied join fails closed with its reason', async () => {
    const pending = new JoinSession('current-key').unlocked()
    pending.completes('pending')
    const waiting = await new KeyringPlanActions(pending.scope).run(
      plan('finishJoining'),
    )
    expect(waiting._unsafeUnwrapErr().translationKey).toBe(
      I18N_KEYS.ProviderIdentitiesJoinPending,
    )

    const denied = new JoinSession('current-key').unlocked()
    denied.completes('denied')
    const refused = await new KeyringPlanActions(denied.scope).run(
      plan('finishJoining'),
    )
    expect(refused._unsafeUnwrapErr().translationKey).toBe(
      I18N_KEYS.ProviderIdentitiesJoinDenied,
    )
  })
  test('a refusal from Rust says what failed and why', async () => {
    const session = new JoinSession('current-key').unlocked()
    const refusal: NookFailure = {
      kind: 'refusal',
      detail: { kind: 'invite', detail: 'keyInUse' },
    }
    vi.spyOn(session.manager, 'complete_keyring_join').mockRejectedValue(
      new NookFailureFixture(refusal),
    )

    const ran = await new KeyringPlanActions(session.scope).run(
      plan('finishJoining'),
    )

    const failure = ran._unsafeUnwrapErr()
    expect(failure.translationKey).toBe(
      I18N_KEYS.ProviderIdentitiesFinishJoinFailed,
    )
    const message = failure.message(session.vault)
    expect(message).toContain(
      session.vault.t(I18N_KEYS.ProviderIdentitiesFinishJoinFailed),
    )
    expect(message).toContain(
      session.vault.t(I18N_KEYS.ErrorsIdentityJoinPasskeyInUse),
    )
    expect(message).not.toContain('unit-test-secret')
  })
})
