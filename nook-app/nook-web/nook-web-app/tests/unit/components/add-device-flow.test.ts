import { KeyringEnrollmentIssue } from '$lib/vault/password-enrollment-issue'
import { GuidedKeyringInvitePhase } from '$lib/vault/guided-keyring-invite'
import { fireEvent, render, screen, within } from '@testing-library/svelte'
import { tick, type ComponentProps } from 'svelte'
import { afterEach, beforeAll, describe, expect, test, vi } from 'vitest'
import { err, ok } from 'neverthrow'
import {
  authorizedAccountsClient,
  AuthorizedAccountsSource,
  AuthorizedAccountsFailure,
  AuthorizedAccountsFailureKind,
} from '$lib/vault/authorized-accounts'
import initNookWasm, {
  DeviceProtectionStatus,
  NookVaultManager,
  type KeyringControlSnapshot,
} from '$app-wasm'
import { type StorageProvider } from '$lib/auth/providers'
import { ProviderRowFixture } from '../provider-fixtures'
import {
  EnrollmentIssueFailure,
  EnrollmentIssueRejection,
} from '$lib/vault/enrollment-issue-failure'
import { InviteProviderChoiceKind } from '$lib/vault/invite-provider-choice'
import { InviteProviderChoices } from '$lib/vault/invite-provider-choice'
import { OAuthOperationOutcome, VaultOAuthActions } from '$lib/vault/oauth'
import { I18N_KEYS } from '../../../../nook-web-shared/src/generated/i18n-keys'
import {
  KeyringActionOutcome,
  KeyringControlViewKind,
  type KeyringControlView,
} from '$lib/vault/keyring-control.svelte'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import GuidedKeyringInviteStep from '$lib/components/login/GuidedKeyringInviteStep.svelte'
import type { GuidedKeyringInvite } from '$lib/vault/guided-keyring-invite'
import AddDeviceFlow from '../../../../nook-web-shared/src/vault-app/lib/components/add-device/AddDeviceFlow.svelte'

beforeAll(async () => {
  await initNookWasm()
})

