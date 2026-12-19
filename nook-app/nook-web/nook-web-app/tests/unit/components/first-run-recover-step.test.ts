import { KeyringDetailsFixture } from '../keyring-details-fixture'
import { fireEvent, render, screen } from '@testing-library/svelte'
import { tick, type ComponentProps } from 'svelte'
import { afterEach, beforeAll, describe, expect, test, vi } from 'vitest'
import { err, ok } from 'neverthrow'
import { Deferred, Effect } from 'effect'
import KeyringRecoveryWords from '$lib/components/provider-vaults/KeyringRecoveryWords.svelte'
import { FirstRunRecovery } from '$lib/vault/first-run-recovery'
import { RecoveryWordsOutcomeKind } from '$lib/vault/recovery-words'
import * as plan from '$lib/components/provider-vaults/keyring-plan.svelte'
import initNookWasm, {
  DeviceProtectionStatus,
  NookVaultManager,
  type KeyringRecoveryPassphraseView,
  type NookProviderSource,
  type NookRecoveryWordsCheck,
  type ProviderKeyringChoice,
  type ProviderVaultSummary,
} from '$app-wasm'
import { I18N_KEYS } from '../../../../nook-web-shared/src/generated/i18n-keys'
import { KeyringDirectoryLoader } from '$lib/components/keyrings/keyring-directory-loader.svelte'
import {
  FirstRunActions,
  FirstRunInventoryKind,
  type FirstRunVaultRead,
} from '$lib/vault/first-run'
import { KeyringActionOutcome } from '$lib/vault/keyring-control.svelte'
import { NativeVaultStorageFailure } from '$lib/runtime/storage-failure'
import {
  FirstRunJoinKind,
  type KeyringJoinIntent,
} from '$lib/vault/keyring-join-wait'
import { FirstRunStage } from '$lib/vault/state/ui.svelte'
import type { VaultState } from '$lib/vault.svelte'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import { en } from '../../fixtures/locales'
import FirstRunRecoverStep from '../../../../nook-web-shared/src/vault-app/lib/components/login/FirstRunRecoverStep.svelte'
import FirstRunSyncStep from '../../../../nook-web-shared/src/vault-app/lib/components/login/FirstRunSyncStep.svelte'
import { VaultOAuthActions } from '$lib/vault/oauth'
import {
  ProviderDraftFixture,
  ProviderFixtureCredentials,
} from '../provider-fixtures'

beforeAll(async () => {
  await initNookWasm()
})

afterEach(() => vi.restoreAllMocks())

const KEYRING = 'idn_familyident'
const SOURCE: NookProviderSource = {
  kind: 'remote',
  source: { kind: 'googleDrive', accessToken: 'drive-token' },
}
const JOIN: KeyringJoinIntent = {
  source: SOURCE,
  keyringId: KEYRING,
  label: 'ripple-canvas-orbit',
}
const PASSPHRASES: KeyringRecoveryPassphraseView[] = [
  { id: 'app_recoverysafe', label: 'Safe', strength: 'standard' },
  { id: 'app_recoverydesk', label: 'Desk drawer', strength: 'high' },
]

/** The words typed for one recovery passphrase, as Rust received them. */
type Recovery = {
  readonly keyringId: string
  readonly recoveryId: string
  readonly words: string
}

/** A first-run browser whose passkey made its key, recovering a keyring
 * found on its Drive. Rust answers each attempt with the next check. */
class RecoverFixture {
  readonly vault: VaultState = VaultStateTestFixture.create()
  readonly manager = new NookVaultManager()
  readonly attempts: Recovery[] = []
  readonly checks: NookRecoveryWordsCheck[] = []
  readonly connected = vi.fn(() => Promise.resolve(true))

  constructor() {
    vi.spyOn(this.vault, 'admitManager').mockReturnValue(ok(this.manager))
    VaultStateTestFixture.runStorageImmediately(this.vault)
    this.vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
    this.vault.firstRun = FirstRunStage.Joining
    this.vault.firstRunJoin = { kind: FirstRunJoinKind.Recovering, join: JOIN }
    vi.spyOn(this.manager, 'recovery_passphrases_at_source').mockResolvedValue({
      passphrases: PASSPHRASES,
    })
    vi.spyOn(this.manager, 'begin_keyring_join').mockResolvedValue(
      'current-key',
    )
    vi.spyOn(
      this.manager,
      'recover_keyring_with_passphrase',
    ).mockImplementation((_source, keyringId, recoveryId, words) => {
      this.attempts.push({ keyringId, recoveryId, words })
      const [next] = this.checks.splice(0, 1)
      const check: NookRecoveryWordsCheck = next ? next : { state: 'accepted' }
      return Promise.resolve(check)
    })
    vi.spyOn(KeyringDirectoryLoader.prototype, 'reload').mockResolvedValue()
    vi.spyOn(this.vault.keyringControl, 'followInviteJoin').mockResolvedValue(
      ok(KeyringActionOutcome.Completed),
    )
    vi.spyOn(FirstRunActions.prototype, 'connectProvider').mockImplementation(
      this.connected,
    )
  }

