import { KeyringDetailsFixture } from '../keyring-details-fixture'
import { afterEach, beforeAll, describe, expect, test, vi } from 'vitest'
import { unselectedVaultScope } from '$lib/auth/providers'
import { err, ok } from 'neverthrow'
import { OAuthFailure, OAuthFailureKind } from '$lib/auth/oauth-failure'
import { OperationFailure } from '$lib/runtime/storage-failure'
import initNookWasm, {
  DeviceMode,
  DeviceProtectionStatus,
  NookDriveRootOrigin,
  NookFirstRunIdentityPreparation,
  NookVaultManager,
  list_s3_vaults,
  s3_provider_draft,
  type NookGoogleDriveVaultListing,
  type NookIdentityJoinCompletion,
  type NookIdentityJoinRequested,
  type NookProviderSource,
  type ProviderIdentityChoice,
} from '$app-wasm'
import { I18N_KEYS } from '../../../../nook-web-shared/src/generated/i18n-keys'
import type { DeviceIdentityInitializationSnapshot } from '$lib/vault/action-contexts'
import {
  FirstRunActions,
  FirstRunIdentityAction,
  FirstRunInventoryKind,
  ProviderFolderBinding,
  ProviderInventoryAction,
  ProviderInventoryDiagnostics,
  type FirstRunProviderSource,
  type FirstRunVaultRead,
  type RecoveredBackup,
  type FirstRunIdentityRun,
} from '$lib/vault/first-run'
import { FirstRunKeyringStep } from '$lib/vault/first-run-keyring.svelte'
import { S3ConnectionFixture } from '../s3-connection-fixture'
import type { ProviderInventoryWarning } from '$lib/vault/first-run-inventory'
import { FirstRunJoinKind } from '$lib/vault/identity-join-wait'
import { ProviderPersistenceActions } from '$lib/vault/provider-persistence.svelte'
import { ReceiverAccessSource } from '$lib/vault/state/session.svelte'
import { IdentityDirectoryLoader } from '$lib/components/identities/identity-directory-loader.svelte'
import {
  IdentityControlViewKind,
  IdentityActionOutcome,
} from '$lib/vault/identity-control.svelte'
import { VaultOAuthActions } from '$lib/vault/oauth'
import {
  DraftS3ConnectionKind,
  S3DraftReads,
} from '$lib/vault/provider-draft-reads'
import { ProviderSetupKinds } from '$lib/vault/provider-setup-kinds'
import { ProviderSaveOutcome } from '$lib/vault/providers.svelte'
import {
  FirstRunPlace,
  FirstRunStage,
  FirstRunSyncSource,
  WorkspaceSection,
} from '$lib/vault/state/ui.svelte'
import { LoginSetupKind } from '$lib/vault/state/provider.svelte'
import type { VaultState } from '$lib/vault.svelte'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import {
  IdentityDirectoryLoadKind,
  IdentityDirectorySelectionKind,
} from '$lib/components/devices-access/identity-directory-view'
import {
  ProviderDraftFixture,
  ProviderFixtureCredentials,
} from '../provider-fixtures'
import { en as enLocale } from '../../fixtures/locales'

// Browser session storage is unavailable to WASM in this test environment.
vi.mock('$app-wasm', async (importOriginal) => ({
  ...(await importOriginal<typeof import('$app-wasm')>()),
  set_vault_session_locked: vi.fn(),
  list_s3_vaults: vi.fn(),
}))

beforeAll(async () => {
  await initNookWasm()
})

afterEach(() => vi.restoreAllMocks())

const IDENTITY = 'idn_familyident'
const SOURCE: NookProviderSource = {
  kind: 'remote',
  source: { kind: 'googleDrive', accessToken: 'drive-token' },
}

/** The S3 location the form staged once it listed. */
function stageS3Location(vault: VaultState): void {
  vault.stageProviderDraft(
    s3_provider_draft(S3ConnectionFixture.configuration()),
  )
}

/** An identity in the Drive folder this browser's key is not a member of. */
function locked(): ProviderIdentityChoice {
  return {
    identity: {
      identityId: IDENTITY,
      shortId: 'familyid',
      name: { state: 'unknown' },
      words: ['ripple', 'canvas', 'orbit'],
      log: { state: 'absent' },
    },
    standing: { kind: 'unchecked' },
    decisions: ['addToBrowser', 'askToJoin'],
    setup: { kind: 'requestToJoin' },
    recovery: 'notOffered',
    details: KeyringDetailsFixture.unavailable(),
    passkey_check: 'Available',
    vaults: [],
  }
}

/** A first-run browser whose passkey made its key, with a manager that
 * answers the calls setup makes. */
