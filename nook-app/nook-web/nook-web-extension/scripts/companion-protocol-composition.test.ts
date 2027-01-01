import 'fake-indexeddb/auto'
import { rejects, throws } from 'node:assert/strict'
import { afterAll, beforeAll, describe, expect, spyOn, test } from 'bun:test'
import { Effect } from 'effect'
import {
  IDBCursor,
  IDBCursorWithValue,
  IDBDatabase,
  IDBFactory,
  IDBIndex,
  IDBKeyRange,
  IDBObjectStore,
  IDBOpenDBRequest,
  IDBRequest,
  IDBTransaction,
  IDBVersionChangeEvent,
} from 'fake-indexeddb'
import { companionWasmReady } from '../../nook-web-shared/src/extension/companion-ready'
import * as nook_companion_wasm from '../../nook-web-shared/src/extension/nook-companion-wasm/nook_companion_wasm.js'
import * as nook_wasm from '../../nook-web-shared/src/vault-app/lib/nook-wasm/nook_wasm.js'
import {
  classify_extension_persistence_databases,
  classify_extension_persistence_stores,
  ExtensionPersistenceArea,
  ExtensionPersistenceDatabaseState,
  ExtensionPersistenceStoreState,
  type ExtensionPersistenceObservation,
  NookCompanionPairingWebsiteProtocol,
  type CompanionPairingWebsiteAuthorization,
} from '../../nook-web-shared/src/extension/nook-companion-wasm/nook_companion_wasm.js'
import {
  default_password_generation_options,
  generate_password,
  default as initNookWasm,
  companion_pairing_provider_manifest_digest,
  configure_vault_application,
  NookCompanionPairingCandidateFailure,
  type NookCompanionPairingCandidateOutcome,
  NookCompanionPairingCandidateOutcomeState,
  NookCompanionPairingExtensionEndpoint,
  NookExternalEventLogRecords,
  NookPreparedCompanionPairingActivation,
  NookStoredCompanionPairingActivationCandidate,
  NookVaultManager,
  NookSecretFormFields,
  SecretType,
  build_secret_yaml,
  NookPrevalidatedCompanionPairingApproval,
  seal_auth_providers_for_device_public_key,
  VaultApplication,
  type CompanionPairingRequest,
  type NookFailure,
  type NookStorageConnection,
} from '../../nook-web-shared/src/vault-app/lib/nook-wasm/nook_wasm.js'
import { WebsiteAuthenticatorBackupAttachMessageMode } from '../src/lib/enrollment-messages'
import {
  ProviderRowFixture,
  type VaultRowRequest,
} from './provider-row-fixture'

type GeneralLoginCompositionContext = {
  readonly self: GeneralLoginCompositionScenario
}

class GeneralLoginCompositionScenario {
  private readonly context: GeneralLoginCompositionContext = { self: this }

  constructor(private readonly manager: NookVaultManager) {}

