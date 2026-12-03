import { fireEvent, render, waitFor } from '@testing-library/svelte'
import { createRawSnippet, tick } from 'svelte'
import { afterEach, expect, test, vi } from 'vitest'
import { err, ok } from 'neverthrow'
import { OAuthFailure, OAuthFailureKind } from '$lib/auth/oauth-failure'
import { VaultOAuthActions, OAuthOperationOutcome } from '$lib/vault/oauth'
import OAuthProviderSetupWizard from '$lib/components/OAuthProviderSetupWizard.svelte'
import { ProviderDraftFixture } from '../provider-fixtures'
import GuidedCloudDock from '$lib/components/login/GuidedCloudDock.svelte'
import { SETUP_CLOUD_SERVICES } from '$lib/components/login/setup-cloud-service'
import { ProviderConnectionPhase } from '$lib/vault/provider-connection-progress'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import en from '../../../../../nook-platform/nook-app-common/locales/en.json' with { type: 'json' }
import ru from '../../../../../nook-platform/nook-app-common/locales/ru.json' with { type: 'json' }

test.each([en, ru])(
  'keeps the selected service and vault visible across upload and retry',
  async (locale) => {
    const vault = VaultStateTestFixture.create()
    vault.translations = JSON.stringify(locale)
    const service = SETUP_CLOUD_SERVICES.find(
      (option) => option.testId === 'provider-option-s3',
    )
    if (!service) throw new Error('Missing S3 option')
    const onRetry = vi.fn()
    const props = {
      vault,
      service,
      vaultName: 'Family',
      busy: false,
      error: '',
      onRetry,
      children: createRawSnippet(() => ({
        render: () => '<input aria-label="Bucket" />',
      })),
    }
    const view = render(GuidedCloudDock, props)
    const bucket = view.getByRole('textbox')
    await fireEvent.input(bucket, { target: { value: 'existing-bucket' } })
    await view.rerender({ ...props, busy: true })
    for (const [phase, message] of [
      [
        ProviderConnectionPhase.Checking,
        locale.auth_storage.connect_progress_checking_title,
      ],
      [
        ProviderConnectionPhase.Saving,
        locale.auth_storage.connect_progress_saving_title,
      ],
      [
        ProviderConnectionPhase.Uploading,
        locale.auth_storage.connect_progress_uploading_title,
      ],
      [
        ProviderConnectionPhase.Syncing,
        locale.auth_storage.connect_progress_syncing_title,
      ],
    ] as const) {
      vault.providerConnectionPhase = phase
      await tick()
      expect(view.getByRole('status').textContent?.trim()).toBe(message)
      expect(view.getByRole('heading').textContent).toContain(
        locale.provider_picker.s3,
      )
      expect(view.getByText('Family')).toBeTruthy()
      expect(view.queryByRole('textbox')).toBeFalsy()
      expect(view.queryByRole('list')).toBeFalsy()
    }
    vault.providerConnectionPhase = ProviderConnectionPhase.Idle
    await view.rerender({ ...props, error: locale.auth_storage.sync_failed })
    expect(view.queryByRole('status')).toBeFalsy()
    expect(view.getByRole('alert').textContent).toContain(
      locale.auth_storage.sync_failed,
    )
    expect(view.queryByRole('textbox')).toBeFalsy()
    await fireEvent.click(
      view.getByRole('button', { name: locale.first_run.connect_retry }),
    )
    expect(onRetry).toHaveBeenCalledOnce()
    await view.rerender(props)
    expect(view.getByDisplayValue('existing-bucket')).toBe(bucket)
  },
)

afterEach(() => vi.restoreAllMocks())

test('holds guided navigation until Apple has prepared its share, then releases the host connection', async () => {
  const vault = VaultStateTestFixture.create()
  vault.translations = JSON.stringify(en)
  vault.isVerifying = false
  vault.stageProviderDraft(ProviderDraftFixture.icloudSignedIn())
  const draft = vault.providerDraft
  if (draft.type !== 'oauth-file') throw new Error('Expected an iCloud draft')
  const onConnect = vi.fn(() => {
    expect(vault.isVerifying).toBe(false)
  })
  let release = () => {}
  const pending = new Promise<void>((resolve) => {
    release = resolve
  })
  const failure = new OAuthFailure(OAuthFailureKind.SharedCreation)
  const createShare = vi
    .spyOn(VaultOAuthActions.prototype, 'createICloudSharedProvider')
    .mockResolvedValueOnce(err(failure))
    .mockImplementationOnce(async () => {
      await pending
      return ok(OAuthOperationOutcome.ICloudSharedProviderCreated)
    })
  const view = render(OAuthProviderSetupWizard, {
    vault,
    draft,
    cloudSetup: true,
    isVerifying: false,
    isInitializing: false,
    onCancelSetup: vi.fn(),
    onConnect,
  })
  expect(view.queryByTestId('icloud-setup-connection-step')).toBeFalsy()
  const create = await view.findByRole('button', {
    name: en.cloud_inventory.create_icloud_share,
  })
  expect(createShare).not.toHaveBeenCalled()
  await fireEvent.click(create)
  await waitFor(() =>
    expect(view.getByRole('alert').textContent).toContain(
      vault.t(failure.translationKey),
    ),
  )
  expect(vault.isVerifying).toBe(false)
  expect(onConnect).not.toHaveBeenCalled()
  await fireEvent.click(create)
  expect(vault.isVerifying).toBe(true)
  expect(onConnect).not.toHaveBeenCalled()
  expect(createShare).toHaveBeenCalledTimes(2)
  release()
  await waitFor(() => expect(onConnect).toHaveBeenCalledOnce())
})
