import { KeyringDetailsFixture } from '../keyring-details-fixture'
import { NookFailureFixture } from '../nook-failure-fixture'
import type { NookFailure } from '$app-wasm'
import { afterEach, beforeAll, describe, expect, test, vi } from 'vitest'
import { ok } from 'neverthrow'
import initNookWasm, {
  DeviceProtectionStatus,
  NookVaultManager,
  type IdentityDecision,
  type NookIdentityConnectionStart,
  type NookIdentityJoinCompletion,
  type NookIdentityJoinRequested,
  type NookProviderSource,
  type ProviderIdentityChoice,
} from '$app-wasm'
import { I18N_KEYS } from '../../../../nook-web-shared/src/generated/i18n-keys'
import type { PlannedDecision } from '$lib/components/provider-vaults/identity-plan.svelte'
import { IdentityDirectoryLoader } from '$lib/components/identities/identity-directory-loader.svelte'
import {
  IdentityJoinPurpose,
  IdentityJoinWaitKind,
  KeyringRecoveryKind,
  type WaitingIdentityJoin,
} from '$lib/vault/identity-join-wait'
import {
  localIdentityAction,
  IdentityJoinActions,
  IdentityJoinAsked,
  IdentityPlanActions,
  IdentityPlanFailureKind,
  IdentityPlanOutcomeKind,
  type IdentityPlanRun,
} from '$lib/vault/identity-plan-actions'
import { IdentityActionOutcome } from '$lib/vault/identity-control.svelte'
import { StagedKeyringDiscovery } from '$lib/vault/provider-connection'
import { NewIdentityStage } from '$lib/vault/state/ui.svelte'
import type { VaultState } from '$lib/vault.svelte'
import { VaultStateTestFixture } from '../vault-state-test-fixture'

beforeAll(async () => {
  await initNookWasm()
})

afterEach(() => vi.restoreAllMocks())

const IDENTITY = 'idn_familyident'
const SOURCE: NookProviderSource = {
  kind: 'remote',
  source: { kind: 'googleDrive', accessToken: 'drive-token' },
}
/** The identity has no known name: it is called by its three words. */
const LABEL = 'ripple-canvas-orbit'