  readonly verify = Effect.fn(this.context, function* () {
    const first = NookSecretFormFields.login(
      'https://accounts.arbitrary-widget.com/login',
      'synthetic-first',
      'synthetic-first-password',
      '',
    )
    const selected = NookSecretFormFields.login(
      'https://arbitrary-widget.com/login',
      'synthetic-selected',
      'synthetic-selected-password',
      '',
    )
    const tenant = NookSecretFormFields.login(
      'https://www.github.io/login',
      'synthetic-private-tenant',
      'synthetic-private-password',
      '',
    )
    try {
      yield* Effect.tryPromise(() =>
        this.manager.add_secret(
          'secret_General0001',
          SecretType.Login,
          build_secret_yaml(first),
        ),
      )
      yield* Effect.tryPromise(() =>
        this.manager.add_secret(
          'secret_General0002',
          SecretType.Login,
          build_secret_yaml(selected),
        ),
      )
      yield* Effect.tryPromise(() =>
        this.manager.add_secret(
          'secret_General0003',
          SecretType.Login,
          build_secret_yaml(tenant),
        ),
      )
    } finally {
      first.free()
      selected.free()
      tenant.free()
    }

    const reveal = spyOn(this.manager, 'reveal_website_login_for_fill')
    try {
      const accounts = yield* Effect.tryPromise(() =>
        this.manager.list_website_login_accounts(
          'https://checkout.arbitrary-widget.com',
        ),
      )
      try {
        const identities = accounts.map((account) => account.secretId).sort()
        const expected: string[] = ['secret_General0001', 'secret_General0002']
        expect(identities).toEqual(expected)
        expect(reveal).toHaveBeenCalledTimes(0)
        // An explicit picker choice carries only the selected opaque identity.
        const chosenIdentity = 'secret_General0002'
        const credential = yield* Effect.tryPromise(() =>
          this.manager.reveal_website_login_for_fill(
            chosenIdentity,
            'https://checkout.arbitrary-widget.com',
          ),
        )
        try {
          expect(credential.username).toBe('synthetic-selected')
          expect(credential.password).toBe('synthetic-selected-password')
          expect(reveal).toHaveBeenCalledTimes(1)
        } finally {
          credential.free()
        }
      } finally {
        for (const account of accounts) account.free()
      }

      const sameTenant = yield* Effect.tryPromise(() =>
        this.manager.list_website_login_accounts('https://www.github.io'),
      )
      try {
        expect(sameTenant).toHaveLength(1)
        expect(sameTenant[0]?.secretId).toBe('secret_General0003')
        expect(sameTenant[0]?.websiteHost).toBe('github.io')
        expect(sameTenant[0]?.websiteUrl).toBe('https://www.github.io/login')
      } finally {
        for (const account of sameTenant) account.free()
      }

      const unrelated = yield* Effect.tryPromise(() =>
        this.manager.list_website_login_accounts('https://other.github.io'),
      )
      try {
        expect(unrelated).toHaveLength(0)
      } finally {
        for (const account of unrelated) account.free()
      }
      yield* Effect.tryPromise(() =>
        rejects(
          this.manager.reveal_website_login_for_fill(
            'secret_General0003',
            'https://other.github.io',
          ),
          Error,
        ),
      )
    } finally {
      reveal.mockRestore()
    }
  })
}

let extension: NookVaultManager
let extensionOwned = false
let extensionAppId = ''
let extensionSigningPublicKey = ''
const previousIndexedDBRuntime = {
  IDBCursor: globalThis.IDBCursor,
  IDBCursorWithValue: globalThis.IDBCursorWithValue,
  IDBDatabase: globalThis.IDBDatabase,
  IDBFactory: globalThis.IDBFactory,
  IDBIndex: globalThis.IDBIndex,
  IDBKeyRange: globalThis.IDBKeyRange,
  IDBObjectStore: globalThis.IDBObjectStore,
  IDBOpenDBRequest: globalThis.IDBOpenDBRequest,
  IDBRequest: globalThis.IDBRequest,
  IDBTransaction: globalThis.IDBTransaction,
  IDBVersionChangeEvent: globalThis.IDBVersionChangeEvent,
  indexedDB: globalThis.indexedDB,
}

type CompanionPairingApprovalFixtureRequest = {
  readonly requestId: string
  readonly substituteProvider: boolean
}

class CompanionPairingApprovalFixture {
  static assertManifestPrevalidation(): void {
    for (const [requestId, substituteProvider] of [
      ['pairing-success', false],
      ['pairing-substitution', true],
    ] as const) {
      const request: CompanionPairingApprovalFixtureRequest = {
        requestId,
        substituteProvider,
      }
      if (substituteProvider) {
        const cause: NookFailure = {
          kind: 'vault',
          detail: {
            kind: 'companionPairing',
            detail: 'providerManifestMismatch',
          },
        }
        throws(() => this.attempt(request), { name: 'NookFailure', cause })
      } else {
        const admission = this.attempt(request)
        expect(admission).toBeInstanceOf(
          NookPrevalidatedCompanionPairingApproval,
        )
        admission.free()
      }
    }
  }