  async render(): Promise<void> {
    const props: ComponentProps<typeof FirstRunRecoverStep> = {
      vault: this.vault,
      join: JOIN,
    }
    render(FirstRunRecoverStep, props)
    await vi.waitFor(() => screen.getByTestId('first-run-recover-words'))
  }

  async recover(words: string): Promise<void> {
    await fireEvent.input(screen.getByTestId('first-run-recover-words'), {
      target: { value: words },
    })
    await fireEvent.click(screen.getByTestId('first-run-recover-submit'))
  }
}

function message(): HTMLElement {
  return screen.getByTestId('first-run-recover-words-message')
}

describe('first-run recovery with a passphrase', () => {
  test.each(['same', 'replaced'])(
    'guided recovery releases only its own %s decision after its form unmounts',
    async (owner) => {
      const fixture = new RecoverFixture()
      const hold = Effect.runSync(Deferred.make<void>())
      const native = vi
        .spyOn(FirstRunRecovery.prototype, 'recover')
        .mockImplementation(async () => {
          await Effect.runPromise(Deferred.await(hold))
          return ok({ kind: RecoveryWordsOutcomeKind.Accepted })
        })
      const view = render(KeyringRecoveryWords, {
        vault: fixture.vault,
        join: JOIN,
        guided: true,
        connect: fixture.connected,
      })
      await view.findByTestId('first-run-recover-words')
      await fixture.recover('fixture recovery words')
      await vi.waitFor(() => expect(native).toHaveBeenCalledOnce())
      expect(fixture.vault.keyringControl.busy).toBe(true)
      view.unmount()
      if (owner === 'replaced') {
        // Even a later attempt for the same keyring has its own busy lifetime.
        fixture.vault.keyringControl.recoveryDecision = {
          kind: plan.KeyringRunKind.Running,
          pick: {
            keyringId: JOIN.keyringId,
            decision: 'recoverWithPassphrase',
          },
        }
      }
      const running = fixture.vault.keyringControl.recoveryDecision
      expect(fixture.vault.keyringControl.busy).toBe(true)
      Effect.runSync(Deferred.succeed(hold, void 0))
      await native.mock.results[0]?.value
      await vi.waitFor(() =>
        expect(fixture.vault.keyringControl.busy).toBe(owner === 'replaced'),
      )
      if (owner === 'replaced')
        expect(fixture.vault.keyringControl.recoveryDecision).toBe(running)
    },
  )

  test('Recover with passphrase on a listed keyring opens its recover step', () => {
    const vault = VaultStateTestFixture.create()
    vault.firstRun = FirstRunStage.Sync
    const choice: ProviderKeyringChoice = {
      keyring: {
        keyringId: KEYRING,
        shortId: 'familyid',
        name: { state: 'unknown' },
        words: ['ripple', 'canvas', 'orbit'],
        log: { state: 'absent' },
      },
      standing: { kind: 'unchecked' },
      decisions: [],
      setup: { kind: 'requestToJoin' },
      recovery: 'offered',
      details: KeyringDetailsFixture.unavailable(),
      passkey_check: 'Available',
      vaults: [],
    }

    new FirstRunActions(vault).recover({ choice, source: SOURCE })

    expect(vault.firstRun).toBe(FirstRunStage.Joining)
    expect(vault.firstRunJoin).toEqual({
      kind: FirstRunJoinKind.Recovering,
      join: JOIN,
    })
  })

  test('offers Back before the selected keyring and recovery words before submission', async () => {
    const fixture = new RecoverFixture()
    await fixture.render()
    const back = screen.getByTestId('first-run-recover-back')
    const keyring = screen.getByTestId('first-run-recover-keyring')
    const words = screen.getByTestId('first-run-recover-words')
    const submit = screen.getByTestId('first-run-recover-submit')
    expect(
      back.compareDocumentPosition(keyring) & Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy()
    expect(
      keyring.compareDocumentPosition(words) & Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy()
    expect(
      words.compareDocumentPosition(submit) & Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy()
    expect(submit.getAttribute('type')).toBe('submit')
  })

  test.each([
    'amber canyon harbor meadow valley',
    'amber-canyon-harbor-meadow-valley',
  ])(
    'the selected recovery phrase receives the original separators, case %#',
    async (words) => {
      const fixture = new RecoverFixture()
      await fixture.render()

      await fireEvent.click(
        screen.getByTestId('first-run-recover-passphrase-app_recoverydesk'),
      )
      await fixture.recover(words)

      await vi.waitFor(() => expect(fixture.attempts).toHaveLength(1))
      expect(fixture.attempts).toEqual([
        {
          keyringId: KEYRING,
          recoveryId: 'app_recoverydesk',
          words,
        },
      ])
    },
  )

  test('refused words say which, and nothing joins until Rust accepts them', async () => {
    const fixture = new RecoverFixture()
    fixture.checks.push(
      { state: 'unknownWords', positions: [2] },
      { state: 'wrongWords' },
    )
    await fixture.render()

    await fixture.recover('amber canyon harbr meadow')
    const unknown: Parameters<typeof fixture.vault.t>[0] = {
      key: I18N_KEYS.RecoveryPassphraseCheckUnknown,
      replacements: { positions: '3' },
    }
    await vi.waitFor(() =>
      expect(message().textContent).toBe(fixture.vault.t(unknown)),
    )

    await fixture.recover('amber canyon harbor meadow')
    await vi.waitFor(() =>
      expect(message().textContent).toBe(
        fixture.vault.t(I18N_KEYS.RecoveryPassphraseCheckWrong),
      ),
    )
    expect(fixture.connected).not.toHaveBeenCalled()
    expect(fixture.vault.firstRunJoin.kind).toBe(FirstRunJoinKind.Recovering)

    await fixture.recover('amber canyon harbor medal')
    await vi.waitFor(() => expect(fixture.connected).toHaveBeenCalledOnce())
    expect(fixture.vault.firstRunJoin).toEqual({ kind: FirstRunJoinKind.None })
    const recovered: Parameters<typeof fixture.vault.t>[0] = {
      key: I18N_KEYS.RecoveryPassphraseRecovered,
      replacements: { identity: JOIN.label },
    }
    expect(fixture.vault.successMsg).toBe(fixture.vault.t(recovered))
  })

  test('a key already in a keyring does not recover, and its staged key is dropped', async () => {
    const fixture = new RecoverFixture()
    vi.spyOn(fixture.manager, 'begin_keyring_join').mockResolvedValue(
      'new-key-staged',
    )
    const dropped = vi
      .spyOn(fixture.manager, 'cancel_local_keyring_creation')
      .mockImplementation(() => {})
    await fixture.render()

    await fixture.recover('amber canyon harbor meadow')

    await vi.waitFor(() => expect(dropped).toHaveBeenCalledOnce())
    expect(fixture.attempts).toEqual([])
    expect(fixture.vault.errorMsg).toContain(
      fixture.vault.t(I18N_KEYS.RecoveryPassphraseRecoverFailed),
    )
  })
})

/** A keyring in the signed-in Google Drive's Nook folder that this
 * browser's fresh key is not in, with one recovery passphrase. */
function recoverableOnDrive(): ProviderVaultSummary {
  return {
    storeId: 'store_familyvault',
    shortId: 'familyab',
    name: { state: 'unknown' },
    keyring: {
      keyringId: KEYRING,
      shortId: 'familyid',
      name: { state: 'unknown' },
      words: ['ripple', 'canvas', 'orbit'],
      log: {
        state: 'read',
        devices: 1,
        newestDevice: { state: 'unreported' },
        vaults: 2,
        recoveryPassphrases: 1,
        thisBrowser: false,
        join: 'notAsked',
      },
    },
    created: { state: 'reported', at: Date.UTC(2026, 9, 1) },
    lastActivity: { state: 'reported', at: Date.UTC(2026, 9, 2) },
    eventCount: 2,
    access: { state: 'locked' },
  }
}

class SignedInDriveStep {
  readonly vault = VaultStateTestFixture.create()

  constructor() {
    this.vault.translations = JSON.stringify(en)
    this.vault.firstRun = FirstRunStage.Sync
    this.vault.stageProviderDraft(ProviderDraftFixture.googleDriveSignedIn())
  }

  render() {
    const props: ComponentProps<typeof FirstRunSyncStep> = { vault: this.vault }
    return render(FirstRunSyncStep, props)
  }
}

describe('first-run recovery from Google Drive', () => {
  test('a failed listing gives its reason without offering a new keyring', async () => {
    const failed: FirstRunVaultRead = {
      kind: FirstRunInventoryKind.Failed,
      failure: I18N_KEYS.ProviderSetupGoogleVaultsListFailed,
    }
    vi.spyOn(FirstRunActions.prototype, 'listVaults').mockResolvedValue(failed)
    const step = new SignedInDriveStep()
    const view = step.render()

    expect((await view.findByRole('alert')).textContent?.trim()).toBe(
      step.vault.t(failed.failure),
    )
    expect(view.queryAllByTestId('first-run-keyrings-empty')).toHaveLength(0)
    expect(view.queryAllByTestId('first-run-create-new-keyring')).toHaveLength(
      0,
    )
  })

  test('a failed keyring projection cannot authorize creation', async () => {
    const listed: FirstRunVaultRead = {
      kind: FirstRunInventoryKind.Loaded,
      listing: { vaults: [recoverableOnDrive()], keyrings: [] },
    }
    vi.spyOn(FirstRunActions.prototype, 'listVaults').mockResolvedValue(listed)
    const failure = new plan.KeyringChoicesFailure()
    vi.spyOn(plan, 'keyringChoices').mockReturnValue(err(failure))
    const step = new SignedInDriveStep()
    const view = step.render()

    expect((await view.findByRole('alert')).textContent?.trim()).toBe(
      step.vault.t(failure.translationKey),
    )
    expect(view.queryAllByTestId('first-run-keyrings-empty')).toHaveLength(0)
    expect(view.queryAllByTestId('first-run-create-new-keyring')).toHaveLength(
      0,
    )
  })

  test('a late Drive error cannot replace a newer verified empty listing', async () => {
    const hold = Effect.runSync(Deferred.make<FirstRunVaultRead>())
    const pending = Effect.runPromise(Deferred.await(hold))
    const empty: FirstRunVaultRead = {
      kind: FirstRunInventoryKind.Loaded,
      listing: { vaults: [], keyrings: [] },
    }
    const list = vi
      .spyOn(FirstRunActions.prototype, 'listVaults')
      .mockReturnValueOnce(pending)
      .mockResolvedValueOnce(empty)
    const step = new SignedInDriveStep()
    const view = step.render()
    await view.findByTestId('first-run-keyrings-loading')
    expect(list).toHaveBeenCalledOnce()
    step.vault.stageProviderDraft(ProviderDraftFixture.googleDriveSignedIn())
    await view.findByTestId('first-run-keyrings-empty')
    const failed: FirstRunVaultRead = {
      kind: FirstRunInventoryKind.Failed,
      failure: I18N_KEYS.ProviderSetupGoogleVaultsListFailed,
    }
    await Effect.runPromise(Deferred.succeed(hold, failed))
    await pending
    await tick()

    expect(step.vault.errorMsg).toBe('')
    expect(view.queryAllByRole('alert')).toHaveLength(0)
    expect(view.getByTestId('first-run-keyrings-empty')).toBeTruthy()
    expect(view.getByTestId('first-run-create-new-keyring')).toBeTruthy()
    expect(list).toHaveBeenCalledTimes(2)
  })

  test('a Drive keyring with a recovery passphrase is recovered through Drive', async () => {
    vi.spyOn(
      VaultOAuthActions.prototype,
      'listGoogleDriveVaults',
    ).mockResolvedValue(
      ok({
        root: 'found',
        listing: {
          vaults: [recoverableOnDrive()],
          keyrings: [],
        },
      }),
    )
    const step = new SignedInDriveStep()
    const { vault } = step
    const view = step.render()

    const card = await vi.waitFor(() => view.getByTestId('setup-keyring'))
    expect(card.dataset.setup).toBe('requestToJoin')
    await fireEvent.click(view.getByTestId('setup-keyring-recover'))

    expect(vault.firstRun).toBe(FirstRunStage.Joining)
    const drive: NookProviderSource = {
      kind: 'remote',
      source: {
        kind: 'googleDrive',
        accessToken: ProviderFixtureCredentials.DRIVE_TOKEN,
      },
    }
    expect(vault.firstRunJoin).toEqual({
      kind: FirstRunJoinKind.Recovering,
      join: { source: drive, keyringId: KEYRING, label: JOIN.label },
    })
  })
})

describe('a recovery that joined but could not load the keyring', () => {
  test('keeps the load failure shown and announces no recovery', async () => {
    const fixture = new RecoverFixture()
    const failure = new NativeVaultStorageFailure('provider unreachable')
    vi.spyOn(
      fixture.vault.keyringControl,
      'followInviteJoin',
    ).mockResolvedValue(err(failure))
    fixture.connected.mockImplementation(() => {
      // Connecting clears the page's error before it runs.
      fixture.vault.errorMsg = ''
      return Promise.resolve(true)
    })
    await fixture.render()

    await fixture.recover('amber canyon harbor meadow')

    await vi.waitFor(() => expect(fixture.connected).toHaveBeenCalledOnce())
    expect(fixture.vault.errorMsg).toBe(fixture.vault.t(failure.translationKey))
    expect(fixture.vault.successMsg).toBe('')
  })
})
