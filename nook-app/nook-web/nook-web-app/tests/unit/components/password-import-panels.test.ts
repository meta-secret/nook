import { ok, err } from 'neverthrow'
import { Effect } from 'effect'
import type { QrCodeReader } from '$lib/qr/qr-code-reader'
import type { PasswordFileImportInput } from '$lib/vault/secret-imports.svelte'
import type { SecretOperationResult } from '$lib/vault/secret-operation-failure'
import { NativeVaultStorageFailure } from '$lib/runtime/storage-failure'
import { NookFailureFixture } from '../nook-failure-fixture'
import { I18N_KEYS } from '../../../../nook-web-shared/src/generated/i18n-keys'
import { describe, expect, onTestFinished, test, vi } from 'vitest'
import { fireEvent, render, waitFor } from '@testing-library/svelte'
import {
  NookImportResult,
  type NookFailure,
  NookPasskeySkip,
  NookVaultManager,
  VaultEditDecision,
} from '$app-wasm'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import { requireButtonElement, requireInputElement } from '../test-dom-helpers'
import { en, ru } from '../../fixtures/locales'
import BitwardenImportPanel from '$lib/components/BitwardenImportPanel.svelte'
import PasswordManagerImportPanel from '$lib/components/PasswordManagerImportPanel.svelte'
import { PASSWORD_IMPORT_PRESETS } from '$lib/components/password-manager-import-presets'
import GoogleAuthenticatorImportPanel from '$lib/components/GoogleAuthenticatorImportPanel.svelte'
import type { TranslationRequest } from '$lib/vault/translation'
import { TranslationMessage } from '$lib/vault/translation'

const qrReads = vi.hoisted(() => ({
  image: vi.fn<QrCodeReader['readImage']>(),
  frame: vi.fn<QrCodeReader['readVideoFrame']>(),
}))

vi.mock('$lib/qr/qr-code-reader', () => ({
  QrCodeReader: class MockQrCodeReader {
    readImage = qrReads.image
    readVideoFrame = qrReads.frame
  },
}))

/** A camera stream whose one video track the panel must stop. */
class CameraStreamFixture extends MediaStream {
  constructor() {
    super(document.createElement('canvas').captureStream().getVideoTracks())
  }

  override getTracks(): MediaStreamTrack[] {
    return this.getVideoTracks()
  }
}

/** Installs `navigator.mediaDevices` for one test. */
class CameraFixture {
  readonly stream = new CameraStreamFixture()
  readonly getUserMedia = vi.fn(async () => this.stream)

  install(): void {
    const mediaDevices: PropertyDescriptor = {
      configurable: true,
      value: { getUserMedia: this.getUserMedia },
    }
    Object.defineProperty(navigator, 'mediaDevices', mediaDevices)
    onTestFinished(() => {
      Reflect.deleteProperty(navigator, 'mediaDevices')
    })
  }
}

const vault = VaultStateTestFixture.create()
vi.spyOn(vault, 't').mockImplementation((request: TranslationRequest) => {
  const message = new TranslationMessage(request)
  const replacements = message.translationReplacements()
  const values = Object.values(replacements)
  const key = message.translationKey()
  return values.length > 0 ? `${key} ${values.join(' ')}` : key
})

class ImportReportFixture {
  static complete(
    skippedPasskeys = 0,
  ): SecretOperationResult<NookImportResult> {
    const result: NookImportResult = {
      imported: 2,
      skippedUnsupported: 2,
      skippedPasskeys,
      passkeySkips: [],
      skippedDuplicates: 3,
      free: vi.fn(),
      [Symbol.dispose]: vi.fn(),
    }
    return ok(result)
  }
}