class Setup {
  readonly vault: VaultState = VaultStateTestFixture.create()
  readonly manager = new NookVaultManager()
  readonly created: string[] = []

  constructor() {
    vi.spyOn(this.vault, 'admitManager').mockReturnValue(ok(this.manager))
    VaultStateTestFixture.runStorageImmediately(this.vault)
    this.vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
    vi.spyOn(this.manager, 'prepare_first_run_identity').mockResolvedValue(
      NookFirstRunIdentityPreparation.Ready,
    )
    const key: DeviceIdentityInitializationSnapshot = {
      deviceId: 'app_fresh',
      devicePublicKey: 'age1fresh',
    }
    vi.spyOn(this.vault, 'initDeviceIdentity').mockResolvedValue(ok(key))
    vi.spyOn(this.vault, 'createLocalVaultWithDeviceKeys').mockImplementation(
      (label) => {
        this.created.push(label)
        return Promise.resolve()
      },
    )
    vi.spyOn(this.manager, 'begin_identity_join').mockResolvedValue(
      'current-key',
    )
    vi.spyOn(this.manager, 'request_identity_join').mockImplementation(
      (_source, identityId) => {
        const requested: NookIdentityJoinRequested = {
          identityId,
          appId: 'app_fresh',
          requestedAt: '2026-10-28T08:00:00Z',
        }
        return Promise.resolve(requested)
      },
    )
  }

  at(stage: FirstRunStage): this {
    this.vault.firstRun = stage
    return this
  }

  /** Names given to the fresh identity. */
  names(): string[] {
    const named: string[] = []
    vi.spyOn(this.manager, 'name_fresh_identity').mockImplementation(
      (label) => {
        named.push(label)
        return Promise.resolve()
      },
    )
    return named
  }

  completes(state: NookIdentityJoinCompletion['state']): void {
    const completion: NookIdentityJoinCompletion = { state }
    vi.spyOn(this.manager, 'complete_identity_join').mockResolvedValue(
      completion,
    )
  }
}

function beginEmptyDriveCreation(vault: VaultState): FirstRunActions {
  vault.translations = JSON.stringify(enLocale)
  vault.identityDirectory = {
    kind: IdentityDirectoryLoadKind.Ready,
    view: {
      identities: [],
      selection: { kind: IdentityDirectorySelectionKind.Empty },
    },
  }
  vault.keyringRecoveryOpen = true
  vault.beginKeyringRecovery()
  vault.beginProviderSetup(ProviderSetupKinds.GOOGLE_DRIVE)
  vault.stageProviderDraft(ProviderDraftFixture.googleDriveSignedIn())
  const actions = new FirstRunActions(vault)
  expect(
    actions.beginEmptyDriveCreation(ProviderFixtureCredentials.DRIVE_TOKEN),
  ).toBe(true)
  return actions
}

function ask(): FirstRunIdentityRun {
  return {
    choice: locked(),
    source: SOURCE,
    action: FirstRunIdentityAction.AskToJoin,
  }
}