  static attempt(request: CompanionPairingApprovalFixtureRequest) {
    const { requestId, substituteProvider } = request
    const pairingRequest = {
      requestId,
      nonce: `nonce-${requestId}`,
      issuedAt: 100,
      expiresAt: Number.MAX_SAFE_INTEGER,
      vaultType: 'simple',
      installation: {
        extensionRuntimeId: 'composition-runtime',
        appId: extension.device_id,
        encryptionPublicKey: extension.device_public_key,
        signingPublicKey: extensionSigningPublicKey,
        installationLabel: 'Composition Extension',
      },
      scopes: ['vault-access', 'sync-provider-credentials'],
    } satisfies CompanionPairingRequest
    const extensionProtocol = new NookCompanionPairingExtensionEndpoint(
      pairingRequest,
    )
    const authority = extensionProtocol.take_authority()
    const websiteProtocol = new NookCompanionPairingWebsiteProtocol({
      request: structuredClone(pairingRequest),
      observedAt: 120,
    })
    const vaultRow: VaultRowRequest = {
      row: ProviderRowFixture.github(ProviderRowFixture.PLAINTEXT),
      storeId: extension.vaultStoreId,
    }
    const providers = seal_auth_providers_for_device_public_key(
      extension.device_public_key,
      {
        providers: [ProviderRowFixture.inVault(vaultRow)],
        activeVaultStoreId: {
          state: 'storeId',
          value: extension.vaultStoreId,
        },
      },
    )
    const authorization = {
      request: structuredClone(pairingRequest),
      observedAt: 130,
      vaultStoreId: extension.vaultStoreId,
      vaultName: extension.vaultName,
      approvedAt: 1_788_739_200_000,
    } satisfies CompanionPairingWebsiteAuthorization
    const approval = websiteProtocol.authorize(
      authorization,
      companion_pairing_provider_manifest_digest(providers),
    )
    if (approval.kind !== 'approved') {
      throw new Error('expected generated website pairing approval')
    }
    if (substituteProvider) {
      const provider = providers.providers[0]
      if (!provider) throw new Error('expected pairing provider')
      provider.label = 'Substituted Provider'
    }
    return authority.prevalidate(
      extension,
      { approval: approval.approval, observedAt: 150 },
      providers,
    )
  }
}

class PairingActivationScenario {
  private static storedCandidate(
    outcome: NookCompanionPairingCandidateOutcome,
  ): NookStoredCompanionPairingActivationCandidate {
    const state = outcome.state
    switch (state) {
      case NookCompanionPairingCandidateOutcomeState.Stored:
        return outcome.into_stored()
      case NookCompanionPairingCandidateOutcomeState.Rejected:
        throw new Error(`candidate storage rejected: ${outcome.into_failure()}`)
      default:
        throw new Error(
          `unreachable candidate outcome: ${state satisfies never}`,
        )
    }
  }

  private static candidateFailure(
    outcome: NookCompanionPairingCandidateOutcome,
  ): NookCompanionPairingCandidateFailure {
    const state = outcome.state
    switch (state) {
      case NookCompanionPairingCandidateOutcomeState.Stored:
        outcome.into_stored().free()
        throw new Error('candidate storage unexpectedly succeeded')
      case NookCompanionPairingCandidateOutcomeState.Rejected:
        return outcome.into_failure()
      default:
        throw new Error(
          `unreachable candidate outcome: ${state satisfies never}`,
        )
    }
  }

  static async run(): Promise<void> {
    const exported = await extension.export_event_log_records_js()
    const eventRecords = exported.to_array()
    exported.free()

    const approvalRequest: CompanionPairingApprovalFixtureRequest = {
      requestId: 'pairing-activation',
      substituteProvider: false,
    }
    const approval = CompanionPairingApprovalFixture.attempt(approvalRequest)
    const records = NookExternalEventLogRecords.from_array(eventRecords)
    const prepared = approval.with_event_log(records)
    expect(prepared).toBeInstanceOf(NookPreparedCompanionPairingActivation)
    const stored = this.storedCandidate(await prepared.commit(extension))
    expect(stored).toBeInstanceOf(NookStoredCompanionPairingActivationCandidate)
    stored.free()
    const replayApprovalRequest: CompanionPairingApprovalFixtureRequest = {
      requestId: 'pairing-activation-replay',
      substituteProvider: false,
    }
    const replayApproval = CompanionPairingApprovalFixture.attempt(
      replayApprovalRequest,
    )
    const replayRecords = NookExternalEventLogRecords.from_array(eventRecords)
    const replay = await replayApproval
      .with_event_log(replayRecords)
      .commit(extension)
    expect(this.candidateFailure(replay)).toBe(
      NookCompanionPairingCandidateFailure.Replay,
    )

    const invalidApprovalRequest: CompanionPairingApprovalFixtureRequest = {
      requestId: 'pairing-activation-empty',
      substituteProvider: false,
    }
    const invalidApproval = CompanionPairingApprovalFixture.attempt(
      invalidApprovalRequest,
    )
    const invalidRecords = NookExternalEventLogRecords.from_array([])
    expect(() => invalidApproval.with_event_log(invalidRecords)).toThrow()
  }
}

