import { afterEach, expect, test, vi } from 'vitest'
import { ok } from 'neverthrow'
import { Deferred, Effect } from 'effect'
import {
  DeviceProtectionStatus,
  NookVaultManager,
  enrollment_shared_provider_for_architecture,
  enrollment_provider_for_architecture,
  default_vault_architecture,
  type GoogleDriveAccess,
} from '$app-wasm'
import {
  EnrollmentPresentation,
  EnrollmentCloudAccess,
} from '$lib/components/join/enrollment-presentation'
import { EnrollmentGrantAccounts } from '$lib/vault/enrollment-grant-access'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import { ProviderRowFixture } from '../provider-fixtures'

import {
  ProviderPersistenceActions,
  ProviderSaveOutcome,
} from '$lib/vault/provider-persistence.svelte'
import { KeyringActionOutcome } from '$lib/vault/keyring-control.svelte'
import { I18N_KEYS } from '../../../../nook-web-shared/src/generated/i18n-keys'

const remove = vi.hoisted(() =>
  vi.fn<typeof import('$app-wasm').remove_drive_invite>(),
)
const decrypt = vi.hoisted(() => vi.fn())
vi.mock('$app-wasm', async (load) => ({
  ...(await load<typeof import('$app-wasm')>()),
  decrypt_enrollment_payload: decrypt,
  remove_drive_invite: remove,
}))

const account = 'member@example.com'
const drive: GoogleDriveAccess = {
  authorization: {
    accessToken: 'test-token',
    expiresAt: '2099-01-01T00:00:00Z',
  },
  account: { state: 'email', email: account },
}
const driveRow = () =>
  ProviderRowFixture.googleDrive(ProviderRowFixture.unscoped('drive'))
const grant = () =>
  enrollment_shared_provider_for_architecture(
    driveRow(),
    default_vault_architecture(),
    account,
  )

afterEach(() => {
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
  decrypt.mockReset()
  remove.mockReset()
})

test.each([
  [{ emailAddress: 'different@example.com' }, false],
  [{ displayName: account }, false],
  [{ emailAddress: 'Member@Example.com' }, true],
])(
  'verifies the actual Drive account without trusting a display name',
  async (user, accepted) => {
    const fetch = vi
      .fn()
      .mockResolvedValue(new Response(JSON.stringify({ user })))
    vi.stubGlobal('fetch', fetch)
    const result = await EnrollmentGrantAccounts.drive({
      invited: account,
      authorization: drive.authorization,
    })
    expect(result.isOk()).toBe(accepted)
    expect(fetch).toHaveBeenCalledWith(expect.any(String), {
      headers: { Authorization: 'Bearer test-token' },
    })
  },
)

test('only projects public cloud and account instructions, in invitation order', () => {
  const github = ProviderRowFixture.github(
    ProviderRowFixture.unscoped('github'),
  )
  decrypt.mockReturnValue({
    providers: [
      grant(),
      enrollment_provider_for_architecture(
        github,
        default_vault_architecture(),
        { kind: 'inviter' },
      ),
      enrollment_provider_for_architecture(
        github,
        default_vault_architecture(),
        { kind: 'joinerProvides' },
      ),
    ],
    free: vi.fn(),
  })
  const clouds = EnrollmentPresentation.open({
    code: 'code',
    password: 'pw',
    providers: [driveRow()],
  })._unsafeUnwrap()
  expect(clouds).toEqual([
    {
      kind: { type: 'oauth-file', preset: 'google-drive' },
      access: EnrollmentCloudAccess.Shared,
      account,
      saved: true,
    },
    { kind: { type: 'github' }, access: EnrollmentCloudAccess.Included },
    { kind: { type: 'github' }, access: EnrollmentCloudAccess.Key },
  ])
})

test.each(['session', 'interaction'])(
  'a delayed account lookup cannot stage credentials or enroll after the %s changes',
  async (change) => {
    const state = VaultStateTestFixture.create()
    const manager = new NookVaultManager()
    state.openManager(manager)
    state.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
    const snapshot = {
      providers: [],
      activeVaultStoreId: { state: 'unselected' as const },
    }
    vi.spyOn(state, 'loadProviders').mockResolvedValue(ok(snapshot))
    const init = vi.spyOn(state, 'initDeviceIdentity')
    const persisted = vi.spyOn(state, 'persistProviders')
    const stage = vi.spyOn(state, 'stageProviderDraft')
    const reply = Effect.runSync(Deferred.make<Response>())
    const fetch = vi.fn(() => Effect.runPromise(Deferred.await(reply)))
    vi.stubGlobal('fetch', fetch)
    decrypt.mockReturnValue({
      providers: [grant()],
      entryId: 'entry',
      free: vi.fn(),
    })
    try {
      const pending = state.connectWithEnrollmentCode({
        code: 'code',
        password: 'pw',
        keys: [],
        drive,
      })
      await vi.waitFor(() => expect(fetch).toHaveBeenCalledOnce())
      if (change === 'session') {
        state.sessionEpoch += 1
        state.deviceProtectionStatus = DeviceProtectionStatus.Passkey
      } else state.enrollmentJoinRevision += 1
      Effect.runSync(
        Deferred.succeed(
          reply,
          new Response(JSON.stringify({ user: { emailAddress: account } })),
        ),
      )
      await pending
      expect(stage).not.toHaveBeenCalled()
      expect(init).not.toHaveBeenCalled()
      expect(persisted).not.toHaveBeenCalled()
      expect(state.receivedVaultAccess).toBe(false)
    } finally {
      state.clearManager()
      manager.free()
    }
  },
)