function family(decisions: IdentityDecision[]): ProviderIdentityChoice {
  return {
    identity: {
      identityId: IDENTITY,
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

function plan(decision: IdentityDecision): IdentityPlanRun {
  const planned: PlannedDecision = {
    choice: family([decision]),
    decision,
  }
  return { source: SOURCE, planned: [planned] }
}

/** A session whose manager answers the join calls, and what they saw. */
class JoinSession {
  readonly vault: VaultState = VaultStateTestFixture.create()
  readonly scope = localIdentityAction(this.vault)
  readonly manager = new NookVaultManager()
  readonly requested: string[] = []
  readonly cancelled: string[] = []

  constructor(start: NookIdentityConnectionStart) {
    vi.spyOn(this.vault, 'admitManager').mockReturnValue(ok(this.manager))
    VaultStateTestFixture.runStorageImmediately(this.vault)
    vi.spyOn(this.manager, 'begin_identity_join').mockResolvedValue(start)
    vi.spyOn(this.manager, 'request_identity_join').mockImplementation(
      (source, identityId) => {
        this.requested.push(`${source.kind}:${identityId}`)
        const requested: NookIdentityJoinRequested = {
          identityId,
          appId: 'app_fresh',
          requestedAt: '2026-10-28T08:00:00Z',
        }
        return Promise.resolve(requested)
      },
    )
    vi.spyOn(this.manager, 'cancel_local_identity_creation').mockImplementation(
      () => {
        this.cancelled.push('staged')
      },
    )
  }

  unlocked(): this {
    this.vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
    return this
  }

  completes(state: NookIdentityJoinCompletion['state']): void {
    const completion: NookIdentityJoinCompletion = { state }
    vi.spyOn(this.manager, 'complete_identity_join').mockResolvedValue(
      completion,
    )
  }
}

describe('asking to join from an identity plan', () => {
  test('a browser with no protected key hands the join to the device protection gate', async () => {
    const session = new JoinSession('current-key')

    const ran = await new IdentityPlanActions(session.scope).run(
      plan('askToJoin'),
    )

    const wait: WaitingIdentityJoin = {
      kind: IdentityJoinWaitKind.Device,
      join: { source: SOURCE, identityId: IDENTITY, label: LABEL },
      purpose: IdentityJoinPurpose.Ask,
    }
    expect(ran._unsafeUnwrap()).toEqual({
      kind: IdentityPlanOutcomeKind.WaitsForKey,
      wait,
    })
    expect(session.vault.identityJoin).toEqual(wait)
    expect(session.requested).toEqual([])
  })

  test('a fresh unlocked key asks at once', async () => {
    const session = new JoinSession('current-key').unlocked()

    const ran = await new IdentityPlanActions(session.scope).run(
      plan('askToJoin'),
    )

    expect(ran._unsafeUnwrap().kind).toBe(IdentityPlanOutcomeKind.Applied)
    expect(session.requested).toEqual([`remote:${IDENTITY}`])
    expect(session.vault.successMsg).toBe(
      session.vault.t(I18N_KEYS.AccessCheckJoinRequested),
    )
    expect(session.vault.identityJoin.kind).toBe(IdentityJoinWaitKind.Idle)
  })

  test('a key that belongs to an identity waits for a new identity of its own', async () => {
    const session = new JoinSession('new-key-staged').unlocked()

    const ran = await new IdentityPlanActions(session.scope).run(
      plan('askToJoin'),
    )

    expect(ran._unsafeUnwrap().kind).toBe(IdentityPlanOutcomeKind.WaitsForKey)
    expect(session.vault.identityJoin.kind).toBe(IdentityJoinWaitKind.NewKey)
    // The new identity's key ceremony opens, named after the identity.
    expect(session.vault.newIdentity).toBe(NewIdentityStage.Key)
    expect(session.vault.newIdentityName).toBe(LABEL)
    expect(session.requested).toEqual([])
  })

  test('the gate made a key: the join asks with it', async () => {
    const session = new JoinSession('current-key').unlocked()
    const wait: WaitingIdentityJoin = {
      kind: IdentityJoinWaitKind.Device,
      join: { source: SOURCE, identityId: IDENTITY, label: LABEL },
      purpose: IdentityJoinPurpose.Ask,
    }
    session.vault.identityJoin = wait

    const resumed = await new IdentityJoinActions(session.scope).resume(wait)

    expect(resumed._unsafeUnwrap()).toBe(IdentityJoinAsked.Requested)
    expect(session.requested).toEqual([`remote:${IDENTITY}`])
    expect(session.vault.identityJoin.kind).toBe(IdentityJoinWaitKind.Idle)
  })

  test('a new key that still cannot ask stops the join instead of another ceremony', async () => {
    const session = new JoinSession('new-key-staged').unlocked()
    const wait: WaitingIdentityJoin = {
      kind: IdentityJoinWaitKind.NewKey,
      join: { source: SOURCE, identityId: IDENTITY, label: LABEL },
      purpose: IdentityJoinPurpose.Ask,
    }
    session.vault.identityJoin = wait

    const resumed = await new IdentityJoinActions(session.scope).resume(wait)

    expect(resumed._unsafeUnwrapErr().kind).toBe(IdentityPlanFailureKind.Join)
    expect(session.cancelled).toEqual(['staged'])
    expect(session.requested).toEqual([])
    expect(session.vault.identityJoin.kind).toBe(IdentityJoinWaitKind.Idle)
  })

  test('a refused request stops the plan with the join failure', async () => {
    const session = new JoinSession('current-key').unlocked()
    vi.spyOn(session.manager, 'request_identity_join').mockRejectedValue(
      new Error('already a member'),
    )

    const ran = await new IdentityPlanActions(session.scope).run(
      plan('askToJoin'),
    )

    expect(ran._unsafeUnwrapErr().translationKey).toBe(
      I18N_KEYS.ProviderIdentitiesJoinFailed,
    )
  })
})

describe('recovering a keyring with a passphrase from an identity plan', () => {
  const join = { source: SOURCE, identityId: IDENTITY, label: LABEL }

  test('a browser with no protected key makes one before the words', async () => {
    const session = new JoinSession('current-key')

    const ran = await new IdentityPlanActions(session.scope).run(
      plan('recoverWithPassphrase'),
    )

    const wait: WaitingIdentityJoin = {
      kind: IdentityJoinWaitKind.Device,
      join,
      purpose: IdentityJoinPurpose.Recover,
    }
    expect(ran._unsafeUnwrap()).toEqual({
      kind: IdentityPlanOutcomeKind.WaitsForKey,
      wait,
    })
    expect(session.vault.identityJoin).toEqual(wait)
    expect(session.vault.keyringRecovery.kind).toBe(KeyringRecoveryKind.None)
  })

  test('a fresh unlocked key goes to the words, asking no device', async () => {
    const session = new JoinSession('current-key').unlocked()

    const ran = await new IdentityPlanActions(session.scope).run(
      plan('recoverWithPassphrase'),
    )

    expect(ran._unsafeUnwrap().kind).toBe(
      IdentityPlanOutcomeKind.RecoveryWordsNext,
    )
    expect(session.vault.keyringRecovery).toEqual({
      kind: KeyringRecoveryKind.Words,
      join,
    })
    expect(session.requested).toEqual([])
    expect(session.vault.identityJoin.kind).toBe(IdentityJoinWaitKind.Idle)
  })

  test('the gate made a key: the words come next, and no device is asked', async () => {
    const session = new JoinSession('current-key').unlocked()
    const wait: WaitingIdentityJoin = {
      kind: IdentityJoinWaitKind.Device,
      join,
      purpose: IdentityJoinPurpose.Recover,
    }
    session.vault.identityJoin = wait

    const resumed = await new IdentityJoinActions(session.scope).resume(wait)

    expect(resumed._unsafeUnwrap()).toBe(IdentityJoinAsked.RecoveryWordsNext)
    expect(session.vault.keyringRecovery).toEqual({
      kind: KeyringRecoveryKind.Words,
      join,
    })
    expect(session.requested).toEqual([])
    expect(session.vault.identityJoin.kind).toBe(IdentityJoinWaitKind.Idle)
  })

  test('a key made on the recovery screen stages its provider again before the words', async () => {
    const session = new JoinSession('current-key').unlocked()
    const staged = vi
      .spyOn(session.vault, 'discoverStagedKeyrings')
      .mockResolvedValue(ok(StagedKeyringDiscovery.Listed))
    const current = {
      source: { kind: 'currentProvider' },
      identityId: IDENTITY,
      label: LABEL,
    } satisfies WaitingIdentityJoin['join']
    const wait: WaitingIdentityJoin = {
      kind: IdentityJoinWaitKind.Device,
      join: current,
      purpose: IdentityJoinPurpose.Recover,
    }

    const resumed = await new IdentityJoinActions(session.scope).resume(wait)

    expect(resumed._unsafeUnwrap()).toBe(IdentityJoinAsked.RecoveryWordsNext)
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
    const wait: WaitingIdentityJoin = {
      kind: IdentityJoinWaitKind.NewKey,
      join: {
        source: { kind: 'currentProvider' },
        identityId: IDENTITY,
        label: LABEL,
      },
      purpose: IdentityJoinPurpose.Ask,
    }

    const resumed = await new IdentityJoinActions(session.scope).resume(wait)

    expect(resumed.isErr()).toBe(true)
    expect(session.requested).toEqual([])
  })

  test('a key that belongs to an identity waits for a new identity of its own first', async () => {
    const session = new JoinSession('new-key-staged').unlocked()

    const ran = await new IdentityPlanActions(session.scope).run(
      plan('recoverWithPassphrase'),
    )

    expect(ran._unsafeUnwrap().kind).toBe(IdentityPlanOutcomeKind.WaitsForKey)
    expect(session.vault.identityJoin).toEqual({
      kind: IdentityJoinWaitKind.NewKey,
      join,
      purpose: IdentityJoinPurpose.Recover,
    })
    expect(session.vault.newIdentity).toBe(NewIdentityStage.Key)
    expect(session.vault.keyringRecovery.kind).toBe(KeyringRecoveryKind.None)
  })
})

describe('adding an identity the passkey in use is a member of', () => {
  test('the passkey in use adds it here without a new passkey or a request', async () => {
    const session = new JoinSession('new-key-staged').unlocked()
    const added = vi
      .spyOn(session.manager, 'add_identity_with_passkey_in_use')
      .mockResolvedValue({
        identityId: IDENTITY,
        selection: 'besideIdentityInUse',
      })
    const reload = vi
      .spyOn(IdentityDirectoryLoader.prototype, 'reload')
      .mockResolvedValue()

    const ran = await new IdentityPlanActions(session.scope).run(
      plan('addWithPasskeyInUse'),
    )

    expect(ran._unsafeUnwrap().kind).toBe(IdentityPlanOutcomeKind.AddedBeside)
    expect(added).toHaveBeenCalledWith(SOURCE, IDENTITY, location.hostname)
    expect(reload).toHaveBeenCalledOnce()
    // No key ceremony opens and no device is asked.
    expect(session.manager.begin_identity_join).not.toHaveBeenCalled()
    expect(session.requested).toEqual([])
    expect(session.vault.newIdentity).not.toBe(NewIdentityStage.Key)
  })
})

describe('finishing a join a device approved', () => {
  test('an approved join adds the identity and follows it like an invite join', async () => {
    const session = new JoinSession('current-key').unlocked()
    session.completes('approved')
    const reload = vi
      .spyOn(IdentityDirectoryLoader.prototype, 'reload')
      .mockResolvedValue()
    const follow = vi
      .spyOn(session.vault.identityControl, 'followInviteJoin')
      .mockResolvedValue(ok(IdentityActionOutcome.Completed))

    const ran = await new IdentityPlanActions(session.scope).run(
      plan('finishJoining'),
    )

    expect(ran._unsafeUnwrap().kind).toBe(IdentityPlanOutcomeKind.Applied)
    expect(session.manager.complete_identity_join).toHaveBeenCalledWith(
      SOURCE,
      IDENTITY,
    )
    expect(reload).toHaveBeenCalledOnce()
    expect(follow).toHaveBeenCalledWith(LABEL)
  })

  test('a pending or denied join fails closed with its reason', async () => {
    const pending = new JoinSession('current-key').unlocked()
    pending.completes('pending')
    const waiting = await new IdentityPlanActions(pending.scope).run(
      plan('finishJoining'),
    )
    expect(waiting._unsafeUnwrapErr().translationKey).toBe(
      I18N_KEYS.ProviderIdentitiesJoinPending,
    )

    const denied = new JoinSession('current-key').unlocked()
    denied.completes('denied')
    const refused = await new IdentityPlanActions(denied.scope).run(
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
    vi.spyOn(session.manager, 'complete_identity_join').mockRejectedValue(
      new NookFailureFixture(refusal),
    )

    const ran = await new IdentityPlanActions(session.scope).run(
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