type ProtectedCompositionContext = {
  readonly self: ProtectedCompositionVault
}

class ProtectedCompositionVault {
  private readonly context: ProtectedCompositionContext = { self: this }

  constructor(private readonly manager: NookVaultManager) {}

  private static prfOutput() {
    return new Uint8Array(32).fill(11)
  }

  readonly connect = Effect.fn(this.context, function* () {
    const setup = yield* Effect.tryPromise(() =>
      this.manager.begin_device_protection(),
    )
    yield* Effect.ensuring(
      Effect.tryPromise(() =>
        this.manager.finish_device_protection(
          new Uint8Array(32).fill(7),
          setup.userHandle,
          setup.prfInput,
          ProtectedCompositionVault.prfOutput(),
        ),
      ),
      Effect.sync(() => setup.free()),
    )
    const connection: NookStorageConnection = { mode: 'local' }
    yield* Effect.tryPromise(() => this.manager.connect_fresh(connection))
  })

  readonly verifyImport = Effect.fn(
    this.context,
    function* (recipient: NookVaultManager) {
      const store = this.manager.vaultStoreId
      const signingKey = yield* Effect.tryPromise(() =>
        this.manager.device_signing_public_key_js(),
      )
      const exportRows = Effect.map(
        Effect.tryPromise(() => this.manager.export_event_log_records_js()),
        (records) => {
          using exported = records
          return exported.to_array()
        },
      )
      const rows = yield* exportRows

      // WASM retains the database connection. Unlock the enrolled identity in a
      // separate session because a successful import retires the prior session.
      yield* Effect.tryPromise(() =>
        recipient.unlock_device_identity(ProtectedCompositionVault.prfOutput()),
      )
      expect(recipient.device_id).toBe(this.manager.device_id)
      expect(recipient.device_public_key).toBe(this.manager.device_public_key)
      const recipientSigningKey = yield* Effect.tryPromise(() =>
        recipient.device_signing_public_key_js(),
      )
      expect(recipientSigningKey).toBe(signingKey)
      const imported = Effect.tryPromise(() =>
        recipient.import_extension_event_log_records_js(
          store,
          this.manager.device_id,
          this.manager.device_public_key,
          signingKey,
          NookExternalEventLogRecords.from_array(rows),
        ),
      )
      const receipt: nook_companion_wasm.ImportedExtensionEventLog =
        yield* Effect.map(imported, (result) => {
          using status = result
          return status.to_object()
        })
      expect(receipt.vaultStoreId).toBe(store)
      expect(receipt.eventCount).toBe(rows.length)
      expect(receipt.accessGranted).toBe(true)
      expect(Array.isArray(receipt.heads)).toBe(true)
      expect(receipt.heads.length).toBeGreaterThan(0)
      const eventIds = rows.map((row) => row.eventId)
      for (const head of receipt.heads) {
        expect(typeof head).toBe('string')
        expect(eventIds).toContain(head)
      }
      expect(this.manager.vaultStoreId).toBe(store)
      const retained = yield* exportRows
      expect(retained.map((row) => row.eventId).sort()).toEqual(eventIds.sort())
    },
  )
}

const compositionIndexedDBRuntime = {
  IDBCursor,
  IDBCursorWithValue,
  IDBDatabase,
  IDBFactory,
  IDBIndex,
  IDBKeyRange,
  IDBObjectStore,
  IDBOpenDBRequest,
  IDBRequest,
  IDBTransaction,
  IDBVersionChangeEvent,
  indexedDB: new IDBFactory(),
}

