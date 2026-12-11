import { iCloudOAuthSession } from '$lib/auth/icloud/oauth'
import { NookFailureFixture } from '../nook-failure-fixture'
import type {
  GoogleDriveAccess,
  InviteGrant,
  NookFailure,
  TokenSource,
} from '$app-wasm'
import { unselectedVaultScope } from '$lib/auth/providers'
import { afterEach, expect, test, vi } from 'vitest'
import { ok } from 'neverthrow'
import {
  DeviceProtectionStatus,
  NookVaultManager,
  default_vault_architecture,
  enrollment_provider_for_architecture,
  enrollment_shared_provider_for_architecture,
} from '$app-wasm'
import type { SerializedLogContext } from '$lib/runtime/log'
import { I18N_KEYS } from '../../../../nook-web-shared/src/generated/i18n-keys'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import {
  ProviderFixtureCredentials,
  ProviderRowFixture,
} from '../provider-fixtures'

const decrypt = vi.hoisted(() => vi.fn())
vi.mock('$app-wasm', async (load) => ({
  ...(await load<typeof import('$app-wasm')>()),
  decrypt_enrollment_payload: decrypt,
}))

const mockLogger = vi.hoisted(() => ({
  debug: vi.fn(),
  info: vi.fn(),
  warn: vi.fn(),
  warnWithContext: vi.fn<(context: SerializedLogContext) => void>(),
}))
vi.mock('$lib/runtime/log', () => ({
  browserLogRuntime: { createLogger: () => mockLogger },
}))

afterEach(() => {
  vi.restoreAllMocks()
  decrypt.mockReset()
  mockLogger.warnWithContext.mockClear()
})

test('an invite on a browser whose passkey holds another keyring says so, not that sync failed', async () => {
  const state = VaultStateTestFixture.create()
  const manager = new NookVaultManager()
  state.openManager(manager)
  VaultStateTestFixture.runStorageImmediately(state)
  state.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
  vi.spyOn(state, 'initDeviceIdentity').mockResolvedValue(
    ok({ deviceId: 'device', devicePublicKey: 'fixture' }),
  )
  const refusal: NookFailure = {
    kind: 'refusal',
    detail: { kind: 'invite', detail: 'keyInUse' },
  }
  const bind = vi
    .spyOn(manager, 'bind_local_identity_to_invitation')
    .mockRejectedValue(new NookFailureFixture(refusal))
  const join = vi.spyOn(manager, 'join_identity_with_invite')
  decrypt.mockReturnValue({
    providers: [
      enrollment_provider_for_architecture(
        ProviderRowFixture.github(ProviderRowFixture.unscoped('github')),
        default_vault_architecture(),
        { kind: 'inviter' },
      ),
    ],
    entryId: 'entry',
    identityId: 'invited-identity',
    identityLabel: 'Family',
    free: vi.fn(),
  })
  try {
    await state.connectWithEnrollmentCode({
      code: 'code',
      password: 'pw',
      keys: [],
    })

    expect(bind).toHaveBeenCalledWith('invited-identity', 'Family')
    expect(join).not.toHaveBeenCalled()
    expect(state.errorMsg).toBe(
      state.t(I18N_KEYS.ErrorsIdentityJoinPasskeyInUse),
    )
    expect(state.errorMsg).not.toBe(state.t(I18N_KEYS.AuthStorageSyncFailed))
    expect(mockLogger.warnWithContext).toHaveBeenCalledOnce()
    const [logged] = mockLogger.warnWithContext.mock.calls.flat()
    const expected: NookFailure = {
      kind: 'flow',
      detail: {
        kind: 'inviteJoin',
        detail: {
          step: { kind: 'invitationBinding' },
          grant: { kind: 'providerKey', detail: { provider: 'github' } },
          switchBack: { kind: 'notRequired' },
          source: refusal,
        },
      },
    }
    if (!logged) throw new Error('missing join warning')
    expect(JSON.parse(logged.serializedContext)).toEqual({
      operation: I18N_KEYS.ProviderIdentitiesJoinFailed,
      messageKey: I18N_KEYS.ErrorsIdentityJoinPasskeyInUse,
      failure: expected,
    })
    expect(logged?.serializedContext).not.toContain('unit-test-secret')
  } finally {
    state.clearManager()
    manager.free()
  }
})

