import { I18N_KEYS } from '../../../../nook-web-shared/src/generated/i18n-keys'
import type { ComponentProps } from 'svelte'
import { describe, expect, test, vi } from 'vitest'
import { fireEvent, render, waitFor } from '@testing-library/svelte'
import {
  SecretType,
  default_password_generation_options,
  type NookSecretRecord,
  type PasswordGenerationOptions,
} from '$lib/nook'
import { TranslationMessage } from '$lib/vault/translation'
import { requireInputElement } from '../test-dom-helpers'
import type { VaultState } from '$lib/vault.svelte'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import AddSecretForm from '$lib/components/AddSecretForm.svelte'
import { SecretTypeSelectionKind } from '$lib/components/secret-form-state'
import { SecretEditorKind } from '$lib/components/secret-vault-state'
import { SecretMutationOutcome } from '$lib/vault/secret-operation-failure'
import { ok } from 'neverthrow'
import { SecretComponentTestFixture } from './secret-component-test-fixture'

type FormProps = ComponentProps<typeof AddSecretForm>
type ReplaceSecret = VaultState['handleReplaceSecret']

interface FieldEdit {
  readonly target: Pick<HTMLInputElement, 'value'>
}

interface AttachmentSelection {
  readonly target: { readonly files: readonly File[] }
}

/** A fresh editor and its vault callbacks for one component scenario. */
class SecretFormFixture {
  readonly onGeneratePassword = vi
    .fn<FormProps['onGeneratePassword']>()
    .mockReturnValue('rust-generated-password')
  readonly onReplaceSecret = vi
    .fn<ReplaceSecret>()
    .mockResolvedValue(ok(SecretMutationOutcome.Replaced))
  private readonly props: FormProps

  constructor() {
    const vault = VaultStateTestFixture.create()
    vi.spyOn(vault, 't').mockImplementation((request) =>
      new TranslationMessage(request).translationKey(),
    )
    this.props = {
      vault,
      isSaving: false,
      onAddSecret: vi
        .fn<FormProps['onAddSecret']>()
        .mockResolvedValue(ok(SecretMutationOutcome.Added)),
      onGeneratePassword: this.onGeneratePassword,
      onCancel: vi.fn(),
    }
  }

  renderNewSecret() {
    return render(AddSecretForm, this.props)
  }

  editLegacyAuthenticator() {
    const fields: Partial<NookSecretRecord> = {
      id: 'legacy-authenticator',
      type: SecretType.Authenticator,
      issuer: 'Legacy service',
      account: 'alice@example.com',
      websiteUrl: '',
      totpSecret: 'JBSWY3DPEHPK3PXP',
      algorithm: 'SHA256',
      digits: 8,
      period: 45,
      backupCodes: ['recovery-one', 'recovery-two'],
    }
    const props: FormProps = {
      ...this.props,
      onReplaceSecret: this.onReplaceSecret,
      editor: {
        kind: SecretEditorKind.Editing,
        record: SecretComponentTestFixture.record(fields),
      },
      selectedTypeState: {
        kind: SecretTypeSelectionKind.EditingFields,
        itemType: SecretType.Authenticator,
      },
    }
    return render(AddSecretForm, props)
  }
}