let compositionSetup: Promise<void> | false = false

beforeAll(() => {
  compositionSetup = (async () => {
    Object.assign(globalThis, compositionIndexedDBRuntime)
    const nookWasmBytes = await Bun.file(
      new URL(
        '../../nook-web-shared/src/vault-app/lib/nook-wasm/nook_wasm_bg.wasm',
        import.meta.url,
      ),
    ).arrayBuffer()
    await Promise.all([
      companionWasmReady,
      initNookWasm({ module_or_path: nookWasmBytes }),
    ])
    configure_vault_application(VaultApplication.Extension)
    extension = new NookVaultManager()
    extensionOwned = true
    const vault = new ProtectedCompositionVault(extension)
    await Effect.runPromise(vault.connect())
    await extension.set_vault_name('Composition Vault')
    extensionAppId = extension.device_id
    extensionSigningPublicKey = await extension.device_signing_public_key_js()
  })()
  return compositionSetup
})

afterAll(async () => {
  try {
    if (compositionSetup) await compositionSetup
  } finally {
    try {
      if (extensionOwned) {
        extension.free()
        extensionOwned = false
      }
    } finally {
      Object.assign(globalThis, previousIndexedDBRuntime)
    }
  }
})

test('imported extension receipts identify the granted store and exported event heads', async () => {
  using recipient = new NookVaultManager()
  const vault = new ProtectedCompositionVault(extension)
  await Effect.runPromise(vault.verifyImport(recipient))
})

type ReviewedBackupContext = {
  readonly self: ReviewedBackupScenario
}

class ReviewedBackupScenario {
  private readonly context: ReviewedBackupContext = { self: this }

  constructor(private readonly manager: NookVaultManager) {}

  readonly verify = Effect.fn(this.context, function* () {
    const origin = 'https://recovery.example'
    const original = yield* Effect.tryPromise(() =>
      this.manager.add_authenticator_from_otpauth_js(
        'otpauth://totp/Example:alice?secret=JBSWY3DPEHPK3PXP&issuer=Example',
        origin,
        'Example',
        'alice',
      ),
    )
    const sample = 'A1B2-C3D4-E5F6'
    const companion = nook_companion_wasm.extract_backup_code_candidates(sample)
    const vault = nook_wasm.extract_backup_code_candidates(sample)
    const attach = Effect.ensuring(
      Effect.tryPromise(() => {
        expect(companion.length).toBe(1)
        expect(vault.length).toBe(1)
        expect(companion[0] === sample).toBe(true)
        expect(vault[0] === sample).toBe(true)
        return this.manager.attach_authenticator_backup_codes_js(
          original,
          companion,
          WebsiteAuthenticatorBackupAttachMessageMode.Replace,
        )
      }),
      Effect.sync(() => {
        companion.fill('')
        vault.fill('')
      }),
    )
    const replacement = yield* Effect.map(attach, (result) => {
      using receipt = result
      expect(receipt.backupCodesVerified).toBe(true)
      expect(receipt.reviewed_input_persisted).toBe(true)
      return receipt.secretId
    })
    expect(typeof replacement).toBe('string')
    expect(replacement).not.toBe(original)
    const listed = yield* Effect.tryPromise(() =>
      this.manager.list_website_site_secrets(origin),
    )
    expect(listed.items).toHaveLength(1)
    expect(listed.items[0]?.secret_id).toBe(replacement)
  })
}

type VaultUrlRejection = {
  readonly url: string
  readonly cause: NookFailure
  readonly message: string
}

type VaultUrlFailureExpectation = {
  readonly name: 'NookFailure'
  readonly cause: NookFailure
}

type CompanionUrlFailureExpectation = {
  readonly message: string
}