describe('first-run setup settles the identity before any vault', () => {
  test('a protected device chooses storage before publishing a keyring or creating a vault', async () => {
    const setup = new Setup().at(FirstRunStage.Protect)

    setup.vault.translations = JSON.stringify(enLocale)
    const names = setup.names()
    await new FirstRunActions(setup.vault).createWithDeviceKeys('Personal')

    expect(names).toEqual([])
    expect(setup.vault.firstRun).toBe(FirstRunStage.Storage)
    expect(setup.created).toEqual([])
  })

  test('explicit local creation names the keyring separately and opens the identities hub', async () => {
    window.history.replaceState({}, '', '/setup')
    const setup = new Setup().at(FirstRunStage.LocalVault)
    const { vault } = setup
    const names = setup.names()
    vault.translations = JSON.stringify(enLocale)
    vi.spyOn(vault, 'createLocalVaultWithDeviceKeys').mockImplementation(
      async (name) => {
        setup.created.push(name)
        vault.isAuthenticated = true
      },
    )
    await new FirstRunActions(vault).createFirstVault('  Custom Label  ')
    expect(names).toEqual([enLocale.first_run.name_placeholder])
    expect(setup.created).toEqual(['Custom Label'])
    expect(vault.firstRun).toBe(FirstRunStage.Off)
    expect(window.location.pathname).toBe('/identities')
    expect(vault.workspaceSection).toBe(WorkspaceSection.Identities)
  })

  test('a cancelled separate passkey leaves the applicant and name available for retry', async () => {
    const setup = new Setup().at(FirstRunStage.Discover)
    const { vault, manager } = setup
    const names = setup.names()
    vault.activateLoginSetup(ProviderSetupKinds.S3)
    stageS3Location(vault)
    const draft = vault.providerDraft
    const original = vault.deviceId
    vi.spyOn(manager, 'prepare_first_run_identity').mockResolvedValue(
      NookFirstRunIdentityPreparation.ProtectSeparateKey,
    )
    const cancel = vi
      .spyOn(manager, 'cancel_local_identity_creation')
      .mockImplementation(() => {})
    vi.spyOn(
      manager,
      'protect_separate_identity_with_passkey',
    ).mockRejectedValue(new Error('cancelled'))
    const actions = new FirstRunActions(vault)
    expect(await actions.createCloudVault('Travel')).toBe(false)
    expect(cancel).toHaveBeenCalledOnce()
    expect(vault.deviceId).toBe(original)
    expect(vault.providerDraft).toBe(draft)
    expect(vault.isVerifying).toBe(false)
    expect(names).toEqual([])
    expect(setup.created).toEqual([])
  })

  test('a changed provider during a passkey tap retires the old key without submitting the changed draft', async () => {
    const setup = new Setup().at(FirstRunStage.Discover)
    const { vault, manager } = setup
    const names = setup.names()
    vault.activateLoginSetup(ProviderSetupKinds.S3)
    stageS3Location(vault)
    const epoch = vault.sessionEpoch
    vi.spyOn(manager, 'prepare_first_run_identity').mockResolvedValue(
      NookFirstRunIdentityPreparation.ProtectSeparateKey,
    )
    vi.spyOn(manager, 'device_id', 'get').mockReturnValue('new-device')
    vi.spyOn(manager, 'device_public_key', 'get').mockReturnValue('new-public')
    vi.spyOn(
      manager,
      'protect_separate_identity_with_passkey',
    ).mockImplementation(async () => {
      vault.stageProviderDraft(ProviderDraftFixture.googleDriveSignedIn())
    })
    expect(await new FirstRunActions(vault).createCloudVault('Travel')).toBe(
      false,
    )
    expect(vault.sessionEpoch).toBeGreaterThan(epoch)
    expect(vault.deviceId).toBe('new-device')
    expect(vault.devicePublicKey).toBe('new-public')
    expect(vault.loginSetup.kind).toBe(LoginSetupKind.Inactive)
    expect(names).toEqual([])
    expect(setup.created).toEqual([])
  })

  test('a pending PIN applicant keeps its key until separate passkey registration succeeds', async () => {
    const setup = new Setup().at(FirstRunStage.LocalVault)
    const { vault, manager } = setup
    const names = setup.names()
    vault.deviceProtectionLockedStatus = DeviceProtectionStatus.Pin
    vault.translations = JSON.stringify(enLocale)
    const prepare = vi
      .spyOn(manager, 'prepare_first_run_identity')
      .mockResolvedValue(
        NookFirstRunIdentityPreparation.RegisterSeparatePasskey,
      )
    const cancel = vi
      .spyOn(manager, 'cancel_local_identity_creation')
      .mockImplementation(() => {})
    const load = vi
      .spyOn(manager, 'load_auth_providers_with_local_row')
      .mockResolvedValue({
        providers: [],
        activeVaultStoreId: unselectedVaultScope(),
      })
    const protect = vi
      .spyOn(manager, 'setup_device_protection_with_passkey_mode')
      .mockRejectedValueOnce(new Error('cancelled'))
      .mockResolvedValue()
    vi.spyOn(manager, 'device_id', 'get').mockReturnValue('new-device')
    vi.spyOn(manager, 'device_public_key', 'get').mockReturnValue('new-public')
    const actions = new FirstRunActions(vault)
    await actions.createFirstVault('Travel')
    expect(actions.keyring.step).toBe(FirstRunKeyringStep.CreatePasskey)
    expect(cancel).toHaveBeenCalledOnce()
    expect(names).toEqual([])
    expect(setup.created).toEqual([])
    expect(protect).not.toHaveBeenCalled()
    expect(
      await actions.keyring.prepare(FirstRunKeyringStep.CreatePasskey),
    ).toBe(false)
    expect(cancel).toHaveBeenCalledTimes(2)
    expect(vault.deviceProtectionLockedStatus).toBe(DeviceProtectionStatus.Pin)
    expect(actions.keyring.step).toBe(FirstRunKeyringStep.CreatePasskey)
    expect(
      await actions.keyring.prepare(FirstRunKeyringStep.CreatePasskey),
    ).toBe(true)
    expect(actions.keyring.step).toBe(FirstRunKeyringStep.NameVault)
    expect(protect).toHaveBeenCalledTimes(2)
    expect(protect).toHaveBeenLastCalledWith(
      location.hostname,
      'Nook',
      enLocale.device_protection.passkey_default_label,
      DeviceMode.AntiHacker,
    )
    expect(vault.deviceProtectionLockedStatus).toBe(
      DeviceProtectionStatus.Passkey,
    )
    expect(load).toHaveBeenCalledOnce()
    expect(vault.providersLoaded).toBe(true)
    expect(vault.deviceId).toBe('new-device')
    prepare.mockResolvedValue(NookFirstRunIdentityPreparation.Ready)
    await actions.createFirstVault('Travel')
    expect(setup.created).toEqual(['Travel'])
  })

  test('explicit cloud creation restores the staged connection after saving locally', async () => {
    const setup = new Setup().at(FirstRunStage.Discover)
    const { vault } = setup
    const names = setup.names()
    vault.translations = JSON.stringify(enLocale)
    vault.activateLoginSetup(ProviderSetupKinds.S3)
    vault.addProviderOpen = true
    stageS3Location(vault)
    const staged = vault.providerDraft
    vi.spyOn(vault, 'createLocalVaultWithDeviceKeys').mockImplementation(
      async (name) => {
        setup.created.push(name)
        vault.isAuthenticated = true
        vault.sessionEpoch += 1
        vault.useThisBrowser()
        vault.clearLoginSetup()
        vault.addProviderOpen = false
      },
    )
    const actions = new FirstRunActions(vault)
    expect(await actions.createCloudVault('  ')).toBe(false)
    expect(names).toEqual([])
    expect(await actions.createCloudVault(' Capitalized ')).toBe(true)
    expect(names).toEqual([enLocale.first_run.name_placeholder])
    expect(setup.created).toEqual(['Capitalized'])
    expect(vault.firstRun).toBe(FirstRunStage.Discover)
    expect(vault.providerDraft).toBe(staged)
    expect(vault.loginSetup.kind).toBe(LoginSetupKind.Active)
    expect(vault.addProviderOpen).toBe(true)
  })

  test('after protection on empty Drive, uses the staged sign-in for naming and connecting', async () => {
    const setup = new Setup()
    const { vault } = setup
    const names = setup.names()
    const actions = beginEmptyDriveCreation(vault)
    const draft = vault.providerDraft

    await actions.createWithDeviceKeys('Personal')

    expect(vault.firstRun).toBe(FirstRunStage.Name)
    expect(vault.firstRunPlace).toBe(FirstRunPlace.SyncProvider)
    expect(vault.keyringRecoveryOpen).toBe(false)
    expect(vault.providerDraft).toBe(draft)
    expect(names).toEqual([])
    expect(setup.created).toEqual([])

    vi.spyOn(vault, 'createLocalVaultWithDeviceKeys').mockImplementationOnce(
      async (name) => {
        setup.created.push(name)
        vault.isAuthenticated = true
      },
    )
    await actions.createNamed('Travel')

    expect(names).toEqual(['Travel'])
    expect(setup.created).toEqual([
      enLocale.workspace.first_identity.vault_label,
    ])
    expect(vault.firstRun).toBe(FirstRunStage.Connect)
    expect(vault.firstRunEmptyDriveToken).toBe('')
    expect(vault.providerDraft).toBe(draft)
  })

  test('leaving protection discards creation intent but keeps Drive recovery signed in', () => {
    const { vault } = new Setup()
    const actions = beginEmptyDriveCreation(vault)
    const draft = vault.providerDraft

    actions.leaveProtection()

    expect(vault.firstRun).toBe(FirstRunStage.Off)
    expect(vault.firstRunEmptyDriveToken).toBe('')
    expect(vault.keyringRecoveryOpen).toBe(true)
    expect(vault.providerDraft).toBe(draft)
  })

  test.each(['before submit', 'while queued'])(
    'losing Drive sign-in %s does not sign a name or create a vault',
    async (when) => {
      const setup = new Setup()
      const { vault } = setup
      const names = setup.names()
      const actions = beginEmptyDriveCreation(vault)
      await actions.createWithDeviceKeys('Personal')
      const replaceDraft = () =>
        vault.stageProviderDraft(
          ProviderDraftFixture.googleDriveAwaitingSignIn(),
        )
      if (when === 'before submit') {
        replaceDraft()
      } else {
        const enqueue = vault.enqueueStorage.bind(vault)
        vault.enqueueStorage = (operation) => {
          replaceDraft()
          return enqueue(operation)
        }
      }

      await actions.createNamed('Travel')

      expect(vault.firstRun).toBe(FirstRunStage.Off)
      expect(vault.errorMsg).toBe(enLocale.first_run.drive_sign_in_changed)
      expect(names).toEqual([])
      expect(setup.created).toEqual([])
    },
  )

  test('a key ready a second time while setup is past it creates no vault', async () => {
    const setup = new Setup().at(FirstRunStage.Protect)
    const actions = new FirstRunActions(setup.vault)

    setup.names()
    // An extension's key arrives through its approval and its queued request.
    await actions.createWithDeviceKeys('Personal')
    await actions.createWithDeviceKeys('Personal')

    expect(setup.vault.firstRun).toBe(FirstRunStage.Storage)
    expect(setup.created).toEqual([])
  })

  test('outside setup a ready key creates the vault as before', async () => {
    const setup = new Setup().at(FirstRunStage.Off)

    await new FirstRunActions(setup.vault).createWithDeviceKeys('Travel')

    expect(setup.created).toEqual(['Travel'])
    expect(setup.vault.firstRun).toBe(FirstRunStage.Off)
  })

  test('an identity the key is not a member of is asked to join, and setup waits', async () => {
    const setup = new Setup().at(FirstRunStage.Sync)

    await new FirstRunActions(setup.vault).runOn(ask())

    expect(setup.vault.firstRun).toBe(FirstRunStage.Joining)
    expect(setup.vault.firstRunJoin).toEqual({
      kind: FirstRunJoinKind.Asked,
      join: {
        source: SOURCE,
        identityId: IDENTITY,
        label: 'ripple-canvas-orbit',
      },
    })
    expect(setup.created).toEqual([])
  })

  test('a join no device answered yet keeps waiting and says so', async () => {
    const setup = new Setup().at(FirstRunStage.Sync)
    await new FirstRunActions(setup.vault).runOn(ask())
    setup.completes('pending')

    await new FirstRunActions(setup.vault).checkJoin()

    expect(setup.vault.firstRun).toBe(FirstRunStage.Joining)
    expect(setup.vault.errorMsg).toBe(
      setup.vault.t(I18N_KEYS.ProviderIdentitiesJoinPending),
    )
  })

  test('backing out of a join returns to the identities and forgets it', async () => {
    const setup = new Setup().at(FirstRunStage.Sync)
    const actions = new FirstRunActions(setup.vault)
    await actions.runOn(ask())

    actions.backFromKeyring()

    expect(setup.vault.firstRun).toBe(FirstRunStage.Sync)
    expect(setup.vault.firstRunJoin).toEqual({ kind: FirstRunJoinKind.None })
  })

  test('a new identity kept on this browser is named next', () => {
    const setup = new Setup().at(FirstRunStage.Storage)

    new FirstRunActions(setup.vault).nameNew(FirstRunPlace.ThisBrowser)

    expect(setup.vault.firstRun).toBe(FirstRunStage.Name)
    expect(setup.vault.firstRunPlace).toBe(FirstRunPlace.ThisBrowser)
  })

  test('a name the identity cannot take creates no vault', async () => {
    const setup = new Setup().at(FirstRunStage.Name)
    vi.spyOn(setup.manager, 'name_fresh_identity').mockRejectedValue(
      new Error('already in use'),
    )

    await new FirstRunActions(setup.vault).createNamed('Family')

    expect(setup.created).toEqual([])
    expect(setup.vault.errorMsg).toBe(
      setup.vault.t(I18N_KEYS.FirstRunNameFailed),
    )
  })

  test('an identity kept on this browser is named, then asks about a vault', async () => {
    const setup = new Setup().at(FirstRunStage.Name)
    setup.vault.firstRunPlace = FirstRunPlace.ThisBrowser
    const named = setup.names()

    await new FirstRunActions(setup.vault).createNamed('  Family  ')

    expect(named).toEqual(['Family'])
    expect(setup.created).toEqual([])
    expect(setup.vault.firstRun).toBe(FirstRunStage.Vault)
  })

  test('a new identity on the sync provider gets its first vault at once', async () => {
    const setup = new Setup().at(FirstRunStage.Name)
    setup.vault.firstRunPlace = FirstRunPlace.SyncProvider
    setup.names()

    await new FirstRunActions(setup.vault).createNamed('Family')

    expect(setup.created).toEqual([
      setup.vault.t(I18N_KEYS.WorkspaceFirstIdentityVaultLabel),
    ])
  })

  test('a new identity on the sync provider is created with no sign-in staged', async () => {
    // A staged sign-in would be saved with the vault as a Google Drive
    // provider without its Nook folder, which no sync can use.
    const setup = new Setup().at(FirstRunStage.Name)
    setup.vault.firstRunPlace = FirstRunPlace.SyncProvider
    setup.names()
    new FirstRunActions(setup.vault).beginGoogleDrive()
    const stagedAtCreation: LoginSetupKind[] = []
    vi.spyOn(setup.vault, 'createLocalVaultWithDeviceKeys').mockImplementation(
      () => {
        stagedAtCreation.push(setup.vault.loginSetup.kind)
        return Promise.resolve()
      },
    )

    await new FirstRunActions(setup.vault).createNamed('Family')

    expect(stagedAtCreation).toEqual([LoginSetupKind.Inactive])
  })

  test('a key that cannot ask yet says why instead of only failing', async () => {
    const setup = new Setup().at(FirstRunStage.Sync)
    vi.spyOn(setup.manager, 'begin_identity_join').mockResolvedValue(
      'new-key-staged',
    )

    await new FirstRunActions(setup.vault).runOn(ask())

    expect(setup.vault.errorMsg).toContain(
      setup.vault.t(I18N_KEYS.ProviderIdentitiesJoinFailed),
    )
    expect(setup.vault.errorMsg).toContain(
      setup.vault.t(I18N_KEYS.ErrorsIdentityJoinPasskeyInUse),
    )
    expect(setup.vault.firstRun).toBe(FirstRunStage.Sync)
  })

  test.each([
    ['/vault', '/setup'],
    ['/setup', '/setup'],
    ['/identities', '/identities'],
    [
      '/extension-connect?connect_id=pending',
      '/extension-connect?connect_id=pending',
    ],
    ['/identity/keys', '/identity/keys'],
  ])('first vault setup at %s continues at %s', async (entry, next) => {
    window.history.replaceState({}, '', entry)
    const setup = new Setup().at(FirstRunStage.Vault)
    vi.spyOn(setup.vault, 'createLocalVaultWithDeviceKeys').mockImplementation(
      (label) => {
        setup.created.push(label)
        setup.vault.isAuthenticated = true
        return Promise.resolve()
      },
    )

    await new FirstRunActions(setup.vault).createFirstVault(' Work ')

    expect(setup.created).toEqual(['Work'])
    expect(setup.vault.firstRun).toBe(FirstRunStage.Off)
    expect(window.location.pathname + window.location.search).toBe(next)
  })

  test('a failed vault creation leaves local setup available', async () => {
    const setup = new Setup().at(FirstRunStage.Vault)
    await new FirstRunActions(setup.vault).createFirstVault('Travel')

    expect(setup.vault.firstRun).toBe(FirstRunStage.Vault)
  })
})

