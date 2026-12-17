import { DiagramLocation } from '../../fixtures/diagram-location'
import { fireEvent, render, waitFor, within } from '@testing-library/svelte'
import type { ComponentProps } from 'svelte'
import { describe, expect, test, vi } from 'vitest'
import { tick } from 'svelte'
import {
  DeviceProtectionStatus,
  get_translation_catalog,
  NookVaultManager,
} from '$app-wasm'
import { ok } from 'neverthrow'
import {
  browserDataLifecycle,
  LocalBrowserDataDeletionOutcome,
  LocalDataRecoverySupportOutcome,
  NookDatabaseCleanupOutcome,
} from '$lib/runtime/browser-data'
import { ProviderSetupKinds } from '$lib/vault/provider-setup-kinds'
import {
  EnrollmentCloudAccess,
  EnrollmentPresentation,
} from '$lib/components/join/enrollment-presentation'
import {
  KeyringDirectoryLoadKind,
  KeyringDirectorySelectionKind,
} from '$lib/components/devices-access/keyring-directory-view'
import type { VaultState } from '$lib/vault.svelte'
import { en as enLocale, ru as ruLocale } from '../../fixtures/locales'
import {
  FirstRunExtensionStage,
  FirstRunStage,
  WorkspaceSection,
} from '$lib/vault/state/ui.svelte'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import VaultAccessGate from '../../../../nook-web-shared/src/vault-app/lib/components/app/VaultAccessGate.svelte'

function gate(
  vault: VaultState,
  showAccessGate: boolean,
  showPasskeyOverlay = false,
) {
  const props = {
    vault,
    showAccessGate,
    existingVaultNeedsDeviceUnlock: false,
    showPasskeyOverlay,
    sentinelInvitationRequest: '',
    sentinelParticipantResponsePending: false,
    sentinelParticipantResponse: '',
    sentinelOnboardingPackage: '',
    onUnlock: vi.fn(async () => {}),
    onUnlockOnCard: vi.fn(async () => {}),
    onUseEnrollmentCode: vi.fn(async () => {}),
    onAcceptSentinelOnboardingPackage: vi.fn(async () => {}),
    onSentinelUnlocked: vi.fn(async () => {}),
    onCreateDeviceVault: vi.fn(async () => {}),
    onStartSentinelGenesis: vi.fn(async () => false),
    onCreateSentinelParticipantKey: vi.fn(async () => {
      throw new Error('Not used in startup failure presentation')
    }),
    onCreateSentinelParticipantResponse: vi.fn(async () => {
      throw new Error('Not used in startup failure presentation')
    }),
    onDismissPasskey: vi.fn(),
  } satisfies ComponentProps<typeof VaultAccessGate>
  return render(VaultAccessGate, props)
}