describe('passkey import feedback', () => {
  test.each([en, ru])(
    'explains the skipped subset without double-counting it',
    async (locale) => {
      const localized = VaultStateTestFixture.create()
      localized.translations = JSON.stringify(locale)
      const view = render(BitwardenImportPanel, {
        vault: localized,
        isSaving: false,
        onImport: async () => ImportReportFixture.complete(1),
      })
      const region = view.getByRole('status')
      expect(region.getAttribute('aria-atomic')).toBe('true')
      expect(
        view.queryByText(locale.bitwarden_import.supported_types),
      ).toBeFalsy()
      expect(view.queryByText(locale.password_import.guide)).toBeFalsy()
      const input = view.getByTestId('bitwarden-json-file')
      await fireEvent.change(input, {
        target: { files: [new File(['{}'], 'synthetic.json')] },
      })
      await fireEvent.click(view.getByTestId('bitwarden-import-submit'))
      const report = await view.findByTestId('bitwarden-import-result')
      expect(region.contains(report)).toBe(true)
      expect(report.textContent).toContain(
        locale.bitwarden_import.result_imported.replace('{count}', '2'),
      )
      expect(report.textContent).toContain(
        locale.bitwarden_import.result_skipped
          .replace('{unsupported}', '2')
          .replace('{duplicates}', '3'),
      )
      expect(report.textContent).toContain(
        locale.import_feedback.skipped_passkeys.replace('{count}', '1'),
      )
      await fireEvent.change(input, { target: { files: [] } })
      expect(view.queryByTestId('import-skipped-passkeys')).toBeFalsy()
    },
  )

  test('Proton shows passkey skips only when the export contains incompatible passkeys', async () => {
    const onImport = vi
      .fn()
      .mockResolvedValueOnce(ImportReportFixture.complete(1))
      .mockResolvedValueOnce(ImportReportFixture.complete())
    const view = render(PasswordManagerImportPanel, {
      ...PASSWORD_IMPORT_PRESETS.ProtonPass,
      vault,
      isSaving: false,
      onImport,
    })
    await fireEvent.change(view.getByTestId('proton-pass-export-file'), {
      target: { files: [new File(['{}'], 'synthetic.json')] },
    })
    const submit = view.getByTestId('proton-pass-import-submit')
    await fireEvent.click(submit)
    expect(
      (await view.findByTestId('import-skipped-passkeys')).textContent,
    ).toContain(I18N_KEYS.ImportFeedbackSkippedPasskeys + ' 1')
    await fireEvent.click(submit)
    await waitFor(() => expect(onImport).toHaveBeenCalledTimes(2))
    expect(await view.findByTestId('proton-pass-import-result')).toBeTruthy()
    expect(view.queryByTestId('import-skipped-passkeys')).toBeFalsy()
  })

  test.each([en, ru])(
    'Proton displays all 21 skips by reason in the active language and releases each reason',
    async (locale) => {
      const localized = VaultStateTestFixture.create()
      localized.translations = JSON.stringify(locale)
      const feedback = locale.import_feedback
      const decode = feedback.passkey_envelope_decode
        .replace('{detail}', feedback.passkey_detail_truncated)
        .replace('{count}', '19')
      const extension = feedback.passkey_unsupported_extension.replace(
        '{count}',
        '2',
      )
      const passkeySkips: NookPasskeySkip[] = [
        {
          translationKey: I18N_KEYS.ImportFeedbackPasskeyEnvelopeDecode,
          count: 19,
          message: vi.fn().mockReturnValue(decode),
          free: vi.fn(),
          [Symbol.dispose]: vi.fn(),
        },
        {
          translationKey: I18N_KEYS.ImportFeedbackPasskeyUnsupportedExtension,
          count: 2,
          message: vi.fn().mockReturnValue(extension),
          free: vi.fn(),
          [Symbol.dispose]: vi.fn(),
        },
      ]
      const result: NookImportResult = {
        imported: 1,
        skippedUnsupported: 22,
        skippedPasskeys: 21,
        passkeySkips,
        skippedDuplicates: 0,
        free: vi.fn(),
        [Symbol.dispose]: vi.fn(),
      }
      const view = render(PasswordManagerImportPanel, {
        ...PASSWORD_IMPORT_PRESETS.ProtonPass,
        vault: localized,
        isSaving: false,
        onImport: async () => ok(result),
      })
      await fireEvent.change(view.getByTestId('proton-pass-export-file'), {
        target: { files: [new File(['{}'], 'synthetic.json')] },
      })
      await fireEvent.click(view.getByTestId('proton-pass-import-submit'))
      const reasons = await view.findByTestId('import-passkey-skip-reasons')
      const items = Array.from(reasons.querySelectorAll('li'), (item) =>
        item.textContent?.trim(),
      )
      expect(items).toEqual([decode, extension])
      expect(view.getByTestId('import-skipped-passkeys').textContent).toContain(
        feedback.skipped_passkeys.replace('{count}', '21'),
      )
      for (const skip of passkeySkips) {
        expect(skip.message).toHaveBeenCalledWith(localized.translations)
        expect(skip.free).toHaveBeenCalledOnce()
      }
      view.unmount()
      expect(result.free).toHaveBeenCalledOnce()
    },
  )
})