describe('first-run provider inventory', () => {
  test('an absent Drive folder is empty while a failed listing stays an error', async () => {
    const vault = VaultStateTestFixture.create()
    const actions = new FirstRunActions(vault)
    const source: FirstRunProviderSource = {
      kind: 'googleDrive',
      accessToken: ProviderFixtureCredentials.DRIVE_TOKEN,
    }
    const failure = new OAuthFailure(OAuthFailureKind.GoogleVaultListing)
    const report = failure.report(I18N_KEYS.ProviderSetupGoogleVaultsListFailed)
    const absent: NookGoogleDriveVaultListing = { root: 'absent' }
    vi.spyOn(VaultOAuthActions.prototype, 'listGoogleDriveVaults')
      .mockResolvedValueOnce(ok(absent))
      .mockResolvedValueOnce(err(failure))
    const record = vi
      .spyOn(ProviderInventoryDiagnostics, 'record')
      .mockImplementation(() => {})
    const save = vi.spyOn(vault, 'ensureProviderSaved')

    const empty: FirstRunVaultRead = {
      kind: FirstRunInventoryKind.Loaded,
      listing: { identities: [], vaults: [] },
    }
    const failed: FirstRunVaultRead = {
      kind: FirstRunInventoryKind.Failed,
      failure: report.messageKey,
    }
    const warning: ProviderInventoryWarning = {
      provider: source.kind,
      action: ProviderInventoryAction.List,
      report,
    }
    expect(await actions.listVaults(source)).toEqual(empty)
    expect(record).not.toHaveBeenCalled()
    expect(await actions.listVaults(source)).toEqual(failed)
    expect(record).toHaveBeenCalledExactlyOnceWith(warning)
    expect(save).not.toHaveBeenCalled()
  })

  test('S3 reads the selected location and reports failure without its credentials', async () => {
    const vault = VaultStateTestFixture.create()
    const source: FirstRunProviderSource = {
      kind: 's3',
      configuration: S3ConnectionFixture.configuration(),
    }
    const cause = new Error(S3ConnectionFixture.SECRET)
    const report = OperationFailure.caught(cause).report(
      I18N_KEYS.ProviderSetupS3ListFailed,
    )
    const record = vi
      .spyOn(ProviderInventoryDiagnostics, 'record')
      .mockImplementation(() => {})
    const list = vi.mocked(list_s3_vaults).mockRejectedValueOnce(cause)

    const failed: FirstRunVaultRead = {
      kind: FirstRunInventoryKind.Failed,
      failure: report.messageKey,
    }
    const warning: ProviderInventoryWarning = {
      provider: source.kind,
      action: ProviderInventoryAction.List,
      report,
    }
    expect(await new FirstRunActions(vault).listVaults(source)).toEqual(failed)
    expect(list).toHaveBeenCalledWith(source.configuration, vault.deviceId)
    expect(record).toHaveBeenCalledExactlyOnceWith(warning)
    expect(JSON.stringify(record.mock.calls)).not.toContain(
      S3ConnectionFixture.SECRET,
    )
  })
})