test('a rejected saved Drive grant and a fresh retry each record only their own credential source', async () => {
  const state = VaultStateTestFixture.create()
  const manager = new NookVaultManager()
  state.openManager(manager)
  VaultStateTestFixture.runStorageImmediately(state)
  state.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
  const row = ProviderRowFixture.googleDrive(
    ProviderRowFixture.unscoped('saved-drive'),
  )
  vi.spyOn(manager, 'load_auth_providers_snapshot').mockResolvedValue({
    providers: [row],
    activeVaultStoreId: unselectedVaultScope(),
  })
  const bind = vi.spyOn(manager, 'bind_local_identity_to_invitation')
  const architecture = default_vault_architecture()
  const account = ProviderFixtureCredentials.ACCOUNT
  const fresh: GoogleDriveAccess = {
    authorization: {
      accessToken: 'private-fresh-access-token',
      expiresAt: ProviderFixtureCredentials.EXPIRES_AT,
    },
    account: { state: 'email', email: account },
  }
  decrypt.mockImplementation(() => ({
    providers: [
      enrollment_shared_provider_for_architecture(row, architecture, account),
    ],
    entryId: 'private-entry',
    identityId: 'private-identity',
    identityLabel: 'private-label',
    free: vi.fn(),
  }))
  const status: ResponseInit = { status: 401 }
  const lookup = vi
    .spyOn(globalThis, 'fetch')
    .mockResolvedValue(new Response('private-body', status))
  const request = {
    code: 'private-code',
    password: 'private-password',
    keys: [],
  }
  try {
    await state.connectWithEnrollmentCode(request)
    await state.connectWithEnrollmentCode({ ...request, drive: fresh })
    expect(lookup).toHaveBeenCalledTimes(2)
    expect(bind).not.toHaveBeenCalled()
    expect(state.errorMsg).toBe(
      state.t(I18N_KEYS.AuthStorageGoogleDriveSignInExpired),
    )
    expect(mockLogger.warnWithContext).toHaveBeenCalledTimes(2)
    const tokens: readonly TokenSource[] = ['savedProvider', 'freshSignIn']
    for (const [index, token] of tokens.entries()) {
      const warning = mockLogger.warnWithContext.mock.calls[index]
      if (!warning) throw new Error('missing attempt warning')
      const [entry] = warning
      const expected: NookFailure = {
        kind: 'flow',
        detail: {
          kind: 'inviteJoin',
          detail: {
            grant: {
              kind: 'sharedSignIn',
              detail: { provider: 'googleDrive', token },
            },
            step: { kind: 'providerGrant' },
            switchBack: { kind: 'notRequired' },
            source: {
              kind: 'provider',
              detail: {
                request: { kind: 'googleDrive', detail: 'about' },
                cause: {
                  kind: 'answered',
                  detail: { status: 401, meaning: 'unauthorized' },
                },
              },
            },
          },
        },
      }
      expect(JSON.parse(entry.serializedContext)).toEqual({
        operation: I18N_KEYS.ProviderIdentitiesJoinFailed,
        messageKey: I18N_KEYS.AuthStorageGoogleDriveSignInExpired,
        failure: expected,
      })
      expect(entry.serializedContext).not.toContain('private-')
      expect(entry.serializedContext).not.toContain(account)
      expect(entry.serializedContext).not.toContain(
        ProviderFixtureCredentials.DRIVE_TOKEN,
      )
    }
  } finally {
    architecture.free()
    state.clearManager()
    manager.free()
  }
})