describe('password import session ownership', () => {
  test.each(['before import', 'during import', 'during sync'])(
    'discards a stale result after switching sessions %s',
    async (phase) => {
      const state = VaultStateTestFixture.create()
      const manager = new NookVaultManager()
      state.openManager(manager)
      state.isAuthenticated = true
      VaultStateTestFixture.runStorageImmediately(state)
      vi.spyOn(state, 'editRestriction', 'get').mockReturnValue({
        decision: VaultEditDecision.Allowed,
      })
      const result = ImportReportFixture.complete()._unsafeUnwrap()
      const input = {
        exportBytes: new Uint8Array([80, 75]),
        password: 'synthetic',
      }
      const importCall = vi
        .spyOn(manager, 'import_proton_pass')
        .mockImplementation(async () => {
          if (phase === 'during import') state.sessionEpoch++
          return result
        })
      const sync = vi
        .spyOn(state, 'runFanOutSyncAfterLocalSave')
        .mockImplementation(async () => {
          expect(input.password).toBe('')
          expect(Array.from(input.exportBytes)).toEqual([0, 0])
          state.sessionEpoch++
          return ok({ publishedEventRecordCount: 0, outboxFlushes: [] })
        })
      const refresh = vi.spyOn(state, 'refreshSecretsFromSession')
      const success = vi.spyOn(state, 'showSuccess')
      const pending = state.handleProtonPassImport(input)
      if (phase === 'before import') state.sessionEpoch++
      const outcome = await pending
      expect(outcome.isErr()).toBe(true)
      expect(state.isSaving).toBe(false)
      expect(input.password).toBe('')
      expect(Array.from(input.exportBytes)).toEqual([0, 0])
      expect(importCall).toHaveBeenCalledTimes(
        phase === 'before import' ? 0 : 1,
      )
      expect(result.free).toHaveBeenCalledTimes(
        phase === 'before import' ? 0 : 1,
      )
      expect(sync).toHaveBeenCalledTimes(phase === 'during sync' ? 1 : 0)
      expect(refresh).not.toHaveBeenCalled()
      expect(success).not.toHaveBeenCalled()
    },
  )
})