describe('first-run setup on S3 storage', () => {
  test('S3 takes the place of Google Drive, and Google Drive can take it back', () => {
    const setup = new Setup().at(FirstRunStage.Sync)
    const actions = new FirstRunActions(setup.vault)
    actions.beginGoogleDrive()

    actions.beginS3()
    stageS3Location(setup.vault)

    expect(actions.syncSource()).toBe(FirstRunSyncSource.S3)
    expect(setup.vault.loginSetup).toEqual({
      kind: LoginSetupKind.Active,
      providerKind: ProviderSetupKinds.S3,
    })
    expect(setup.vault.providerDraft.type).toBe('s3')

    actions.beginGoogleDrive()

    expect(actions.syncSource()).toBe(FirstRunSyncSource.GoogleDrive)
    // The S3 connection, its secret included, goes with the S3 setup.
    expect(S3DraftReads.connection(setup.vault.providerDraft).kind).toBe(
      DraftS3ConnectionKind.NotReady,
    )
    expect(JSON.stringify(setup.vault.providerDraft)).not.toContain(
      S3ConnectionFixture.SECRET,
    )
  })

  test('a new identity on S3 is made here first, then S3 connects with the same location', async () => {
    const setup = new Setup().at(FirstRunStage.Name)
    setup.vault.firstRunPlace = FirstRunPlace.SyncProvider
    setup.names()
    const actions = new FirstRunActions(setup.vault)
    actions.beginS3()
    stageS3Location(setup.vault)
    const stagedAtCreation: LoginSetupKind[] = []
    vi.spyOn(setup.vault, 'createLocalVaultWithDeviceKeys').mockImplementation(
      () => {
        stagedAtCreation.push(setup.vault.loginSetup.kind)
        setup.vault.isAuthenticated = true
        return Promise.resolve()
      },
    )

    await actions.createNamed('Family')

    // Nothing was staged while the vault was made on this browser.
    expect(stagedAtCreation).toEqual([LoginSetupKind.Inactive])
    expect(setup.vault.firstRun).toBe(FirstRunStage.Connect)
    expect(actions.syncSource()).toBe(FirstRunSyncSource.S3)
    expect(setup.vault.providerDraft).toEqual(
      s3_provider_draft(S3ConnectionFixture.configuration()),
    )
  })

  test('an S3 keyring is saved and synced with no Drive folder to bind', async () => {
    const vault = VaultStateTestFixture.create()
    const actions = new FirstRunActions(vault)
    actions.beginS3()
    stageS3Location(vault)
    const order: string[] = []
    const folder = vi.spyOn(
      VaultOAuthActions.prototype,
      'connectGoogleVaultFolder',
    )
    vi.spyOn(vault, 'ensureProviderSaved').mockImplementation(() => {
      order.push('save')
      return Promise.resolve(ok(ProviderSaveOutcome.Saved))
    })
    vi.spyOn(vault.identityControl, 'syncWithMounts').mockImplementation(() => {
      order.push('sync')
      return Promise.resolve(ok(IdentityActionOutcome.Completed))
    })
    vi.spyOn(vault.identityControl, 'grantedVaultElsewhere').mockReturnValue(
      false,
    )
    vi.spyOn(vault, 'openSection').mockImplementation(() => {})
    vault.firstRun = FirstRunStage.Connect

    const connected = await actions.connectProvider()

    expect(connected).toBe(true)
    expect(order).toEqual(['save', 'sync'])
    expect(folder).not.toHaveBeenCalled()
    expect(vault.firstRun).toBe(FirstRunStage.Off)
  })
})

