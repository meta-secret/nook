import { afterEach, describe, expect, onTestFinished, test, vi } from 'vitest'
import { SecretAddEntry } from '$lib/components/vault/secret-add-entry.svelte'
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from '@testing-library/svelte'
import { err, ok } from 'neverthrow'
import { NookVaultManager } from '$app-wasm'
import SecretVault from '$lib/components/SecretVault.svelte'
import {
  VaultStorageFailure,
  VaultStorageFailureKind,
} from '$lib/runtime/storage-failure'
import type { SecretCreationInput } from '$lib/vault/secret-mutations.svelte'
import type { SecretPageRefreshSnapshot } from '$lib/vault/action-contexts'
import { VaultStateTestFixture } from '../vault-state-test-fixture'

afterEach(() => {
  cleanup()
  vi.restoreAllMocks()
})

class ApiKeyCreation {
  readonly vault = VaultStateTestFixture.create()
  readonly manager = new NookVaultManager()
  readonly add = vi.spyOn(this.manager, 'add_secret').mockResolvedValue()
  readonly refresh = vi.spyOn(this.vault, 'refreshSecretsFromSession')
  readonly sync = vi.spyOn(this.vault, 'runFanOutSyncAfterLocalSave')
  readonly success = vi.spyOn(this.vault, 'showSuccess')
  readonly failure = new VaultStorageFailure(VaultStorageFailureKind.TimedOut)

  constructor() {
    onTestFinished(() => this.manager.free())
    vi.spyOn(this.vault, 'admitManager').mockReturnValue(ok(this.manager))
    VaultStateTestFixture.runStorageImmediately(this.vault)
    vi.spyOn(this.vault, 't').mockImplementation((request) =>
      typeof request === 'string' ? request : request.key,
    )
    const snapshot: SecretPageRefreshSnapshot = {
      displayedSecretCount: 1,
      totalSecretCount: 1,
      pageOffset: 0,
      query: '',
    }
    this.refresh.mockResolvedValue(ok(snapshot))
    this.sync.mockResolvedValue(err(this.failure))
  }

  async clickSave() {
    const view = render(SecretVault, {
      vault: this.vault,
      isSaving: false,
      onAddSecret: (request: SecretCreationInput) =>
        this.vault.handleAddSecret(request),
      onReplaceSecret: vi.fn(),
      onDeleteSecret: vi.fn(),
      onGeneratePassword: vi.fn(),
      onImport: vi.fn(),
      onListEmptyChange: vi.fn(),
      addEntry: new SecretAddEntry(),
    })
    await fireEvent.click(view.getByTestId('add-secret-btn'))
    await fireEvent.click(view.getByTestId('item-type-api-key'))
    await fireEvent.input(view.getByTestId('secret-label'), {
      target: { value: 'Test key' },
    })
    await fireEvent.input(view.getByTestId('secret-value'), {
      target: { value: 'test-only' },
    })
    await fireEvent.click(view.getByTestId('save-secret-btn'))
    return view
  }

  async submit() {
    const view = await this.clickSave()
    await waitFor(() => expect(this.vault.errorMsg).toBeTruthy())
    expect(this.success).not.toHaveBeenCalled()
    expect(this.vault.isSaving).toBe(false)
    return view
  }
}

describe('creating a secret across the local commit boundary', () => {
  test('keeps the editor open until the native save completes', async () => {
    const creation = new ApiKeyCreation()
    const commit = new EventTarget()
    creation.add.mockImplementationOnce(
      () =>
        new Promise<void>((resolve) => {
          commit.addEventListener('complete', () => resolve(), { once: true })
        }),
    )
    creation.sync.mockResolvedValue(
      ok({ publishedEventRecordCount: 0, outboxFlushes: [] }),
    )

    const view = await creation.clickSave()
    await waitFor(() => expect(creation.add).toHaveBeenCalledOnce())
    expect(view.getByTestId('add-secret-panel')).toBeTruthy()
    expect(creation.refresh).not.toHaveBeenCalled()
    expect(creation.success).not.toHaveBeenCalled()

    commit.dispatchEvent(new Event('complete'))
    await waitFor(() =>
      expect(view.queryByTestId('add-secret-panel')).toBeFalsy(),
    )
    expect(creation.refresh).toHaveBeenCalledBefore(creation.success)
    expect(creation.success).toHaveBeenCalledOnce()
    expect(creation.vault.isSaving).toBe(false)
  })

  test('closes the saved draft and keeps the sync error visible when publication fails', async () => {
    const creation = new ApiKeyCreation()
    const view = await creation.submit()
    expect(creation.add).toHaveBeenCalledTimes(1)
    expect(creation.refresh).toHaveBeenCalledBefore(creation.sync)
    expect(creation.vault.errorMsg).toBe(creation.failure.translationKey)
    expect(view.queryByTestId('add-secret-panel')).toBeFalsy()
  })

  test('closes the saved draft if the first list refresh fails', async () => {
    const creation = new ApiKeyCreation()
    creation.refresh.mockResolvedValue(err(creation.failure))
    const view = await creation.submit()
    expect(creation.add).toHaveBeenCalledTimes(1)
    expect(creation.sync).not.toHaveBeenCalled()
    expect(creation.vault.errorMsg).toBe(creation.failure.translationKey)
    expect(view.queryByTestId('add-secret-panel')).toBeFalsy()
  })

  test('a late sync failure cannot close a newer add form', async () => {
    const creation = new ApiKeyCreation()
    creation.sync.mockImplementation(async () => {
      await fireEvent.click(screen.getByTestId('add-secret-cancel-btn'))
      await fireEvent.click(screen.getByTestId('add-secret-btn'))
      await fireEvent.click(screen.getByTestId('item-type-api-key'))
      await fireEvent.input(screen.getByTestId('secret-label'), {
        target: { value: 'Next key' },
      })
      return err(creation.failure)
    })
    const view = await creation.submit()
    expect(creation.vault.errorMsg).toBe(creation.failure.translationKey)
    expect(view.getByTestId('secret-label')).toHaveProperty('value', 'Next key')
  })

  test('stops after a session change and preserves the new session message', async () => {
    const creation = new ApiKeyCreation()
    creation.refresh.mockImplementation(async () => {
      creation.vault.sessionEpoch += 1
      creation.vault.errorMsg = 'new session'
      return err(creation.failure)
    })
    await creation.submit()
    expect(creation.sync).not.toHaveBeenCalled()
    expect(creation.vault.errorMsg).toBe('new session')
  })

  test('keeps the draft editable when the local write fails', async () => {
    const creation = new ApiKeyCreation()
    creation.add.mockRejectedValue(new Error('local write failed'))
    const view = await creation.submit()
    expect(creation.refresh).not.toHaveBeenCalled()
    expect(creation.sync).not.toHaveBeenCalled()
    expect(view.getByTestId('secret-label')).toHaveProperty('value', 'Test key')
    expect(view.getByTestId('secret-value')).toHaveProperty(
      'value',
      'test-only',
    )
  })
})