describe('password-capable imports', () => {
  const cases = [
    {
      preset: PASSWORD_IMPORT_PRESETS.KeePassXc,
      extension: '.kdbx',
      plain: 'vault.csv',
      resultKey: I18N_KEYS.KeepassxcImportResultImported,
    },
    {
      preset: PASSWORD_IMPORT_PRESETS.Keeper,
      extension: '.kdbx',
      plain: 'vault.csv',
      resultKey: I18N_KEYS.KeeperImportResultImported,
    },
    {
      preset: PASSWORD_IMPORT_PRESETS.ProtonPass,
      extension: '.pgp',
      plain: 'vault.zip',
      resultKey: I18N_KEYS.ProtonPassImportResultImported,
    },
  ]

  test.each(cases)(
    '$preset.providerId supports plaintext and clears passwords on change, failed attempts and retry',
    async ({ preset, extension, plain, resultKey }) => {
      const id = preset.providerId
      const attempts: string[] = []
      const seen: Uint8Array[] = []
      const onImport = async (input: PasswordFileImportInput) => {
        attempts.push(input.password)
        seen.push(input.exportBytes)
        expect(Array.from(input.exportBytes)).toEqual([80, 75, 3, 4])
        return attempts.length === 2
          ? err(new NativeVaultStorageFailure(new Error('rejected')))
          : ImportReportFixture.complete()
      }
      const view = render(PasswordManagerImportPanel, {
        ...preset,
        vault,
        isSaving: false,
        onImport,
      })
      const picker = requireInputElement(view.getByTestId(preset.fileTestId))
      expect(picker.accept).toContain(extension)
      expect(picker.accept).toContain(plain.slice(plain.lastIndexOf('.')))
      const submit = requireButtonElement(
        view.getByTestId(id + '-import-submit'),
      )
      expect(submit.disabled).toBe(true)
      expect(view.queryByTestId(id + '-export-password')).toBeFalsy()
      const choose = (name: string) =>
        fireEvent.change(picker, {
          target: { files: [new File([new Uint8Array([80, 75, 3, 4])], name)] },
        })
      await choose(plain)
      const field = requireInputElement(
        view.getByTestId(id + '-export-password'),
      )
      expect(view.getByLabelText(I18N_KEYS.PasswordImportFilePassword)).toBe(
        field,
      )
      expect(field.type).toBe('password')
      expect(field.autocomplete).toBe('off')
      expect(attempts).toEqual([])
      await fireEvent.click(submit)
      expect(
        (await view.findByTestId(id + '-import-result')).textContent,
      ).toContain(resultKey + ' 2')
      expect(attempts).toEqual([''])
      field.value = 'discard on file change'
      await choose('fixture' + extension)
      expect(field.value).toBe('')
      field.value = 'incorrect'
      await fireEvent.click(submit)
      expect(field.value).toBe('')
      expect((await view.findByRole('alert')).textContent).not.toContain(
        'incorrect',
      )
      await waitFor(() => expect(document.activeElement).toBe(field))
      field.value = ' synthetic spaces '
      await fireEvent.click(submit)
      expect(await view.findByTestId(id + '-import-result')).toBeTruthy()
      expect(field.value).toBe('')
      expect(attempts).toEqual(['', 'incorrect', ' synthetic spaces '])
      expect(seen.every((bytes) => bytes.every((byte) => byte === 0))).toBe(
        true,
      )
      field.value = 'discard on close'
      view.unmount()
      expect(field.value).toBe('')
    },
  )

  test('closing a provider while reading a file discards the bytes before import', async () => {
    let finishRead!: (data: ArrayBuffer) => void
    const pendingRead = new Promise<ArrayBuffer>((resolve) => {
      finishRead = resolve
    })
    const file = new File(['synthetic'], 'vault.pgp')
    vi.spyOn(file, 'arrayBuffer').mockReturnValue(pendingRead)
    const onImport = vi.fn(async () => ImportReportFixture.complete())
    const view = render(PasswordManagerImportPanel, {
      ...PASSWORD_IMPORT_PRESETS.ProtonPass,
      vault,
      isSaving: false,
      onImport,
    })
    await fireEvent.change(view.getByTestId('proton-pass-export-file'), {
      target: { files: [file] },
    })
    const field = requireInputElement(
      view.getByTestId('proton-pass-export-password'),
    )
    field.value = 'synthetic'
    await fireEvent.click(view.getByTestId('proton-pass-import-submit'))
    await waitFor(() => expect(file.arrayBuffer).toHaveBeenCalled())
    view.unmount()
    expect(field.value).toBe('')
    const bytes = new Uint8Array([80, 75])
    finishRead(bytes.buffer)
    await waitFor(() => expect(Array.from(bytes)).toEqual([0, 0]))
    expect(onImport).not.toHaveBeenCalled()
  })

  test.each(cases)(
    '$preset.providerId rejects oversized files before reading the body',
    async ({ preset, extension }) => {
      const file = new File(['synthetic'], 'large' + extension)
      Object.defineProperty(file, 'size', { value: 2 ** 32 })
      const read = vi.spyOn(file, 'arrayBuffer')
      const onImport = vi.fn(async () => ImportReportFixture.complete())
      const view = render(PasswordManagerImportPanel, {
        ...preset,
        vault,
        isSaving: false,
        onImport,
      })
      await fireEvent.change(view.getByTestId(preset.fileTestId), {
        target: { files: [file] },
      })
      const field = requireInputElement(
        view.getByTestId(preset.providerId + '-export-password'),
      )
      field.value = 'synthetic'
      await fireEvent.click(
        view.getByTestId(preset.providerId + '-import-submit'),
      )
      expect((await view.findByRole('alert')).textContent).toContain(
        I18N_KEYS.PasswordImportExportTooLarge,
      )
      expect(read).not.toHaveBeenCalled()
      expect(onImport).not.toHaveBeenCalled()
      expect(field.value).toBe('')
    },
  )

  test('Bitwarden clears its password on file changes and rejected imports', async () => {
    const onImport = vi.fn(async () =>
      err(new NativeVaultStorageFailure(new Error('rejected'))),
    )
    const view = render(BitwardenImportPanel, {
      vault,
      isSaving: false,
      onImport,
    })
    const field = requireInputElement(
      view.getByTestId('bitwarden-export-password'),
    )
    expect(view.getByLabelText(I18N_KEYS.BitwardenImportPasswordLabel)).toBe(
      field,
    )
    const hint = view.getByText(I18N_KEYS.BitwardenImportPasswordHint)
    expect(field.getAttribute('aria-describedby')).toBe(hint.id)
    field.value = 'discard'
    await fireEvent.input(field)
    expect(field.hasAttribute('value')).toBe(false)
    await fireEvent.change(view.getByTestId('bitwarden-json-file'), {
      target: { files: [new File(['{}'], 'synthetic.json')] },
    })
    expect(field.value).toBe('')
    field.value = ' synthetic '
    await fireEvent.click(view.getByTestId('bitwarden-import-submit'))
    expect(await view.findByRole('alert')).toBeTruthy()
    expect(onImport).toHaveBeenCalledWith({
      json: '{}',
      password: ' synthetic ',
    })
    expect(field.value).toBe('')
    await waitFor(() => expect(document.activeElement).toBe(field))
  })
})