describe('vault access gate', () => {
  test.each([
    { code: 'en', locale: enLocale },
    { code: 'ru', locale: ruLocale },
  ])(
    'storage choices let a protected browser discover before naming',
    async ({ code, locale }) => {
      const vault = VaultStateTestFixture.create()
      vault.translations = get_translation_catalog(code)
      vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
      vault.firstRun = FirstRunStage.Storage
      vault.isInitializing = false
      const create = vi.spyOn(vault, 'createLocalVaultWithDeviceKeys')
      const view = gate(vault, true)
      function expectCurrent(target: DiagramLocation) {
        const diagram = view.getByTestId('setup-diagram')
        const current = diagram.querySelectorAll(
          '.location[aria-current="step"]',
        )
        expect(current).toHaveLength(1)
        expect(current[0]).toBe(diagram.querySelector('.location.' + target))
      }
      expectCurrent(DiagramLocation.Device)
      expect(
        view.getByRole('heading', { name: locale.first_run.extension_title }),
      ).toBeTruthy()
      await fireEvent.click(view.getByTestId('setup-extension-continue'))
      expectCurrent(DiagramLocation.Cloud)
      expect(
        view.getByText(locale.first_run.guide.discover_benefit),
      ).toBeTruthy()
      expect(view.queryByRole('textbox')).toBeFalsy()
      await fireEvent.click(view.getByTestId('setup-open-vault'))
      expect(view.getByDisplayValue('citadel')).toBeTruthy()
      expectCurrent(DiagramLocation.Device)
      await fireEvent.click(view.getByTestId('setup-local-back'))
      expect(document.activeElement).toBe(view.getByTestId('setup-open-vault'))
      expectCurrent(DiagramLocation.Cloud)
      await fireEvent.click(view.getByTestId('setup-start-cloud'))
      expect(vault.firstRun).toBe(FirstRunStage.Discover)
      expect(view.getByTestId('setup-cloud-overview')).toBeTruthy()
      expectCurrent(DiagramLocation.Cloud)
      await fireEvent.click(view.getByTestId('setup-back-to-ready'))
      expect(vault.firstRun).toBe(FirstRunStage.Storage)
      expect(view.getByTestId('first-run-storage-step')).toBeTruthy()
      expect(document.activeElement).toBe(view.getByTestId('setup-start-cloud'))
      expect(create).not.toHaveBeenCalled()
    },
  )

  test.each([
    { change: 'Back', expected: 'My Draft' },
    { change: 'another device key', expected: 'citadel' },
    { change: 'another session', expected: 'citadel' },
    { change: 'choosing cloud', expected: 'citadel' },
  ])('local vault name after $change', async ({ change, expected }) => {
    const vault = VaultStateTestFixture.create()
    vault.translations = JSON.stringify(enLocale)
    vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
    vault.firstRun = FirstRunStage.Storage
    vault.firstRunExtension = FirstRunExtensionStage.Passed
    vault.isInitializing = false
    const view = gate(vault, true)
    const local = () => fireEvent.click(view.getByTestId('setup-open-vault'))
    await local()
    await fireEvent.input(view.getByRole('textbox'), {
      target: { value: 'My Draft' },
    })
    await fireEvent.click(view.getByTestId('setup-local-back'))
    if (change === 'another device key') vault.deviceId = 'different-device'
    if (change === 'another session') vault.sessionEpoch += 1
    if (change === 'choosing cloud') {
      await fireEvent.click(view.getByTestId('setup-start-cloud'))
      vault.firstRun = FirstRunStage.Storage
    }
    await tick()
    await local()
    expect(view.getByDisplayValue(expected)).toBeTruthy()
  })

  test.each(['session', 'workspace', 'route', 'lock'] as const)(
    'drops protected welcome after a %s change',
    async (change) => {
      const vault = VaultStateTestFixture.create()
      vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
      vault.isInitializing = false
      vault.workspaceSection = WorkspaceSection.Setup
      vault.firstRun = FirstRunStage.Storage
      const view = gate(vault, true)
      await fireEvent.click(view.getByTestId('setup-local-back'))
      expect(vault.firstRun).toBe(FirstRunStage.Welcome)
      if (change === 'session') vault.sessionEpoch += 1
      if (change === 'route') await view.rerender({ setupRoute: true })
      if (change === 'workspace')
        vault.workspaceSection = WorkspaceSection.Keyrings
      if (change === 'lock')
        vault.deviceProtectionStatus = DeviceProtectionStatus.Passkey
      await tick()
      expect(vault.firstRun).toBe(FirstRunStage.Off)
      expect(view.queryByTestId('first-run-create-keyring-btn')).toBeFalsy()
    },
  )

  test('keeps the first vault form while an unlocked manager is still saving it', () => {
    const vault = VaultStateTestFixture.create()
    vault.firstRun = FirstRunStage.Vault
    vault.isAuthenticated = true
    vault.isVerifying = true
    const view = gate(vault, true)

    expect(view.queryByTestId('first-run-vault-step')).toBeTruthy()
    expect(
      view
        .getByTestId('login-create-device-vault-btn')
        .hasAttribute('disabled'),
    ).toBe(true)
  })

  test.each([enLocale, ruLocale])(
    'keeps protection in step one and lets the user go back before creating a vault',
    async (locale) => {
      const vault = VaultStateTestFixture.create()
      vault.translations = JSON.stringify(locale)
      vault.deviceProtectionStatus = DeviceProtectionStatus.Missing
      vault.firstRun = FirstRunStage.Protect
      const view = gate(vault, true, true)

      const progress = within(
        view.getByRole('list', { name: locale.first_run.guide.progress }),
      )
      expect(progress.getAllByRole('listitem')).toHaveLength(3)
      expect(
        progress
          .getByText(locale.first_run.guide.local_access)
          .closest('li')
          ?.getAttribute('aria-current'),
      ).toBe('step')
      const step = within(
        view.getByRole('region', { name: locale.first_run.protect_title }),
      )
      expect(step.getByTestId('device-protection-gate')).toBeTruthy()
      expect(
        view
          .getByTestId('setup-diagram')
          .querySelector('.location.source[aria-current="step"]'),
      ).toBeTruthy()
      const purpose = locale.first_run.guide.protect_purpose
      expect(step.getByText(purpose)).toBeTruthy()
      expect(step.queryByRole('img', { name: purpose })).toBeFalsy()
      await fireEvent.click(
        within(view.getByTestId('setup-navigation')).getByRole('button', {
          name: locale.common.back,
        }),
      )
      expect(vault.firstRun).toBe(FirstRunStage.Off)
      expect(view.queryAllByTestId('first-run-protect-step')).toHaveLength(0)
    },
  )

  test.each([
    enLocale.device_protection.not_found_title,
    enLocale.device_protection.passkey_create_not_allowed,
  ])(
    'presents a protection error once beside the controls and clears it on Back',
    async (error) => {
      const vault = VaultStateTestFixture.create()
      vault.translations = JSON.stringify(enLocale)
      vault.deviceProtectionStatus = DeviceProtectionStatus.Missing
      vault.firstRun = FirstRunStage.Protect
      const view = gate(vault, true, true)
      vault.errorMsg = error
      await tick()

      const alert = view.getByRole('alert')
      expect(alert).toBe(view.getByTestId('device-protection-error'))
      expect(alert.textContent).toContain(error)
      await fireEvent.click(view.getByTestId('first-run-back'))
      expect(view.queryByRole('alert')).toBeFalsy()
      expect(vault.errorMsg).toBe('')
    },
  )

  test.each([
    {
      protection: DeviceProtectionStatus.Missing,
      next: 'receiver-protect-device',
    },
    {
      protection: DeviceProtectionStatus.Unlocked,
      next: 'enrollment-password-input',
    },
  ])(
    'accepted manual invitations focus $next; a malformed link stays in its field',
    async ({ protection, next }) => {
      const vault = VaultStateTestFixture.create()
      vault.translations = JSON.stringify(enLocale)
      vault.isInitializing = false
      vault.providersLoaded = true
      vault.deviceProtectionStatus = protection
      vault.keyringDirectory = {
        kind: KeyringDirectoryLoadKind.Ready,
        view: {
          selection: { kind: KeyringDirectorySelectionKind.Empty },
          keyrings: [],
        },
      }
      vi.spyOn(vault, 'showLoginVaultPicker', 'get').mockReturnValue(false)
      const valid = vi
        .spyOn(EnrollmentPresentation, 'valid')
        .mockImplementation((code) => code === 'fixture-envelope')
      try {
        const view = gate(vault, true)
        await fireEvent.click(await view.findByTestId('welcome-returning'))
        await fireEvent.click(await view.findByTestId('login-join-keyring-btn'))
        const field = view.getByTestId('enrollment-code-input')
        await fireEvent.input(field, { target: { value: 'unrecognized' } })
        await fireEvent.click(view.getByTestId('submit-enrollment-code-btn'))
        expect(field.getAttribute('aria-invalid')).toBe('true')
        const described = field.getAttribute('aria-describedby')
        if (!described) throw new Error('Invalid link lacks a description')
        expect(document.getElementById(described)?.textContent).toBe(
          enLocale.receiver.unavailable_hint,
        )
        expect(document.activeElement).toBe(field)
        await fireEvent.input(field, {
          target: { value: 'https://localhost/app/#enroll=fixture-envelope' },
        })
        await fireEvent.click(view.getByTestId('submit-enrollment-code-btn'))
        await waitFor(() =>
          expect(document.activeElement).toBe(view.getByTestId(next)),
        )
      } finally {
        valid.mockRestore()
      }
    },
  )

  test('a terminal signed response focuses the unavailable heading after the admission form is replaced', async () => {
    const vault = VaultStateTestFixture.create()
    vault.translations = JSON.stringify(enLocale)
    vault.isInitializing = false
    vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
    vault.enrollmentFromUrlPending = true
    vault.prefillEnrollmentCode = 'fixture-envelope'
    const valid = vi
      .spyOn(EnrollmentPresentation, 'valid')
      .mockReturnValue(true)
    const inspect = vi.spyOn(EnrollmentPresentation, 'open').mockReturnValue(
      ok([
        {
          kind: ProviderSetupKinds.S3,
          access: EnrollmentCloudAccess.Included,
        },
      ]),
    )
    try {
      const view = gate(vault, true)
      const redeem = vi.fn(async () => {
        vault.prefillEnrollmentCode = ''
        vault.errorMsg = enLocale.join.invite_expired
      })
      await view.rerender({ onUseEnrollmentCode: redeem })
      await fireEvent.input(view.getByTestId('enrollment-password-input'), {
        target: { value: 'fixture words' },
      })
      await fireEvent.click(view.getByTestId('submit-enrollment-code-btn'))
      await view.findByTestId('receiver-connect-cloud')
      await fireEvent.click(view.getByTestId('submit-enrollment-code-btn'))
      await waitFor(() =>
        expect(document.activeElement).toBe(
          view.getByRole('heading', { name: enLocale.receiver.unavailable }),
        ),
      )
      expect(redeem).toHaveBeenCalledOnce()
      expect(view.queryByTestId('receiver-save-offline')).toBeFalsy()
    } finally {
      valid.mockRestore()
      inspect.mockRestore()
    }
  })

  test('a fresh direct invite returns to the existing-vault chooser after device protection', async () => {
    const vault = VaultStateTestFixture.create()
    vault.translations = JSON.stringify(enLocale)
    vault.isInitializing = false
    vault.providersLoaded = true
    vault.enrollmentFromUrlPending = true
    vi.spyOn(vault, 'showLoginVaultPicker', 'get').mockReturnValue(false)
    vault.deviceProtectionStatus = DeviceProtectionStatus.Missing
    vault.prefillEnrollmentCode = 'invalid'
    const view = gate(vault, true)
    vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
    await tick()
    await fireEvent.click(view.getByTestId('join-back'))
    await waitFor(() =>
      expect(document.activeElement).toBe(
        view.getByTestId('login-join-keyring-btn'),
      ),
    )
    expect(view.getByTestId('returning-vault-routes')).toBeTruthy()
    expect(vault.prefillEnrollmentCode).toBe('')
    const invite = view.getByTestId('login-join-keyring-btn')
    vault.keyringDirectory = {
      kind: KeyringDirectoryLoadKind.Ready,
      view: {
        selection: { kind: KeyringDirectorySelectionKind.Empty },
        keyrings: [],
      },
    }
    await tick()
    expect(document.activeElement).toBe(invite)
    expect(view.getByTestId('login-join-keyring-btn')).toBe(invite)
  })

  test('a protected direct arrival with an unread directory keeps the ordinary workspace exit', () => {
    const vault = VaultStateTestFixture.create()
    vault.isInitializing = false
    vault.translations = JSON.stringify(enLocale)
    vault.deviceProtectionStatus = DeviceProtectionStatus.Passkey
    vault.enrollmentFromUrlPending = true
    vault.prefillEnrollmentCode = 'invalid'
    const view = gate(vault, true)
    expect(view.getByTestId('join-back').textContent).toContain(
      enLocale.common.back,
    )
  })

  test('keeps global errors when a direct invitation is shown ahead of protection', () => {
    const vault = VaultStateTestFixture.create()
    vault.translations = JSON.stringify(enLocale)
    vault.firstRun = FirstRunStage.Protect
    vault.enrollmentFromUrlPending = true
    vault.errorMsg = 'Could not load local settings'
    const view = gate(vault, true, true)
    expect(view.getByTestId('join-this-device')).toBeTruthy()
    expect(
      within(view.getByTestId('vault-status-bar')).getByRole('alert')
        .textContent,
    ).toContain(vault.errorMsg)
  })

  test.each([enLocale, ruLocale])(
    'labels the suggested vault name and requires a nonblank name',
    async (locale) => {
      const vault = VaultStateTestFixture.create()
      vault.translations = JSON.stringify(locale)
      vault.isInitializing = false
      vault.firstRun = FirstRunStage.Vault
      const view = gate(vault, true)

      const step = within(
        view.getByRole('region', { name: locale.first_run.guide.name_vault }),
      )
      const field = step.getByRole('textbox', {
        name: locale.login.vault_name_label,
      })
      const submit = step.getByRole('button', {
        name: locale.first_run.vault_create,
      })
      expect(step.getByDisplayValue('citadel')).toBe(field)
      expect(field.getAttribute('placeholder')).toContain('citadel')
      await fireEvent.input(field, { target: { value: '  ' } })
      expect(submit.matches(':disabled')).toBe(true)
      await fireEvent.input(field, { target: { value: 'Family' } })
      expect(step.getByDisplayValue('Family')).toBe(field)
      expect(submit.matches(':disabled')).toBe(false)
    },
  )

  test('shows a startup failure before provider loading makes login available', () => {
    const vault = VaultStateTestFixture.create()
    vault.errorMsg = 'Provider startup failed'
    vi.spyOn(vault, 't').mockImplementation((request) =>
      typeof request === 'string' ? request : request.key,
    )
    const view = gate(vault, false)

    expect(view.getByTestId('vault-error').textContent).toContain(
      'Provider startup failed',
    )
    expect(view.queryAllByTestId('login-gate')).toHaveLength(0)
  })

  test('a failed startup can clear browser data without an active manager', async () => {
    const vault = VaultStateTestFixture.create()
    vault.translations = JSON.stringify(enLocale)
    vault.errorMsg = 'Local catalog unavailable'
    vault.isInitializing = false
    expect(vault.hasManager).toBe(false)
    const erase = vi
      .spyOn(NookVaultManager.prototype, 'delete_local_browser_data')
      .mockResolvedValue()
    vi.spyOn(
      browserDataLifecycle,
      'requireLocalDataRecoverySupport',
    ).mockReturnValue(ok(LocalDataRecoverySupportOutcome.Available))
    vi.spyOn(browserDataLifecycle, 'deleteLocalBrowserData').mockImplementation(
      async (clearDatabases) => {
        const result = await clearDatabases()
        expect(result._unsafeUnwrap()).toBe(NookDatabaseCleanupOutcome.Cleared)
        return ok(LocalBrowserDataDeletionOutcome.Cleared)
      },
    )
    const view = gate(vault, false)
    await fireEvent.click(view.getByTestId('keyring-more-options'))
    expect(erase).not.toHaveBeenCalled()
    await fireEvent.click(
      view.getByRole('button', {
        name: enLocale.settings.delete_local_confirm_button,
      }),
    )
    await waitFor(() => expect(erase).toHaveBeenCalledOnce())
    expect(vault.hasManager).toBe(false)
  })
})
