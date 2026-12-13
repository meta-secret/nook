import { fireEvent, render, waitFor } from '@testing-library/svelte'
import { createRawSnippet, tick, type ComponentProps } from 'svelte'
import { begin_provider_draft } from '$app-wasm'
import { ProviderSetupKinds } from '$lib/vault/provider-setup-kinds'
import { ICLOUD_CONTAINER_ID } from '$lib/auth/icloud/config'
import type { CloudKitGlobal } from '$lib/auth/icloud/cloudkit-runtime'
import * as oauthOrigin from '$lib/auth/oauth-origin'
import { ICloudOAuthTestFixture } from '../lib/icloud-oauth-test-fixture'
import { afterEach, assert, expect, test, vi } from 'vitest'
import { err, ok } from 'neverthrow'
import { OAuthFailure, OAuthFailureKind } from '$lib/auth/oauth-failure'
import { VaultOAuthActions, OAuthOperationOutcome } from '$lib/vault/oauth'
import OAuthProviderSetupWizard from '$lib/components/OAuthProviderSetupWizard.svelte'
import {
  ProviderDraftFixture,
  ProviderFixtureCredentials,
} from '../provider-fixtures'
import GuidedCloudDock from '$lib/components/login/GuidedCloudDock.svelte'
import { SETUP_CLOUD_SERVICES } from '$lib/components/login/setup-cloud-service'
import { ProviderConnectionPhase } from '$lib/vault/provider-connection-progress'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import { en, ru } from '../../fixtures/locales'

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

afterEach(() => {
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

test('a failed Apple sign-in replaces the native controls and waits for another click', async () => {
  const support: oauthOrigin.OAuthOriginSupport = {
    supported: true,
    origin: 'http://localhost:5173',
  }
  vi.spyOn(oauthOrigin, 'resolveCurrentOAuthOriginSupport').mockReturnValue(
    support,
  )
  const setUpAuth = ICloudOAuthTestFixture.resolvedSignedOutIdentity()
  const failure = { serverErrorCode: 'INTERNAL_ERROR' }
  const whenUserSignsIn = vi
    .fn()
    .mockRejectedValueOnce(failure)
    .mockReturnValue(new Promise(() => {}))
  const sdk: CloudKitGlobal = {
    configure: vi.fn(() => {
      for (const id of ['apple-sign-in-button', 'apple-sign-out-button']) {
        const mount = document.getElementById(id)
        assert(mount)
        const button = document.createElement('button')
        button.type = 'button'
        button.dataset.testid = id
        mount.append(button)
      }
    }),
    getDefaultContainer: () => ({ setUpAuth, whenUserSignsIn }),
  }
  vi.stubGlobal('CloudKit', sdk)
  const vault = VaultStateTestFixture.create()
  vault.translations = JSON.stringify(en)
  const draft = begin_provider_draft(ProviderSetupKinds.ICLOUD)
  assert(draft.type === 'oauth-file')
  vault.activateLoginSetup(ProviderSetupKinds.ICLOUD)
  vault.stageProviderDraft(draft)
  const props: ComponentProps<typeof OAuthProviderSetupWizard> = {
    vault,
    draft,
    cloudSetup: true,
    isVerifying: false,
    isInitializing: false,
    onConnect: vi.fn(),
  }
  const view = render(OAuthProviderSetupWizard, props)
  await waitFor(() => expect(vault.icloudOAuthReady).toBe(true))
  const first = ICloudOAuthTestFixture.firstConfigureRequest()
  vi.mocked(sdk.configure).mockClear()
  const firstSignIn = view.getByTestId('apple-sign-in-button')
  const firstSignOut = view.getByTestId('apple-sign-out-button')
  await fireEvent.click(firstSignIn)
  await waitFor(() => expect(setUpAuth).toHaveBeenCalledTimes(2))
  await waitFor(() => expect(vault.icloudOAuthReady).toBe(true))
  expect(whenUserSignsIn).toHaveBeenCalledOnce()
  expect(vault.errorMsg).not.toBe('')
  expect(firstSignIn.isConnected).toBe(false)
  expect(firstSignOut.isConnected).toBe(false)
  expect(view.getAllByTestId('apple-sign-in-button')).toHaveLength(1)
  expect(view.getAllByTestId('apple-sign-out-button')).toHaveLength(1)
  first.services?.authTokenStore?.putToken(ICLOUD_CONTAINER_ID, 'expired')
  await fireEvent.click(view.getByTestId('apple-sign-in-button'))
  await waitFor(() => expect(whenUserSignsIn).toHaveBeenCalledTimes(2))
  const retry = ICloudOAuthTestFixture.firstConfigureRequest()
  retry.services?.authTokenStore?.putToken(
    ICLOUD_CONTAINER_ID,
    ProviderFixtureCredentials.ICLOUD_TOKEN,
  )
  await waitFor(() =>
    expect(vault.providerDraft).toEqual(ProviderDraftFixture.icloudSignedIn()),
  )
  expect(setUpAuth).toHaveBeenCalledTimes(2)
  expect(vault.errorMsg).toBe('')
  view.unmount()
  expect(vault.icloudOAuthReady).toBe(false)
})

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