describe('CSV password import panels', () => {
  test.each([
    {
      preset: PASSWORD_IMPORT_PRESETS.ChromePasswords,
      id: 'chrome-passwords',
      fileTestId: 'chrome-passwords-csv-file',
      resultKey: I18N_KEYS.ChromePasswordsImportResultImported,
      accept: '.csv,text/csv',
    },
  ])(
    '$id submits the selected text and renders the result',
    async ({ preset, id, fileTestId, resultKey, accept }) => {
      const onImport = vi.fn(async () => ImportReportFixture.complete())
      const view = render(PasswordManagerImportPanel, {
        ...preset,
        vault,
        isSaving: false,
        onImport,
      })
      const input = requireInputElement(view.getByTestId(fileTestId))
      const submit = requireButtonElement(
        view.getByTestId(`${id}-import-submit`),
      )

      expect(input.accept).toBe(accept)
      expect(submit.disabled).toBe(true)
      await fireEvent.change(input, {
        target: {
          files: [
            new File(
              ['Group,Title,Username,Password,URL,Notes\n'],
              `${id}.csv`,
            ),
          ],
        },
      })
      expect(submit.disabled).toBe(false)

      await fireEvent.click(submit)
      await waitFor(() => expect(onImport).toHaveBeenCalledTimes(1))
      expect(onImport).toHaveBeenCalledWith(
        'Group,Title,Username,Password,URL,Notes\n',
      )
      await waitFor(() => {
        expect(view.getByTestId(`${id}-import-result`).textContent).toContain(
          `${resultKey} 2`,
        )
      })
    },
  )
})