describe('a keyring brought here keeps its provider and opens its vault', () => {
  test('Drive is saved and synced, the granted vault opens, and setup ends on its card', async () => {
    const vault = VaultStateTestFixture.create()
    const order: string[] = []
    vi.spyOn(
      VaultOAuthActions.prototype,
      'connectGoogleVaultFolder',
    ).mockImplementation(() => {
      order.push('folder')
      return Promise.resolve(
        ok({ name: 'Nook', origin: NookDriveRootOrigin.Existing }),
      )
    })
    vi.spyOn(vault, 'ensureProviderSaved').mockImplementation(() => {
      order.push('save')
      return Promise.resolve(ok(ProviderSaveOutcome.Saved))
    })
    vi.spyOn(vault.identityControl, 'syncWithMounts').mockImplementation(() => {
      order.push('sync')
      return Promise.resolve(ok(IdentityActionOutcome.Completed))
    })
    vi.spyOn(vault.identityControl, 'grantedVaultElsewhere').mockReturnValue({
      storeId: 'store_personalv1',
      grantedToCurrentInstallation: true,
      membersMissingDek: [],
    })
    const open = vi
      .spyOn(vault.identityControl, 'openVault')
      .mockImplementation(() => {
        order.push('open')
        return Promise.resolve(ok(IdentityActionOutcome.Completed))
      })
    const section = vi.spyOn(vault, 'openSection').mockImplementation(() => {})
    vault.firstRun = FirstRunStage.Sync

    const connected = await new FirstRunActions(vault).connectProvider()

    expect(connected).toBe(true)
    expect(order).toEqual(['folder', 'save', 'sync', 'open'])
    expect(open).toHaveBeenCalledWith('store_personalv1')
    expect(vault.firstRun).toBe(FirstRunStage.Off)
    // Not inside the vault: its card, with the vault's panel beside it.
    expect(section).toHaveBeenCalledWith(WorkspaceSection.Identities)
    expect(vault.vaultPanelStoreId).toBe('store_personalv1')
  })
})