afterEach(() => {
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

const KEYRING = 'Personal'

function cloudMount(): StorageProvider {
  return {
    ...ProviderRowFixture.github(ProviderRowFixture.unscoped('github-1')),
    label: 'GitHub',
  }
}

function snapshot(
  standing: KeyringControlSnapshot['standing'],
): KeyringControlSnapshot {
  return {
    keyringId: 'idn_test',
    keyringLabel: KEYRING,
    standing,
    members: [],
    devices: [],
    deviceCount: 0,
    creation: { state: 'Unavailable' },
    extensionOnThisDevice: 'notJoined',
    joinRequests: [],
    vaults: [],
    mounts: [],
    recoveryPassphrases: [],
  }
}

function renderFlow(
  standing: KeyringControlSnapshot['standing'],
  guided = false,
  mount = cloudMount(),
) {
  const vault = VaultStateTestFixture.create()
  const ready: KeyringControlView = {
    kind: KeyringControlViewKind.Ready,
    snapshot: snapshot(standing),
  }
  vault.keyringControl.view = ready
  vault.keyringControl.mounts = [mount]
  vault.deviceProtectionLockedStatus = DeviceProtectionStatus.Passkey
  vault.openActiveVault('store_vault')
  vi.spyOn(vault.keyringControl, 'followOpenVault').mockResolvedValue(
    ok(KeyringActionOutcome.Completed),
  )
  const props = {
    vault,
    keyringName: KEYRING,
    vaultName: 'Work vault',
    ...(guided
      ? {
          onBackToCloud: vi.fn(),
          preferredMountId: mount.id,
          skipLabel: vault.t(I18N_KEYS.AddDeviceSkipToKeyrings),
        }
      : {}),
    onBack: vi.fn(),
    onOpenSync: vi.fn(),
    onManageAccounts: vi.fn(),
  } satisfies ComponentProps<typeof AddDeviceFlow>
  const view = render(AddDeviceFlow, props)
  return { vault, view }
}

function phraseEditor(): HTMLTextAreaElement {
  const editor = screen.getByRole('textbox')
  if (!(editor instanceof HTMLTextAreaElement))
    throw new Error('Missing passphrase editor')
  return editor
}

describe('add a device', () => {
  test('says this browser has not joined instead of showing nothing', () => {
    const { vault } = renderFlow('pendingJoin')

    const guide = within(screen.getByTestId('setup-guide'))
    expect(guide.getByRole('figure')).toBeTruthy()
    const steps = guide.getAllByRole('listitem')
    expect(steps.at(2)?.getAttribute('aria-current')).toBe('step')
    expect(screen.getByTestId('add-device-stage').dataset.stage).toBe(
      'not-member',
    )
    expect(screen.getByTestId('add-device-not-member').textContent).toContain(
      vault.t({
        key: I18N_KEYS.AddDeviceNotMemberBrowser,
        replacements: { identity: KEYRING },
      }),
    )
    expect(screen.queryAllByTestId('onboard-device-submit')).toHaveLength(0)
  })

  test('a selected keyring with several members prepares its own invitation without opening a vault or issuing early', async () => {
    const vault = VaultStateTestFixture.create()
    const mount = cloudMount()
    const member = { ...snapshot('member'), deviceCount: 3 }
    vault.keyringControl.view = {
      kind: KeyringControlViewKind.Ready,
      snapshot: member,
    }
    vault.keyringControl.mounts = [mount]
    const follow = vi.spyOn(vault.keyringControl, 'followOpenVault')
    const issue = vi.spyOn(vault, 'issueEnrollmentCode')
    const view = render(AddDeviceFlow, {
      vault,
      keyringId: member.keyringId,
      keyringName: 'Family keyring',
      preferredMountId: mount.id,
      selectedCloud: mount.label,
      deviceCount: member.deviceCount,
      onBack: vi.fn(),
      onOpenSync: vi.fn(),
      onManageAccounts: vi.fn(),
    })
    expect(view.getByTestId('add-device-stage').dataset.stage).toBe('invite')
    expect(
      view.getByRole('heading', { name: 'Invite a device to Family keyring' }),
    ).toBeTruthy()
    expect(view.getByTestId('onboard-device-panel').textContent).not.toContain(
      'Family keyring · GitHub',
    )
    // The ordered list numbers the steps; the third is current.
    const guideSteps = Array.from(
      view.getByTestId('setup-guide').querySelectorAll('ol > li'),
    )
    expect(
      guideSteps.findIndex(
        (item) => item.getAttribute('aria-current') === 'step',
      ),
    ).toBe(2)
    expect(view.queryByTestId('add-device-skip')).toBeFalsy()
    expect(view.queryByTestId('setup-prepare-invite')).toBeFalsy()
    expect(document.activeElement).toBe(
      view.getByTestId('onboard-settings-heading'),
    )
    expect(view.getByTestId('onboard-device-submit')).toBeTruthy()
    expect(follow).not.toHaveBeenCalled()
    expect(issue).not.toHaveBeenCalled()
  })

  test('guided setup asks for credential confirmation before issuing', async () => {
    const { vault, view } = renderFlow('member', true)
    const issue = vi.spyOn(vault, 'issueEnrollmentCode')
    expect(view.queryByTestId('onboard-device-submit')).toBeFalsy()
    await fireEvent.click(view.getByTestId('setup-prepare-invite'))
    expect(document.activeElement).toBe(
      view.getByTestId('onboard-settings-heading'),
    )
    expect(view.queryByTestId('invite-row-recipient')).toBeFalsy()
    const settings = view.getByTestId('invite-provider-settings')
    const steps = view.getByTestId('onboard-device-panel')
    expect(steps.querySelector('[aria-current="step"]')).toBe(
      view.getByTestId('invite-row-link'),
    )
    expect(
      view.getByTestId('invite-row-link').querySelector('.marker')?.textContent,
    ).toBe('1')
    expect(
      view.getByTestId('invite-row-passphrase').querySelector('.marker')
        ?.textContent,
    ).toBe('2')
    expect(settings.getAttribute('aria-expanded')).toBe('false')
    await fireEvent.click(settings)
    expect(view.queryByTestId('onboard-passphrase-input')).toBeFalsy()
    const senderToken = view.getByTestId('onboard-key-option-inviter')
    const otherToken = view.getByTestId('onboard-key-option-joiner')
    expect(senderToken.matches(':checked')).toBe(true)
    await fireEvent.click(otherToken)
    expect(otherToken.matches(':checked')).toBe(true)
    await fireEvent.keyDown(otherToken, { key: 'Escape' })
    expect(document.activeElement).toBe(settings)
    await fireEvent.click(view.getByTestId('onboard-customize-passphrase'))
    const passphrase = view.getByTestId('onboard-passphrase-input')
    const submit = view.getByTestId('onboard-device-submit')
    await fireEvent.input(passphrase, { target: { value: '  short ' } })
    expect(submit.matches(':disabled')).toBe(true)
    expect(view.getByRole('status').textContent).toBe(
      vault.t(I18N_KEYS.IdentityControlErrorPassphraseShort),
    )
    const form = submit.closest('form')
    if (!form) throw new Error('Missing invitation form')
    await fireEvent.submit(form)
    await fireEvent.input(passphrase, { target: { value: 'long enough' } })
    expect(submit.hasAttribute('disabled')).toBe(false)
    expect(issue).not.toHaveBeenCalled()
  })

  test('the workspace cannot issue with an empty mount selection or a short phrase', async () => {
    const { vault, view } = renderFlow('member')
    const issue = vi.spyOn(vault, 'issueEnrollmentCode')
    const settings = view.getByTestId('invite-provider-settings')
    await fireEvent.click(settings)
    await fireEvent.click(
      view.getByTestId('onboard-provider-' + cloudMount().id),
    )
    await fireEvent.click(settings)
    expect(view.queryByTestId('invite-row-recipient')).toBeFalsy()
    const submit = view.getByTestId('onboard-device-submit')
    expect(submit.matches(':disabled')).toBe(true)
    await fireEvent.click(view.getByTestId('onboard-customize-passphrase'))
    await fireEvent.keyDown(view.getByRole('textbox'), { key: 'Enter' })
    await fireEvent.click(settings)
    await fireEvent.click(
      view.getByTestId('onboard-provider-' + cloudMount().id),
    )
    await fireEvent.click(settings)
    const field = view.getByRole('textbox')
    await fireEvent.input(field, { target: { value: 'short' } })
    await fireEvent.keyDown(field, { key: 'Enter' })
    expect(view.getByTestId('onboard-device-submit').matches(':disabled')).toBe(
      true,
    )
    expect(issue).not.toHaveBeenCalled()
    await fireEvent.input(field, { target: { value: 'a valid manual phrase' } })
    expect(view.getByTestId('onboard-device-submit').matches(':disabled')).toBe(
      false,
    )
  })

  test('issues the generated phrase without opening customization and displays it after the link', async () => {
    const { vault, view } = renderFlow('member', true)
    const issue = vi
      .spyOn(vault, 'issueEnrollmentCode')
      .mockImplementation(async ({ passphrase }) => {
        vault.issuedEnrollment = {
          code: 'test-invite',
          passphrase,
          accounts: [],
          providerIds: [cloudMount().id],
        }
        return ok('test-invite')
      })
    await fireEvent.click(view.getByTestId('setup-prepare-invite'))
    expect(
      view
        .getByTestId('onboard-customize-passphrase')
        .getAttribute('aria-expanded'),
    ).toBe('false')
    expect(view.queryByTestId('onboard-passphrase-input')).toBeFalsy()
    expect(view.getByTestId('invite-row-link').nextElementSibling).toBe(
      view.getByTestId('invite-row-passphrase'),
    )
    await fireEvent.click(view.getByTestId('onboard-device-submit'))
    const phrase = await view.findByTestId('onboard-passphrase-display')
    expect(phrase.textContent).toMatch(/^[a-z]+(?:-[a-z]+){3}$/)
    expect(phrase.textContent).toBe(issue.mock.calls[0]?.[0].passphrase)
    expect(view.getByTestId('invite-row-link').nextElementSibling).toBe(
      view.getByTestId('invite-row-passphrase'),
    )
  })

  test('suggests four hyphen-separated words each time and preserves a manual phrase through issuance', async () => {
    const { vault, view } = renderFlow('member', true)
    const suggest = vi.spyOn(vault.keyringControl, 'newPassphrase')
    const issue = vi
      .spyOn(vault, 'issueEnrollmentCode')
      .mockImplementation(async ({ passphrase }) => {
        vault.issuedEnrollment = {
          code: 'test-invite',
          passphrase,
          accounts: [],
          providerIds: [cloudMount().id],
        }
        return ok('test-invite')
      })
    await fireEvent.click(view.getByTestId('setup-prepare-invite'))
    await fireEvent.click(view.getByTestId('onboard-customize-passphrase'))
    const editor = phraseEditor()
    const first = editor.value
    const fourWords = /^[a-z]+(?:-[a-z]+){3}$/
    expect(fourWords.test(first)).toBe(true)
    expect(editor.getAttribute('wrap')).toBe('soft')
    await fireEvent.click(view.getByTestId('onboard-new-passphrase-btn'))
    const second = editor.value
    expect(fourWords.test(second) && second !== first).toBe(true)
    await fireEvent.input(editor, { target: { value: 'two\nlines' } })
    await fireEvent.keyDown(editor, { key: 'Enter' })
    expect(view.getByTestId('onboard-device-submit').matches(':disabled')).toBe(
      true,
    )
    expect(view.getByRole('status').textContent).toBe(
      vault.t(I18N_KEYS.AddDevicePassphraseOneLine),
    )
    expect(issue).not.toHaveBeenCalled()
    const manual = 'M!xed  Case\tLegacy-42'
    await fireEvent.input(editor, { target: { value: manual } })
    await fireEvent.keyDown(editor, { key: 'Enter' })
    const confirmed = await view.findByTestId('onboard-passphrase-display')
    expect(confirmed.textContent === manual).toBe(true)
    await fireEvent.click(view.getByTestId('onboard-clear-code-btn'))
    await fireEvent.click(view.getByTestId('onboard-customize-passphrase'))
    const next = phraseEditor().value
    expect(fourWords.test(next) && next !== first && next !== second).toBe(true)
    expect(suggest).toHaveBeenCalledTimes(3)
  })

  test('copies the editable draft only on request and discards stale feedback', async () => {
    const { vault, view } = renderFlow('member')
    const issue = vi.spyOn(vault, 'issueEnrollmentCode')
    const writeText = vi.fn().mockResolvedValue(true)
    vi.stubGlobal('navigator', { languages: ['en'], clipboard: { writeText } })
    await fireEvent.click(view.getByTestId('onboard-customize-passphrase'))
    const editor = phraseEditor()
    const copy = view.getByTestId('onboard-copy-draft-passphrase')
    expect(writeText).not.toHaveBeenCalled()
    await fireEvent.input(editor, { target: { value: 'Manual  Test-42' } })
    await fireEvent.click(copy)
    expect(writeText).toHaveBeenCalledWith(editor.value)
    expect(copy.textContent).toContain(vault.t(I18N_KEYS.AddDeviceCopied))
    await fireEvent.click(view.getByTestId('onboard-new-passphrase-btn'))
    expect(copy.textContent).not.toContain(vault.t(I18N_KEYS.AddDeviceCopied))
    let release = () => {}
    writeText.mockReturnValueOnce(
      new Promise<void>((resolve) => {
        release = resolve
      }),
    )
    await fireEvent.click(copy)
    const same = editor.value
    await fireEvent.input(editor, { target: { value: 'another manual value' } })
    await fireEvent.input(editor, { target: { value: same } })
    release()
    await tick()
    expect(copy.textContent).not.toContain(vault.t(I18N_KEYS.AddDeviceCopied))
    writeText.mockRejectedValueOnce(new Error('clipboard unavailable'))
    await fireEvent.click(copy)
    expect(document.activeElement).toBe(editor)
    expect(editor.selectionStart).toBe(0)
    expect(editor.selectionEnd).toBe(editor.value.length)
    await fireEvent.click(copy)
    expect(copy.textContent).toContain(vault.t(I18N_KEYS.AddDeviceCopied))
    const toggle = view.getByTestId('onboard-customize-passphrase')
    await fireEvent.click(toggle)
    expect(view.queryByTestId('onboard-passphrase-input')).toBeFalsy()
    await fireEvent.click(toggle)
    expect(
      view.getByTestId('onboard-copy-draft-passphrase').textContent,
    ).not.toContain(vault.t(I18N_KEYS.AddDeviceCopied))
    expect(issue).not.toHaveBeenCalled()
  })

  test('offers manual entry after a generation failure and retains a valid phrase if a reroll fails', async () => {
    const { vault, view } = renderFlow('member', true)
    const fail = () => {
      throw new Error('Random source unavailable')
    }
    const generate = vi
      .spyOn(vault.keyringControl, 'newPassphrase')
      .mockImplementationOnce(fail)
    await fireEvent.click(view.getByTestId('setup-prepare-invite'))
    const editor = phraseEditor()
    const submit = view.getByTestId('onboard-device-submit')
    const regenerate = view.getByTestId('onboard-new-passphrase-btn')
    const failure = vault.t(I18N_KEYS.AddDevicePassphraseGenerationFailed)
    expect(editor.value.length).toBe(0)
    expect(submit.matches(':disabled')).toBe(true)
    expect(view.getByRole('status').textContent).toBe(failure)
    const manual = 'temporary  Manual-42'
    await fireEvent.input(editor, { target: { value: manual } })
    expect(submit.matches(':disabled')).toBe(false)
    generate.mockImplementationOnce(fail)
    await fireEvent.click(regenerate)
    expect(editor.value === manual).toBe(true)
    expect(view.getByRole('status').textContent).toBe(failure)
    expect(submit.matches(':disabled')).toBe(false)
    await fireEvent.click(regenerate)
    expect(editor.value !== manual && editor.value.length > 0).toBe(true)
    expect(view.queryByRole('status')).toBeFalsy()
  })

  test('Drive defaults to a passphrase and keeps links behind an explicit choice', async () => {
    const mount = ProviderRowFixture.googleDrive(ProviderRowFixture.unscoped('drive'))
    const list = vi.spyOn(authorizedAccountsClient, 'list')
    const add = vi.spyOn(authorizedAccountsClient, 'add')
    const { vault, view } = renderFlow('member', true, mount)
    const issue = vi.spyOn(KeyringEnrollmentIssue.prototype, 'issueDriveInvite')
      .mockResolvedValueOnce(err(new EnrollmentIssueFailure(EnrollmentIssueRejection.ProviderNotMount)))
      .mockImplementationOnce(async () => {
        vault.issuedEnrollment = {
          code: 'private-example',
          passphrase: 'example generated phrase',
          driveAccount: 'owner@example.test',
          cleanupWarning: true,
          accounts: [{ service: 'google-drive', email: 'owner@example.test' }],
          providerIds: [mount.id],
        }
        return ok('private-example')
      })
    expect(view.queryByTestId('guided-account-picker')).toBeFalsy()
    expect(view.queryByTestId('onboard-customize-passphrase')).toBeFalsy()
    expect(view.getByTestId('drive-invite-options').textContent).toContain(
      vault.t(I18N_KEYS.AddDeviceDriveReplacement),
    )
    const submit = view.getByTestId('drive-add-my-device')
    await fireEvent.click(submit)
    expect(await view.findByTestId('onboard-error')).toBeTruthy()
    expect(view.queryByTestId('onboard-enrollment-result')).toBeFalsy()
    await fireEvent.click(submit)
    expect(issue).toHaveBeenCalledWith(mount.id)
    expect((await view.findByTestId('onboard-passphrase-display')).textContent).toBe(
      'example generated phrase',
    )
    expect(view.getByTestId('drive-cleanup-warning').textContent).toContain(
      vault.t(I18N_KEYS.AddDeviceDriveCleanupWarning),
    )
    expect(view.queryByTestId('enrollment-qr')).toBeFalsy()
    expect(view.queryByTestId('onboarding-link-url')).toBeFalsy()
    expect(view.queryByTestId('copy-onboard-link-btn')).toBeFalsy()
    await fireEvent.click(view.getByTestId('issued-other-ways'))
    expect(view.getByTestId('enrollment-qr')).toBeTruthy()
    expect(view.getByTestId('copy-onboard-link-btn')).toBeTruthy()
    expect(list).not.toHaveBeenCalled()
    expect(add).not.toHaveBeenCalled()
  })

  test('missing Drive authorization stops private issuance before publication', async () => {
    const mount = ProviderRowFixture.googleDrive(ProviderRowFixture.unscoped('drive'))
    const { vault, view } = renderFlow('member', true, mount)
    vault.openManager(new NookVaultManager())
    const access = vi.spyOn(authorizedAccountsClient, 'access').mockResolvedValue(
      err(new AuthorizedAccountsFailure(AuthorizedAccountsFailureKind.SignInRequired)),
    )
    const sync = vi.spyOn(vault.keyringControl, 'syncWithMounts')
    const issue = vi.spyOn(vault.keyringControl, 'issueDriveInvite')
    await fireEvent.click(view.getByTestId('drive-add-my-device'))
    expect((await view.findByTestId('onboard-error')).textContent).toContain(
      vault.t(I18N_KEYS.AuthorizedAccountsSignInRequired),
    )
    expect(access).toHaveBeenCalledOnce()
    expect(sync).not.toHaveBeenCalled()
    expect(issue).not.toHaveBeenCalled()
    expect(vault.issuedEnrollment).toBe(false)
    expect(vault.isInviteBusy).toBe(false)
    expect(view.queryByTestId('onboarding-link-url')).toBeFalsy()
  })

  test('requires a current writable account before generating a guided shared invite', async () => {
    const owner = 'owner@example.test'
    const reader = 'reader@example.test'
    const mount = ProviderRowFixture.googleDrive(
      ProviderRowFixture.unscoped('drive'),
    )
    vi.spyOn(authorizedAccountsClient, 'access').mockResolvedValue(
      ok({
        source: AuthorizedAccountsSource.GoogleDrive,
        folderId: 'test-folder',
        accessToken: 'test-token',
        accountHint: owner,
      }),
    )
    vi.spyOn(authorizedAccountsClient, 'list').mockResolvedValue(
      ok({
        accounts: [
          { accessId: '1', email: owner, role: 'owner', status: 'active' },
          { accessId: '2', email: reader, role: 'reader', status: 'active' },
        ],
      }),
    )
    const { view } = renderFlow('member', true, mount)
    await fireEvent.click(view.getByTestId('drive-other-ways'))
    expect(view.getByTestId('guided-account-picker')).toBeTruthy()
    expect(view.queryByTestId('onboard-passphrase-input')).toBeFalsy()
    const radio = await view.findByRole('radio', { name: owner })
    expect(radio.matches(':checked')).toBe(false)
    expect(view.queryByTestId('onboard-device-submit')).toBeFalsy()
    expect(
      view
        .getByTestId('authorized-account-pick-' + reader)
        .hasAttribute('disabled'),
    ).toBe(true)
    expect(view.queryByTestId('authorized-accounts-manage-link')).toBeFalsy()
    expect(view.queryByTestId('authorized-accounts-refresh')).toBeFalsy()
    await fireEvent.click(radio)
    expect(radio.matches(':checked')).toBe(true)
    expect(
      view.getByTestId('onboard-device-submit').hasAttribute('disabled'),
    ).toBe(false)
  })

  test('adds another account from the guided recipient step and picks it for the invite', async () => {
    const owner = 'owner@example.test'
    const partner = 'partner@example.test'
    const mount = ProviderRowFixture.googleDrive(
      ProviderRowFixture.unscoped('drive'),
    )
    const access = {
      source: AuthorizedAccountsSource.GoogleDrive,
      folderId: 'test-folder',
      accessToken: 'test-token',
      accountHint: owner,
    } as const
    vi.spyOn(authorizedAccountsClient, 'access').mockResolvedValue(ok(access))
    vi.spyOn(authorizedAccountsClient, 'list').mockResolvedValue(
      ok({
        accounts: [
          { accessId: '1', email: owner, role: 'owner', status: 'active' },
        ],
      }),
    )
    const add = vi.spyOn(authorizedAccountsClient, 'add').mockResolvedValue(
      ok({
        access,
        accounts: {
          accounts: [
            { accessId: '1', email: owner, role: 'owner', status: 'active' },
            {
              accessId: '2',
              email: partner,
              role: 'writer',
              status: 'invited',
            },
          ],
        },
        tokens: {
          accessToken: 'shared-token',
          expiresAt: '2030-01-01T00:00:00.000Z',
        },
      }),
    )
    vi.spyOn(
      VaultOAuthActions.prototype,
      'adoptGoogleProviderTokens',
    ).mockResolvedValue(ok(OAuthOperationOutcome.GoogleTokensApplied))
    const { view } = renderFlow('member', true, mount)
    await fireEvent.click(view.getByTestId('drive-share-person'))
    await fireEvent.click(
      await view.findByTestId('authorized-accounts-add-open'),
    )
    expect(view.getByTestId('authorized-accounts-share-hint')).toBeTruthy()
    const email = view.getByTestId('authorized-account-email-input')
    expect(document.activeElement).toBe(email)
    await fireEvent.keyDown(email, { key: 'Escape' })
    expect(view.queryByTestId('authorized-account-email-input')).toBeFalsy()
    await fireEvent.click(view.getByTestId('authorized-accounts-add-open'))
    await fireEvent.input(view.getByTestId('authorized-account-email-input'), {
      target: { value: 'OWNER@example.test' },
    })
    await fireEvent.click(view.getByTestId('authorized-account-add-btn'))
    expect(view.queryByTestId('drive-share-review')).toBeFalsy()
    expect(add).not.toHaveBeenCalled()
    await fireEvent.input(view.getByTestId('authorized-account-email-input'), {
      target: { value: partner },
    })
    await fireEvent.keyDown(
      view.getByTestId('authorized-account-email-input'),
      {
        key: 'Enter',
      },
    )
    expect(add).not.toHaveBeenCalled()
    expect(view.getByTestId('drive-share-review').textContent).toContain(partner)
    await fireEvent.click(view.getByTestId('drive-share-cancel'))
    expect(add).not.toHaveBeenCalled()
    await fireEvent.click(view.getByTestId('authorized-account-add-btn'))
    await fireEvent.click(view.getByTestId('drive-share-confirm'))
    expect(add).toHaveBeenCalledWith({ access, email: partner })
    const picked = await view.findByRole('radio', { name: partner })
    expect(picked.matches(':checked')).toBe(true)
    expect(view.queryByTestId('authorized-account-email-input')).toBeFalsy()
    expect(
      view.getByTestId('onboard-device-submit').hasAttribute('disabled'),
    ).toBe(false)
  })

  test('the named panel retains its account and passphrase in place when a retry issues a link', async () => {
    const mount = ProviderRowFixture.googleDrive(
      ProviderRowFixture.unscoped('drive'),
    )
    const owner = 'owner@example.test'
    const writer = 'writer@example.test'
    vi.spyOn(authorizedAccountsClient, 'access').mockResolvedValue(
      ok({
        source: AuthorizedAccountsSource.GoogleDrive,
        folderId: 'test-folder',
        accessToken: 'test-token',
        accountHint: owner,
      }),
    )
    const list = vi.spyOn(authorizedAccountsClient, 'list').mockResolvedValue(
      ok({
        accounts: [
          { accessId: '1', email: owner, role: 'owner', status: 'active' },
          { accessId: '2', email: writer, role: 'writer', status: 'active' },
        ],
      }),
    )
    const { vault, view } = renderFlow('member', true, mount)
    const issue = vi
      .spyOn(vault, 'issueEnrollmentCode')
      .mockResolvedValueOnce(
        err(
          new EnrollmentIssueFailure(EnrollmentIssueRejection.ProviderNotMount),
        ),
      )
    const heading = view.getByTestId('onboard-settings-heading')
    const panel = view.getByTestId('onboard-device-panel')
    function expectProgress(current: string) {
      const rows = panel.querySelectorAll('ol > li[data-state]')
      expect(rows).toHaveLength(3)
      expect(panel.querySelectorAll('[aria-current="step"]')).toHaveLength(1)
      expect(panel.querySelector('[aria-current="step"]')).toBe(
        view.getByTestId('invite-row-' + current),
      )
    }
    await fireEvent.click(view.getByTestId('drive-share-person'))
    expectProgress('recipient')
    const preview = within(view.getByTestId('invite-row-link')).getByRole(
      'heading',
    ).textContent
    const picker = view.getByTestId('guided-account-picker')
    expect(view.queryByTestId('onboard-passphrase-input')).toBeFalsy()
    expect((await view.findByRole('radio', { name: owner })).matches(':disabled')).toBe(true)
    await fireEvent.click(view.getByRole('radio', { name: writer }))
    expect(view.queryByTestId('onboard-device-submit')).toBeFalsy()
    await fireEvent.click(view.getByTestId('drive-share-confirm'))
    await fireEvent.click(view.getByTestId('onboard-customize-passphrase'))
    const phrase = view.getByTestId('onboard-passphrase-input')
    expectProgress('link')
    await fireEvent.input(phrase, { target: { value: 'example phrase' } })
    await fireEvent.click(view.getByTestId('onboard-device-submit'))
    expect(await view.findByTestId('onboard-error')).toBeTruthy()
    expect(view.queryByTestId('onboard-enrollment-result')).toBeFalsy()
    expect(view.getByDisplayValue('example phrase')).toBeTruthy()
    if (mount.provider.type !== 'oauth-file')
      throw new Error('Expected an OAuth file mount')
    vault.keyringControl.mounts = [
      { ...mount, provider: { ...mount.provider } },
    ]
    await tick()
    expect(list).toHaveBeenCalledOnce()
    expect(view.getByRole('radio', { name: writer }).matches(':checked')).toBe(
      true,
    )
    let release = () => {}
    issue.mockImplementationOnce(async ({ providers, passphrase }) => {
      expect(providers).toMatchObject([
        { kind: InviteProviderChoiceKind.Shared, joiner: { email: writer } },
      ])
      await new Promise<void>((resolve) => {
        release = resolve
      })
      vault.issuedEnrollment = {
        code: 'test-invite',
        passphrase,
        providerIds: [mount.id],
        accounts: [{ service: 'google-drive', email: writer }],
      }
      return ok('test-invite')
    })
    await fireEvent.click(view.getByTestId('onboard-device-submit'))
    expect(picker.hasAttribute('disabled')).toBe(true)
    expect(
      view.getByTestId('onboard-passphrase-input').matches(':disabled'),
    ).toBe(true)
    expect(
      view.getByTestId('onboard-new-passphrase-btn').hasAttribute('disabled'),
    ).toBe(true)
    release()
    const receipt = await view.findByTestId('onboard-enrollment-result')
    expect(view.getByTestId('onboard-settings-heading')).toBe(heading)
    expect(view.getByTestId('onboard-device-panel')).toBe(panel)
    const account = within(receipt).getByTestId('onboard-issued-account')
    expect(account.textContent).toContain(writer)
    const sharing = within(receipt).getByTestId('invite-row-link')
    expectProgress('link')
    expect(preview).toBe(vault.t(I18N_KEYS.AddDeviceSharingPreview))
    expect(within(sharing).getByRole('heading').textContent).toBe(
      vault.t(I18N_KEYS.AddDeviceOpenTitle),
    )
    expect(sharing.querySelector('.marker')?.textContent).toBe('2')
    const words = within(receipt).getByTestId('invite-row-passphrase')
    expect(sharing.getAttribute('aria-current')).toBe('step')
    expect(document.activeElement).toBe(
      within(sharing).getByTestId('onboard-receipt-heading'),
    )
    expect(sharing.nextElementSibling).toBe(words)
    expect(words.querySelector('.marker')?.textContent).toBe('3')
    expect(
      within(words).getByTestId('onboard-passphrase-display').textContent,
    ).toBe('example phrase')
    expect(
      within(words).getByTestId('onboard-copy-passphrase-btn'),
    ).toBeTruthy()
    expect(words.getAttribute('data-state')).toBe('ready')
    expect(sharing.getAttribute('aria-current')).toBe('step')
    expect(view.queryByTestId('onboard-passphrase-input')).toBeFalsy()
    expect(view.getAllByText('example phrase')).toHaveLength(1)
    expect(receipt.querySelector('a[href]')).toBeFalsy()
    await fireEvent.click(view.getByTestId('onboard-clear-code-btn'))
    expect(view.queryByTestId('onboard-enrollment-result')).toBeFalsy()
    expect(view.getByTestId('drive-add-my-device')).toBeTruthy()
    expect(view.queryByTestId('onboard-device-submit')).toBeFalsy()
    expect(document.activeElement).toBe(heading)
  })

  test.each(['drive-other-ways', 'drive-share-person'])(
    '%s cannot select a writer when the signed-in identity is missing',
    async (mode) => {
      const mount = ProviderRowFixture.googleDrive(ProviderRowFixture.unscoped('drive'))
      vi.spyOn(authorizedAccountsClient, 'access').mockResolvedValue(
        ok({
          source: AuthorizedAccountsSource.GoogleDrive,
          folderId: 'folder',
          accessToken: 'test-token',
          accountHint: '',
        }),
      )
      const email = 'person@example.test'
      vi.spyOn(authorizedAccountsClient, 'list').mockResolvedValue(
        ok({ accounts: [{ accessId: '1', email, role: 'writer', status: 'active' }] }),
      )
      const { view } = renderFlow('member', true, mount)
      await fireEvent.click(view.getByTestId(mode))
      expect((await view.findByRole('radio', { name: email })).matches(':disabled')).toBe(true)
      expect(view.queryByTestId('onboard-device-submit')).toBeFalsy()
      expect(view.getByTestId('drive-identity-required')).toBeTruthy()
      expect(view.queryByTestId('authorized-accounts-add-open')).toBeFalsy()
      expect(view.queryByTestId('drive-share-confirm')).toBeFalsy()
    },
  )

  test('a list without an eligible account explains the required access without an account detour in setup', async () => {
    const reader = 'reader@example.test'
    const mount = ProviderRowFixture.googleDrive(
      ProviderRowFixture.unscoped('drive'),
    )
    vi.spyOn(authorizedAccountsClient, 'access').mockResolvedValue(
      ok({
        source: AuthorizedAccountsSource.GoogleDrive,
        folderId: 'test-folder',
        accessToken: 'test-token',
        accountHint: reader,
      }),
    )
    const list = vi.spyOn(authorizedAccountsClient, 'list').mockResolvedValue(
      ok({
        accounts: [
          {
            accessId: 'read',
            email: reader,
            role: 'reader',
            status: 'active',
          },
        ],
      }),
    )
    list.mockResolvedValueOnce(
      err(new AuthorizedAccountsFailure(AuthorizedAccountsFailureKind.Load)),
    )
    const { view } = renderFlow('member', true, mount)
    await fireEvent.click(view.getByTestId('drive-share-person'))
    expect(await view.findByTestId('authorized-accounts-error')).toBeTruthy()
    await fireEvent.click(view.getByTestId('authorized-accounts-retry'))
    expect(
      await view.findByTestId('authorized-accounts-access-needed'),
    ).toBeTruthy()
    expect(view.queryByTestId('authorized-accounts-retry')).toBeFalsy()
    expect(
      view
        .getByRole('radio', { name: /reader@example/ })
        .hasAttribute('disabled'),
    ).toBe(true)
    expect(view.queryByTestId('onboard-device-submit')).toBeFalsy()
    expect(view.queryByTestId('authorized-accounts-manage-link')).toBeFalsy()
    expect(view.queryByTestId('onboard-device-submit')).toBeFalsy()
  })

  test('leaving the issuer cannot restore a late invitation receipt', async () => {
    const { vault, view } = renderFlow('member')
    vault.openManager(new NookVaultManager())
    vi.spyOn(vault.keyringControl, 'syncWithMounts').mockResolvedValue(
      ok(KeyringActionOutcome.Completed),
    )
    const issue = vi
      .spyOn(vault.keyringControl, 'issueInvite')
      .mockImplementation(async () => {
        view.unmount()
        return ok('late-code')
      })
    const request: Parameters<typeof vault.issueEnrollmentCode>[0] = {
      passphrase: 'separate phrase',
      providers: [
        {
          kind: InviteProviderChoiceKind.Personal,
          providerId: cloudMount().id,
          credential: InviteProviderChoices.INVITER,
        },
      ],
    }
    const result = await vault.issueEnrollmentCode(request)
    expect(issue).toHaveBeenCalledOnce()
    expect(result.isErr()).toBe(true)
    expect(vault.issuedEnrollment).toBe(false)
  })

  test('Done discards the entire receipt before returning to the vault', async () => {
    const { vault, view } = renderFlow('member')
    vault.issuedEnrollment = {
      code: 'x'.repeat(3000),
      passphrase: 'one-time phrase',
      providerIds: [cloudMount().id],
      accounts: [],
    }
    await fireEvent.click(await view.findByTestId('add-device-done'))
    expect(vault.issuedEnrollment).toBe(false)
  })

  test('the guided receipt offers one Done action to leave its handoff', async () => {
    const { vault, view } = renderFlow('member', true)
    vault.issuedEnrollment = {
      code: 'x'.repeat(3000),
      passphrase: 'one-time phrase',
      providerIds: [cloudMount().id],
      accounts: [],
    }
    expect(await view.findByTestId('onboard-enrollment-result')).toBeTruthy()
    expect(view.getAllByTestId('add-device-done')).toHaveLength(1)
    expect(view.queryByTestId('add-device-skip')).toBeFalsy()
    expect(view.queryByTestId('setup-open-vault')).toBeFalsy()
  })

  test('shows a failure on the page', () => {
    const vault = VaultStateTestFixture.create()
    vault.errorMsg = 'Could not load the keyring.'
    vi.spyOn(vault.keyringControl, 'followOpenVault').mockResolvedValue(
      ok(KeyringActionOutcome.Completed),
    )
    render(AddDeviceFlow, {
      vault,
      keyringName: KEYRING,
      vaultName: 'Work vault',
      onBack: vi.fn(),
      onOpenSync: vi.fn(),
      onManageAccounts: vi.fn(),
    })

    expect(screen.queryAllByTestId('setup-guide')).toHaveLength(0)
    expect(screen.getByTestId('add-device-back')).toBeTruthy()
    expect(screen.getByTestId('add-device-error').textContent).toContain(
      'Could not load the keyring.',
    )
  })
})

test('skipping an adopted keyring invitation leaves setup for the dashboard', async () => {
  const vault = VaultStateTestFixture.create()
  const mount = cloudMount()
  const member = snapshot('member')
  const origin = window.location.href
  vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
  vault.keyringControl.view = {
    kind: KeyringControlViewKind.Ready,
    snapshot: member,
  }
  vault.keyringControl.mounts = [mount]
  const step: GuidedKeyringInvite = {
    phase: GuidedKeyringInvitePhase.Ready,
    keyringId: member.keyringId,
    label: member.keyringLabel,
    mountId: mount.id,
    failure: '',
    epoch: vault.sessionEpoch,
    origin,
    cloud: false,
    switchKeyring: false,
    restoreOnly: false,
  }
  vault.guidedKeyringInvite = step
  const issue = vi.spyOn(vault, 'issueEnrollmentCode')
  const view = render(GuidedKeyringInviteStep, { vault, step })
  const skip = view.getByTestId('add-device-skip')
  expect(skip.textContent).toContain(
    vault.t(I18N_KEYS.AddDeviceSkipToDashboard),
  )
  expect(view.queryByTestId('add-device-back')).toBeFalsy()
  try {
    await fireEvent.click(skip)
    expect(vault.guidedKeyringInvite).toBe(false)
    expect(window.location.pathname).toBe('/identities')
    expect(issue).not.toHaveBeenCalled()
    expect(vault.isAuthenticated).toBe(false)
  } finally {
    window.history.replaceState({}, '', origin)
  }
})

test('reports the selected keyring operation and leaves failed or invalid scopes actionable', async () => {
  const vault = VaultStateTestFixture.create()
  const step: GuidedKeyringInvite = {
    phase: GuidedKeyringInvitePhase.Opening,
    keyringId: 'idn_test',
    label: '',
    mountId: '',
    failure: '',
    epoch: vault.sessionEpoch,
    origin: window.location.href,
    cloud: false,
    switchKeyring: false,
    restoreOnly: false,
  }
  const view = render(GuidedKeyringInviteStep, { vault, step })
  const phases = [
    [GuidedKeyringInvitePhase.Opening, I18N_KEYS.CloudInventoryOpeningKeyring],
    [
      GuidedKeyringInvitePhase.VerifyingPasskey,
      I18N_KEYS.DeviceProtectionAuthorizing,
    ],
    [
      GuidedKeyringInvitePhase.Connecting,
      I18N_KEYS.CloudInventoryConnectingKeyring,
    ],
    [
      GuidedKeyringInvitePhase.Preparing,
      I18N_KEYS.CloudInventoryPreparingInvite,
    ],
  ] as const
  for (const [phase, key] of phases) {
    await view.rerender({ step: { ...step, phase } })
    expect(view.getByRole('status').textContent?.trim()).toBe(vault.t(key))
    expect(
      view.getByTestId('guided-keyring-invite-back').hasAttribute('disabled'),
    ).toBe(true)
    expect(view.queryByTestId('onboard-device-submit')).toBeFalsy()
  }
  await view.rerender({
    step: {
      ...step,
      phase: GuidedKeyringInvitePhase.Failed,
      failure: 'Cloud unavailable',
    },
  })
  expect(view.getByRole('alert').textContent).toBe('Cloud unavailable')
  expect(
    view.getByTestId('guided-keyring-invite-retry').hasAttribute('disabled'),
  ).toBe(false)
  await view.rerender({
    step: { ...step, phase: GuidedKeyringInvitePhase.Ready },
  })
  expect(view.queryByRole('status')).toBeFalsy()
  expect(view.getByRole('alert').textContent).toBe(
    vault.t(I18N_KEYS.CloudInventoryReselectKeyring),
  )
  expect(
    view.getByTestId('guided-keyring-invite-back').hasAttribute('disabled'),
  ).toBe(false)
  expect(view.queryByTestId('onboard-device-submit')).toBeFalsy()
})