test.each(['trap', 'rejection'] as const)(
  'iCloud reads the browser session and a provider %s after binding records only known rollback facts',
  async (outcome) => {
    const state = VaultStateTestFixture.create()
    const manager = new NookVaultManager()
    const architecture = default_vault_architecture()
    state.openManager(manager)
    VaultStateTestFixture.runStorageImmediately(state)
    state.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
    const account = 'member@icloud.com'
    const row = ProviderRowFixture.icloud(ProviderRowFixture.unscoped('shared'))
    vi.spyOn(state, 'initDeviceIdentity').mockResolvedValue(
      ok({ deviceId: 'device', devicePublicKey: 'fixture' }),
    )
    vi.spyOn(manager, 'load_auth_providers_snapshot').mockResolvedValue({
      providers: [],
      activeVaultStoreId: unselectedVaultScope(),
    })
    vi.spyOn(iCloudOAuthSession, 'currentEnrollmentAccess').mockResolvedValue(
      ok({
        webAuthToken: ProviderFixtureCredentials.ICLOUD_TOKEN,
        account: { state: 'email', email: account },
      }),
    )
    vi.spyOn(iCloudOAuthSession, 'enrollmentTokenCurrent').mockReturnValue(true)
    vi.spyOn(iCloudOAuthSession, 'acceptICloudSharedVault').mockResolvedValue(
      ok({
        role: 'owner',
        zoneName: 'zone',
        ownerRecordName: 'owner',
        rootRecordName: 'root',
        shortGuid: 'guid',
        storageTargetId: ProviderFixtureCredentials.ICLOUD_SHARE,
      }),
    )
    decrypt.mockReturnValue({
      providers: [
        enrollment_shared_provider_for_architecture(row, architecture, account),
      ],
      entryId: 'entry',
      identityId: 'private-id',
      identityLabel: 'private-label',
      free: vi.fn(),
    })
    const grant: InviteGrant = {
      kind: 'sharedSignIn',
      detail: { provider: 'iCloud', token: 'browserSession' },
    }
    const trap: NookFailure = {
      kind: 'flow',
      detail: {
        kind: 'inviteJoin',
        detail: {
          grant,
          step: { kind: 'providerCall' },
          switchBack: { kind: 'unknown' },
          source: { kind: 'engine', detail: { kind: 'trapped' } },
        },
      },
    }
    const rejection: NookFailure = {
      kind: 'flow',
      detail: {
        kind: 'inviteJoin',
        detail: {
          grant,
          step: { kind: 'provider', detail: 'remoteKeyringFetch' },
          switchBack: {
            kind: 'failed',
            detail: { kind: 'browser', detail: 'lockFailed' },
          },
          source: { kind: 'browser', detail: 'timedOut' },
        },
      },
    }
    const bind = vi
      .spyOn(manager, 'bind_local_identity_to_invitation')
      .mockResolvedValue()
    const join = vi.spyOn(manager, 'join_identity_with_invite')
    const failures = {
      trap: {
        error: new WebAssembly.RuntimeError('private-trap'),
        expected: trap,
      },
      rejection: {
        error: new NookFailureFixture(rejection),
        expected: rejection,
      },
    }
    const failure = failures[outcome]
    join.mockRejectedValue(failure.error)
    try {
      await state.connectWithEnrollmentCode({
        code: 'private-code',
        password: 'private-password',
        keys: [],
      })
      expect(bind).toHaveBeenCalledOnce()
      expect(join).toHaveBeenCalledOnce()
      expect(join.mock.calls[0]?.[3]).toEqual(grant)
      expect(mockLogger.warnWithContext).toHaveBeenCalledOnce()
      const [warning] = mockLogger.warnWithContext.mock.calls.flat()
      if (!warning) throw new Error('missing provider warning')
      expect(JSON.parse(warning.serializedContext)).toMatchObject({
        failure: failure.expected,
      })
      expect(warning.serializedContext).not.toContain('private-')
      expect(warning.serializedContext).not.toContain(account)
      expect(warning.serializedContext).not.toContain(
        ProviderFixtureCredentials.ICLOUD_TOKEN,
      )
    } finally {
      architecture.free()
      state.clearManager()
      manager.free()
    }
  },
)