describe('guided backup access', () => {
  function authorized() {
    const vault = VaultStateTestFixture.create()
    vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
    vault.keyringRecoveryOpen = true
    vault.identityControl.view = {
      kind: IdentityControlViewKind.Ready,
      snapshot: {
        identityId: IDENTITY,
        identityLabel: 'Family',
        standing: 'member',
        members: [],
        devices: [],
        deviceCount: 1,
        creation: { state: 'Unavailable' },
        extensionOnThisDevice: 'notJoined',
        joinRequests: [],
        mounts: [],
        recoveryPassphrases: [],
        vaults: [],
      },
    }
    const localCopy = vi.spyOn(vault.identityControl, 'openVault')
    const check = vi
      .spyOn(vault.identityControl, 'loadSnapshot')
      .mockResolvedValue(ok(IdentityActionOutcome.Completed))
    const save = vi
      .spyOn(ProviderPersistenceActions.prototype, 'ensureProviderSaved')
      .mockResolvedValue(ok(ProviderSaveOutcome.Saved))
    const sync = vi
      .spyOn(vault.identityControl, 'syncWithMounts')
      .mockResolvedValue(ok(IdentityActionOutcome.Completed))
    vi.spyOn(IdentityDirectoryLoader.prototype, 'reload').mockResolvedValue()
    const selection: RecoveredBackup = {
      binding: ProviderFolderBinding.Named,
      identityId: IDENTITY,
      cloud: ProviderSetupKinds.S3,
      current: () => true,
    }
    return { vault, localCopy, check, save, sync, selection }
  }

  test('a real identity and retained provider lead to access, never an implicit offline save', async () => {
    const { vault, localCopy, check, save, sync, selection } = authorized()
    expect(
      await new FirstRunActions(vault).connectRecoveredKeyring(selection),
    ).toBe(true)
    expect(check).toHaveBeenCalledWith(IDENTITY)
    expect(save).toHaveBeenCalledOnce()
    expect(sync).toHaveBeenCalledWith(IDENTITY)
    expect(localCopy).not.toHaveBeenCalled()
    expect(vault.receivedVaultAccess).toEqual({
      source: ReceiverAccessSource.Backup,
      identityId: IDENTITY,
      cloud: ProviderSetupKinds.S3,
    })
    expect(vault.localVaults).toHaveLength(0)
  })

  test('rejects a backup for a different signed identity before saving its provider', async () => {
    const { vault, save, sync, selection } = authorized()
    const different: RecoveredBackup = { ...selection, identityId: 'another' }
    expect(
      await new FirstRunActions(vault).connectRecoveredKeyring(different),
    ).toBe(false)
    expect(save).not.toHaveBeenCalled()
    expect(sync).not.toHaveBeenCalled()
    expect(vault.receivedVaultAccess).toBe(false)
  })

  test('a canceled or switched receiver cannot publish a late save to its new session', async () => {
    const { vault, save, sync, selection } = authorized()
    save.mockImplementationOnce(async (attempt) => {
      expect(attempt?.current()).toBe(true)
      vault.sessionEpoch += 1
      expect(attempt?.current()).toBe(false)
      return ok(ProviderSaveOutcome.Saved)
    })
    expect(
      await new FirstRunActions(vault).connectRecoveredKeyring(selection),
    ).toBe(false)
    expect(sync).not.toHaveBeenCalled()
    expect(vault.receivedVaultAccess).toBe(false)
  })
})