describe('LastPass import panel', () => {
  test('shows progress and locks the file input until import finishes', async () => {
    let finishImport: (
      result: SecretOperationResult<NookImportResult>,
    ) => void = () => {}
    const onImport = vi.fn(
      async () =>
        new Promise<SecretOperationResult<NookImportResult>>((resolve) => {
          finishImport = resolve
        }),
    )
    const view = render(PasswordManagerImportPanel, {
      ...PASSWORD_IMPORT_PRESETS.LastPass,
      vault,
      isSaving: false,
      onImport,
    })
    const input = requireInputElement(view.getByTestId('lastpass-csv-file'))
    const submit = requireButtonElement(
      view.getByTestId('lastpass-import-submit'),
    )
    await fireEvent.change(input, {
      target: {
        files: [new File(['url,username,password\n'], 'lastpass.csv')],
      },
    })

    await fireEvent.click(submit)
    await waitFor(() => {
      expect(
        view.getByTestId('lastpass-import-panel-progress').textContent,
      ).toContain(I18N_KEYS.CommonImportProgressTitle)
    })
    expect(input.disabled).toBe(true)
    expect(submit.disabled).toBe(true)

    finishImport(ImportReportFixture.complete())
    await waitFor(() => {
      expect(
        view.queryAllByTestId('lastpass-import-panel-progress'),
      ).toHaveLength(0)
    })
  })

  test('enables submission after file selection and renders the result', async () => {
    const onImport = vi.fn(async () => ImportReportFixture.complete())
    const view = render(PasswordManagerImportPanel, {
      ...PASSWORD_IMPORT_PRESETS.LastPass,
      vault,
      isSaving: false,
      onImport,
    })
    const input = requireInputElement(view.getByTestId('lastpass-csv-file'))
    const submit = requireButtonElement(
      view.getByTestId('lastpass-import-submit'),
    )

    expect(submit.disabled).toBe(true)
    await fireEvent.change(input, {
      target: {
        files: [new File(['url,username,password\n'], 'lastpass.csv')],
      },
    })
    expect(submit.disabled).toBe(false)

    await fireEvent.click(submit)
    await waitFor(() => expect(onImport).toHaveBeenCalledTimes(1))
    expect(onImport).toHaveBeenCalledWith('url,username,password\n')
    await waitFor(() => {
      expect(view.getByTestId('lastpass-import-result').textContent).toContain(
        'lastpass_import.result_imported 2',
      )
    })
  })

  test('renders import errors and keeps submission disabled while saving', async () => {
    const onImport = vi.fn(async () => {
      return err(new NativeVaultStorageFailure(new Error('rejected')))
    })
    const view = render(PasswordManagerImportPanel, {
      ...PASSWORD_IMPORT_PRESETS.LastPass,
      vault,
      isSaving: true,
      onImport,
    })
    const input = requireInputElement(view.getByTestId('lastpass-csv-file'))
    const submit = requireButtonElement(
      view.getByTestId('lastpass-import-submit'),
    )
    await fireEvent.change(input, {
      target: { files: [new File(['invalid'], 'lastpass.csv')] },
    })
    expect(submit.disabled).toBe(true)

    await view.rerender({ vault, isSaving: false, onImport })
    await fireEvent.click(submit)
    await waitFor(() => {
      expect(view.getByTestId('lastpass-import-error').textContent).toContain(
        I18N_KEYS.AuthStorageSyncFailed,
      )
    })
  })

  test('renders a typed failure when text import rejects', async () => {
    const onImport = vi.fn(async () => {
      throw new Error('adapter rejected')
    })
    const view = render(PasswordManagerImportPanel, {
      ...PASSWORD_IMPORT_PRESETS.LastPass,
      vault,
      isSaving: false,
      onImport,
    })
    const input = requireInputElement(view.getByTestId('lastpass-csv-file'))
    await fireEvent.change(input, {
      target: { files: [new File(['invalid'], 'lastpass.csv')] },
    })
    await fireEvent.click(view.getByTestId('lastpass-import-submit'))

    await waitFor(() => {
      expect(view.getByTestId('lastpass-import-error').textContent).toContain(
        I18N_KEYS.AuthStorageSyncFailed,
      )
    })
  })
})

describe('binary password import panels', () => {
  test.each([
    {
      preset: PASSWORD_IMPORT_PRESETS.ApplePasswords,
      id: 'apple-passwords',
      fileTestId: 'apple-passwords-csv-file',
      resultKey: I18N_KEYS.ApplePasswordsImportResultImported,
      accept: '.csv,.zip,text/csv,application/zip,application/x-zip-compressed',
      filename: 'Safari.zip',
    },
    {
      preset: PASSWORD_IMPORT_PRESETS.Dashlane,
      id: 'dashlane',
      fileTestId: 'dashlane-export-file',
      resultKey: I18N_KEYS.DashlaneImportResultImported,
      accept: '.csv,.zip,text/csv,application/zip,application/x-zip-compressed',
      filename: 'dashlane.zip',
    },
    {
      preset: PASSWORD_IMPORT_PRESETS.OnePassword,
      id: 'onepassword',
      fileTestId: 'onepassword-pux-file',
      resultKey: I18N_KEYS.OnepasswordImportResultImported,
      accept: '.1pux,application/zip,application/x-zip-compressed',
      filename: 'export.1pux',
    },
  ])(
    '$id submits the selected bytes and renders the result',
    async ({ preset, id, fileTestId, resultKey, accept, filename }) => {
      let receivedBytes: number[] = []
      const onImport = vi.fn(async (bytes: Uint8Array) => {
        receivedBytes = Array.from(bytes)
        return ImportReportFixture.complete()
      })
      const view = render(PasswordManagerImportPanel, {
        ...preset,
        vault,
        isSaving: false,
        onImport,
      })
      const input = requireInputElement(view.getByTestId(fileTestId))
      const submit = requireButtonElement(
        view.getByTestId(`${id}-import-submit`),
      )

      expect(input.accept).toBe(accept)
      expect(submit.disabled).toBe(true)
      await fireEvent.change(input, {
        target: {
          files: [new File([new Uint8Array([80, 75, 3, 4])], filename)],
        },
      })
      expect(submit.disabled).toBe(false)

      await fireEvent.click(submit)
      await waitFor(() => expect(onImport).toHaveBeenCalledTimes(1))
      expect(receivedBytes).toEqual([80, 75, 3, 4])
      await waitFor(() => {
        expect(view.getByTestId(`${id}-import-result`).textContent).toContain(
          `${resultKey} 2`,
        )
      })
    },
  )
})