test('a discovered invitation verifies the grant and joins once even when Drive cleanup fails', async () => {
  const state = VaultStateTestFixture.create()
  const manager = new NookVaultManager()
  state.openManager(manager)
  VaultStateTestFixture.runStorageImmediately(state)
  state.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
  state.prefillEnrollmentCode = 'code'
  state.enrollmentFromUrlPending = true
  state.pendingDriveInvite = { code: 'code', drive }
  const validate = vi.fn()
  decrypt.mockImplementation(() => ({
    validate_drive_invite: validate,
    providers: [grant()],
    entryId: 'entry',
    keyringId: 'keyring',
    keyringLabel: 'label',
    free: vi.fn(),
  }))
  const snapshot = {
    providers: [],
    activeVaultStoreId: { state: 'unselected' as const },
  }
  vi.spyOn(state, 'loadProviders').mockResolvedValue(ok(snapshot))
  vi.spyOn(state, 'initDeviceIdentity').mockResolvedValue(
    ok({ deviceId: 'device', devicePublicKey: 'fixture' }),
  )
  const verify = vi
    .spyOn(EnrollmentGrantAccounts, 'drive')
    .mockResolvedValue(ok(drive))
  const bind = vi
    .spyOn(manager, 'bind_local_keyring_to_drive_invitation')
    .mockResolvedValue()
  const join = vi
    .spyOn(manager, 'join_keyring_with_drive_invite')
    .mockResolvedValue()
  vi.spyOn(
    ProviderPersistenceActions.prototype,
    'ensureProviderSaved',
  ).mockResolvedValue(ok(ProviderSaveOutcome.Saved))
  vi.spyOn(state.keyringControl, 'followInviteJoin').mockResolvedValue(
    ok(KeyringActionOutcome.Completed),
  )
  remove.mockRejectedValue(new Error('fixture failure'))
  try {
    const request = { code: 'code', password: 'fixture', keys: [] }
    await state.connectWithEnrollmentCode(request)
    expect(validate).toHaveBeenCalledOnce()
    expect(verify).toHaveBeenCalledWith({
      invited: account,
      authorization: drive.authorization,
    })
    expect(bind).toHaveBeenCalledOnce()
    expect(join).toHaveBeenCalledOnce()
    expect(remove).toHaveBeenCalledWith(drive.authorization.accessToken, 'code')
    expect(state.pendingDriveInvite).toBe(false)
    expect(state.receivedVaultAccess).toBeTruthy()
    expect(state.errorMsg).toBe(
      state.t(I18N_KEYS.LoginEmailInviteCleanupFailed),
    )
  } finally {
    state.clearManager()
    manager.free()
  }
})

test('a discovered envelope rejected by Rust cannot select a provider or consume the invitation', async () => {
  const state = VaultStateTestFixture.create()
  const manager = new NookVaultManager()
  state.openManager(manager)
  state.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
  state.prefillEnrollmentCode = 'code'
  state.pendingDriveInvite = { code: 'code', drive }
  const free = vi.fn()
  decrypt.mockReturnValue({
    validate_drive_invite: () => {
      throw new Error('unexpected grant')
    },
    free,
  })
  const load = vi.spyOn(state, 'loadProviders')
  const bind = vi.spyOn(manager, 'bind_local_keyring_to_drive_invitation')
  try {
    const request = { code: 'code', password: 'fixture', keys: [] }
    await state.connectWithEnrollmentCode(request)
    expect(state.errorMsg).toBe(state.t(I18N_KEYS.LoginEmailInviteFailed))
    expect(load).not.toHaveBeenCalled()
    expect(bind).not.toHaveBeenCalled()
    expect(remove).not.toHaveBeenCalled()
    expect(free).toHaveBeenCalledOnce()
    expect(state.pendingDriveInvite).toBe(false)
  } finally {
    state.clearManager()
    manager.free()
  }
})

test('a private Drive invitation cannot use a PIN-unlocked device key', async () => {
  const state = VaultStateTestFixture.create()
  const manager = new NookVaultManager()
  state.openManager(manager)
  state.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
  state.deviceProtectionLockedStatus = DeviceProtectionStatus.WordPin
  state.prefillEnrollmentCode = 'code'
  state.pendingDriveInvite = { code: 'code', drive }
  try {
    const request = { code: 'code', password: 'fixture', keys: [] }
    await state.connectWithEnrollmentCode(request)
    expect(state.errorMsg).toBe(
      state.t(I18N_KEYS.LoginEmailInvitePasskeyRequired),
    )
    expect(decrypt).not.toHaveBeenCalled()
    expect(remove).not.toHaveBeenCalled()
  } finally {
    state.clearManager()
    manager.free()
  }
})
