import { afterEach, beforeAll, expect, test, vi } from 'vitest'
import { err, ok } from 'neverthrow'
import initNookWasm, {
  DeviceProtectionStatus,
  NookVaultManager,
  s3_provider_draft,
  type NookKeyringJoinRequested,
} from '$app-wasm'
import { KeyringDirectoryLoader } from '$lib/components/keyrings/keyring-directory-loader.svelte'
import { NativeVaultStorageFailure } from '$lib/runtime/storage-failure'
import { FirstRunRecovery } from '$lib/vault/first-run-recovery'
import { GuidedKeyringJoinActions } from '$lib/vault/guided-keyring-join'
import {
  KeyringJoinPurpose,
  KeyringJoinWaitKind,
  type WaitingKeyringJoin,
} from '$lib/vault/keyring-join-wait'
import {
  ProviderSaveOutcome,
  ProviderPersistenceActions,
} from '$lib/vault/provider-persistence.svelte'
import { WorkspaceSection } from '$lib/vault/state/ui.svelte'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import { S3ConnectionFixture } from '../s3-connection-fixture'

beforeAll(async () => {
  await initNookWasm()
})
afterEach(() => vi.restoreAllMocks())

function requester(purpose: KeyringJoinPurpose = KeyringJoinPurpose.Ask) {
  const vault = VaultStateTestFixture.create()
  const manager = new NookVaultManager()
  vault.openManager(manager)
  VaultStateTestFixture.runStorageImmediately(vault)
  vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
  vault.deviceId = 'app_fresh'
  const configuration = S3ConnectionFixture.configuration()
  const wait: WaitingKeyringJoin = {
    kind: KeyringJoinWaitKind.NewKey,
    purpose,
    join: {
      keyringId: 'idn_travel',
      label: 'Travel',
      source: { kind: 'remote', source: { kind: 's3', configuration } },
      guidedDraft: s3_provider_draft(configuration),
    },
  }
  const requested: NookKeyringJoinRequested = {
    keyringId: wait.join.keyringId,
    appId: vault.deviceId,
    requestedAt: '2026-11-30T12:00:00Z',
  }
  vi.spyOn(manager, 'begin_keyring_join').mockResolvedValue('current-key')
  const request = vi
    .spyOn(manager, 'request_keyring_join')
    .mockResolvedValue(requested)
  const admission = vi.spyOn(manager, 'complete_keyring_join')
  const save = vi
    .spyOn(ProviderPersistenceActions.prototype, 'saveProviderForAddedKeyring')
    .mockResolvedValue(ok(ProviderSaveOutcome.Saved))
  const open = vi.spyOn(vault.keyringControl, 'openVault')
  vi.spyOn(vault, 'loadProviders').mockResolvedValue(
    ok({ providers: [], activeVaultStoreId: { state: 'unselected' } }),
  )
  vi.spyOn(KeyringDirectoryLoader.prototype, 'reload').mockResolvedValue()
  const step = () => {
    if (!vault.guidedKeyringJoin)
      throw new Error('Expected an active guided keyring join')
    return vault.guidedKeyringJoin
  }
  return {
    vault,
    manager,
    wait,
    requested,
    request,
    admission,
    open,
    save,
    step,
    actions: new GuidedKeyringJoinActions(vault),
  }
}

test('only an approved signed answer connects the selected cloud, and retry only seals that keyring', async () => {
  const { vault, wait, request, admission, save, open, actions, step } =
    requester()
  admission
    .mockResolvedValueOnce({ state: 'pending' })
    .mockResolvedValueOnce({ state: 'approved' })
  save.mockResolvedValueOnce(
    err(new NativeVaultStorageFailure(new Error('provider unavailable'))),
  )
  await actions.begin(wait)
  expect(request).toHaveBeenCalledWith(wait.join.source, wait.join.keyringId)
  expect(step().phase).toBe('waiting')
  await actions.check(step())
  expect(step().phase).toBe('waiting')
  expect(save).not.toHaveBeenCalled()
  await actions.check(step())
  expect(step().phase).toBe('admitted')
  await actions.save(step())
  expect(save).toHaveBeenCalledTimes(2)
  for (const [request] of save.mock.calls) {
    expect(request).toMatchObject({
      keyringId: wait.join.keyringId,
      selection: { draft: wait.join.guidedDraft, existing: false },
    })
  }
  expect(admission).toHaveBeenCalledTimes(2)
  expect(request).toHaveBeenCalledOnce()
  expect(vault.guidedKeyringJoin).toBe(false)
  expect(vault.workspaceSection).toBe(WorkspaceSection.Keyrings)
  expect(vault.isAuthenticated).toBe(false)
  expect(open).not.toHaveBeenCalled()
})

test('a denied request can be left without sealing or opening a vault', async () => {
  const { vault, wait, admission, actions, save, open, step } = requester()
  admission.mockResolvedValue({ state: 'denied' })
  await actions.begin(wait)
  await actions.check(step())
  expect(step().phase).toBe('denied')
  await actions.check(step())
  expect(admission).toHaveBeenCalledOnce()
  actions.leave()
  expect(save).not.toHaveBeenCalled()
  expect(open).not.toHaveBeenCalled()
  expect(vault.guidedKeyringJoin).toBe(false)
})

test('submitting a guided request twice cannot sign twice and leaving drops a late answer', async () => {
  const { vault, wait, requested, request, admission, actions, save, step } =
    requester()
  let finish: (requested: NookKeyringJoinRequested) => void = () => {}
  request.mockReturnValue(
    new Promise((resolve) => {
      finish = resolve
    }),
  )
  const sending = actions.begin(wait)
  expect(step().phase).toBe('sending')
  await actions.request(step())
  await vi.waitFor(() => expect(request).toHaveBeenCalledOnce())
  actions.leave()
  finish(requested)
  await sending
  expect(vault.guidedKeyringJoin).toBe(false)
  expect(admission).not.toHaveBeenCalled()
  expect(save).not.toHaveBeenCalled()
})

test('refused words stay on the same keyring and accepted words save the chosen cloud without requesting or opening', async () => {
  const {
    vault,
    manager,
    actions,
    wait,
    request,
    admission,
    step,
    save,
    open,
  } = requester(KeyringJoinPurpose.Recover)
  const words = vi
    .spyOn(manager, 'recover_keyring_with_passphrase')
    .mockResolvedValueOnce({ state: 'wrongWords' })
    .mockResolvedValueOnce({ state: 'accepted' })
  await actions.begin(wait)
  const scope = step()
  expect(scope.phase).toBe('words')
  const recovery = new FirstRunRecovery({
    vault,
    current: () => actions.current(scope),
  })
  const attempt: Parameters<typeof recovery.recover>[0] = {
    join: wait.join,
    recoveryId: 'recovery-fixture',
    words: 'test-only words',
    connect: () => actions.admitted(scope),
  }
  expect((await recovery.recover(attempt)).isOk()).toBe(true)
  expect(step().phase).toBe('words')
  expect(save).not.toHaveBeenCalled()
  await recovery.recover(attempt)
  expect(words).toHaveBeenCalledTimes(2)
  expect(save).toHaveBeenCalledOnce()
  expect(vault.guidedKeyringJoin).toBe(false)
  expect(request).not.toHaveBeenCalled()
  expect(admission).not.toHaveBeenCalled()
  expect(open).not.toHaveBeenCalled()
})