describe('AddSecretForm file attachment picker', () => {
  test('shows the file attachment type in the item picker', async () => {
    const view = new SecretFormFixture().renderNewSecret()

    expect(view.getByTestId('item-type-file-attachment')).toBeTruthy()
    await fireEvent.click(view.getByTestId('item-type-file-attachment'))
    const picker = requireInputElement(
      await view.findByTestId('file-attachment-input'),
    )
    expect(picker.type).toBe('file')
    expect(view.getByTestId('file-attachment-title')).toBeTruthy()
  })

  test('rejects an empty file and accepts a replacement', async () => {
    const view = new SecretFormFixture().renderNewSecret()
    await fireEvent.click(view.getByTestId('item-type-file-attachment'))
    const picker = requireInputElement(
      view.getByTestId('file-attachment-input'),
    )
    const noContent: BlobPart[] = []
    const empty: AttachmentSelection = {
      target: { files: [new File(noContent, 'empty.txt')] },
    }
    await fireEvent.change(picker, empty)
    expect(view.getByTestId('file-attachment-error')).toBeTruthy()
    expect(picker.value).toBe('')

    const content: BlobPart[] = ['sample']
    const retry: AttachmentSelection = {
      target: { files: [new File(content, 'retry.txt')] },
    }
    await fireEvent.change(picker, retry)
    const selected = await view.findByTestId('file-attachment-selected')
    expect(selected.textContent).toContain('retry.txt')
    expect(view.queryByTestId('file-attachment-error')).toBeFalsy()
    expect(view.getByTestId('file-attachment-title')).toHaveProperty(
      'value',
      'retry.txt',
    )
  })
})

describe('AddSecretForm password generation', () => {
  test('passes the Rust-owned default option contract to password generation', async () => {
    const fixture = new SecretFormFixture()
    const view = fixture.renderNewSecret()

    await fireEvent.click(view.getByTestId('item-type-login'))
    await fireEvent.click(view.getByTestId('password-generator-toggle'))
    await fireEvent.click(view.getByTestId('generate-password-btn'))

    const defaults: PasswordGenerationOptions =
      default_password_generation_options()
    expect(fixture.onGeneratePassword).toHaveBeenCalledWith(defaults)
    const secretValue = requireInputElement(view.getByTestId('secret-value'))
    expect(secretValue.value).toBe('rust-generated-password')
  })

  test('passes edited length and character classes through to generation', async () => {
    const fixture = new SecretFormFixture()
    const view = fixture.renderNewSecret()
    await fireEvent.click(view.getByTestId('item-type-login'))
    await fireEvent.click(view.getByTestId('password-generator-toggle'))
    const lengthInput: FieldEdit = { target: { value: '39' } }
    await fireEvent.input(view.getByRole('slider'), lengthInput)
    await fireEvent.click(view.getByLabelText('A-Z'))
    await fireEvent.click(view.getByLabelText('0-9'))
    await fireEvent.click(view.getByTestId('generate-password-btn'))

    const defaults = default_password_generation_options()
    const options: PasswordGenerationOptions = {
      length: 39,
      lowercase: defaults.lowercase,
      uppercase: !defaults.uppercase,
      numbers: !defaults.numbers,
      symbols: defaults.symbols,
    }
    expect(fixture.onGeneratePassword).toHaveBeenCalledWith(options)
  })

  test('keeps the entered value and autocomplete when revealing and concealing', async () => {
    const view = new SecretFormFixture().renderNewSecret()
    await fireEvent.click(view.getByTestId('item-type-login'))
    const input = view.getByTestId('secret-value')
    const toggle = view.getByTestId('toggle-password-visibility')
    const edit: FieldEdit = { target: { value: 'typed-value' } }
    await fireEvent.input(input, edit)
    expect(input.getAttribute('type')).toBe('password')
    await fireEvent.click(toggle)
    expect(input.getAttribute('type')).toBe('text')
    expect(view.getByDisplayValue(edit.target.value)).toBe(input)
    await fireEvent.click(toggle)
    expect(input.getAttribute('type')).toBe('password')
    expect(input.getAttribute('autocomplete')).toBe('new-password')
    expect(view.getByDisplayValue(edit.target.value)).toBe(input)
  })
})