describe('Proton Pass import panel', () => {
  test('preserves a typed encryption refusal through a rejected import', async () => {
    const failure: NookFailure = {
      kind: 'refusal',
      detail: { kind: 'protonPassImport', detail: 'encryptedExport' },
    }
    const onImport = vi.fn(async () => {
      throw new NookFailureFixture(failure)
    })
    const view = render(PasswordManagerImportPanel, {
      ...PASSWORD_IMPORT_PRESETS.ProtonPass,
      vault,
      isSaving: false,
      onImport,
    })
    const input = requireInputElement(
      view.getByTestId('proton-pass-export-file'),
    )
    await fireEvent.change(input, {
      target: { files: [new File(['encrypted'], 'proton.zip')] },
    })
    await fireEvent.click(view.getByTestId('proton-pass-import-submit'))

    await waitFor(() => {
      expect(
        view.getByTestId('proton-pass-import-error').textContent,
      ).toContain(I18N_KEYS.PasswordImportPasswordRequired)
    })
  })
})

describe('Google Authenticator import panel', () => {
  test('collects QR images and submits the migration batch without displaying its contents', async () => {
    const firstUri = 'otpauth-migration://offline?data=first-secret-payload'
    const secondUri = 'otpauth-migration://offline?data=second-secret-payload'
    qrReads.image
      .mockReturnValueOnce(Effect.succeed([firstUri]))
      .mockReturnValueOnce(Effect.succeed([secondUri]))
    const onImport = vi.fn(async () => ImportReportFixture.complete())
    const view = render(GoogleAuthenticatorImportPanel, {
      vault,
      isSaving: false,
      onImport,
    })
    const input = requireInputElement(
      view.getByTestId('google-authenticator-qr-image'),
    )
    const submit = requireButtonElement(
      view.getByTestId('google-authenticator-import-submit'),
    )

    expect(submit.disabled).toBe(true)
    await fireEvent.change(input, {
      target: { files: [new File(['first'], 'first.png')] },
    })
    await waitFor(() => expect(qrReads.image).toHaveBeenCalledTimes(1))
    await fireEvent.change(input, {
      target: { files: [new File(['second'], 'second.png')] },
    })
    await waitFor(() => {
      expect(
        view.getByTestId('google-authenticator-scanned-count').textContent,
      ).toContain('google_authenticator_import.scanned_count 2')
    })
    expect(view.container.textContent).not.toContain(firstUri)
    expect(view.container.textContent).not.toContain(secondUri)

    await fireEvent.click(submit)
    await waitFor(() => expect(onImport).toHaveBeenCalledTimes(1))
    expect(onImport).toHaveBeenCalledWith([firstUri, secondUri])
    await waitFor(() => {
      expect(
        view.getByTestId('google-authenticator-import-result').textContent,
      ).toContain('google_authenticator_import.result_imported 2')
    })
    expect(submit.disabled).toBe(true)
  })

  test('reads every QR image chosen at once and keeps an unreadable one visible', async () => {
    const firstUri = 'otpauth-migration://offline?data=first-of-many'
    const lastUri = 'otpauth-migration://offline?data=last-of-many'
    qrReads.image
      .mockReturnValueOnce(Effect.succeed([firstUri]))
      .mockReturnValueOnce(Effect.succeed([]))
      .mockReturnValueOnce(Effect.succeed([lastUri]))
    const onImport = vi.fn(async () => ImportReportFixture.complete())
    const view = render(GoogleAuthenticatorImportPanel, {
      vault,
      isSaving: false,
      onImport,
    })
    const input = requireInputElement(
      view.getByTestId('google-authenticator-qr-image'),
    )

    expect(input.multiple).toBe(true)
    await fireEvent.change(input, {
      target: {
        files: [
          new File(['1'], '1.jpg'),
          new File(['2'], '2.jpg'),
          new File(['3'], '3.jpg'),
        ],
      },
    })
    await waitFor(() => {
      expect(
        view.getByTestId('google-authenticator-scanned-count').textContent,
      ).toContain('google_authenticator_import.scanned_count 2')
      expect(
        view.getByTestId('google-authenticator-import-error').textContent,
      ).toContain(I18N_KEYS.GoogleAuthenticatorImportImageFailed)
    })

    await fireEvent.click(
      view.getByTestId('google-authenticator-import-submit'),
    )
    await waitFor(() =>
      expect(onImport).toHaveBeenCalledWith([firstUri, lastUri]),
    )
  })

  test('rejects duplicate, unrelated, and unreadable QR images before import', async () => {
    const migrationUri = 'otpauth-migration://offline?data=secret-payload'
    qrReads.image
      .mockReturnValueOnce(Effect.succeed([migrationUri]))
      .mockReturnValueOnce(Effect.succeed([migrationUri]))
      .mockReturnValueOnce(Effect.succeed(['https://example.com']))
      .mockReturnValueOnce(Effect.succeed([]))
    const view = render(GoogleAuthenticatorImportPanel, {
      vault,
      isSaving: false,
      onImport: vi.fn(async () => ImportReportFixture.complete()),
    })
    const input = requireInputElement(
      view.getByTestId('google-authenticator-qr-image'),
    )
    const upload = async (name: string) => {
      await fireEvent.change(input, {
        target: { files: [new File([name], name)] },
      })
    }
    const errorText = () =>
      view.getByTestId('google-authenticator-import-error').textContent

    await upload('first.png')
    await upload('duplicate.png')
    await waitFor(() => {
      expect(errorText()).toContain(
        I18N_KEYS.GoogleAuthenticatorImportDuplicateQr,
      )
    })
    await upload('other.png')
    await waitFor(() => {
      expect(errorText()).toContain(
        I18N_KEYS.GoogleAuthenticatorImportInvalidQr,
      )
    })
    await upload('blank.png')
    await waitFor(() => {
      expect(errorText()).toContain(
        I18N_KEYS.GoogleAuthenticatorImportImageFailed,
      )
    })
  })

  test('keeps the camera scanning and ignores codes it already collected', async () => {
    const firstUri = 'otpauth-migration://offline?data=first-batch'
    const secondUri = 'otpauth-migration://offline?data=second-batch'
    const camera = new CameraFixture()
    camera.install()
    qrReads.frame
      .mockReturnValueOnce(Effect.succeed([firstUri]))
      .mockReturnValueOnce(Effect.succeed([firstUri]))
      .mockReturnValueOnce(Effect.succeed([secondUri]))
      .mockReturnValue(Effect.succeed([]))
    const view = render(GoogleAuthenticatorImportPanel, {
      vault,
      isSaving: false,
      onImport: vi.fn(async () => ImportReportFixture.complete()),
    })
    const toggle = view.getByTestId('google-authenticator-camera-toggle')

    await fireEvent.click(toggle)
    await waitFor(() => {
      expect(
        view.getByTestId('google-authenticator-scanned-count').textContent,
      ).toContain('google_authenticator_import.scanned_count 2')
    })
    expect(qrReads.frame.mock.calls.length).toBeGreaterThanOrEqual(3)
    expect(
      view.queryAllByTestId('google-authenticator-import-error'),
    ).toHaveLength(0)
    expect(toggle.textContent).toContain(
      I18N_KEYS.GoogleAuthenticatorImportStopCamera,
    )

    await fireEvent.click(toggle)
    const [track] = camera.stream.getVideoTracks()
    await waitFor(() => expect(track?.readyState).toBe('ended'))
    expect(camera.getUserMedia).toHaveBeenCalledTimes(1)
    expect(toggle.textContent).toContain(
      I18N_KEYS.GoogleAuthenticatorImportScanCamera,
    )
  })

  test('reports a camera that cannot start', async () => {
    const camera = new CameraFixture()
    camera.getUserMedia.mockRejectedValueOnce(
      new DOMException('Permission denied', 'NotAllowedError'),
    )
    camera.install()
    const view = render(GoogleAuthenticatorImportPanel, {
      vault,
      isSaving: false,
      onImport: vi.fn(async () => ImportReportFixture.complete()),
    })
    const toggle = view.getByTestId('google-authenticator-camera-toggle')

    await fireEvent.click(toggle)
    await waitFor(() => {
      expect(
        view.getByTestId('google-authenticator-import-error').textContent,
      ).toContain(I18N_KEYS.GoogleAuthenticatorImportCameraFailed)
    })
    expect(toggle.textContent).toContain(
      I18N_KEYS.GoogleAuthenticatorImportScanCamera,
    )
  })
})