test('both packages reject an insecure scheme before embedded credentials and redact rejected targets', () => {
  const insecure = 'http://private:marker@example.test/'
  const httpsRequired =
    'The Simple Vault URL must use HTTPS, except for localhost development.'
  const credentials: NookFailure = {
    kind: 'vault',
    detail: { kind: 'vaultHost', detail: 'embeddedCredentials' },
  }
  const noCredentials =
    'The Simple Vault URL must not contain a username or password.'
  const cases: readonly VaultUrlRejection[] = [
    {
      url: insecure,
      cause: {
        kind: 'vault',
        detail: { kind: 'vaultHost', detail: 'insecureNonLocalhost' },
      },
      message: httpsRequired,
    },
    {
      url: 'https://private:marker@example.test/',
      cause: credentials,
      message: noCredentials,
    },
    {
      url: 'http://private:marker@127.0.0.1:5174/',
      cause: credentials,
      message: noCredentials,
    },
  ]
  for (const { url, cause, message } of cases) {
    const vault: VaultUrlFailureExpectation = { name: 'NookFailure', cause }
    const companion: CompanionUrlFailureExpectation = { message }
    throws(() => nook_wasm.normalize_simple_vault_base_url(url), vault)
    throws(
      () => nook_companion_wasm.normalize_simple_vault_base_url(url),
      companion,
    )
  }

  const hint =
    'use one of nokey, meta-secret, localhost, or an absolute Simple vault URL.'
  const rejected: CompanionUrlFailureExpectation = {
    message: `Simple vault target [redacted] is not a usable Simple vault URL (${httpsRequired}): ${hint}`,
  }
  const malformed: CompanionUrlFailureExpectation = {
    message: `Unknown Simple vault target [redacted]: ${hint}`,
  }
  throws(
    () => nook_companion_wasm.resolve_simple_vault_target(insecure),
    rejected,
  )
  throws(
    () =>
      nook_companion_wasm.resolve_simple_vault_target(
        'https://private:marker@[bad-host/',
      ),
    malformed,
  )
})

