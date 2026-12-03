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

const decrypt = vi.hoisted(() => vi.fn())
vi.mock('$app-wasm', async (load) => ({
  ...(await load<typeof import('$app-wasm')>()),
  decrypt_enrollment_payload: decrypt,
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