describe('AddSecretForm note editing', () => {
  test('uses translated labels for both modes and an empty preview', async () => {
    const view = new SecretFormFixture().renderNewSecret()
    await fireEvent.click(view.getByTestId('item-type-secure-note'))
    expect(view.getByTestId('markdown-tab-write').textContent).toContain(
      I18N_KEYS.CommonEdit,
    )
    const preview = view.getByTestId('markdown-tab-preview')
    expect(preview.textContent).toContain(I18N_KEYS.AddSecretNotePreview)
    await fireEvent.click(preview)
    expect(view.getByText(I18N_KEYS.AddSecretNothingToPreview)).toBeTruthy()
  })

  test('preserves Markdown source when returning to the editor from preview', async () => {
    const view = new SecretFormFixture().renderNewSecret()
    await fireEvent.click(view.getByTestId('item-type-secure-note'))
    const edit: FieldEdit = { target: { value: '**First** line\nSecond line' } }
    await fireEvent.input(view.getByTestId('secret-value'), edit)
    await fireEvent.click(view.getByTestId('markdown-tab-preview'))
    expect(view.getByTestId('markdown-preview').textContent).toContain('First')
    await fireEvent.click(view.getByTestId('markdown-tab-write'))
    expect(view.getByTestId('secret-value')).toHaveProperty(
      'value',
      edit.target.value,
    )
  })
})

describe('AddSecretForm seed phrase editing', () => {
  test('distributes words and returns focus to the first field on clear', async () => {
    const view = new SecretFormFixture().renderNewSecret()
    await fireEvent.click(view.getByTestId('item-type-seed-phrase'))
    const first = view.getByTestId('seed-word-1')
    const second = view.getByTestId('seed-word-2')
    const words: FieldEdit = { target: { value: 'abandon about' } }
    await fireEvent.input(first, words)
    expect(first).toHaveProperty('value', 'abandon')
    expect(second).toHaveProperty('value', 'about')
    expect(first.hasAttribute('value')).toBe(false)
    expect(second.hasAttribute('value')).toBe(false)
    expect(document.activeElement).toBe(view.getByTestId('seed-word-3'))

    const clear = view.getByTestId('seed-phrase-clear-btn')
    await fireEvent.click(clear)
    expect(first).toHaveProperty('value', '')
    expect(second).toHaveProperty('value', '')
    expect(document.activeElement).toBe(first)
    expect(clear).toHaveProperty('disabled', true)
  })
})

describe('AddSecretForm authenticator editing', () => {
  test('preserves hidden settings when only setup-key formatting changes', async () => {
    const fixture = new SecretFormFixture()
    const view = fixture.editLegacyAuthenticator()

    const setupKey = await view.findByTestId('authenticator-secret')
    const edit: FieldEdit = { target: { value: 'jbsw-y3dp ehpk-3pxp====' } }
    await fireEvent.input(setupKey, edit)
    await fireEvent.click(view.getByTestId('save-secret-btn'))

    await waitFor(() =>
      expect(fixture.onReplaceSecret).toHaveBeenCalledTimes(1),
    )
    const [call] = fixture.onReplaceSecret.mock.calls
    if (!call) expect.fail('editing must replace the authenticator secret')
    const [request] = call
    expect(request.type).toBe(SecretType.Authenticator)
    expect(request.data).toContain('algorithm: SHA256')
    expect(request.data).toContain('digits: 8')
    expect(request.data).toContain('period: 45')
    expect(request.data).toContain('recovery-one')
    expect(request.data).toContain('recovery-two')
  })

  test('resets hidden protocol settings and recovery codes when the setup key changes', async () => {
    const fixture = new SecretFormFixture()
    const view = fixture.editLegacyAuthenticator()

    const setupKey = await view.findByTestId('authenticator-secret')
    const edit: FieldEdit = { target: { value: 'KRUGS4ZANFZSAYJA' } }
    await fireEvent.input(setupKey, edit)
    await fireEvent.click(view.getByTestId('save-secret-btn'))

    await waitFor(() =>
      expect(fixture.onReplaceSecret).toHaveBeenCalledTimes(1),
    )
    const [call] = fixture.onReplaceSecret.mock.calls
    if (!call) expect.fail('editing must replace the authenticator secret')
    const [request] = call
    expect(request.type).toBe(SecretType.Authenticator)
    expect(request.data).toContain('algorithm: SHA1')
    expect(request.data).toContain('digits: 6')
    expect(request.data).toContain('period: 30')
    expect(request.data).not.toContain('recovery-one')
    expect(request.data).not.toContain('recovery-two')
  })
})