describe('generated companion protocol composition', () => {
  test('both generated packages project the same four canonical scopes', () => {
    expect([
      nook_companion_wasm.extension_vault_access_scope(),
      nook_companion_wasm.extension_password_filling_scope(),
      nook_companion_wasm.extension_passkey_management_scope(),
      nook_companion_wasm.extension_sync_provider_credentials_scope(),
    ]).toEqual([
      nook_wasm.extension_vault_access_scope(),
      nook_wasm.extension_password_filling_scope(),
      nook_wasm.extension_passkey_management_scope(),
      nook_wasm.extension_sync_provider_credentials_scope(),
    ])
  })
  test('generated companion persistence distinguishes present database and absent store', () => {
    const database: ExtensionPersistenceObservation = {
      area: ExtensionPersistenceArea.Pairing,
      observedNames: ['nook_extension'],
    }
    const stores: ExtensionPersistenceObservation = {
      area: ExtensionPersistenceArea.Pairing,
      observedNames: ['unrelated'],
    }
    expect(classify_extension_persistence_databases(database)).toBe(
      ExtensionPersistenceDatabaseState.Present,
    )
    expect(classify_extension_persistence_stores(stores)).toBe(
      ExtensionPersistenceStoreState.Absent,
    )
  })
  test('generated default options produce a twenty-character password', () => {
    const password = generate_password(default_password_generation_options())
    expect(typeof password).toBe('string')
    expect(password.length).toBe(20)
  })

  test('both packages expose the same vault URL and store ID strings', () => {
    const url = 'https://simple.nokey.sh/root'
    const expected = 'https://simple.nokey.sh/root/'
    expect(nook_wasm.normalize_simple_vault_base_url(url)).toBe(expected)
    expect(nook_companion_wasm.normalize_simple_vault_base_url(url)).toBe(
      expected,
    )
    using presence = extension.vaultStoreIdPresence
    using store = presence.store_id()
    expect(store.value).toBe(extension.vaultStoreId)
    using pairing = new nook_companion_wasm.NookPairingVaultId(store.value)
    expect(pairing.value).toBe(extension.vaultStoreId)
  })

  test('login workflow steps and the observation index are JavaScript numbers', () => {
    using login = new nook_wasm.NookAuthenticationPageObservation(
      1,
      1,
      0,
      0,
      0,
      false,
      false,
      false,
      false,
      0,
    )
    using pages = new nook_wasm.NookAuthenticationPageObservations()
    pages.add(login)
    using match = nook_wasm.authentication_workflow_snapshot(pages)
    using snapshot = match.snapshot()
    expect(snapshot.currentStep).toBe(1)
    expect(snapshot.totalSteps).toBe(3)
    expect(snapshot.observationIndex).toBe(0)
  })

  test('reviewed backup codes yield the replacement authenticator ID listed by the vault', () => {
    const scenario = new ReviewedBackupScenario(extension)
    return Effect.runPromise(scenario.verify())
  })

  test('generated login listing rejects invalid origins as JavaScript errors and allows valid unmatched origins', async () => {
    for (const origin of ['', 'https://']) {
      const listing = extension.list_website_login_accounts(origin)
      await rejects(listing, Error)
      const cause: NookFailure = {
        kind: 'vault',
        detail: { kind: 'websiteHostInvalid' },
      }
      await rejects(listing, { name: 'NookFailure', cause })
    }

    const accounts = await extension.list_website_login_accounts(
      'https://unmatched.example',
    )
    try {
      expect(accounts).toEqual([])
    } finally {
      for (const account of accounts) account.free()
    }
  })

  test('real WASM lists arbitrary sibling logins, reveals the chosen identity and isolates private tenants', () => {
    const scenario = new GeneralLoginCompositionScenario(extension)
    return Effect.runPromise(scenario.verify())
  })

  test('real WASM lists the site-bound kinds matched to an origin as display fields only', async () => {
    const login = NookSecretFormFields.login(
      'https://www.sitelisting.example/login',
      'site-user',
      'site-listing-password',
      '',
    )
    const authenticator = NookSecretFormFields.authenticator(
      'Sitelisting',
      'site-user',
      'https://www.sitelisting.example',
      'JBSWY3DPEHPK3PXP',
      'SHA1',
      '6',
      '30',
      '',
    )
    const apiKey = NookSecretFormFields.api_key(
      'https://www.sitelisting.example',
      'sk-site-listing-key',
      '',
    )
    const added: Array<[string, SecretType, NookSecretFormFields]> = [
      ['secret_SiteLst0001', SecretType.Login, login],
      ['secret_SiteLst0002', SecretType.Authenticator, authenticator],
      ['secret_SiteLst0003', SecretType.ApiKey, apiKey],
    ]
    try {
      for (const [secretId, type, fields] of added) {
        await extension.add_secret(secretId, type, build_secret_yaml(fields))
      }
    } finally {
      for (const [, , fields] of added) fields.free()
    }

    const matches = await extension.list_website_site_secrets(
      'https://www.sitelisting.example',
    )
    expect(
      matches.items.map((item) => [item.kind, item.secret_id]).sort(),
    ).toEqual([
      ['ApiKey', 'secret_SiteLst0003'],
      ['Authenticator', 'secret_SiteLst0002'],
      ['Login', 'secret_SiteLst0001'],
    ])
    const wire = JSON.stringify(matches)
    for (const secret of [
      'site-listing-password',
      'JBSWY3DPEHPK3PXP',
      'sk-site-listing-key',
    ]) {
      expect(wire).not.toContain(secret)
    }
    const unrelated = await extension.list_website_site_secrets(
      'https://unrelated.example',
    )
    expect(unrelated.items).toEqual([])
    await rejects(extension.list_website_site_secrets(''), Error)
  })

  test('resolves stored Sentinel deliveries without borrowing the live manager', async () => {
    const request = extension.sentinel_stored_deliveries_request()
    const resolution = request.resolve()

    expect(extension.device_id).toBe(extensionAppId)
    expect(extension.vaultStoreId).not.toBe('')

    try {
      const deliveries = await resolution
      try {
        expect(deliveries).toEqual([])
      } finally {
        for (const delivery of deliveries) delivery.free()
      }
    } finally {
      request.free()
    }
  })

  test('prevalidates sealed providers and rejects manifest substitution', () => {
    CompanionPairingApprovalFixture.assertManifestPrevalidation()
  })

  test('stores pairing activation through generated owned wrappers', async () => {
    await PairingActivationScenario.run()
  })
})
